//! Run the native XDG smoke on Linux with
//! `cargo test --locked -p opendefaults-platform-linux native_xdg_read_only_smoke`.
//! For separate desktop QA, run `opendefaults get text/plain --json` and
//! `gio mime text/plain` as the same non-root user in a logged-in session.
//! Compare desktop IDs and record the distro, desktop, and GIO version. Repeat
//! with `x-scheme-handler/https` in GIO and `opendefaults get https --json`.
//! Record a fallback or disagreement as such. The adapter reads XDG files, and
//! the smoke test needs neither GIO nor a desktop session.

use crate::LinuxAdapter;
use chrono::Utc;
use opendefaults_core::{
    infer_portable_alias, well_known_types, ApplicationRef, AssociationKey, AssociationKind,
    AssociationRole, Capability, CapabilityLevel, ChangeOutcome, ChangePlan, ChangeResult,
    Confidence, CoreError, ObservedAssociation, PlatformAdapter, PlatformCapabilities,
    PlatformKind,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[cfg(unix)]
mod write;

const AMBIGUOUS_EXTENSION: &str =
    "This extension maps to multiple or case-dependent XDG types; use an explicit MIME type";
const ROLE_UNSUPPORTED: &str = "XDG uses one default per MIME type; choose the All role";

fn supports_write_role(key: &AssociationKey) -> bool {
    matches!(key.role, None | Some(AssociationRole::All))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgEnv {
    pub config_home: PathBuf,
    pub config_dirs: Vec<PathBuf>,
    pub data_home: PathBuf,
    pub data_dirs: Vec<PathBuf>,
    pub current_desktop: Vec<String>,
}

impl XdgEnv {
    pub fn from_system() -> Self {
        let home = std::env::home_dir().filter(|path| path.is_absolute());
        let home_path = |name, default| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .or_else(|| home.as_ref().map(|home| home.join(default)))
                .unwrap_or_default()
        };
        let paths = |name, defaults| {
            let paths = std::env::var_os(name)
                .map(|value| {
                    std::env::split_paths(&value)
                        .filter(|path| path.is_absolute())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if paths.is_empty() {
                defaults
            } else {
                paths
            }
        };
        Self {
            config_home: home_path("XDG_CONFIG_HOME", ".config"),
            config_dirs: paths("XDG_CONFIG_DIRS", vec!["/etc/xdg".into()]),
            data_home: home_path("XDG_DATA_HOME", ".local/share"),
            data_dirs: paths(
                "XDG_DATA_DIRS",
                vec!["/usr/local/share".into(), "/usr/share".into()],
            ),
            current_desktop: std::env::var("XDG_CURRENT_DESKTOP")
                .unwrap_or_default()
                .split(':')
                .filter(|name| !name.is_empty())
                .map(str::to_ascii_lowercase)
                .collect(),
        }
    }
}

impl LinuxAdapter {
    #[cfg(target_os = "linux")]
    pub fn new() -> Self {
        let mut adapter = Self::from_env(XdgEnv::from_system());
        if let Ok(release) = fs::read_to_string("/proc/sys/kernel/osrelease") {
            adapter.os_version = release.trim().to_owned();
        }
        adapter
    }

    pub fn from_env(env: XdgEnv) -> Self {
        Self {
            env: Some(env),
            os_version: "unknown".into(),
        }
    }

    fn env(&self) -> Result<&XdgEnv, CoreError> {
        self.env
            .as_ref()
            .ok_or_else(|| CoreError::Unsupported("native XDG discovery requires Linux".into()))
    }
}

fn write_capability(notes: Option<String>) -> Capability {
    Capability {
        read: true,
        write: if notes.is_some() {
            CapabilityLevel::Unsupported
        } else {
            CapabilityLevel::DirectWrite
        },
        notes,
    }
}

fn unsupported_change(message: &str) -> ChangeResult {
    ChangeResult {
        outcome: ChangeOutcome::Unsupported,
        observed_after: None,
        error: Some(message.into()),
    }
}

impl PlatformAdapter for LinuxAdapter {
    fn platform(&self) -> PlatformKind {
        PlatformKind::Linux
    }

    fn capabilities(&self) -> Result<PlatformCapabilities, CoreError> {
        #[cfg(unix)]
        let notes = write::config_dir(self.env()?).err().map(str::to_owned);
        #[cfg(not(unix))]
        let notes = {
            self.env()?;
            Some("XDG writes require Unix".into())
        };
        let capability = write_capability(notes);
        Ok(PlatformCapabilities {
            platform: self.platform(),
            os_version: self.os_version.clone(),
            discovery: true,
            file_associations: capability.clone(),
            protocol_handlers: capability,
            notes: Vec::new(),
        })
    }

    fn list_apps(&self) -> Result<Vec<ApplicationRef>, CoreError> {
        Ok(discover_apps(self.env()?)?
            .into_values()
            .filter_map(|entry| entry.map(|entry| entry.app))
            .filter(|app| !app.no_display)
            .map(|app| app.reference)
            .collect())
    }

    fn list_associations(&self) -> Result<Vec<ObservedAssociation>, CoreError> {
        let snapshot = XdgSnapshot::load(self.env()?)?;
        let mut observations: Vec<_> = well_known_types()
            .iter()
            .map(|item| match item.kind {
                AssociationKind::Protocol => AssociationKey::protocol(item.value),
                _ => AssociationKey::extension(item.value),
            })
            .map(|key| snapshot.observe(&key))
            .collect();
        let mut types = BTreeSet::new();
        types.extend(snapshot.declared.keys().map(String::as_str));
        for file in &snapshot.files {
            for map in [&file.defaults, &file.added, &file.removed] {
                types.extend(map.keys().map(String::as_str));
            }
        }
        for mime in types {
            let key = match mime.strip_prefix("x-scheme-handler/") {
                Some(scheme)
                    if well_known_types().iter().any(|item| {
                        item.kind == AssociationKind::Protocol && item.value == scheme
                    }) =>
                {
                    continue
                }
                Some(scheme) => AssociationKey::protocol(scheme),
                None => AssociationKey::content_type(mime),
            };
            observations.push(snapshot.observe(&key));
        }
        Ok(observations)
    }

    fn get_default(&self, key: &AssociationKey) -> Result<ObservedAssociation, CoreError> {
        let env = self.env()?;
        validate_key(key)?;
        Ok(XdgSnapshot::load(env)?.observe(key))
    }

    fn compatible_apps(&self, key: &AssociationKey) -> Result<Vec<ApplicationRef>, CoreError> {
        let env = self.env()?;
        validate_key(key)?;
        let snapshot = XdgSnapshot::load(env)?;
        Ok(snapshot
            .mime_for_key(key)
            .map(|mime| snapshot.associated(&mime))
            .unwrap_or_default()
            .into_iter()
            .map(|app| app.reference.clone())
            .collect())
    }

    fn plan_change(
        &self,
        key: &AssociationKey,
        app: &ApplicationRef,
    ) -> Result<ChangePlan, CoreError> {
        let env = self.env()?;
        validate_key(key)?;
        let snapshot = XdgSnapshot::load(env)?;
        let observed = snapshot.observe(key);
        let mut warnings = Vec::new();
        let native_affected_keys = observed
            .native_type
            .as_deref()
            .map(|mime| snapshot.affected_keys(mime))
            .unwrap_or_default();
        let limitation = if !supports_write_role(key) {
            Some(ROLE_UNSUPPORTED)
        } else if snapshot.extension_is_ambiguous(key) {
            Some(AMBIGUOUS_EXTENSION)
        } else if let Some(mime) = observed.native_type.as_deref() {
            if native_affected_keys.len() > 2 {
                warnings.push(format!(
                    "Multiple extensions share the XDG MIME type {mime}"
                ));
            }
            #[cfg(unix)]
            {
                match write::preview_destination(env, snapshot, mime, &app.native_id) {
                    Ok(note) => {
                        warnings.push(note);
                        None
                    }
                    Err(reason) => Some(reason),
                }
            }
            #[cfg(not(unix))]
            Some("XDG writes require Unix")
        } else {
            Some("No XDG MIME type maps to this key")
        };
        if let Some(reason) = limitation {
            warnings.push(reason.into());
        }
        Ok(ChangePlan {
            key: key.clone(),
            desired_handler: app.clone(),
            observed_before: Some(observed),
            native_affected_keys,
            capability: write_capability(limitation.map(str::to_owned)),
            warnings,
        })
    }

    fn apply_change(&self, plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
        #[cfg(unix)]
        return write::apply(self.env()?, plan);
        #[cfg(not(unix))]
        {
            self.env()?;
            validate_key(&plan.key)?;
            Ok(unsupported_change("XDG writes require Unix"))
        }
    }

    fn verify(
        &self,
        key: &AssociationKey,
        expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError> {
        validate_key(key)?;
        if !supports_write_role(key) {
            return Err(CoreError::Unsupported(ROLE_UNSUPPORTED.into()));
        }
        Ok(XdgSnapshot::load(self.env()?)?.verify(key, &expected.native_id, None))
    }

    fn open_system_settings(
        &self,
        _key: Option<&AssociationKey>,
    ) -> Result<ChangeResult, CoreError> {
        self.env()?;
        Ok(unsupported_change(
            "No XDG default application settings launcher is available",
        ))
    }
}

fn validate_key(key: &AssociationKey) -> Result<(), CoreError> {
    let input = match key.kind {
        AssociationKind::Extension => format!(".{}", key.value),
        AssociationKind::Protocol => format!("{}:", key.value),
        AssociationKind::ContentType => key.value.clone(),
    };
    let parsed = AssociationKey::parse(input)?;
    if parsed.kind != key.kind || !parsed.value.eq_ignore_ascii_case(&key.value) {
        return Err(CoreError::InvalidInput(
            "invalid XDG association key".into(),
        ));
    }
    Ok(())
}

struct DesktopEntry {
    reference: ApplicationRef,
    no_display: bool,
}

struct InstalledApp {
    app: DesktopEntry,
    rank: usize,
}

type DesktopApps = BTreeMap<String, Option<InstalledApp>>;

#[derive(Default)]
struct MimeApps {
    rank: usize,
    #[cfg(unix)]
    path: PathBuf,
    defaults: HashMap<String, Vec<String>>,
    added: HashMap<String, Vec<String>>,
    removed: HashMap<String, Vec<String>>,
}

struct XdgSnapshot {
    apps: DesktopApps,
    declared: HashMap<String, Vec<String>>,
    files: Vec<MimeApps>,
    globs: HashMap<String, ExtensionGlobs>,
    observed_at: chrono::DateTime<Utc>,
}

impl XdgSnapshot {
    fn load(env: &XdgEnv) -> Result<Self, CoreError> {
        Self::load_with_destination(env, None)
    }

    fn load_with_destination(
        env: &XdgEnv,
        destination: Option<(&Path, Option<&str>)>,
    ) -> Result<Self, CoreError> {
        let mut files = Vec::new();
        for root in roots(&env.config_home, &env.config_dirs) {
            read_mime_files(
                root,
                &env.current_desktop,
                0,
                false,
                &mut files,
                destination,
            )?;
        }
        let mut globs = HashMap::new();
        for (rank, root) in data_roots(env) {
            read_mime_files(
                &root.join("applications"),
                &env.current_desktop,
                rank,
                rank > 0,
                &mut files,
                destination,
            )?;
            if let Some(content) = read_config(&root.join("mime/globs2"))? {
                load_globs(&content, &mut globs);
            }
        }
        let apps = discover_apps(env)?;
        let mut declared: HashMap<String, Vec<String>> = HashMap::new();
        for entry in apps.values().flatten() {
            let app = &entry.app.reference;
            for mime in &app.supported_types {
                declared
                    .entry(mime.clone())
                    .or_default()
                    .push(app.native_id.clone());
            }
        }
        Ok(Self {
            apps,
            declared,
            files,
            globs,
            observed_at: Utc::now(),
        })
    }

    fn mime_for_key(&self, key: &AssociationKey) -> Option<String> {
        let value = key.value.to_ascii_lowercase();
        match key.kind {
            AssociationKind::Protocol => Some(format!("x-scheme-handler/{value}")),
            AssociationKind::ContentType => value.contains('/').then_some(value),
            AssociationKind::Extension => self.preferred_extension_mime(&value).map(str::to_owned),
        }
    }

    fn preferred_extension_mime(&self, extension: &str) -> Option<&str> {
        self.globs
            .get(extension)
            .and_then(|globs| globs.primary.as_ref()?.1.first().map(String::as_str))
            .or_else(|| common_extension_mime(extension))
    }

    fn extension_is_ambiguous(&self, key: &AssociationKey) -> bool {
        if key.kind != AssociationKind::Extension {
            return false;
        }
        let extension = key.value.to_ascii_lowercase();
        let preferred = self.preferred_extension_mime(&extension);
        self.globs
            .get(&extension)
            .is_some_and(|globs| globs.possible_mimes().any(|mime| Some(mime) != preferred))
    }

    fn affected_keys(&self, mime: &str) -> Vec<String> {
        std::iter::once(mime.to_owned())
            .chain(
                self.extensions_for_mime(mime)
                    .into_iter()
                    .map(|ext| format!(".{ext}")),
            )
            .collect()
    }

    fn extensions_for_mime(&self, mime: &str) -> BTreeSet<&str> {
        self.globs
            .keys()
            .map(String::as_str)
            .chain(
                well_known_types()
                    .iter()
                    .filter(|item| item.kind == AssociationKind::Extension)
                    .map(|item| item.value),
            )
            .chain(COMMON_EXTENSION_MIMES.iter().map(|(ext, _)| *ext))
            .filter(|ext| {
                self.preferred_extension_mime(ext) == Some(mime)
                    || self.globs.get(*ext).is_some_and(|globs| {
                        globs.possible_mimes().any(|candidate| candidate == mime)
                    })
            })
            .collect()
    }

    fn installed(&self, id: &str) -> Option<&InstalledApp> {
        self.apps.get(id)?.as_ref()
    }

    fn associated(&self, mime: &str) -> Vec<&DesktopEntry> {
        let mut associated = Vec::new();
        let mut blocked = HashSet::new();
        for file in &self.files {
            for id in file.added.get(mime).into_iter().flatten() {
                if let Some(entry) = self.installed(id) {
                    if entry.rank >= file.rank && blocked.insert(id.as_str()) {
                        associated.push((file.rank, &entry.app));
                    }
                }
            }
            for id in file.removed.get(mime).into_iter().flatten() {
                if self
                    .installed(id)
                    .is_some_and(|entry| entry.rank >= file.rank)
                {
                    blocked.insert(id);
                }
            }
        }
        for id in self.declared.get(mime).into_iter().flatten() {
            if blocked.insert(id) {
                if let Some(entry) = self.installed(id) {
                    associated.push((entry.rank, &entry.app));
                }
            }
        }
        // Within one directory, additions take precedence over desktop declarations.
        associated.sort_by_key(|(rank, _)| *rank);
        associated.into_iter().map(|(_, app)| app).collect()
    }

    fn observe(&self, key: &AssociationKey) -> ObservedAssociation {
        let native_type = self.mime_for_key(key);
        let known = well_known_types()
            .iter()
            .find(|item| item.kind == key.kind && item.value.eq_ignore_ascii_case(&key.value));
        let mut source = "XDG MIME applications";
        let mut confidence = Confidence::Unknown;
        let handler = native_type.as_deref().and_then(|mime| {
            let associated = self.associated(mime);
            let default = self.files.iter().find_map(|file| {
                file.defaults
                    .get(mime)?
                    .iter()
                    .find_map(|id| associated.iter().find(|app| app.reference.native_id == *id))
            });
            if let Some(app) = default {
                source = "XDG MIME application defaults";
                confidence = Confidence::High;
                Some(app.reference.clone())
            } else {
                associated.first().map(|app| {
                    source = "XDG MIME association fallback";
                    confidence = Confidence::Medium;
                    app.reference.clone()
                })
            }
        });
        ObservedAssociation {
            key: key.clone(),
            category: known.map(|item| item.category.into()),
            description: known.map(|item| item.description.into()),
            native_type,
            handler,
            source: source.into(),
            observed_at: self.observed_at,
            confidence,
        }
    }

    fn verify(&self, key: &AssociationKey, id: &str, planned_mime: Option<&str>) -> ChangeResult {
        let observed = self.observe(key);
        let (outcome, error) =
            if planned_mime.is_some() && observed.native_type.as_deref() != planned_mime {
                (
                    ChangeOutcome::Conflict,
                    Some("The XDG MIME mapping changed since the plan was prepared"),
                )
            } else if self.extension_is_ambiguous(key) {
                (ChangeOutcome::Unknown, Some(AMBIGUOUS_EXTENSION))
            } else if observed.confidence != Confidence::High {
                (
                    ChangeOutcome::Unknown,
                    Some("No explicit XDG default could be verified"),
                )
            } else if observed
                .handler
                .as_ref()
                .is_some_and(|handler| handler.native_id == id)
            {
                (ChangeOutcome::Verified, None)
            } else {
                (
                    ChangeOutcome::Conflict,
                    Some("Observed XDG default differs from expected"),
                )
            };
        ChangeResult {
            outcome,
            observed_after: Some(observed),
            error: error.map(str::to_owned),
        }
    }
}

fn roots<'a>(home: &'a Path, dirs: &'a [PathBuf]) -> impl Iterator<Item = &'a Path> {
    std::iter::once(home)
        .chain(dirs.iter().map(PathBuf::as_path))
        .filter(|path| !path.as_os_str().is_empty())
}

fn data_roots(env: &XdgEnv) -> impl Iterator<Item = (usize, &Path)> {
    std::iter::once(env.data_home.as_path())
        .chain(env.data_dirs.iter().map(PathBuf::as_path))
        .enumerate()
        .filter(|(_, path)| !path.as_os_str().is_empty())
}

fn read_config(path: &Path) -> Result<Option<String>, CoreError> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(read_error(path, &error)),
    }
    match fs::read_to_string(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) => {
            Ok(None)
        }
        Err(error) => Err(read_error(path, &error)),
    }
}

fn read_error(path: &Path, error: &std::io::Error) -> CoreError {
    CoreError::PlatformError(format!("cannot read XDG path {}: {error}", path.display()))
}

fn discover_apps(env: &XdgEnv) -> Result<DesktopApps, CoreError> {
    let mut apps = BTreeMap::new();
    for (rank, root) in data_roots(env) {
        scan_apps(&root.join("applications"), "", rank, &mut apps)?;
    }
    Ok(apps)
}

fn scan_apps(
    dir: &Path,
    prefix: &str,
    rank: usize,
    apps: &mut DesktopApps,
) -> Result<(), CoreError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(read_error(dir, &error)),
    };
    let mut entries = entries
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| read_error(dir, &error))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for item in entries {
        let name = item.file_name();
        let Some(name) = name.to_str() else { continue };
        let path = item.path();
        let file_type = item
            .file_type()
            .map_err(|error| read_error(&path, &error))?;
        let id = format!("{prefix}{name}");
        if file_type.is_dir() {
            scan_apps(&path, &format!("{id}-"), rank, apps)?;
        } else if name.ends_with(".desktop") && !apps.contains_key(&id) {
            if let Some(content) = read_config(&path)? {
                let fields: HashMap<_, _> = fields(&content)
                    .filter(|(group, _, _)| *group == "Desktop Entry")
                    .map(|(_, key, value)| (key, value))
                    .collect();
                if fields.get("Hidden") == Some(&"true")
                    || fields
                        .get("TryExec")
                        .is_some_and(|value| !try_exec_available(value))
                {
                    // Keep lower-priority files from supplying the same desktop ID.
                    apps.insert(id, None);
                } else if let Some(app) = parse_desktop_entry(&id, &fields) {
                    apps.insert(id, Some(InstalledApp { app, rank }));
                }
            }
        }
    }
    Ok(())
}

