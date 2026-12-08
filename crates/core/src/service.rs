use crate::redact::redact_diagnostic;
use crate::{
    resolve_app_query, ApplicationRef, AssociationKey, AssociationKind, ChangeOutcome, ChangePlan,
    ChangeResult, CoreError, DoctorReport, ObservedAssociation, PlatformAdapter,
    PlatformCapabilities, PlatformKind,
};

pub struct OpenDefaultsService<A: PlatformAdapter> {
    adapter: A,
}

impl<A: PlatformAdapter> OpenDefaultsService<A> {
    pub fn new(adapter: A) -> Self {
        Self { adapter }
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
        let apps = self.adapter.list_apps()?;
        let app = resolve_app_query(app_query, &apps)?;
        self.adapter.plan_change(key, app)
    }

    pub fn apply_change_dry_run_only(
        &self,
        key: &AssociationKey,
        app_query: &str,
    ) -> Result<ChangePlan, CoreError> {
        self.plan_change(key, app_query)
    }

    pub fn apply_change(&self, _plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
        Ok(ChangeResult {
            outcome: ChangeOutcome::Unsupported,
            observed_after: None,
            error: Some("OpenDefaults v0.1 is read-only".into()),
        })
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
        let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok();
        self.doctor_with_home(home.as_deref())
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
