use std::sync::Mutex;

use crate::redact::redact_diagnostic;
use crate::{
    infer_portable_alias, resolve_app_query, ApplicationRef, AssociationKey, AssociationKind,
    CapabilityLevel, ChangeOutcome, ChangePlan, ChangeResult, CoreError, DoctorReport,
    HistoryEntry, ObservedAssociation, PlatformAdapter, PlatformCapabilities, PlatformKind,
    Profile, ProfileEntry, RestoreItem, RestorePlan, RestoreStatus, PROFILE_VERSION,
};

pub struct OpenDefaultsService<A: PlatformAdapter> {
    pub(crate) adapter: A,
    mutation_lock: Mutex<()>,
}

impl<A: PlatformAdapter> OpenDefaultsService<A> {
    pub fn new(adapter: A) -> Self {
        Self {
            adapter,
            mutation_lock: Mutex::new(()),
        }
    }

    pub fn capabilities(&self) -> Result<PlatformCapabilities, CoreError> {
        self.adapter.capabilities()
    }

    pub fn list_apps(&self, filter: Option<&str>) -> Result<Vec<ApplicationRef>, CoreError> {
        let apps = self.adapter.list_apps()?;
        let Some(filter) = search_phrase(filter) else {
            return Ok(apps);
        };
        Ok(apps
            .into_iter()
            .filter(|app| app_matches(app, &filter))
            .collect())
    }

    pub fn list_associations(
        &self,
        category: Option<&str>,
        search: Option<&str>,
    ) -> Result<Vec<ObservedAssociation>, CoreError> {
        let category = search_phrase(category);
        let search = search_phrase(search);
        Ok(self
            .adapter
            .list_associations()?
            .into_iter()
            .filter(|association| {
                category.as_deref().map_or(true, |category| {
                    association
                        .category
                        .as_deref()
                        .is_some_and(|value| value.eq_ignore_ascii_case(category))
                })
            })
            .filter(|association| {
                search.as_deref().map_or(true, |search| {
                    let key_search = match association.key.kind {
                        AssociationKind::Extension => search.strip_prefix('.').unwrap_or(search),
                        AssociationKind::Protocol => search.strip_suffix(':').unwrap_or(search),
                        AssociationKind::ContentType => search,
                    };
                    (!key_search.is_empty()
                        && association.key.value.to_lowercase().contains(key_search))
                        || [&association.description, &association.native_type]
                            .into_iter()
                            .flatten()
                            .any(|value| value.to_lowercase().contains(search))
                        || association
                            .handler
                            .as_ref()
                            .is_some_and(|app| app_matches(app, search))
                })
            })
            .collect())
    }

    pub fn get_default(&self, key: &AssociationKey) -> Result<ObservedAssociation, CoreError> {
        key.validate()?;
        self.adapter.get_default(key)
    }

    pub fn compatible_apps(&self, key: &AssociationKey) -> Result<Vec<ApplicationRef>, CoreError> {
        key.validate()?;
        self.adapter.compatible_apps(key)
    }