fn fields(content: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut group = "";
    content
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(move |line| {
            let line = line.trim();
            if let Some(header) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                group = header;
                return None;
            }
            if line.starts_with(['#', ';']) {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            Some((group, key.trim(), value.trim()))
        })
}

fn parse_desktop_entry(id: &str, fields: &HashMap<&str, &str>) -> Option<DesktopEntry> {
    if fields.get("Type") != Some(&"Application") {
        return None;
    }
    let name = unescape(fields.get("Name")?);
    if name.is_empty() {
        return None;
    }
    let executable_path = fields.get("Exec").and_then(|value| executable(value));
    if executable_path.is_none() && fields.get("DBusActivatable") != Some(&"true") {
        return None;
    }

    let supported_types = fields
        .get("MimeType")
        .into_iter()
        .flat_map(|value| list_items(value))
        .filter_map(mime_type)
        .collect();
    Some(DesktopEntry {
        reference: ApplicationRef {
            portable_alias: infer_portable_alias(id, &name).map(str::to_owned),
            native_id: id.into(),
            name,
            executable_path,
            version: None,
            available: true,
            supported_types,
        },
        no_display: fields.get("NoDisplay") == Some(&"true"),
    })
}

fn try_exec_available(value: &str) -> bool {
    let value = unescape(value);
    if value.is_empty() {
        return false;
    }
    let executable = Path::new(&value);
    if executable.is_absolute() {
        return executable_file(executable);
    }
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|directory| executable_file(&directory.join(executable)))
    })
}

