use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, TimeDelta, Utc};
use objc2::rc::autoreleasepool;
use objc2_foundation::NSUUID;
use opendefaults_core::CoreError;

#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub(crate) struct PendingMarker {
    request_id: String,
    target_key: String,
    pub(crate) expected_native_id: String,
    requested_at: DateTime<Utc>,
    pid: u32,
}

impl PendingMarker {
    pub(crate) fn is_active(&self) -> bool {
        let pid = libc::pid_t::try_from(self.pid).ok().filter(|pid| *pid > 0);
        let pid_alive = pid.is_some_and(|pid| {
            // Signal zero checks process existence without sending a signal.
            (unsafe { libc::kill(pid, 0) == 0 })
                || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
        });
        pid_alive || Utc::now() - self.requested_at <= TimeDelta::seconds(60)
    }
}

pub(crate) fn marker_path(dir: &Path, protocol: bool, native_key: &str) -> PathBuf {
    let safe = native_key
        .bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'+' => char::from(byte).to_string(),
            b'A'..=b'Z' => char::from(byte.to_ascii_lowercase()).to_string(),
            byte => format!("%{byte:02x}"),
        })
        .collect::<String>();
    let prefix = if protocol { "scheme" } else { "type" };
    dir.join(format!("{prefix}-{safe}.json"))
}

pub(crate) struct MarkerLock {
    path: PathBuf,
    _file: File,
}

fn pending_error(action: &str, error: impl std::fmt::Display) -> CoreError {
    CoreError::PlatformError(format!("could not {action} pending marker: {error}"))
}

pub(crate) fn read_marker(path: &Path) -> Result<Option<PendingMarker>, CoreError> {
    // Atomic replacement lets verification read a complete marker without taking a write lock.
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(pending_error("open", error)),
    };
    serde_json::from_reader(std::io::BufReader::new(file))
        .map(Some)
        .map_err(|error| pending_error("decode", error))
}

impl MarkerLock {
    pub(crate) fn acquire(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| pending_error("create directory for", error))?;
        }
        // Keep the companion lockfile inode stable across marker replacements.
        let mut lock_path = path.as_os_str().to_os_string();
        lock_path.push(".lock");
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(lock_path)
            .map_err(|error| pending_error("open lock for", error))?;
        loop {
            // Closing the file releases the advisory lock.
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
                return Ok(Self {
                    path: path.into(),
                    _file: file,
                });
            }
            let error = std::io::Error::last_os_error();
            if error.kind() != ErrorKind::Interrupted {
                return Err(pending_error("lock", error));
            }
        }
    }

    pub(crate) fn read(&self) -> Result<Option<PendingMarker>, CoreError> {
        read_marker(&self.path)
    }

    fn write(&self, marker: &PendingMarker) -> Result<(), CoreError> {
        let temporary = self
            .path
            .with_file_name(format!(".{}.tmp", marker.request_id));
        let data = serde_json::to_vec(marker).map_err(|error| pending_error("encode", error))?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .map_err(|error| pending_error("create temporary", error))?;
        let installed = file
            .write_all(&data)
            .and_then(|()| fs::rename(&temporary, &self.path));
        if installed.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        installed.map_err(|error| pending_error("install", error))
    }

    fn remove_if_matches(&self, request_id: &str) -> Result<(), CoreError> {
        if self
            .read()?
            .is_some_and(|marker| marker.request_id == request_id)
        {
            fs::remove_file(&self.path).map_err(|error| pending_error("remove", error))?;
        }
        Ok(())
    }

    pub(crate) fn reserve(
        &self,
        target_key: &str,
        expected_native_id: &str,
    ) -> Result<Option<PendingGuard>, CoreError> {
        if !active_requests()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(self.path.clone())
        {
            return Ok(None);
        }
        let request = PendingGuard {
            path: self.path.clone(),
            id: new_request_id(),
        };
        self.write(&PendingMarker {
            request_id: request.id.clone(),
            target_key: target_key.into(),
            expected_native_id: expected_native_id.into(),
            requested_at: Utc::now(),
            pid: std::process::id(),
        })?;
        Ok(Some(request))
    }
}

fn new_request_id() -> String {
    autoreleasepool(|_| NSUUID::UUID().UUIDString().to_string())
}

fn active_requests() -> &'static Mutex<HashSet<PathBuf>> {
    static ACTIVE: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

pub(crate) struct PendingGuard {
    path: PathBuf,
    id: String,
}

impl PendingGuard {
    pub(crate) fn finish(self) -> Result<(), CoreError> {
        let lock = MarkerLock::acquire(&self.path)?;
        let result = lock.remove_if_matches(&self.id);
        drop(self);
        result
    }
}

impl Drop for PendingGuard {
    fn drop(&mut self) {
        active_requests()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.path);
    }
}

#[cfg(test)]
pub(crate) struct TestDir(pub(crate) PathBuf);

#[cfg(test)]
impl TestDir {
    pub(crate) fn new() -> Self {
        let path = std::env::temp_dir().join(format!("opendefaults-{}", new_request_id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_completion_preserves_replacement() {
        let dir = TestDir::new();
        let path = marker_path(&dir.0, false, "public.jpeg");
        let lock = MarkerLock::acquire(&path).unwrap();
        let first = lock.reserve("jpg", "com.example.first").unwrap().unwrap();
        let replacement = PendingMarker {
            request_id: new_request_id(),
            target_key: "jpeg".into(),
            expected_native_id: "com.example.second".into(),
            requested_at: Utc::now(),
            pid: std::process::id(),
        };
        lock.write(&replacement).unwrap();
        drop(lock);

        first.finish().unwrap();
        let lock = MarkerLock::acquire(&path).unwrap();
        assert_eq!(
            lock.read().unwrap().unwrap().request_id,
            replacement.request_id
        );
        lock.remove_if_matches(&replacement.request_id).unwrap();
        assert!(lock.read().unwrap().is_none());
    }

    #[test]
    fn marker_paths_keep_protocols_and_content_types_distinct() {
        let dir = Path::new("pending");
        assert_ne!(
            marker_path(dir, true, "public.jpeg"),
            marker_path(dir, false, "public.jpeg")
        );
        assert_ne!(marker_path(dir, true, "a.b"), marker_path(dir, true, "a+b"));
        assert_eq!(marker_path(dir, false, "a/b").parent(), Some(dir));
    }
}
