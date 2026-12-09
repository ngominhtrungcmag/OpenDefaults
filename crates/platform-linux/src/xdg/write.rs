use super::*;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Component;
use std::sync::atomic::{AtomicUsize, Ordering};

const CONFIG_UNUSABLE: &str = "A writable user XDG configuration directory is required";
const ELEVATED: &str = "Run OpenDefaults as a regular user to change XDG defaults";

pub(super) fn config_dir(env: &XdgEnv) -> Result<PathBuf, &'static str> {
    if effective_uid() == 0 {
        return Err(ELEVATED);
    }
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

pub(super) fn effective_uid() -> libc::uid_t {
    // SAFETY: geteuid has no arguments and does not access caller memory.
    unsafe { libc::geteuid() }
}

fn owner_can_write(metadata: &Metadata) -> bool {
    metadata.uid() == effective_uid() && metadata.mode() & 0o200 != 0
}

fn valid_desktop_id(id: &str) -> bool {
    id.strip_suffix(".desktop")
        .is_some_and(|name| !name.is_empty())
        && id.trim() == id
        && !id.contains(['=', ';', '[', ']', '/', '\\'])
        && !id.chars().any(char::is_control)
}

pub(super) fn preview_destination(
    env: &XdgEnv,
    mut snapshot: XdgSnapshot,
    mime: &str,
    id: &str,
) -> Result<String, &'static str> {
    let path = target(env, &snapshot, mime)?;
    check_target(env, &mut snapshot, &path, mime, id)?;
    destination_note(&path).ok_or("The XDG destination path is not valid UTF-8")
}

fn destination_note(path: &Path) -> Option<String> {
    Some(format!("XDG write destination: {}", path.to_str()?))
}

fn target(env: &XdgEnv, snapshot: &XdgSnapshot, mime: &str) -> Result<PathBuf, &'static str> {
    let config = config_dir(env)?;
    let user_file = env.config_home.join("mimeapps.list");
    let desktop_file = snapshot.files.iter().find(|file| {
        file.path.parent() == Some(env.config_home.as_path())
            && file.path != user_file
            && file.defaults.get(mime).is_some_and(|ids| !ids.is_empty())
    });
    Ok(if let Some(file) = desktop_file {
        config.join(file.path.file_name().expect("desktop MIME file has a name"))
    } else {
        config.join("mimeapps.list")
    })
}

fn check_target(
    env: &XdgEnv,
    snapshot: &mut XdgSnapshot,
    path: &Path,
    mime: &str,
    id: &str,
) -> Result<(), &'static str> {
    if mime_type(mime).as_deref() != Some(mime) || !valid_desktop_id(id) {
        return Err("Invalid XDG MIME type or desktop ID");
    }
    if snapshot.installed(id).is_none() {
        return Err("The desktop entry is not installed");
    }
    if path.ends_with("mimeapps.list") {
        // Check associations as they would be after cleaning the target file's removals.
        let user_file = env.config_home.join("mimeapps.list");
        if let Some(ids) = snapshot
            .files
            .iter_mut()
            .find(|file| file.path == user_file)
            .and_then(|file| file.removed.get_mut(mime))
        {
            ids.retain(|removed| removed != id);
        }
    }
    if !writable_file(path) {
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
    Ok(())
}

fn writable_file(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(metadata) => metadata.is_file() && owner_can_write(&metadata),
        Err(error) => error.kind() == ErrorKind::NotFound,
    }
}

pub(super) fn apply(env: &XdgEnv, plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
    validate_key(&plan.key)?;
    let id = &plan.desired_handler.native_id;
    if !valid_desktop_id(id) {
        return Err(CoreError::InvalidInput("invalid XDG desktop ID".into()));
    }
    if !supports_write_role(&plan.key) {
        return Ok(unsupported_change(ROLE_UNSUPPORTED));
    }
    if effective_uid() == 0 {
        return Ok(unsupported_change(ELEVATED));
    }
    if plan.capability.write != CapabilityLevel::DirectWrite {
        return Ok(unsupported_change(
            plan.capability
                .notes
                .as_deref()
                .unwrap_or("The XDG change requires a supported preview"),
        ));
    }
    let mut snapshot = XdgSnapshot::load(env)?;
    let current = snapshot.observe(&plan.key);
    let path = match revalidate(env, &mut snapshot, plan, &current) {
        Ok(path) => path,
        Err((outcome, message)) => return Ok(rejected(current, outcome, message)),
    };
    drop(snapshot);
    fs::create_dir_all(path.parent().expect("user MIME file has a parent"))
        .map_err(|error| write_error(&path, error))?;
    let _lock = lock_file(&path).map_err(|error| write_error(&path, error))?;

    let destination = read_destination(&path).map_err(|error| write_error(&path, error))?;
    let source = env
        .config_home
        .join(path.file_name().expect("user MIME file has a name"));
    let mut snapshot = XdgSnapshot::load_with_destination(
        env,
        Some((
            &source,
            destination.as_ref().map(|file| file.content.as_str()),
        )),
    )?;
    let current = snapshot.observe(&plan.key);
    if let Err((outcome, message)) = revalidate(env, &mut snapshot, plan, &current) {
        return Ok(rejected(current, outcome, message));
    }
    let mime = current
        .native_type
        .as_deref()
        .expect("revalidated MIME type");
    if !update_file(&path, destination.as_ref(), mime, id)
        .map_err(|error| write_error(&path, error))?
    {
        let current = XdgSnapshot::load(env)?.observe(&plan.key);
        return Ok(rejected(
            current,
            ChangeOutcome::Conflict,
            "The XDG destination changed during the request; preview again",
        ));
    }
    drop(snapshot);
    Ok(XdgSnapshot::load(env)?.verify(&plan.key, id, Some(mime)))
}