fn executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: c_path is a live NUL-terminated string.
        unsafe { libc::access(c_path.as_ptr(), libc::X_OK) == 0 }
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn unescape(value: &str) -> String {
    let mut text = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            text.push(ch);
            continue;
        }
        match chars.next() {
            Some('s') => text.push(' '),
            Some('n') => text.push('\n'),
            Some('r') => text.push('\r'),
            Some('t') => text.push('\t'),
            Some('\\') => text.push('\\'),
            Some(ch) => {
                text.push('\\');
                text.push(ch);
            }
            None => text.push('\\'),
        }
    }
    text
}

fn executable(value: &str) -> Option<String> {
    let value = unescape(value);
    if let Some(quoted) = value.strip_prefix('"') {
        let mut name = String::new();
        let mut chars = quoted.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '"' => return (!name.is_empty()).then_some(name),
                '\\' => name.push(chars.next()?),
                _ => name.push(ch),
            }
        }
        None
    } else {
        value.split_ascii_whitespace().next().map(str::to_owned)
    }
}

fn read_mime_files(
    dir: &Path,
    desktops: &[String],
    rank: usize,
    legacy: bool,
    files: &mut Vec<MimeApps>,
    destination: Option<(&Path, Option<&str>)>,
) -> Result<(), CoreError> {
    for desktop in desktops {
        if !desktop.is_empty()
            && desktop
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || b"_+-".contains(&ch))
        {
            let name = format!("{}-mimeapps.list", desktop.to_ascii_lowercase());
            read_mime_file(&dir.join(name), rank, false, files, destination)?;
        }
    }
    // Desktop-specific files may only define defaults. The generic user file
    // also carries Added/Removed Associations.
    read_mime_file(&dir.join("mimeapps.list"), rank, true, files, destination)?;
    if legacy {
        read_mime_file(&dir.join("defaults.list"), rank, false, files, destination)?;
    }
    Ok(())
}

