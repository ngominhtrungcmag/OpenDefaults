use super::*;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Component;
use std::sync::atomic::{AtomicUsize, Ordering};

const CONFIG_UNUSABLE: &str = "A writable user XDG configuration directory is required";

pub(super) fn config_dir(env: &XdgEnv) -> Result<PathBuf, &'static str> {
    let home = &env.config_home;
    if !home.is_absolute() || home.components().any(|part| part == Component::ParentDir) {
        return Err(CONFIG_UNUSABLE);
    }
    for ancestor in home.ancestors() {
        let metadata = match fs::symlink_metadata(ancestor) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(_) => return Err(CONFIG_UNUSABLE),
        };
        if !metadata.is_dir() || !owner_can_write(&metadata) || metadata.mode() & 0o100 == 0 {
            return Err(CONFIG_UNUSABLE);
        }
        let config = fs::canonicalize(ancestor)
            .map_err(|_| CONFIG_UNUSABLE)?
            .join(home.strip_prefix(ancestor).map_err(|_| CONFIG_UNUSABLE)?);
        let protected = [
            "/etc",
            "/private/etc",
            "/usr",
            "/root",
            "/var/root",
            "/private/var/root",
        ];
        if config.parent().is_none()
            || protected.iter().any(|path| config.starts_with(path))
            || env.config_dirs.iter().chain(&env.data_dirs).any(|path| {
                !path.as_os_str().is_empty()
                    && (config.starts_with(path)
                        || fs::canonicalize(path).is_ok_and(|path| config.starts_with(path)))
            })
        {
            return Err(CONFIG_UNUSABLE);
        }
        return Ok(config);
    }
    Err(CONFIG_UNUSABLE)
}

fn owner_can_write(metadata: &Metadata) -> bool {
    // SAFETY: geteuid has no arguments and does not access caller memory.
    metadata.uid() == unsafe { libc::geteuid() } && metadata.mode() & 0o200 != 0
}

fn valid_desktop_id(id: &str) -> bool {
    id.strip_suffix(".desktop")
        .is_some_and(|name| !name.is_empty())
        && id.trim() == id
        && !id.contains(['=', ';', '[', ']', '/', '\\'])
        && !id.chars().any(char::is_control)
}

pub(super) fn target(
    env: &XdgEnv,
    mut snapshot: XdgSnapshot,
    mime: &str,
    id: &str,
) -> Result<PathBuf, &'static str> {
    if mime_type(mime).as_deref() != Some(mime) || !valid_desktop_id(id) {
        return Err("Invalid XDG MIME type or desktop ID");
    }
    if snapshot.installed(id).is_none() {
        return Err("The desktop entry is not installed");
    }
    let config = config_dir(env)?;
    let user_file = env.config_home.join("mimeapps.list");
    let desktop_file = snapshot.files.iter().find(|file| {
        file.path.parent() == Some(env.config_home.as_path())
            && file.path != user_file
            && file.defaults.get(mime).is_some_and(|ids| !ids.is_empty())
    });
    let path = if let Some(file) = desktop_file {
        config.join(file.path.file_name().expect("desktop MIME file has a name"))
    } else {
        // Check associations as they would be after cleaning the target file's removals.
        if let Some(ids) = snapshot
            .files
            .iter_mut()
            .find(|file| file.path == user_file)
            .and_then(|file| file.removed.get_mut(mime))
        {
            ids.retain(|removed| removed != id);
        }
        config.join("mimeapps.list")
    };
    if !writable_file(&path) {
        return Err(if path.ends_with("mimeapps.list") {
            "The user mimeapps.list cannot be safely updated"
        } else {
            "An active desktop-specific default cannot be safely updated"
        });
    }
    if !snapshot
        .associated(mime)
        .iter()
        .any(|entry| entry.reference.native_id == id)
    {
        return Err("The desktop entry is not associated with this MIME type");
    }
    Ok(path)
}

fn writable_file(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(metadata) => metadata.is_file() && owner_can_write(&metadata),
        Err(error) => error.kind() == ErrorKind::NotFound,
    }
}