fn revalidate(
    env: &XdgEnv,
    snapshot: &mut XdgSnapshot,
    plan: &ChangePlan,
    current: &ObservedAssociation,
) -> Result<PathBuf, (ChangeOutcome, &'static str)> {
    let stale = (
        ChangeOutcome::Conflict,
        "The XDG default or affected keys changed; preview again",
    );
    let before = plan.observed_before.as_ref().ok_or(stale.clone())?;
    let mime = current.native_type.as_deref().ok_or(stale.clone())?;
    if before.native_type != current.native_type
        || snapshot.affected_keys(mime) != plan.native_affected_keys
    {
        return Err(stale);
    }
    if snapshot.extension_is_ambiguous(&plan.key) {
        return Err((ChangeOutcome::Conflict, AMBIGUOUS_EXTENSION));
    }
    let unsupported = |reason| (ChangeOutcome::Unsupported, reason);
    let path = target(env, snapshot, mime).map_err(unsupported)?;
    if !destination_note(&path).is_some_and(|note| plan.warnings.contains(&note)) {
        return Err((
            ChangeOutcome::Conflict,
            "The XDG destination changed; preview again",
        ));
    }
    check_target(env, snapshot, &path, mime, &plan.desired_handler.native_id)
        .map_err(unsupported)?;
    if before.handler.as_ref().map(|app| &app.native_id)
        != current.handler.as_ref().map(|app| &app.native_id)
    {
        return Err(stale);
    }
    Ok(path)
}

fn rejected(observed: ObservedAssociation, outcome: ChangeOutcome, message: &str) -> ChangeResult {
    ChangeResult {
        outcome,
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

#[derive(PartialEq, Eq)]
struct DestinationSnapshot {
    content: String,
    identity: (u64, u64),
    changed: (i64, i64),
    mode: u32,
}

fn read_destination(path: &Path) -> io::Result<Option<DestinationSnapshot>> {
    let mut file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || !owner_can_write(&metadata) {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "unsafe MIME applications file",
        ));
    }
    let mut content = String::new();
    file.read_to_string(&mut content)?;
    Ok(Some(DestinationSnapshot {
        content,
        identity: (metadata.dev(), metadata.ino()),
        changed: (metadata.ctime(), metadata.ctime_nsec()),
        mode: metadata.mode() & 0o777,
    }))
}

fn destination_unchanged(path: &Path, expected: Option<&DestinationSnapshot>) -> io::Result<bool> {
    if read_destination(path)?.as_ref() != expected {
        return Ok(false);
    }
    // Check the directory entry again after reading from the open descriptor.
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(expected.is_some_and(|file| {
            metadata.is_file()
                && file.identity == (metadata.dev(), metadata.ino())
                && file.changed == (metadata.ctime(), metadata.ctime_nsec())
        })),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(expected.is_none()),
        Err(error) => Err(error),
    }
}

fn update_file(
    path: &Path,
    destination: Option<&DestinationSnapshot>,
    mime: &str,
    id: &str,
) -> io::Result<bool> {
    let (content, mode) = destination
        .map(|file| (file.content.as_str(), file.mode))
        .unwrap_or(("", 0o600));
    let updated = update_content(content, mime, id, path.ends_with("mimeapps.list"));
    if content == updated {
        return Ok(true);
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
    let result = (|| {
        temp.write_all(updated.as_bytes())?;
        temp.set_permissions(fs::Permissions::from_mode(mode))?;
        temp.sync_all()?;
        // shortcut: outside writers can still race this check and rename; closing that gap requires shared locking.
        if !destination_unchanged(path, destination)? {
            return Ok(false);
        }
        fs::rename(&temp_path, path)?;
        Ok(true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(temp_path);
    }
    result
}

fn update_content(content: &str, mime: &str, id: &str, clean_removals: bool) -> String {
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
            ("Default Applications", Some((_, value))) => {
                updated.push_str(&default);
                let mut seen = HashSet::from([id]);
                for fallback in list_items(value).filter(|item| seen.insert(*item)) {
                    updated.push_str(fallback);
                    updated.push(';');
                }
                updated.push_str(ending);
                replaced_default = true;
            }
            ("Removed Associations", Some((_, value)))
                if clean_removals && list_items(value).any(|item| item == id) =>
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

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;

    #[test]
    fn aborts_replacement_after_destination_contents_identity_or_absence_changes() {
        let fixture = Fixture::new();
        let original = "[Default Applications]\ntext/plain=old.desktop;\n";
        let unrelated_save =
            "[Default Applications]\ntext/plain=old.desktop;\nimage/png=viewer.desktop;\n";
        let path = fixture.write("config/mimeapps.list", original);
        let destination = read_destination(&path).unwrap().unwrap();

        fs::write(&path, unrelated_save).unwrap();
        assert!(!update_file(&path, Some(&destination), "text/plain", "new.desktop").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), unrelated_save);

        let destination = read_destination(&path).unwrap().unwrap();
        let replacement = fixture.write("config/replacement", unrelated_save);
        fs::rename(replacement, &path).unwrap();
        assert!(!update_file(&path, Some(&destination), "text/plain", "new.desktop").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), unrelated_save);

        fs::remove_file(&path).unwrap();
        let destination = read_destination(&path).unwrap();
        assert!(destination.is_none());
        fs::write(&path, unrelated_save).unwrap();
        assert!(!update_file(&path, destination.as_ref(), "text/plain", "new.desktop").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), unrelated_save);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }
}
