use chrono::Utc;
use opendefaults_core::{
    infer_portable_alias, well_known_types, ApplicationRef, AssociationKey, AssociationKind,
    Confidence, CoreError, ObservedAssociation,
};
use std::collections::{BTreeMap, BTreeSet};

/// The shell supplies the effective default, including legacy command lines for protocols.
pub trait ShellAssociationQuery: Send + Sync {
    fn query_current_default(&self, key: &AssociationKey) -> Result<Option<String>, CoreError>;
}

#[derive(Clone, Debug, Default)]
pub struct ProgIdMetadata {
    pub friendly_name: Option<String>,
    pub open_command: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ApplicationRegistration {
    pub name: String,
    pub file_associations: BTreeMap<String, String>,
    pub url_associations: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default)]
pub struct WindowsRegistrySnapshot {
    /// Registry map keys are lowercase. ProgID values can retain their original case.
    pub prog_ids: BTreeMap<String, ProgIdMetadata>,
    pub open_with_progids: BTreeMap<String, Vec<String>>,
    pub registered_applications: Vec<ApplicationRegistration>,
    /// Optional fixture data. Live discovery has no reason to read either of these.
    pub machine_defaults: BTreeMap<String, String>,
    pub user_choices: BTreeMap<String, String>,
}

pub(crate) fn query_key(key: &AssociationKey) -> Result<String, CoreError> {
    let input = match key.kind {
        AssociationKind::Extension => format!(".{}", key.value),
        AssociationKind::Protocol => format!("{}:", key.value),
        AssociationKind::ContentType => {
            return Err(CoreError::Unsupported(
                "Windows discovery supports file extensions and URL schemes".into(),
            ));
        }
    };
    let parsed = AssociationKey::parse(&input)?;
    if !parsed.value.eq_ignore_ascii_case(&key.value) || input.len() > 255 {
        return Err(CoreError::InvalidInput(
            "invalid Windows association key".into(),
        ));
    }
    Ok(match key.kind {
        AssociationKind::Extension => format!(".{}", parsed.value),
        _ => parsed.value,
    })
}

pub(crate) fn resolve_default(
    snapshot: &WindowsRegistrySnapshot,
    shell: &dyn ShellAssociationQuery,
    key: &AssociationKey,
) -> ObservedAssociation {
    let value = query_key(key)
        .ok()
        .and_then(|_| shell.query_current_default(key).ok().flatten());
    observe(snapshot, key, value.as_deref())
}

pub(crate) fn observe(
    snapshot: &WindowsRegistrySnapshot,
    key: &AssociationKey,
    value: Option<&str>,
) -> ObservedAssociation {
    let catalog = well_known_types()
        .iter()
        .find(|entry| entry.kind == key.kind && entry.value.eq_ignore_ascii_case(&key.value));
    let mut native_type = None;
    let handler = value.map(str::trim).and_then(|value| {
        let progid = is_progid(value);
        if key.kind == AssociationKind::Protocol
            && (!progid
                || (!value.contains('\\')
                    && executable_stem(value).is_some()
                    && !snapshot.prog_ids.contains_key(&value.to_ascii_lowercase())))
        {
            return executable_from_command(value).map(|path| snapshot.app_for_executable(path));
        }
        if !progid {
            return None;
        }
        native_type = Some(value.to_owned());
        Some(snapshot.app_for_progid(value))
    });
    ObservedAssociation {
        key: key.clone(),
        category: catalog.map(|entry| entry.category.into()),
        description: catalog.map(|entry| entry.description.into()),
        native_type,
        confidence: if handler.is_some() {
            Confidence::High
        } else {
            Confidence::Unknown
        },
        handler,
        source: "IApplicationAssociationRegistration::QueryCurrentDefault".into(),
        observed_at: Utc::now(),
    }
}

pub(crate) fn is_progid(value: &str) -> bool {
    let application = value
        .split_once('\\')
        .filter(|(prefix, _)| prefix.eq_ignore_ascii_case("Applications"));
    let component = application.map_or(value, |(_, file)| file);
    !component.is_empty()
        && !matches!(component, "." | "..")
        && component.encode_utf16().count() <= 255
        && !component.contains(['\\', '/', ':', '"'])
        && (application.is_some() || !component.chars().any(char::is_whitespace))
        && !component.chars().any(char::is_control)
}