    pub fn plan_change(
        &self,
        key: &AssociationKey,
        app_query: &str,
    ) -> Result<ChangePlan, CoreError> {
        key.validate()?;
        let app_query = app_query.trim();
        if app_query.is_empty() || app_query.chars().any(char::is_control) {
            return Err(CoreError::InvalidInput("invalid application query".into()));
        }

        let platform = self.adapter.platform();
        match platform {
            PlatformKind::Windows => {
                let apps = self.adapter.compatible_apps(key)?;
                return self
                    .adapter
                    .plan_change(key, resolve_app_query(app_query, &apps)?);
            }
            PlatformKind::MacOs | PlatformKind::Linux => {
                // Inventory queries still work when per-key discovery is unavailable.
                if let Ok(apps) = self.adapter.compatible_apps(key) {
                    if let Some(app) = apps.iter().find(|app| {
                        app.available
                            && if platform == PlatformKind::Linux {
                                app.native_id == app_query
                            } else {
                                app.native_id.eq_ignore_ascii_case(app_query)
                            }
                    }) {
                        return self.adapter.plan_change(key, app);
                    }
                }
            }
            PlatformKind::Other(_) => {}
        }

        let apps = self.adapter.list_apps()?;
        let app = if platform == PlatformKind::Linux
            && app_query
                .rsplit_once('.')
                .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("desktop"))
        {
            apps.iter()
                .find(|app| app.available && app.native_id == app_query)
                .ok_or_else(|| CoreError::NotFound(app_query.into()))?
        } else {
            resolve_app_query(app_query, &apps)?
        };
        self.adapter.plan_change(key, app)
    }

    pub fn apply_change_dry_run_only(
        &self,
        key: &AssociationKey,
        app_query: &str,
    ) -> Result<ChangePlan, CoreError> {
        self.plan_change(key, app_query)
    }

    pub fn apply_change(&self, plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
        plan.key.validate()?;
        if plan.desired_handler.native_id.trim().is_empty() {
            return Err(CoreError::InvalidInput(
                "desired handler native ID must not be empty".into(),
            ));
        }

        let _guard = self.mutation_lock.lock().unwrap_or_else(|e| e.into_inner());
        let current = self.adapter.get_default(&plan.key)?;
        if plan.capability.write == CapabilityLevel::Unsupported {
            return Ok(ChangeResult {
                outcome: ChangeOutcome::Unsupported,
                observed_after: Some(current),
                error: plan.capability.notes.clone().or_else(|| {
                    Some("Changing this association is not supported on this platform".into())
                }),
            });
        }
        if let Some(before) = &plan.observed_before {
            let before_id = before.handler.as_ref().map(|app| app.native_id.as_str());
            let current_id = current.handler.as_ref().map(|app| app.native_id.as_str());
            let matches = match (before_id, current_id) {
                (Some(before), Some(current)) => match self.adapter.platform() {
                    PlatformKind::Linux => before == current,
                    _ => before.eq_ignore_ascii_case(current),
                },
                (None, None) => true,
                _ => false,
            };
            if !matches {
                return Ok(ChangeResult {
                    outcome: ChangeOutcome::Conflict,
                    observed_after: Some(current),
                    error: Some(
                        "Default changed since plan was prepared; refresh and preview again".into(),
                    ),
                });
            }
        }
        self.adapter.apply_change(plan)
    }

    pub fn open_system_settings(
        &self,
        key: Option<&AssociationKey>,
    ) -> Result<ChangeResult, CoreError> {
        if let Some(key) = key {
            key.validate()?;
        }
        let _guard = self.mutation_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.adapter.open_system_settings(key)
    }

    pub fn verify(
        &self,
        key: &AssociationKey,
        expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError> {
        key.validate()?;
        self.adapter.verify(key, expected)
    }

    pub fn doctor(&self) -> Result<DoctorReport, CoreError> {
        self.doctor_with_home(home_dir().as_deref())
    }

    /// Snapshot current defaults (only keys with an observed handler), redacting home paths.
    pub fn capture_profile(&self, name: &str) -> Result<Profile, CoreError> {
        self.capture_profile_with_home(name, home_dir().as_deref())
    }

    pub(crate) fn capture_profile_with_home(
        &self,
        name: &str,
        home: Option<&str>,
    ) -> Result<Profile, CoreError> {
        let capabilities = self.adapter.capabilities()?;
        let mut entries = Vec::new();
        for association in self.adapter.list_associations()? {
            let Some(app) = &association.handler else {
                continue;
            };
            let mut entry = ProfileEntry::from_app(association.key, app);
            entry.application.native_id = redact_diagnostic(&entry.application.native_id, home);
            entry.application.name = redact_diagnostic(&entry.application.name, home);
            if !entries.iter().any(|e: &ProfileEntry| e.key == entry.key) {
                entries.push(entry);
            }
        }
        Ok(Profile {
            version: PROFILE_VERSION,
            name: name.into(),
            platform: capabilities.platform,
            os_version: redact_diagnostic(&capabilities.os_version, home),
            created_at: chrono::Utc::now(),
            entries,
        })
    }

    /// Read-only: resolve every entry against installed apps through the normal plan flow.
    pub fn plan_restore(&self, profile: &Profile) -> Result<RestorePlan, CoreError> {
        profile.validate()?;
        Ok(RestorePlan {
            profile_name: profile.name.clone(),
            items: profile.entries.iter().map(|e| self.plan_entry(e)).collect(),
        })
    }

    fn plan_entry(&self, entry: &ProfileEntry) -> RestoreItem {
        let item = |status, plan, message: Option<String>| RestoreItem {
            key: entry.key.clone(),
            status,
            plan,
            result: None,
            message,
        };
        let app = &entry.application;
        let alias = app.portable_alias.as_deref();
        for (query, by_alias) in [(Some(app.native_id.as_str()), false), (alias, true)] {
            let Some(query) = query else { continue };
            match self.plan_change(&entry.key, query) {
                // plan_change falls back to substring matching; accept only exact identity here.
                Ok(plan) if restore_match(&plan.desired_handler, query, by_alias) => {
                    let current = plan
                        .observed_before
                        .as_ref()
                        .and_then(|before| before.handler.as_ref());
                    let status = if current.is_some_and(|c| {
                        c.native_id
                            .eq_ignore_ascii_case(&plan.desired_handler.native_id)
                    }) {
                        RestoreStatus::AlreadySet
                    } else {
                        RestoreStatus::Ready
                    };
                    return item(status, Some(plan), None);
                }
                Ok(_) | Err(CoreError::NotFound(_)) => {}
                Err(CoreError::Ambiguous(_)) => {
                    return item(
                        RestoreStatus::Conflict,
                        None,
                        Some(format!("{query:?} matches several installed applications")),
                    )
                }
                Err(error) => return item(RestoreStatus::Error, None, Some(error.to_string())),
            }
        }
        item(
            RestoreStatus::MissingApp,
            None,
            Some(format!("{} is not installed", app.name)),
        )
    }

    /// Apply each Ready item independently; failures are recorded per key and never stop the batch.
    pub fn apply_restore(&self, plan: &RestorePlan) -> RestorePlan {
        let mut report = plan.clone();
        for item in &mut report.items {
            let (RestoreStatus::Ready, Some(change)) = (&item.status, &item.plan) else {
                continue;
            };
            match self.apply_change(change) {
                Ok(result) => item.result = Some(result),
                Err(error) => {
                    item.status = RestoreStatus::Error;
                    item.message = Some(error.to_string());
                }
            }
        }
        report
    }

    /// Read-only: a normal change plan back to the entry's `before` handler; nothing is applied.
    pub fn plan_undo(&self, entry: &HistoryEntry) -> Result<ChangePlan, CoreError> {
        let Some(before) = &entry.before else {
            return Err(CoreError::InvalidInput(
                "this change had no previous default to return to".into(),
            ));
        };
        let missing = || {
            CoreError::NotFound(format!(
                "previous default {:?} is not installed, so this change cannot be undone",
                before.name
            ))
        };
        let plan =
            self.plan_change(&entry.key, &before.native_id)
                .map_err(|error| match error {
                    CoreError::NotFound(_) => missing(),
                    other => other,
                })?;
        if restore_match(&plan.desired_handler, &before.native_id, false) {
            Ok(plan)
        } else {
            Err(missing())
        }
    }

    fn doctor_with_home(&self, home: Option<&str>) -> Result<DoctorReport, CoreError> {
        let redact = |value: &mut String| *value = redact_diagnostic(value, home);
        let mut capabilities = self.adapter.capabilities().map_err(|mut error| {
            match &mut error {
                CoreError::InvalidInput(detail)
                | CoreError::NotFound(detail)
                | CoreError::Unsupported(detail)
                | CoreError::PlatformError(detail)
                | CoreError::Ambiguous(detail) => redact(detail),
            }
            error
        })?;
        if let PlatformKind::Other(platform) = &mut capabilities.platform {
            redact(platform);
        }
        redact(&mut capabilities.os_version);
        for note in capabilities
            .notes
            .iter_mut()
            .chain(&mut capabilities.file_associations.notes)
            .chain(&mut capabilities.protocol_handlers.notes)
        {
            redact(note);
        }
        let mut checks = self.adapter.doctor_checks();
        for check in &mut checks {
            redact(&mut check.name);
            redact(&mut check.detail);
        }
        Ok(DoctorReport {
            platform: capabilities.platform.clone(),
            os_version: capabilities.os_version.clone(),
            capabilities,
            checks,
            warnings: Vec::new(),
        })
    }
}