pub(super) fn apply(
    adapter: &LinuxAdapter,
    env: &XdgEnv,
    plan: &ChangePlan,
) -> Result<ChangeResult, CoreError> {
    validate_key(&plan.key)?;
    let id = &plan.desired_handler.native_id;
    if !valid_desktop_id(id) {
        return Err(CoreError::InvalidInput("invalid XDG desktop ID".into()));
    }

    let snapshot = XdgSnapshot::load(env)?;
    let Some(mime) = snapshot.mime_for_key(&plan.key) else {
        return Ok(unsupported_change("No XDG MIME type maps to this key"));
    };
    let path = match target(env, snapshot, &mime, id) {
        Ok(path) => path,
        Err(reason) => return Ok(unsupported_change(reason)),
    };
    fs::create_dir_all(path.parent().expect("user MIME file has a parent"))
        .map_err(|error| write_error(&path, error))?;
    let lock = lock_file(&path).map_err(|error| write_error(&path, error))?;

    let snapshot = XdgSnapshot::load(env)?;
    let current = snapshot.observe(&plan.key);
    let handler_id = |observation: &ObservedAssociation| {
        observation
            .handler
            .as_ref()
            .map(|app| app.native_id.clone())
    };
    if current.native_type.as_deref() != Some(&mime)
        || plan.observed_before.as_ref().is_some_and(|before| {
            before.native_type != current.native_type || handler_id(before) != handler_id(&current)
        })
    {
        return Ok(conflict(
            current,
            "The default or MIME mapping changed since the plan was prepared",
        ));
    }
    match target(env, snapshot, &mime, id) {
        Ok(current_path) if current_path == path => {}
        Ok(_) => {
            return Ok(conflict(
                current,
                "XDG desktop precedence changed during the request",
            ))
        }
        Err(reason) => return Ok(unsupported_change(reason)),
    }
    update_file(&path, &mime, id).map_err(|error| write_error(&path, error))?;
    drop(lock);
    adapter.verify(&plan.key, &plan.desired_handler)
}

fn conflict(observed: ObservedAssociation, message: &str) -> ChangeResult {
    ChangeResult {
        outcome: ChangeOutcome::Conflict,
        observed_after: Some(observed),
        error: Some(message.into()),
    }
}

fn write_error(path: &Path, error: io::Error) -> CoreError {
    CoreError::PlatformError(format!(
        "cannot update XDG path {}: {error}",
        path.display()
    ))
}

fn lock_file(path: &Path) -> io::Result<File> {
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path.with_extension("list.lock"))?;
    let metadata = lock.metadata()?;
    if !metadata.is_file() || !owner_can_write(&metadata) || metadata.nlink() != 1 {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "unsafe MIME applications lockfile",
        ));
    }
    loop {
        // SAFETY: lock owns a live descriptor for the duration of the call.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(lock);
        }
        let error = io::Error::last_os_error();
        if error.kind() != ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn update_file(path: &Path, mime: &str, id: &str) -> io::Result<()> {
    let (content, permissions) = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(mut file) => {
            let metadata = file.metadata()?;
            if !metadata.is_file() || !owner_can_write(&metadata) {
                return Err(io::Error::new(
                    ErrorKind::PermissionDenied,
                    "unsafe MIME applications file",
                ));
            }
            let mut content = String::new();
            io::Read::read_to_string(&mut file, &mut content)?;
            (content, metadata.mode() & 0o777)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => (String::new(), 0o600),
        Err(error) => return Err(error),
    };
    let updated = update_content(&content, mime, id);
    if content == updated {
        return Ok(());
    }

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let (temp_path, mut temp) = loop {
        let temp_path = path.with_file_name(format!(
            ".mimeapps.{}.{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp_path)
        {
            Ok(file) => break (temp_path, file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let result = temp
        .write_all(updated.as_bytes())
        .and_then(|()| temp.set_permissions(fs::Permissions::from_mode(permissions)))
        .and_then(|()| temp.sync_all())
        .and_then(|()| fs::rename(&temp_path, path));
    if result.is_err() {
        let _ = fs::remove_file(temp_path);
    }
    result
}

fn update_content(content: &str, mime: &str, id: &str) -> String {
    let mut updated = String::new();
    let content = if let Some(content) = content.strip_prefix('\u{feff}') {
        updated.push('\u{feff}');
        content
    } else {
        content
    };
    let start = updated.len();
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let default = format!("{mime}={id};");
    let mut group = "";
    let mut default_position = None;
    let mut replaced_default = false;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim();
        let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
        if let Some(header) = trimmed
            .strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
        {
            group = header;
        }
        let value = trimmed
            .split_once('=')
            .filter(|(key, _)| key.trim().eq_ignore_ascii_case(mime));
        match (group, value) {
            ("Default Applications", Some(_)) => {
                updated.push_str(&default);
                updated.push_str(ending);
                replaced_default = true;
            }
            ("Removed Associations", Some((_, value)))
                if list_items(value).any(|item| item == id) =>
            {
                let remaining: Vec<_> = list_items(value).filter(|item| *item != id).collect();
                if !remaining.is_empty() {
                    updated.push_str(&format!("{mime}={};{ending}", remaining.join(";")));
                }
            }
            _ => updated.push_str(line),
        }
        if group == "Default Applications" {
            default_position = Some(updated.len());
        }
    }
    if !replaced_default {
        let position = default_position.unwrap_or(updated.len());
        let mut insertion = String::new();
        if position > start && !updated[..position].ends_with('\n') {
            insertion.push_str(newline);
        }
        if default_position.is_none() {
            insertion.push_str("[Default Applications]");
            insertion.push_str(newline);
        }
        insertion.push_str(&default);
        insertion.push_str(newline);
        updated.insert_str(position, &insertion);
    }
    updated
}