fn read_mime_file(
    path: &Path,
    rank: usize,
    allow_overrides: bool,
    files: &mut Vec<MimeApps>,
    destination: Option<(&Path, Option<&str>)>,
) -> Result<(), CoreError> {
    let from_disk;
    let content = match destination {
        Some((destination_path, content)) if destination_path == path => content,
        _ => {
            from_disk = read_config(path)?;
            from_disk.as_deref()
        }
    };
    if let Some(content) = content {
        let mut file = MimeApps {
            rank,
            #[cfg(unix)]
            path: path.to_owned(),
            ..MimeApps::default()
        };
        for (group, key, value) in fields(content) {
            let map = match group {
                "Default Applications" => &mut file.defaults,
                "Added Associations" if allow_overrides => &mut file.added,
                "Removed Associations" if allow_overrides => &mut file.removed,
                _ => continue,
            };
            if let Some(mime) = mime_type(key) {
                map.insert(mime, list_items(value).map(str::to_owned).collect());
            }
        }
        files.push(file);
    }
    Ok(())
}

fn list_items(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(';')
        .map(str::trim)
        .filter(|item| !item.is_empty())
}

fn mime_type(value: &str) -> Option<String> {
    value.contains('/').then_some(())?;
    let mime = AssociationKey::parse(value).ok()?.value;
    if let Some(scheme) = mime.strip_prefix("x-scheme-handler/") {
        AssociationKey::parse(format!("{scheme}:")).ok()?;
    }
    Some(mime)
}

#[derive(Default)]
struct ExtensionGlobs {
    primary: Option<(u8, Vec<String>)>,
    case_sensitive: Vec<(u8, String)>,
}

impl ExtensionGlobs {
    fn possible_mimes(&self) -> impl Iterator<Item = &str> {
        self.primary
            .iter()
            .flat_map(|(_, mimes)| mimes.iter().map(String::as_str))
            .chain(self.case_sensitive.iter().filter_map(|(weight, mime)| {
                (*weight
                    >= self
                        .primary
                        .as_ref()
                        .map(|(weight, _)| *weight)
                        .unwrap_or(0))
                .then_some(mime.as_str())
            }))
    }
}

// shortcut: extension keys model simple suffix globs, use full MIME detection for file-based lookups.
fn load_globs(content: &str, globs: &mut HashMap<String, ExtensionGlobs>) {
    for line in content.lines() {
        let mut parts = line.split(':');
        let (Some(weight), Some(mime), Some(pattern)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(weight), Some(mime), Some(ext)) = (
            weight.parse::<u8>(),
            mime_type(mime),
            pattern.strip_prefix("*."),
        ) else {
            continue;
        };
        if AssociationKey::parse(format!(".{ext}")).is_err() {
            continue;
        }
        let entry = globs.entry(ext.to_ascii_lowercase()).or_default();
        if parts
            .next()
            .is_some_and(|flags| flags.split(',').any(|flag| flag == "cs"))
        {
            entry.case_sensitive.push((weight, mime));
        } else {
            match &mut entry.primary {
                Some((best, mimes)) if weight == *best => {
                    if !mimes.contains(&mime) {
                        mimes.push(mime);
                    }
                }
                Some((best, _)) if weight < *best => {}
                _ => entry.primary = Some((weight, vec![mime])),
            }
        }
    }
}