fn executable_from_command(command: &str) -> Option<&str> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        let (path, tail) = rest.split_once('"')?;
        if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
            return None;
        }
        return executable_stem(path).map(|_| path);
    }
    // The executable can have spaces. End at the first .exe followed by whitespace or EOF.
    let lower = command.to_ascii_lowercase();
    let end = lower
        .match_indices(".exe")
        .map(|(index, _)| index + 4)
        .find(|&end| {
            command[end..].is_empty() || command[end..].starts_with(char::is_whitespace)
        })?;
    let path = &command[..end];
    if path.contains('"') {
        return None;
    }
    executable_stem(path).map(|_| path)
}

fn executable_stem(path: &str) -> Option<&str> {
    let file = path.rsplit(['\\', '/']).next()?;
    let (stem, extension) = file.rsplit_once('.')?;
    (!stem.is_empty()
        && extension.eq_ignore_ascii_case("exe")
        && !path.chars().any(char::is_control))
    .then_some(stem)
}

fn executable_name(stem: &str) -> &str {
    match stem.to_ascii_lowercase().as_str() {
        "msedge" => "Microsoft Edge",
        "firefox" => "Mozilla Firefox",
        "thunderbird" => "Mozilla Thunderbird",
        "chrome" => "Google Chrome",
        _ => stem,
    }
}

pub(crate) fn resolve_compatible_apps(
    snapshot: &WindowsRegistrySnapshot,
    key: &AssociationKey,
) -> Vec<ApplicationRef> {
    let Ok(query) = query_key(key) else {
        return Vec::new();
    };
    let ids = snapshot.candidate_progids(Some((&key.kind, &query)));
    snapshot.resolve_candidates(ids)
}

impl WindowsRegistrySnapshot {
    pub(crate) fn candidate_progids(&self, query: Option<(&AssociationKind, &str)>) -> Vec<&str> {
        let mut ids = Vec::new();
        match query {
            Some((AssociationKind::Extension, key)) => {
                ids.extend(
                    self.open_with_progids
                        .get(key)
                        .into_iter()
                        .flatten()
                        .map(String::as_str),
                );
            }
            None => ids.extend(
                self.open_with_progids
                    .values()
                    .flatten()
                    .map(String::as_str),
            ),
            _ => {}
        }
        for registration in &self.registered_applications {
            match query {
                Some((AssociationKind::Extension, key)) => {
                    ids.extend(registration.file_associations.get(key).map(String::as_str));
                }
                Some((AssociationKind::Protocol, key)) => {
                    ids.extend(registration.url_associations.get(key).map(String::as_str));
                }
                None => ids.extend(
                    registration
                        .associations()
                        .map(|(_, progid)| progid.as_str()),
                ),
                _ => {}
            }
        }
        ids
    }

    pub(crate) fn list_apps(&self) -> Vec<ApplicationRef> {
        self.resolve_candidates(self.candidate_progids(None))
    }

    fn resolve_candidates(&self, ids: Vec<&str>) -> Vec<ApplicationRef> {
        let mut seen = BTreeSet::new();
        ids.into_iter()
            .filter(|id| {
                let normalized = id.to_ascii_lowercase();
                self.prog_ids.contains_key(&normalized) && seen.insert(normalized)
            })
            .map(|id| self.app_for_progid(id))
            .collect()
    }

    fn app_for_progid(&self, id: &str) -> ApplicationRef {
        let metadata = self.prog_ids.get(&id.to_ascii_lowercase());
        let executable = metadata
            .and_then(|entry| entry.open_command.as_deref())
            .and_then(executable_from_command);
        let mut registered_name = None;
        let mut supported_types = BTreeSet::new();
        for registration in &self.registered_applications {
            for (key, progid) in registration.associations() {
                if progid.eq_ignore_ascii_case(id) {
                    registered_name.get_or_insert(registration.name.as_str());
                    supported_types.insert(key.trim_start_matches('.'));
                }
            }
        }
        for (extension, progids) in &self.open_with_progids {
            if progids.iter().any(|progid| progid.eq_ignore_ascii_case(id)) {
                supported_types.insert(extension.trim_start_matches('.'));
            }
        }
        let name = registered_name
            .filter(|name| !name.trim().is_empty())
            .or_else(|| {
                metadata
                    .and_then(|entry| entry.friendly_name.as_deref())
                    .filter(|name| !name.trim().is_empty() && !name.starts_with('@'))
            })
            .or_else(|| executable.and_then(executable_stem).map(executable_name))
            .unwrap_or(id);
        let mut app = application(id, name, executable);
        app.supported_types = supported_types.into_iter().map(str::to_owned).collect();
        app
    }

