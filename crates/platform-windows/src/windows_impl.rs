use crate::resolver::{is_progid, is_shell_progid, observe, query_key, unconfirmed};
use crate::{ApplicationRegistration, ProgIdMetadata, WindowsRegistrySnapshot};
use opendefaults_core::{
    well_known_types, AssociationKey, AssociationKind, CoreError, ObservedAssociation,
};
use std::collections::{BTreeMap, BTreeSet};
use windows::core::{w, Error, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NO_ASSOCIATION, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND,
    RPC_E_CHANGED_MODE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumValueW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{
    ApplicationAssociationRegistration, IApplicationAssociationRegistration, ShellExecuteW,
    AL_EFFECTIVE, AT_FILEEXTENSION, AT_URLPROTOCOL,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub(crate) fn get_default(key: &AssociationKey) -> Result<ObservedAssociation, CoreError> {
    let input = wide(&query_key(key)?);
    let kind = match key.kind {
        AssociationKind::Protocol => AT_URLPROTOCOL,
        _ => AT_FILEEXTENSION,
    };

    // COM is initialized per calling thread. An existing apartment stays owned by its caller.
    let status = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _apartment = if status == RPC_E_CHANGED_MODE {
        None
    } else {
        status
            .ok()
            .map_err(|error| platform_error("CoInitializeEx", error))?;
        Some(ComApartment)
    };
    // QueryCurrentDefault allocates the returned string with the COM task allocator.
    let value = unsafe {
        let registration: IApplicationAssociationRegistration = CoCreateInstance(
            &ApplicationAssociationRegistration,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .map_err(|error| platform_error("CoCreateInstance", error))?;
        let value =
            match registration.QueryCurrentDefault(PCWSTR(input.as_ptr()), kind, AL_EFFECTIVE) {
                Ok(value) => value,
                Err(error) => return observe_query_failure(key, error),
            };
        if value.0.is_null() {
            // The API documents a returned identity and defines no successful absence sentinel.
            String::new()
        } else {
            let result = value.to_string();
            CoTaskMemFree(Some(value.0.cast()));
            result
                .map_err(|_| CoreError::PlatformError("invalid shell association string".into()))?
        }
    };
    let mut snapshot = WindowsRegistrySnapshot::default();
    let id = value.trim();
    if is_shell_progid(key, id) {
        if let Ok(Some(metadata)) = read_progid(id) {
            snapshot.prog_ids.insert(id.to_ascii_lowercase(), metadata);
        }
    }
    Ok(observe(&snapshot, key, Some(&value)))
}

fn observe_query_failure(
    key: &AssociationKey,
    error: Error,
) -> Result<ObservedAssociation, CoreError> {
    let code = error.code();
    let error = platform_error("QueryCurrentDefault", error);
    if code == ERROR_NO_ASSOCIATION.to_hresult() {
        Ok(unconfirmed(key, &error.to_string()))
    } else {
        Err(error)
    }
}

struct ComApartment;

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub(crate) fn os_version() -> Result<String, CoreError> {
    let key = RegistryKey::open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
    )?;
    Ok(key
        .and_then(|key| key.string("CurrentBuildNumber"))
        .map_or_else(
            || "unknown".into(),
            |build| format!("Windows build {build}"),
        ))
}

pub fn open_default_apps_settings() -> Result<(), CoreError> {
    // The verb and URI are static, NUL-terminated strings.
    let status = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:defaultapps"),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    let code = status.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(CoreError::PlatformError(format!(
            "Could not open Windows Default Apps settings (ShellExecuteW returned {code})"
        )))
    }
}

pub(crate) fn read_discovery(
    query: Option<(&AssociationKind, &str)>,
) -> Result<WindowsRegistrySnapshot, CoreError> {
    let mut snapshot = WindowsRegistrySnapshot {
        registered_applications: read_registered_applications(query)?,
        ..Default::default()
    };
    match query {
        Some((AssociationKind::Extension, name)) => {
            snapshot
                .open_with_progids
                .insert(name.into(), read_open_with(name)?);
        }
        None => {
            for entry in well_known_types()
                .iter()
                .filter(|entry| entry.kind == AssociationKind::Extension)
            {
                let name = format!(".{}", entry.value);
                let ids = read_open_with(&name)?;
                if !ids.is_empty() {
                    snapshot.open_with_progids.insert(name, ids);
                }
            }
        }
        _ => {}
    }
    let ids: BTreeSet<_> = snapshot
        .candidate_progids(query)
        .into_iter()
        .filter(|id| is_progid(id))
        .map(str::to_ascii_lowercase)
        .collect();
    for id in ids {
        if let Some(metadata) = read_progid(&id)? {
            snapshot.prog_ids.insert(id, metadata);
        }
    }
    Ok(snapshot)
}