const COMMON_EXTENSION_MIMES: &[(&str, &str)] = &[
    ("cs", "text/x-csharp"),
    ("css", "text/css"),
    ("gz", "application/gzip"),
    ("htm", "text/html"),
    ("html", "text/html"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("js", "text/javascript"),
    ("json", "application/json"),
    ("markdown", "text/markdown"),
    ("md", "text/markdown"),
    ("mp3", "audio/mpeg"),
    ("mp4", "video/mp4"),
    ("pdf", "application/pdf"),
    ("png", "image/png"),
    ("py", "text/x-python"),
    ("rs", "text/rust"),
    ("sql", "application/sql"),
    ("svg", "image/svg+xml"),
    ("tar", "application/x-tar"),
    ("toml", "application/toml"),
    ("ts", "text/typescript"),
    ("tsx", "text/tsx"),
    ("txt", "text/plain"),
    ("yaml", "application/yaml"),
    ("yml", "application/yaml"),
    ("zip", "application/zip"),
];

fn common_extension_mime(extension: &str) -> Option<&'static str> {
    COMMON_EXTENSION_MIMES
        .iter()
        .find(|(ext, _)| *ext == extension)
        .map(|(_, mime)| *mime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    pub(super) struct Fixture {
        root: PathBuf,
        env: XdgEnv,
    }

    impl Fixture {
        pub(super) fn new() -> Self {
            let root = loop {
                let root = std::env::temp_dir().join(format!(
                    "opendefaults-linux-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&root) {
                    Ok(()) => break root,
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("{error}"),
                }
            };
            let env = XdgEnv {
                config_home: root.join("config"),
                config_dirs: vec![root.join("config-system"), root.join("config-system-2")],
                data_home: root.join("data"),
                data_dirs: vec![root.join("data-system"), root.join("data-system-2")],
                current_desktop: vec!["gnome".into(), "xfce".into()],
            };
            Self { root, env }
        }

        pub(super) fn write(&self, path: impl AsRef<Path>, content: &str) -> PathBuf {
            let path = self.root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            path
        }

        fn app(&self, dir: &str, id: &str, mime: &str, extra: &str) {
            self.write(
                Path::new(dir).join("applications").join(id),
                &format!("[Desktop Entry]\nType=Application\nName=Editor\nExec=editor %f\nMimeType={mime};\n{extra}"),
            );
        }

        fn adapter(&self) -> LinuxAdapter {
            LinuxAdapter::from_env(self.env.clone())
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn default_id(adapter: &LinuxAdapter, key: AssociationKey) -> String {
        adapter
            .get_default(&key)
            .unwrap()
            .handler
            .unwrap()
            .native_id
    }

    #[test]
    fn resolves_defaults_in_location_and_desktop_order() {
        let fixture = Fixture::new();
        let ranked = [
            "config/gnome-mimeapps.list",
            "config/xfce-mimeapps.list",
            "config/mimeapps.list",
            "config-system/mimeapps.list",
            "config-system-2/gnome-mimeapps.list",
            "data/applications/gnome-mimeapps.list",
            "data/applications/mimeapps.list",
            "data-system/applications/gnome-mimeapps.list",
            "data-system/applications/mimeapps.list",
            "data-system/applications/defaults.list",
            "data-system-2/applications/mimeapps.list",
        ];
        let mut files = Vec::new();
        for (index, path) in ranked.iter().enumerate() {
            let id = format!("editor-{index}.desktop");
            fixture.app("data-system", &id, "text/markdown", "");
            files.push((
                fixture.write(
                    path,
                    &format!("[Default Applications]\ntext/markdown=missing.desktop;{id};\n"),
                ),
                id,
            ));
        }
        let adapter = fixture.adapter();
        for (file, id) in files {
            assert_eq!(default_id(&adapter, AssociationKey::extension("md")), id);
            fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn association_overrides_apply_to_their_own_and_lower_data_directories() {
        let fixture = Fixture::new();
        fixture.app("data", "user.desktop", "text/plain", "");
        fixture.app("data-system", "removed.desktop", "text/plain", "");
        fixture.app("data-system", "added.desktop", "text/markdown", "");
        fixture.app("data-system", "survivor.desktop", "text/plain", "");
        let config = fixture.write(
            "config/mimeapps.list",
            "[Removed Associations]\ntext/plain=removed.desktop;\n[Added Associations]\ntext/plain=added.desktop;\n",
        );
        fixture.write(
            "config/gnome-mimeapps.list",
            "[Removed Associations]\ntext/plain=survivor.desktop;\n",
        );
        fixture.write(
            "data-system/applications/mimeapps.list",
            "[Default Applications]\ntext/plain=removed.desktop;non-handler.desktop;\n[Removed Associations]\ntext/plain=added.desktop;user.desktop;\n",
        );
        fixture.app("data-system", "non-handler.desktop", "image/png", "");

        let adapter = fixture.adapter();
        let key = AssociationKey::content_type("text/plain");
        let ids: Vec<_> = adapter
            .compatible_apps(&key)
            .unwrap()
            .into_iter()
            .map(|app| app.native_id)
            .collect();
        assert_eq!(ids, ["added.desktop", "user.desktop", "survivor.desktop"]);
        assert_eq!(default_id(&adapter, key.clone()), "added.desktop");
        fs::remove_file(config).unwrap();
        assert_eq!(default_id(&adapter, key.clone()), "removed.desktop");
        fixture.write(
            "data-system/applications/mimeapps.list",
            "[Added Associations]\ntext/plain=added.desktop;\n",
        );
        assert_eq!(default_id(&adapter, key), "user.desktop");
    }

    #[test]
    fn parses_desktop_entries_and_masks_hidden_system_copies() {
        let fixture = Fixture::new();
        fixture.app("data-system", "masked.desktop", "text/plain", "");
        fixture.write(
            "data/applications/masked.desktop",
            "[Desktop Entry]\nHidden=true\n",
        );
        fixture.write(
            "data/applications/kde/firefox.desktop",
            "[Desktop Entry]\r\nType=Application\r\nName=Firefox\r\nExec=\"/opt/Browser App/firefox\" %u\r\nMimeType=text/html;x-scheme-handler/https;\r\n[Desktop Action Demo]\r\nName=Ignored\r\n",
        );
        fixture.app(
            "data",
            "no-display.desktop",
            "text/plain",
            "NoDisplay=true\n",
        );
        fixture.write(
            "data/applications/link.desktop",
            "[Desktop Entry]\nType=Link\nName=Link\nExec=unused\n",
        );
        let adapter = fixture.adapter();
        let apps = adapter.list_apps().unwrap();
        assert_eq!(apps.len(), 1);
        let app = &apps[0];
        assert_eq!(app.native_id, "kde-firefox.desktop");
        assert_eq!(app.name, "Firefox");
        assert_eq!(app.portable_alias.as_deref(), Some("firefox"));
        assert_eq!(
            app.executable_path.as_deref(),
            Some("/opt/Browser App/firefox")
        );
        assert_eq!(app.supported_types, ["text/html", "x-scheme-handler/https"]);
        assert_eq!(
            default_id(&adapter, AssociationKey::extension("txt")),
            "no-display.desktop"
        );
    }

    #[test]
    fn resolves_globs_and_protocols_and_verifies_fresh_reads() {
        let fixture = Fixture::new();
        fixture.app("data", "editor.desktop", "text/markdown", "");
        fixture.app("data", "browser.desktop", "x-scheme-handler/https", "");
        fixture.write(
            "data/mime/globs2",
            "10:text/plain:*.md\n70:application/x-example:*.example\n",
        );
        fixture.write("data-system/mime/globs2", "50:text/markdown:*.md\n");
        let config = fixture.write(
            "config/mimeapps.list",
            "[Default Applications]\ntext/markdown=editor.desktop;\nx-scheme-handler/https=browser.desktop;\n",
        );
        let adapter = fixture.adapter();
        let md = AssociationKey::extension(".md");
        let observed = adapter.get_default(&md).unwrap();
        assert_eq!(observed.native_type.as_deref(), Some("text/markdown"));
        let editor = observed.handler.unwrap();
        assert_eq!(editor.native_id, "editor.desktop");
        assert_eq!(
            default_id(&adapter, AssociationKey::protocol("https")),
            "browser.desktop"
        );
        assert_eq!(
            adapter
                .get_default(&AssociationKey::extension("example"))
                .unwrap()
                .native_type
                .as_deref(),
            Some("application/x-example")
        );
        assert_eq!(
            adapter
                .get_default(&AssociationKey::extension("json"))
                .unwrap()
                .native_type
                .as_deref(),
            Some("application/json")
        );
        assert!(adapter
            .get_default(&AssociationKey::extension("unknown-ext"))
            .unwrap()
            .native_type
            .is_none());
        assert!(adapter
            .list_associations()
            .unwrap()
            .iter()
            .any(|item| item.key == md && item.handler.is_some()));

        assert_eq!(
            adapter.open_system_settings(None).unwrap().outcome,
            ChangeOutcome::Unsupported
        );
        assert_eq!(
            adapter.verify(&md, &editor).unwrap().outcome,
            ChangeOutcome::Verified
        );
        fixture.app("data", "second.desktop", "text/markdown", "");
        fs::write(
            config,
            "[Default Applications]\ntext/markdown=second.desktop;\n",
        )
        .unwrap();
        assert_eq!(
            adapter.verify(&md, &editor).unwrap().outcome,
            ChangeOutcome::Conflict
        );
        fixture.write("config/mimeapps.list", "[Default Applications]\n");
        let result = adapter.verify(&md, &editor).unwrap();
        assert_eq!(result.outcome, ChangeOutcome::Unknown);
        assert_eq!(
            result.observed_after.unwrap().handler.unwrap().native_id,
            editor.native_id
        );
        assert_eq!(
            adapter
                .verify(&AssociationKey::content_type("text/plain"), &editor)
                .unwrap()
                .outcome,
            ChangeOutcome::Unknown
        );
    }

    #[test]
    fn verification_rejects_specific_roles_for_an_explicit_default() {
        let fixture = Fixture::new();
        fixture.app("data", "editor.desktop", "text/plain", "");
        fixture.write(
            "config/mimeapps.list",
            "[Default Applications]\ntext/plain=editor.desktop;\n",
        );
        let adapter = fixture.adapter();
        let mut key = AssociationKey::content_type("text/plain");
        let expected = adapter.get_default(&key).unwrap().handler.unwrap();

        for role in [None, Some(AssociationRole::All)] {
            key.role = role;
            let result = adapter.verify(&key, &expected).unwrap();
            assert_eq!(result.outcome, ChangeOutcome::Verified);
            assert_eq!(result.observed_after.unwrap().confidence, Confidence::High);
        }

        for role in [
            AssociationRole::Viewer,
            AssociationRole::Editor,
            AssociationRole::Shell,
        ] {
            key.role = Some(role);
            assert!(matches!(
                adapter.verify(&key, &expected).unwrap_err(),
                CoreError::Unsupported(message) if message == ROLE_UNSUPPORTED
            ));
        }
    }

    #[test]
    fn verification_of_a_plan_rejects_a_new_mime_with_the_same_explicit_default() {
        let fixture = Fixture::new();
        fixture.app("data", "editor.desktop", "text/plain;text/markdown", "");
        fixture.write(
            "config/mimeapps.list",
            "[Default Applications]\ntext/plain=editor.desktop;\ntext/markdown=editor.desktop;\n",
        );
        fixture.write("data/mime/globs2", "50:text/plain:*.md\n");
        let snapshot = XdgSnapshot::load(&fixture.env).unwrap();
        let result = snapshot.verify(
            &AssociationKey::extension("md"),
            "editor.desktop",
            Some("text/markdown"),
        );
        assert_eq!(result.outcome, ChangeOutcome::Conflict);
        let observed = result.observed_after.unwrap();
        assert_eq!(observed.native_type.as_deref(), Some("text/plain"));
        assert_eq!(observed.confidence, Confidence::High);
    }

    #[cfg(unix)]
    mod writes {
        use super::*;

        fn writable_fixture() -> Option<Fixture> {
            (write::effective_uid() != 0).then(Fixture::new)
        }

        #[test]
        fn refuses_elevated_writes_before_creating_the_config_directory() {
            if write::effective_uid() != 0 {
                return;
            }
            let fixture = Fixture::new();
            fixture.app("data", "editor.desktop", "text/plain", "");
            let adapter = fixture.adapter();
            let app = adapter.list_apps().unwrap().remove(0);
            let mut plan = adapter
                .plan_change(&AssociationKey::extension("txt"), &app)
                .unwrap();
            assert_eq!(plan.capability.write, CapabilityLevel::Unsupported);
            plan.capability.write = CapabilityLevel::DirectWrite;
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Unsupported
            );
            assert!(!fixture.env.config_home.exists());
        }

        #[test]
        fn rejects_changed_extension_scope_and_destination_with_the_same_default() {
            let Some(fixture) = writable_fixture() else {
                return;
            };
            fixture.app("data", "old.desktop", "image/jpeg", "");
            fixture.app("data", "new.desktop", "image/jpeg", "");
            let original = "[Default Applications]\nimage/jpeg=old.desktop;\n";
            let generic = fixture.write("config/mimeapps.list", original);
            let adapter = fixture.adapter();
            let key = AssociationKey::extension("jpg");
            let app = adapter.list_apps().unwrap().remove(0);
            let plan = adapter.plan_change(&key, &app).unwrap();
            let globs = fixture.write("data/mime/globs2", "50:image/jpeg:*.jpe\n");
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Conflict
            );
            assert_eq!(fs::read_to_string(&generic).unwrap(), original);

            fs::remove_file(globs).unwrap();
            let desktop = fixture.write("config/gnome-mimeapps.list", original);
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Conflict
            );
            assert_eq!(fs::read_to_string(&desktop).unwrap(), original);
            assert_eq!(fs::read_to_string(generic).unwrap(), original);
        }

        #[test]
        fn rejects_role_specific_writes_and_allows_all_roles() {
            let Some(fixture) = writable_fixture() else {
                return;
            };
            fixture.app("data", "editor.desktop", "text/plain", "");
            let adapter = fixture.adapter();
            let app = adapter.list_apps().unwrap().remove(0);
            let mut key = AssociationKey::extension("txt");
            key.role = Some(AssociationRole::All);
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(plan.capability.write, CapabilityLevel::DirectWrite);
            for role in [
                AssociationRole::Viewer,
                AssociationRole::Editor,
                AssociationRole::Shell,
            ] {
                let mut changed = plan.clone();
                changed.key.role = Some(role);
                let refused = adapter.plan_change(&changed.key, &app).unwrap();
                assert_eq!(refused.capability.write, CapabilityLevel::Unsupported);
                assert_eq!(refused.capability.notes.as_deref(), Some(ROLE_UNSUPPORTED));
                assert_eq!(
                    adapter.apply_change(&changed).unwrap().outcome,
                    ChangeOutcome::Unsupported
                );
            }
            assert!(!fixture.env.config_home.exists());
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Verified
            );
        }

        #[test]
        fn rejects_ambiguous_extension_writes_but_accepts_explicit_mime() {
            let Some(fixture) = writable_fixture() else {
                return;
            };
            fixture.app("data", "editor.desktop", "text/plain", "");
            let adapter = fixture.adapter();
            let app = adapter.list_apps().unwrap().remove(0);
            let ext = AssociationKey::extension("example");
            let mime = AssociationKey::content_type("text/plain");
            for glob in [
                "50:text/markdown:*.example",
                "60:text/markdown:*.Example:cs",
            ] {
                fixture.write(
                    "data/mime/globs2",
                    &format!("50:text/plain:*.example\n{glob}\n"),
                );
                let plan = adapter.plan_change(&ext, &app).unwrap();
                assert_eq!(plan.capability.write, CapabilityLevel::Unsupported);
                assert!(plan
                    .capability
                    .notes
                    .unwrap()
                    .contains("explicit MIME type"));
            }
            assert_eq!(
                adapter.plan_change(&mime, &app).unwrap().capability.write,
                CapabilityLevel::DirectWrite
            );
            assert!(!fixture.env.config_home.exists());
        }

        #[test]
        fn writes_fresh_protocol_default_and_verifies() {
            let Some(fixture) = writable_fixture() else {
                return;
            };
            fixture.app("data", "browser.desktop", "x-scheme-handler/https", "");
            let adapter = fixture.adapter();
            let app = adapter.list_apps().unwrap().remove(0);
            let key = AssociationKey::protocol("https");
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(plan.capability.write, CapabilityLevel::DirectWrite);
            assert!(!fixture.env.config_home.exists());

            let result = adapter.apply_change(&plan).unwrap();
            assert_eq!(result.outcome, ChangeOutcome::Verified);
            assert_eq!(default_id(&adapter, key), app.native_id);
            assert_eq!(
                fs::read_to_string(fixture.env.config_home.join("mimeapps.list")).unwrap(),
                "[Default Applications]\nx-scheme-handler/https=browser.desktop;\n"
            );
            assert!(fixture.env.config_home.join("mimeapps.list.lock").is_file());
        }

        #[test]
        fn preserves_unrelated_lines_and_cleans_removed_associations() {
            let Some(fixture) = writable_fixture() else {
                return;
            };
            fixture.app("data", "editor.desktop", "text/plain", "");
            let path = fixture.write(
                "config/mimeapps.list",
                "\u{feff}# keep\r\n[Default Applications]\r\ntext/plain=old.desktop;editor.desktop;other.desktop;old.desktop;\r\nimage/png=viewer.desktop;\r\n\r\n[Removed Associations]\r\ntext/plain=editor.desktop;other.desktop;\r\n[Other]\r\ntext/plain=unchanged;",
            );
            let adapter = fixture.adapter();
            let key = AssociationKey::extension("txt");
            let app = adapter.list_apps().unwrap().remove(0);
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Verified
            );
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                "\u{feff}# keep\r\n[Default Applications]\r\ntext/plain=editor.desktop;old.desktop;other.desktop;\r\nimage/png=viewer.desktop;\r\n\r\n[Removed Associations]\r\ntext/plain=other.desktop;\r\n[Other]\r\ntext/plain=unchanged;"
            );
            let before = fs::read_to_string(&path).unwrap();
            let repeated = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(
                adapter.apply_change(&repeated).unwrap().outcome,
                ChangeOutcome::Verified
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), before);

            fs::write(
                &path,
                "[Removed Associations]\ntext/plain=editor.desktop;\n",
            )
            .unwrap();
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Verified
            );
            assert_eq!(
                fs::read_to_string(path).unwrap(),
                "[Removed Associations]\n[Default Applications]\ntext/plain=editor.desktop;\n"
            );
        }

        #[test]
        fn rejects_unassociated_missing_and_invalid_desktop_ids_without_writing() {
            let Some(fixture) = writable_fixture() else {
                return;
            };
            fixture.app("data", "viewer.desktop", "image/png", "");
            let original = "# unchanged\n";
            let path = fixture.write("config/mimeapps.list", original);
            let adapter = fixture.adapter();
            let mut app = adapter.list_apps().unwrap().remove(0);
            let key = AssociationKey::extension("txt");
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(plan.capability.write, CapabilityLevel::Unsupported);
            assert!(!plan.warnings.is_empty());
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Unsupported
            );

            app.native_id = "missing.desktop".into();
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(plan.capability.write, CapabilityLevel::Unsupported);
            assert!(matches!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Unsupported | ChangeOutcome::Failed
            ));

            let mut plan = plan;
            for id in [
                "",
                ".desktop",
                "bad\n.desktop",
                "bad\r.desktop",
                "bad=.desktop",
                "bad;.desktop",
                "bad[.desktop",
                "bad].desktop",
                "bad/.desktop",
                "bad\\.desktop",
                "bad\0.desktop",
            ] {
                plan.desired_handler.native_id = id.into();
                assert!(
                    matches!(adapter.apply_change(&plan), Err(CoreError::InvalidInput(_))),
                    "{id:?}"
                );
            }
            plan.key.value = "text/plain;injected".into();
            assert!(matches!(
                adapter.apply_change(&plan),
                Err(CoreError::InvalidInput(_))
            ));
            assert_eq!(fs::read_to_string(path).unwrap(), original);
            assert!(!fixture.env.config_home.join("mimeapps.list.lock").exists());
        }

        #[test]
        fn rejects_unavailable_try_exec_without_writing() {
            use std::os::unix::fs::PermissionsExt;

            let Some(fixture) = writable_fixture() else {
                return;
            };
            let executable = fixture.write("bin/editor", "");
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
            fixture.app(
                "data",
                "editor.desktop",
                "text/plain",
                &format!("TryExec={}\n", executable.display()),
            );
            fixture.app("data-system", "editor.desktop", "text/plain", "");
            let original = "# unchanged\n";
            let path = fixture.write("config/mimeapps.list", original);
            let adapter = fixture.adapter();
            let app = adapter.list_apps().unwrap().remove(0);
            let key = AssociationKey::extension("txt");
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(plan.capability.write, CapabilityLevel::DirectWrite);

            let non_executable = fixture.write("bin/not-executable", "");
            fs::set_permissions(&non_executable, fs::Permissions::from_mode(0o600)).unwrap();
            for unavailable in [non_executable, fixture.root.join("bin/missing")] {
                fixture.app(
                    "data",
                    "editor.desktop",
                    "text/plain",
                    &format!("TryExec={}\n", unavailable.display()),
                );
                assert_eq!(
                    adapter.apply_change(&plan).unwrap().outcome,
                    ChangeOutcome::Unsupported
                );
                assert!(adapter.list_apps().unwrap().is_empty());
                assert_eq!(
                    adapter.plan_change(&key, &app).unwrap().capability.write,
                    CapabilityLevel::Unsupported
                );
                assert_eq!(fs::read_to_string(&path).unwrap(), original);
            }
            assert!(!fixture.env.config_home.join("mimeapps.list.lock").exists());
        }

        #[test]
        fn rejects_try_exec_without_owner_execute_permission() {
            use std::os::unix::fs::PermissionsExt;

            let Some(fixture) = writable_fixture() else {
                return;
            };
            let executable = fixture.write("bin/editor", "");
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
            fixture.app(
                "data",
                "editor.desktop",
                "text/plain",
                &format!("TryExec={}\n", executable.display()),
            );
            let original = "# unchanged\n";
            let path = fixture.write("config/mimeapps.list", original);
            let adapter = fixture.adapter();
            let app = adapter.list_apps().unwrap().remove(0);
            let plan = adapter
                .plan_change(&AssociationKey::extension("txt"), &app)
                .unwrap();
            assert_eq!(plan.capability.write, CapabilityLevel::DirectWrite);

            fs::set_permissions(&executable, fs::Permissions::from_mode(0o601)).unwrap();
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Unsupported
            );
            assert_eq!(fs::read_to_string(path).unwrap(), original);
        }

        #[test]
        fn uses_highest_precedence_desktop_file_for_an_added_association() {
            let Some(fixture) = writable_fixture() else {
                return;
            };
            fixture.app("data", "old.desktop", "text/plain", "");
            fixture.app("data", "new.desktop", "image/png", "");
            let original = "[Default Applications]\ntext/plain=old.desktop;\n";
            let active = fixture.write("config/gnome-mimeapps.list", original);
            let other = fixture.write("config/xfce-mimeapps.list", original);
            let generic = "[Added Associations]\ntext/plain=new.desktop;\n";
            let generic_path = fixture.write("config/mimeapps.list", generic);
            let adapter = fixture.adapter();
            let app = adapter.list_apps().unwrap().remove(0);
            let key = AssociationKey::extension("txt");
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert!(!plan.warnings.is_empty());
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Verified
            );
            assert_eq!(
                fs::read_to_string(active).unwrap(),
                "[Default Applications]\ntext/plain=new.desktop;old.desktop;\n"
            );
            assert_eq!(fs::read_to_string(other).unwrap(), original);
            assert_eq!(fs::read_to_string(generic_path).unwrap(), generic);
        }

        #[test]
        fn rejects_a_desktop_override_that_cannot_be_safely_targeted() {
            let Some(fixture) = writable_fixture() else {
                return;
            };
            fixture.app("data", "old.desktop", "text/plain", "");
            fixture.app("data", "new.desktop", "text/plain", "");
            let original = "[Default Applications]\ntext/plain=old.desktop;\n";
            let external = fixture.write("config-system/gnome-mimeapps.list", original);
            fs::create_dir(&fixture.env.config_home).unwrap();
            let active = fixture.env.config_home.join("gnome-mimeapps.list");
            std::os::unix::fs::symlink(&external, &active).unwrap();
            let adapter = fixture.adapter();
            let app = adapter.list_apps().unwrap().remove(0);
            let plan = adapter
                .plan_change(&AssociationKey::extension("txt"), &app)
                .unwrap();
            assert_eq!(plan.capability.write, CapabilityLevel::Unsupported);
            assert!(!plan.warnings.is_empty());
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Unsupported
            );
            assert_eq!(fs::read_to_string(external).unwrap(), original);
            assert!(active.is_symlink());
            assert!(!fixture.env.config_home.join("mimeapps.list").exists());
            assert!(!fixture
                .env
                .config_home
                .join("gnome-mimeapps.list.lock")
                .exists());
        }

        #[test]
        fn reports_fallback_aliases_and_glob_siblings_using_effective_mappings() {
            let fixture = Fixture::new();
            fixture.app("data", "viewer.desktop", "image/jpeg", "");
            let adapter = fixture.adapter();
            let app = adapter.list_apps().unwrap().remove(0);
            let key = AssociationKey::extension("jpg");
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(plan.native_affected_keys, ["image/jpeg", ".jpeg", ".jpg"]);
            assert!(!plan.warnings.is_empty());

            fixture.write(
                "data/mime/globs2",
                "50:image/jpeg:*.jpe\n50:image/png:*.jpeg\n",
            );
            let plan = adapter.plan_change(&key, &app).unwrap();
            assert_eq!(plan.native_affected_keys, ["image/jpeg", ".jpe", ".jpg"]);
        }

        #[test]
        fn concurrent_writers_preserve_unrelated_defaults_and_reject_stale_plans() {
            let Some(fixture) = writable_fixture() else {
                return;
            };
            let adapter = fixture.adapter();
            let path = fixture.write(
                "config/mimeapps.list",
                "# keep\n[Default Applications]\nimage/png=untouched.desktop;\n",
            );
            let mut plans = Vec::new();
            for (id, mime) in [
                ("first.desktop", "text/plain"),
                ("second.desktop", "text/plain"),
                ("third.desktop", "image/jpeg"),
                ("fourth.desktop", "text/html"),
            ] {
                fixture.app("data", id, mime, "");
            }
            for app in adapter.list_apps().unwrap() {
                let key = AssociationKey::content_type(&app.supported_types[0]);
                plans.push(adapter.plan_change(&key, &app).unwrap());
            }
            // Start with a default different from both proposed text/plain handlers.
            fixture.app("data", "old.desktop", "text/plain", "");
            fs::write(&path, "# keep\n[Default Applications]\nimage/png=untouched.desktop;\ntext/plain=old.desktop;\n").unwrap();
            for plan in &mut plans {
                plan.observed_before = Some(adapter.get_default(&plan.key).unwrap());
            }

            let barrier = std::sync::Barrier::new(plans.len());
            let outcomes = std::thread::scope(|scope| {
                plans
                    .iter()
                    .map(|plan| {
                        let adapter = fixture.adapter();
                        let barrier = &barrier;
                        scope.spawn(move || {
                            barrier.wait();
                            adapter.apply_change(plan).unwrap().outcome
                        })
                    })
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|thread| thread.join().unwrap())
                    .collect::<Vec<_>>()
            });
            assert_eq!(
                outcomes
                    .iter()
                    .filter(|outcome| **outcome == ChangeOutcome::Verified)
                    .count(),
                3
            );
            assert_eq!(
                outcomes
                    .iter()
                    .filter(|outcome| **outcome == ChangeOutcome::Conflict)
                    .count(),
                1
            );
            let contents = fs::read_to_string(path).unwrap();
            assert!(contents.contains("# keep\n"));
            assert!(contents.contains("image/png=untouched.desktop;\n"));
            assert!(contents.contains("image/jpeg=third.desktop;\n"));
            assert!(contents.contains("text/html=fourth.desktop;\n"));
            assert!(
                contents.contains("text/plain=first.desktop;old.desktop;\n")
                    || contents.contains("text/plain=second.desktop;old.desktop;\n")
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_xdg_read_only_smoke() {
        let adapter = LinuxAdapter::new();
        let capabilities = adapter.capabilities().unwrap();
        assert_eq!(capabilities.platform, PlatformKind::Linux);
        assert!(capabilities.discovery);
        assert!(adapter
            .list_apps()
            .unwrap()
            .iter()
            .all(|app| app.native_id.ends_with(".desktop")));
        let associations = adapter.list_associations().unwrap();
        for (key, mime) in [
            (AssociationKey::protocol("https"), "x-scheme-handler/https"),
            (AssociationKey::content_type("text/plain"), "text/plain"),
        ] {
            let observed = adapter.get_default(&key).unwrap();
            assert_eq!(observed.native_type.as_deref(), Some(mime));
            let compatible = adapter.compatible_apps(&key).unwrap();
            if let Some(candidate) = compatible.first() {
                let plan = adapter.plan_change(&key, candidate).unwrap();
                assert_eq!(
                    plan.native_affected_keys.first().map(String::as_str),
                    Some(mime)
                );
            }
            if let Some(handler) = observed.handler.as_ref() {
                assert!(compatible
                    .iter()
                    .any(|app| app.native_id == handler.native_id));
                let result = adapter.verify(&key, handler).unwrap();
                let expected = if observed.confidence == Confidence::High {
                    ChangeOutcome::Verified
                } else {
                    ChangeOutcome::Unknown
                };
                assert_eq!(result.outcome, expected);
            } else {
                assert!(compatible.is_empty());
            }
        }
        assert!(associations
            .iter()
            .any(|item| item.key == AssociationKey::protocol("https")));
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn native_constructor_is_unsupported_off_linux() {
        let adapter = LinuxAdapter::new();
        assert!(matches!(
            adapter.list_apps(),
            Err(CoreError::Unsupported(_))
        ));
        assert!(matches!(
            adapter.capabilities(),
            Err(CoreError::Unsupported(_))
        ));
    }
}