    fn app_for_executable(&self, path: &str) -> ApplicationRef {
        let mut matches = self.prog_ids.iter().filter(|(_, metadata)| {
            metadata
                .open_command
                .as_deref()
                .and_then(executable_from_command)
                .is_some_and(|registered| registered.eq_ignore_ascii_case(path))
        });
        if let Some((id, _)) = matches.next() {
            if matches.next().is_none() {
                return self.app_for_progid(id);
            }
        }
        let stem = executable_stem(path).unwrap_or(path);
        application(path, executable_name(stem), Some(path))
    }
}

impl ApplicationRegistration {
    fn associations(&self) -> impl Iterator<Item = (&String, &String)> {
        self.file_associations.iter().chain(&self.url_associations)
    }
}

fn application(id: &str, name: &str, executable: Option<&str>) -> ApplicationRef {
    ApplicationRef {
        portable_alias: infer_portable_alias(id, name).map(str::to_owned),
        native_id: id.into(),
        name: name.into(),
        executable_path: executable.map(str::to_owned),
        version: None,
        available: true,
        supported_types: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WindowsAdapter;
    use opendefaults_core::{CapabilityLevel, ChangeOutcome, PlatformAdapter};
    use std::sync::{Arc, Mutex};

    struct FixtureQuery(Result<Option<&'static str>, ()>);

    impl ShellAssociationQuery for FixtureQuery {
        fn query_current_default(
            &self,
            _key: &AssociationKey,
        ) -> Result<Option<String>, CoreError> {
            self.0
                .map(|value| value.map(str::to_owned))
                .map_err(|()| CoreError::PlatformError("shell query failed".into()))
        }
    }

    const THUNDERBIRD_PATH: &str = r"C:\Program Files\Mozilla Thunderbird\thunderbird.exe";
    const THUNDERBIRD_COMMAND: &str =
        r#""C:\Program Files\Mozilla Thunderbird\thunderbird.exe" "%1""#;

    fn fixture() -> WindowsRegistrySnapshot {
        WindowsRegistrySnapshot {
            prog_ids: BTreeMap::from([
                (
                    "active.pdf".into(),
                    ProgIdMetadata {
                        friendly_name: Some("Active Reader".into()),
                        ..Default::default()
                    },
                ),
                ("openwith.pdf".into(), ProgIdMetadata::default()),
                (
                    "msedgehtm".into(),
                    ProgIdMetadata {
                        friendly_name: Some("Microsoft Edge".into()),
                        open_command: Some(
                            r#""C:\Program Files\Microsoft\Edge\msedge.exe" -- "%1""#.into(),
                        ),
                    },
                ),
                (
                    "thunderbird.url.mailto".into(),
                    ProgIdMetadata {
                        open_command: Some(THUNDERBIRD_COMMAND.into()),
                        ..Default::default()
                    },
                ),
            ]),
            user_choices: BTreeMap::from([(".pdf".into(), "Uninstalled.Pdf".into())]),
            machine_defaults: BTreeMap::from([(".pdf".into(), "Active.Pdf".into())]),
            open_with_progids: BTreeMap::from([(
                ".pdf".into(),
                vec![
                    "Active.Pdf".into(),
                    "OpenWith.Pdf".into(),
                    "Uninstalled.Pdf".into(),
                ],
            )]),
            registered_applications: vec![
                ApplicationRegistration {
                    name: "Mozilla Thunderbird".into(),
                    url_associations: BTreeMap::from([(
                        "mailto".into(),
                        "Thunderbird.Url.mailto".into(),
                    )]),
                    ..Default::default()
                },
                ApplicationRegistration {
                    name: "Microsoft Edge".into(),
                    file_associations: BTreeMap::from([(".pdf".into(), "MSEdgeHTM".into())]),
                    url_associations: BTreeMap::from([("https".into(), "MSEdgeHTM".into())]),
                },
                ApplicationRegistration {
                    name: "Active Reader".into(),
                    file_associations: BTreeMap::from([(".pdf".into(), "ACTIVE.PDF".into())]),
                    ..Default::default()
                },
            ],
        }
    }

    #[test]
    fn shell_replacement_wins_over_stale_user_choice() {
        let mut snapshot = fixture();
        snapshot
            .machine_defaults
            .insert(".pdf".into(), "Machine.Pdf".into());
        let adapter = WindowsAdapter::from_snapshot(snapshot, FixtureQuery(Ok(Some("Active.Pdf"))));
        let observed = adapter
            .get_default(&AssociationKey::extension("pdf"))
            .unwrap();
        assert_eq!(observed.confidence, Confidence::High);
        assert_eq!(observed.handler.unwrap().native_id, "Active.Pdf");
    }

    #[test]
    fn registry_candidate_remains_unconfirmed_when_shell_returns_none_or_fails() {
        for result in [Ok(None), Err(()), Ok(Some(" "))] {
            let adapter = WindowsAdapter::from_snapshot(fixture(), FixtureQuery(result));
            let observed = adapter
                .get_default(&AssociationKey::extension("pdf"))
                .unwrap();
            assert!(observed.handler.is_none());
            assert_eq!(observed.confidence, Confidence::Unknown);
        }
    }

    #[test]
    fn resolves_url_progid_and_metadata() {
        let mut snapshot = fixture();
        snapshot.registered_applications.clear();
        let adapter = WindowsAdapter::from_snapshot(snapshot, FixtureQuery(Ok(Some("MSEdgeHTM"))));
        let observed = adapter
            .get_default(&AssociationKey::protocol("https"))
            .unwrap();
        let app = observed.handler.unwrap();
        assert_eq!(observed.native_type.as_deref(), Some("MSEdgeHTM"));
        assert_eq!(app.native_id, "MSEdgeHTM");
        assert_eq!(app.name, "Microsoft Edge");
        assert_eq!(
            app.executable_path.as_deref(),
            Some(r"C:\Program Files\Microsoft\Edge\msedge.exe")
        );
    }

    #[test]
    fn resolves_legacy_command_lines_with_or_without_quotes() {
        for command in [
            THUNDERBIRD_COMMAND,
            r#"C:\Program Files\Mozilla Thunderbird\THUNDERBIRD.EXE "%1""#,
        ] {
            let adapter = WindowsAdapter::from_snapshot(fixture(), FixtureQuery(Ok(Some(command))));
            let observed = adapter
                .get_default(&AssociationKey::protocol("mailto"))
                .unwrap();
            let app = observed.handler.unwrap();
            assert_eq!(observed.native_type, None);
            assert_eq!(app.name, "Mozilla Thunderbird");
            assert_eq!(app.executable_path.as_deref(), Some(THUNDERBIRD_PATH));
        }

        let command = r#"C:\Tools\Mail.exe "%1""#;
        let adapter = WindowsAdapter::from_snapshot(fixture(), FixtureQuery(Ok(Some(command))));
        let app = adapter
            .get_default(&AssociationKey::protocol("mailto"))
            .unwrap()
            .handler
            .unwrap();
        assert_eq!(app.native_id, r"C:\Tools\Mail.exe");
    }

    #[test]
    fn combines_open_with_and_registered_apps_case_insensitively() {
        let adapter = WindowsAdapter::from_snapshot(fixture(), FixtureQuery(Ok(None)));
        let pdf = adapter
            .compatible_apps(&AssociationKey::extension("PDF"))
            .unwrap();
        let ids = pdf
            .iter()
            .map(|app| app.native_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["Active.Pdf", "OpenWith.Pdf", "MSEdgeHTM"]);
        assert_eq!(pdf[1].supported_types, ["pdf"]);
        let mail = adapter
            .compatible_apps(&AssociationKey::protocol("mailto"))
            .unwrap();
        assert_eq!(mail[0].native_id, "Thunderbird.Url.mailto");
        assert_eq!(adapter.list_apps().unwrap().len(), 4);
    }

    #[test]
    fn capabilities_advertise_guided_changes_for_files_and_protocols() {
        let adapter = WindowsAdapter::from_snapshot(fixture(), FixtureQuery(Ok(None)));
        let capabilities = adapter.capabilities().unwrap();
        for capability in [
            capabilities.file_associations,
            capabilities.protocol_handlers,
        ] {
            assert_eq!(capability.write, CapabilityLevel::GuidedWrite);
            let notes = capability.notes.unwrap();
            assert!(notes.contains("ms-settings:defaultapps"));
            assert!(notes.contains("UserChoice"));
            assert!(notes.contains("UCPD"));
        }
        assert!(capabilities
            .notes
            .iter()
            .all(|note| !note.contains("read-only")));
    }

    #[test]
    fn guided_changes_wait_for_the_user_and_verify_fresh_shell_observations() {
        struct ChangingShell(Arc<Mutex<Option<&'static str>>>);

        impl ShellAssociationQuery for ChangingShell {
            fn query_current_default(
                &self,
                _key: &AssociationKey,
            ) -> Result<Option<String>, CoreError> {
                Ok(self.0.lock().unwrap().map(str::to_owned))
            }
        }

        let current = Arc::new(Mutex::new(Some("Active.Pdf")));
        let adapter = WindowsAdapter::from_snapshot(fixture(), ChangingShell(Arc::clone(&current)));
        let key = AssociationKey::extension("pdf");
        let expected = adapter.compatible_apps(&key).unwrap().pop().unwrap();

        let plan = adapter.plan_change(&key, &expected).unwrap();
        assert_eq!(plan.native_affected_keys, [".pdf"]);
        assert_eq!(plan.capability.write, CapabilityLevel::GuidedWrite);
        assert!(plan.warnings.iter().any(|warning| {
            warning.contains("ms-settings:defaultapps") && warning.contains("Verify")
        }));
        assert!(plan
            .warnings
            .iter()
            .all(|warning| !warning.contains("read-only")));
        assert_eq!(
            plan.observed_before
                .as_ref()
                .unwrap()
                .handler
                .as_ref()
                .unwrap()
                .native_id,
            "Active.Pdf"
        );
        for result in [
            adapter.open_system_settings(Some(&key)).unwrap(),
            adapter.apply_change(&plan).unwrap(),
        ] {
            assert_eq!(result.outcome, ChangeOutcome::PendingUser);
            assert!(result.error.unwrap().contains("Verify"));
            let observed = result.observed_after.unwrap();
            assert_eq!(observed.key, key);
            assert_eq!(observed.handler.unwrap().native_id, "Active.Pdf");
        }
        let without_key = adapter.open_system_settings(None).unwrap();
        assert_eq!(without_key.outcome, ChangeOutcome::PendingUser);
        assert!(without_key.observed_after.is_none());
        assert_eq!(
            adapter.verify(&key, &expected).unwrap().outcome,
            ChangeOutcome::Conflict
        );
        assert_eq!(*current.lock().unwrap(), Some("Active.Pdf"));

        *current.lock().unwrap() = Some("msedgehtm");
        assert_eq!(
            adapter.verify(&key, &expected).unwrap().outcome,
            ChangeOutcome::Verified
        );
        *current.lock().unwrap() = None;
        assert_eq!(
            adapter.verify(&key, &expected).unwrap().outcome,
            ChangeOutcome::Unknown
        );
    }

    #[test]
    fn rejects_registry_paths_and_embedded_nuls_as_association_keys() {
        let adapter = WindowsAdapter::from_snapshot(fixture(), FixtureQuery(Ok(None)));
        for key in [
            AssociationKey::extension(r"pdf\OpenWithProgids"),
            AssociationKey::protocol("https\0ignored"),
        ] {
            assert!(matches!(
                adapter.get_default(&key),
                Err(CoreError::InvalidInput(_))
            ));
            assert!(matches!(
                adapter.open_system_settings(Some(&key)),
                Err(CoreError::InvalidInput(_))
            ));
        }
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn live_constructor_reports_unsupported_discovery_on_other_platforms() {
        let adapter = WindowsAdapter::new();
        assert!(matches!(
            adapter.capabilities(),
            Err(CoreError::Unsupported(_))
        ));
        assert!(matches!(
            adapter.list_apps(),
            Err(CoreError::Unsupported(_))
        ));
        let key = AssociationKey::extension("pdf");
        let result = adapter.open_system_settings(Some(&key)).unwrap();
        assert_eq!(result.outcome, ChangeOutcome::Unsupported);
        assert!(result.observed_after.is_none());
    }
}