fn read_registered_applications(
    query: Option<(&AssociationKind, &str)>,
) -> Result<Vec<ApplicationRegistration>, CoreError> {
    let mut applications = Vec::new();
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let Some(registered) = RegistryKey::open(hive, r"SOFTWARE\RegisteredApplications")? else {
            continue;
        };
        for name in registered.value_names()? {
            let Some(path) = registered.string(&name) else {
                continue;
            };
            if path.is_empty() {
                continue;
            }
            let files = read_capabilities(
                hive,
                &path,
                "FileAssociations",
                AssociationKind::Extension,
                query,
            )?;
            let urls = read_capabilities(
                hive,
                &path,
                "URLAssociations",
                AssociationKind::Protocol,
                query,
            )?;
            if !files.is_empty() || !urls.is_empty() {
                applications.push(ApplicationRegistration {
                    name,
                    file_associations: files,
                    url_associations: urls,
                });
            }
        }
    }
    Ok(applications)
}

fn read_capabilities(
    hive: HKEY,
    path: &str,
    subkey: &str,
    kind: AssociationKind,
    query: Option<(&AssociationKind, &str)>,
) -> Result<BTreeMap<String, String>, CoreError> {
    if query.is_some_and(|(selected, _)| *selected != kind) {
        return Ok(BTreeMap::new());
    }
    let Some(key) = RegistryKey::open(hive, &format!("{path}\\{subkey}"))? else {
        return Ok(BTreeMap::new());
    };
    let names = match query {
        Some((_, name)) => vec![name.to_owned()],
        None => key.value_names()?,
    };
    Ok(names
        .into_iter()
        .filter_map(|name| {
            let id = key.string(&name).filter(|id| is_progid(id))?;
            Some((name.to_ascii_lowercase(), id))
        })
        .collect())
}

fn read_open_with(extension: &str) -> Result<Vec<String>, CoreError> {
    let mut ids = Vec::new();
    for (hive, path) in [
        (HKEY_CLASSES_ROOT, format!(r"{extension}\OpenWithProgids")),
        (
            HKEY_CURRENT_USER,
            format!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{extension}\OpenWithProgids"
            ),
        ),
    ] {
        if let Some(key) = RegistryKey::open(hive, &path)? {
            ids.extend(
                key.value_names()?
                    .into_iter()
                    .filter(|name| is_progid(name)),
            );
        }
    }
    Ok(ids)
}

fn read_progid(id: &str) -> Result<Option<ProgIdMetadata>, CoreError> {
    let Some(key) = RegistryKey::open(HKEY_CLASSES_ROOT, id)? else {
        return Ok(None);
    };
    let application = RegistryKey::open(key.0, "Application")?;
    let command = RegistryKey::open(key.0, r"shell\open\command")?;
    let friendly_name = application
        .and_then(|application| application.string("ApplicationName"))
        .filter(|name| !name.starts_with('@'))
        .or_else(|| key.string("FriendlyTypeName"));
    Ok(Some(ProgIdMetadata {
        friendly_name,
        open_command: command.and_then(|command| command.string("")),
    }))
}

struct RegistryKey(HKEY);

impl RegistryKey {
    fn open(hive: HKEY, path: &str) -> Result<Option<Self>, CoreError> {
        let path = wide(path);
        let mut key = HKEY::default();
        let result = unsafe { RegOpenKeyExW(hive, PCWSTR(path.as_ptr()), 0, KEY_READ, &mut key) };
        match result {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            _ => {
                result
                    .ok()
                    .map_err(|error| platform_error("RegOpenKeyExW", error))?;
                Ok(Some(Self(key)))
            }
        }
    }