pub(crate) fn home_dir() -> Option<String> {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok()
}

fn restore_match(app: &ApplicationRef, query: &str, by_alias: bool) -> bool {
    if by_alias {
        app.portable_alias
            .as_deref()
            .or_else(|| infer_portable_alias(&app.native_id, &app.name))
            .is_some_and(|alias| alias.eq_ignore_ascii_case(query))
    } else {
        app.native_id.eq_ignore_ascii_case(query)
    }
}

fn search_phrase(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase)
}

fn app_matches(app: &ApplicationRef, search: &str) -> bool {
    app.name.to_lowercase().contains(search)
        || app.native_id.to_lowercase().contains(search)
        || app
            .portable_alias
            .as_deref()
            .is_some_and(|alias| alias.to_lowercase().contains(search))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockPlatformAdapter;
    use crate::DiagnosticCheck;

    fn app(id: &str, name: &str) -> ApplicationRef {
        ApplicationRef {
            portable_alias: None,
            native_id: id.into(),
            name: name.into(),
            executable_path: None,
            version: None,
            available: true,
            supported_types: vec!["md".into()],
        }
    }

    struct CandidateAdapter {
        platform: PlatformKind,
        inventory: Vec<ApplicationRef>,
        candidates: Vec<ApplicationRef>,
    }

    impl PlatformAdapter for CandidateAdapter {
        fn platform(&self) -> PlatformKind {
            self.platform.clone()
        }

        fn capabilities(&self) -> Result<PlatformCapabilities, CoreError> {
            unreachable!()
        }

        fn list_apps(&self) -> Result<Vec<ApplicationRef>, CoreError> {
            assert_ne!(self.platform, PlatformKind::Windows);
            Ok(self.inventory.clone())
        }

        fn list_associations(&self) -> Result<Vec<ObservedAssociation>, CoreError> {
            unreachable!()
        }

        fn get_default(&self, _key: &AssociationKey) -> Result<ObservedAssociation, CoreError> {
            unreachable!()
        }

        fn compatible_apps(&self, key: &AssociationKey) -> Result<Vec<ApplicationRef>, CoreError> {
            assert_eq!(*key, AssociationKey::extension("md"));
            Ok(self.candidates.clone())
        }

        fn plan_change(
            &self,
            key: &AssociationKey,
            app: &ApplicationRef,
        ) -> Result<ChangePlan, CoreError> {
            MockPlatformAdapter::new().plan_change(key, app)
        }

        fn apply_change(&self, _plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
            unreachable!()
        }

        fn verify(
            &self,
            _key: &AssociationKey,
            _expected: &ApplicationRef,
        ) -> Result<ChangeResult, CoreError> {
            unreachable!()
        }

        fn open_system_settings(
            &self,
            _key: Option<&AssociationKey>,
        ) -> Result<ChangeResult, CoreError> {
            unreachable!()
        }
    }

    #[test]
    fn filters_lists_and_creates_read_only_plan() {
        let key = AssociationKey::extension("md");
        let editor = app("code.desktop", "Editor");
        let viewer = app("org.other", "Viewer");
        let mut markdown = MockPlatformAdapter::association(key.clone(), Some(viewer.clone()));
        markdown.category = Some("Documents".into());
        markdown.native_type = Some("text/markdown".into());
        let adapter = MockPlatformAdapter::new()
            .with_app(editor.clone())
            .with_app(viewer)
            .with_association(markdown.clone())
            .with_association(MockPlatformAdapter::association(
                AssociationKey::extension("txt"),
                None,
            ));
        let service = OpenDefaultsService::new(adapter);
        assert_eq!(
            service.list_apps(Some(" EDITOR ")).unwrap(),
            std::slice::from_ref(&editor)
        );
        for query in [".md", "markdown", "VIEWER"] {
            assert_eq!(
                service
                    .list_associations(Some(" documents "), Some(query))
                    .unwrap(),
                std::slice::from_ref(&markdown)
            );
        }
        assert!(service
            .list_associations(Some("Code"), Some("md"))
            .unwrap()
            .is_empty());
        let plan = service.apply_change_dry_run_only(&key, "Editor").unwrap();
        assert_eq!(plan.desired_handler, editor);
        assert_eq!(plan.observed_before, Some(markdown.clone()));
        assert_eq!(
            service.apply_change(&plan).unwrap().outcome,
            ChangeOutcome::Unsupported
        );
        assert_eq!(service.get_default(&key).unwrap(), markdown);
    }

    #[test]
    fn plan_rejects_unknown_ambiguous_and_invalid_inputs() {
        let service = OpenDefaultsService::new(
            MockPlatformAdapter::new()
                .with_app(app("org.one", "Editor One"))
                .with_app(app("org.two", "Editor Two")),
        );
        let key = AssociationKey::extension("md");
        assert!(matches!(
            service.plan_change(&key, "missing"),
            Err(CoreError::NotFound(_))
        ));
        assert!(matches!(
            service.plan_change(&key, "editor"),
            Err(CoreError::Ambiguous(_))
        ));
        assert!(matches!(
            service.plan_change(&AssociationKey::extension("/path"), "editor"),
            Err(CoreError::InvalidInput(_))
        ));
    }

    #[test]
    fn windows_plans_resolve_only_available_candidates_for_the_key() {
        let key = AssociationKey::extension("md");
        let mut editor = app("Editor.Markdown", "Markdown Editor");
        editor.portable_alias = Some("vscode".into());
        let mut unavailable = app("Editor.Missing", "Markdown Editor");
        unavailable.portable_alias = Some("vscode".into());
        unavailable.available = false;
        let service = OpenDefaultsService::new(CandidateAdapter {
            platform: PlatformKind::Windows,
            inventory: vec![app("Editor.Other", "Other Editor")],
            candidates: vec![
                editor.clone(),
                unavailable,
                app("Viewer.Markdown", "Viewer"),
            ],
        });

        for query in [" EDITOR.MARKDOWN ", "VSCODE"] {
            assert_eq!(
                service.plan_change(&key, query).unwrap().desired_handler,
                editor
            );
            assert_eq!(
                service
                    .apply_change_dry_run_only(&key, query)
                    .unwrap()
                    .desired_handler,
                editor
            );
        }
        assert!(matches!(
            service.plan_change(&key, "markdown"),
            Err(CoreError::Ambiguous(_))
        ));
        for query in ["Editor.Other", "Editor.Missing"] {
            assert!(matches!(
                service.plan_change(&key, query),
                Err(CoreError::NotFound(_))
            ));
        }
    }

    #[test]
    fn native_candidate_ids_outside_inventory_follow_platform_case_rules() {
        let key = AssociationKey::extension("md");
        let mut inventory_app = app("viewer", "Markdown Viewer");
        inventory_app.portable_alias = Some("markdown-viewer".into());

        for (platform, native_id, wrong_case_id) in [
            (
                PlatformKind::MacOs,
                "org.Example.Editor",
                "org.example.editor",
            ),
            (PlatformKind::Linux, "Editor.desktop", "editor.desktop"),
        ] {
            let editor = app(native_id, "Markdown Editor");
            let mut unavailable = app("unavailable", "Missing Editor");
            unavailable.available = false;
            let case_insensitive = platform == PlatformKind::MacOs;
            let service = OpenDefaultsService::new(CandidateAdapter {
                platform,
                inventory: vec![inventory_app.clone()],
                candidates: vec![editor.clone(), unavailable],
            });

            assert_eq!(
                service
                    .plan_change(&key, native_id)
                    .unwrap()
                    .desired_handler,
                editor
            );
            let wrong_case = service.plan_change(&key, wrong_case_id);
            if case_insensitive {
                assert_eq!(wrong_case.unwrap().desired_handler, editor);
            } else {
                assert!(matches!(wrong_case, Err(CoreError::NotFound(_))));
            }
            assert_eq!(
                service
                    .plan_change(&key, "markdown-viewer")
                    .unwrap()
                    .desired_handler,
                inventory_app
            );
            for query in ["Markdown Editor", "unavailable"] {
                assert!(matches!(
                    service.plan_change(&key, query),
                    Err(CoreError::NotFound(_))
                ));
            }
            assert!(matches!(
                service.plan_change(&key, "bad\0id"),
                Err(CoreError::InvalidInput(_))
            ));
        }
    }

    #[test]
    fn linux_explicit_desktop_ids_require_an_exact_inventory_match() {
        let key = AssociationKey::extension("md");
        let mut editor = app("Editor.desktop", "Markdown Editor");
        editor.portable_alias = Some("legacy.desktop".into());
        let service = OpenDefaultsService::new(CandidateAdapter {
            platform: PlatformKind::Linux,
            inventory: vec![editor.clone()],
            candidates: vec![],
        });

        for query in [
            "editor.desktop",
            "Editor.DESKTOP",
            "legacy.desktop",
            "ditor.desktop",
        ] {
            assert!(
                matches!(
                    service.plan_change(&key, query),
                    Err(CoreError::NotFound(_))
                ),
                "{query}"
            );
        }
        for query in [" Editor.desktop ", "markdown editor"] {
            assert_eq!(
                service.plan_change(&key, query).unwrap().desired_handler,
                editor
            );
        }
    }

    #[test]
    fn apply_change_rejects_stale_plans_before_calling_adapter() {
        let key = AssociationKey::extension("md");
        let editor = app("code.desktop", "Editor");
        let current = MockPlatformAdapter::association(key.clone(), Some(editor.clone()));
        let adapter = MockPlatformAdapter::new()
            .with_association(current.clone())
            .with_apply_handler(|_| panic!("stale plans must not reach the adapter"));
        let mut plan = adapter.plan_change(&key, &editor).unwrap();
        plan.capability.write = CapabilityLevel::DirectWrite;
        let service = OpenDefaultsService::new(adapter);
        for handler in [Some(app("viewer.desktop", "Viewer")), None] {
            plan.observed_before = Some(MockPlatformAdapter::association(key.clone(), handler));
            let result = service.apply_change(&plan).unwrap();
            assert_eq!(result.outcome, ChangeOutcome::Conflict);
            assert_eq!(result.observed_after.as_ref(), Some(&current));
            assert_eq!(
                result.error.as_deref(),
                Some("Default changed since plan was prepared; refresh and preview again")
            );
        }
    }

    #[test]
    fn apply_change_rejects_linux_default_with_different_native_id_case() {
        let key = AssociationKey::extension("md");
        let editor = app("editor.desktop", "Editor");
        let current = MockPlatformAdapter::association(key.clone(), Some(editor.clone()));
        let adapter = MockPlatformAdapter::new()
            .with_platform(PlatformKind::Linux, "fixture")
            .with_association(current.clone())
            .with_apply_handler(|_| panic!("stale plans must not reach the adapter"));
        let mut plan = adapter.plan_change(&key, &editor).unwrap();
        plan.capability.write = CapabilityLevel::DirectWrite;
        plan.observed_before = Some(MockPlatformAdapter::association(
            key,
            Some(app("Editor.desktop", "Editor")),
        ));

        let result = OpenDefaultsService::new(adapter)
            .apply_change(&plan)
            .unwrap();
        assert_eq!(result.outcome, ChangeOutcome::Conflict);
        assert_eq!(result.observed_after, Some(current));
    }

    #[test]
    fn apply_change_reports_unsupported_with_current_default() {
        let key = AssociationKey::extension("md");
        let editor = app("code.desktop", "Editor");
        let current = MockPlatformAdapter::association(key.clone(), None);
        let adapter = MockPlatformAdapter::new()
            .with_association(current.clone())
            .with_apply_handler(|_| panic!("unsupported plans must not reach the adapter"));
        let mut plan = adapter.plan_change(&key, &editor).unwrap();
        let service = OpenDefaultsService::new(adapter);
        for (notes, message) in [
            (
                None,
                "Changing this association is not supported on this platform",
            ),
            (Some("Read-only adapter"), "Read-only adapter"),
        ] {
            plan.capability.notes = notes.map(str::to_owned);
            let result = service.apply_change(&plan).unwrap();
            assert_eq!(result.outcome, ChangeOutcome::Unsupported);
            assert_eq!(result.observed_after.as_ref(), Some(&current));
            assert_eq!(result.error.as_deref(), Some(message));
        }
    }

    #[test]
    fn apply_change_reports_unsupported_when_default_changed() {
        let key = AssociationKey::extension("md");
        let editor = app("code.desktop", "Editor");
        let previous = MockPlatformAdapter::association(key.clone(), None);
        let plan = MockPlatformAdapter::new()
            .with_association(previous)
            .plan_change(&key, &editor)
            .unwrap();
        let current = MockPlatformAdapter::association(key, Some(editor));
        let adapter = MockPlatformAdapter::new()
            .with_association(current.clone())
            .with_apply_handler(|_| panic!("unsupported plans must not reach the adapter"));

        let result = OpenDefaultsService::new(adapter)
            .apply_change(&plan)
            .unwrap();
        assert_eq!(result.outcome, ChangeOutcome::Unsupported);
        assert_eq!(result.observed_after, Some(current));
    }

    #[test]
    fn apply_change_delegates_matching_direct_and_guided_plans() {
        let key = AssociationKey::extension("md");
        let editor = app("code.desktop", "Editor");
        let adapter = MockPlatformAdapter::new().with_association(
            MockPlatformAdapter::association(key.clone(), Some(editor.clone())),
        );
        let mut plan = adapter.plan_change(&key, &editor).unwrap();
        plan.observed_before = Some(MockPlatformAdapter::association(
            key,
            Some(app("CODE.DESKTOP", "Previous name")),
        ));
        for (capability, outcome) in [
            (CapabilityLevel::DirectWrite, ChangeOutcome::Verified),
            (CapabilityLevel::GuidedWrite, ChangeOutcome::PendingUser),
        ] {
            plan.capability.write = capability;
            let expected_plan = plan.clone();
            let expected_result = ChangeResult {
                outcome,
                observed_after: None,
                error: None,
            };
            let result = expected_result.clone();
            let service =
                OpenDefaultsService::new(adapter.clone().with_apply_handler(move |plan| {
                    assert_eq!(plan, &expected_plan);
                    Ok(result.clone())
                }));
            assert_eq!(service.apply_change(&plan).unwrap(), expected_result);
        }
    }

    #[test]
    fn apply_change_validates_key_and_native_id_before_reading_default() {
        let adapter = MockPlatformAdapter::new();
        let service = OpenDefaultsService::new(adapter.clone());
        for (key, native_id) in [
            (AssociationKey::extension("/path"), "code.desktop"),
            (AssociationKey::extension("md"), " \t"),
        ] {
            let plan = adapter
                .plan_change(&key, &app(native_id, "Editor"))
                .unwrap();
            assert!(matches!(
                service.apply_change(&plan),
                Err(CoreError::InvalidInput(_))
            ));
        }
    }

    #[test]
    fn open_system_settings_validates_key_and_delegates() {
        let expected = ChangeResult {
            outcome: ChangeOutcome::PendingUser,
            observed_after: None,
            error: None,
        };
        let service = OpenDefaultsService::new(
            MockPlatformAdapter::new().with_settings_result(expected.clone()),
        );
        assert!(matches!(
            service.open_system_settings(Some(&AssociationKey::protocol("1invalid"))),
            Err(CoreError::InvalidInput(_))
        ));
        assert_eq!(
            service
                .open_system_settings(Some(&AssociationKey::protocol("https")))
                .unwrap(),
            expected
        );
        assert_eq!(service.open_system_settings(None).unwrap(), expected);
    }

    #[test]
    fn doctor_redacts_home_paths_in_checks_and_capabilities() {
        let adapter = MockPlatformAdapter::new();
        let mut capabilities = adapter.capabilities().unwrap();
        capabilities.notes.push("searched /home/alice".into());
        capabilities.file_associations.notes = Some("/home/alice/.config".into());
        let report = OpenDefaultsService::new(adapter.with_capabilities(capabilities).with_check(
            DiagnosticCheck {
                name: "Discovery".into(),
                ok: false,
                detail: r#"Read "/home/alice/.config" and /home/alice2/.config"#.into(),
            },
        ))
        .doctor_with_home(Some("/home/alice"))
        .unwrap();
        assert_eq!(report.capabilities.notes, ["searched ~"]);
        assert_eq!(
            report.capabilities.file_associations.notes.as_deref(),
            Some("~/.config")
        );
        assert_eq!(
            report.checks[0].detail,
            r#"Read "~/.config" and /home/alice2/.config"#
        );
    }
}