    fn string(&self, name: &str) -> Option<String> {
        let name = wide(name);
        let mut size = 0;
        let name = PCWSTR(name.as_ptr());
        // RegGetValueW expands REG_EXPAND_SZ to REG_SZ before filtering the value type.
        unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                name,
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut size),
            )
        }
        .ok()
        .ok()?;
        // Registry strings here are paths, names, or commands. Bound allocation from external data.
        if size > 2 * 32_768 {
            return None;
        }
        let mut value = vec![0u16; (size as usize).div_ceil(2) + 1];
        size = (value.len() * 2) as u32;
        unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                name,
                RRF_RT_REG_SZ,
                None,
                Some(value.as_mut_ptr().cast()),
                Some(&mut size),
            )
        }
        .ok()
        .ok()?;
        let end = value.iter().position(|&unit| unit == 0)?;
        String::from_utf16(&value[..end]).ok()
    }

    fn value_names(&self) -> Result<Vec<String>, CoreError> {
        // The documented maximum Registry value name is 16,383 UTF-16 code units.
        let mut buffer = vec![0u16; 16_384];
        let mut names = Vec::new();
        for index in 0.. {
            let mut len = buffer.len() as u32;
            let result = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    PWSTR(buffer.as_mut_ptr()),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if result == ERROR_NO_MORE_ITEMS {
                break;
            }
            result
                .ok()
                .map_err(|error| platform_error("RegEnumValueW", error))?;
            if let Ok(name) = String::from_utf16(&buffer[..len as usize]) {
                if !name.is_empty() {
                    names.push(name);
                }
            }
        }
        Ok(names)
    }
}

impl Drop for RegistryKey {
    fn drop(&mut self) {
        // This handle belongs to RegOpenKeyExW. Predefined root handles are never wrapped.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn platform_error(operation: &str, error: windows::core::Error) -> CoreError {
    CoreError::PlatformError(format!(
        "Windows {operation} failed (HRESULT 0x{:08X})",
        error.code().0 as u32
    ))
}

#[cfg(test)]
#[test]
fn reads_windows_build_number_from_registry() {
    let build = os_version().unwrap();
    assert!(build
        .strip_prefix("Windows build ")
        .is_some_and(|number| number.parse::<u32>().is_ok()));
}

#[cfg(test)]
#[test]
fn no_association_hresult_is_inconclusive_and_preserves_the_diagnostic() {
    use opendefaults_core::Confidence;
    use windows::Win32::Foundation::E_ACCESSDENIED;

    let key = AssociationKey::extension("txt");
    let observed =
        observe_query_failure(&key, Error::from_hresult(ERROR_NO_ASSOCIATION.to_hresult()))
            .unwrap();
    assert_eq!(observed.key, key);
    assert_eq!(observed.confidence, Confidence::Unknown);
    assert!(observed.handler.is_none());
    assert!(observed.native_type.is_none());
    assert!(observed
        .source
        .contains("Windows QueryCurrentDefault failed (HRESULT 0x80070483)"));
    assert!(
        matches!(observe_query_failure(&key, Error::from_hresult(E_ACCESSDENIED)),
            Err(CoreError::PlatformError(detail)) if detail.contains("HRESULT 0x80070005"))
    );
}

#[cfg(test)]
#[test]
fn reads_shell_defaults_and_per_association_candidates() {
    use crate::WindowsAdapter;
    use opendefaults_core::{Confidence, PlatformAdapter};

    let adapter = WindowsAdapter::new();
    for key in [
        AssociationKey::extension("txt"),
        AssociationKey::protocol("https"),
    ] {
        let observed = adapter
            .get_default(&key)
            .unwrap_or_else(|error| panic!("unexpected error querying {key:?}: {error}"));
        assert_eq!(observed.key, key);
        assert!(observed.source.contains("QueryCurrentDefault"));
        if let Some(id) = observed.native_type {
            assert!(is_shell_progid(&key, &id));
            assert_eq!(observed.confidence, Confidence::High);
            assert_eq!(observed.handler.unwrap().native_id, id);
        } else {
            assert_eq!(observed.confidence, Confidence::Unknown);
        }
        let mut ids = BTreeSet::new();
        for candidate in adapter.compatible_apps(&key).unwrap() {
            assert!(candidate.available && is_progid(&candidate.native_id));
            assert!(candidate.supported_types.contains(&key.value));
            assert!(ids.insert(candidate.native_id.to_ascii_lowercase()));
        }
    }
}
