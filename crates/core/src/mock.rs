use std::sync::Arc;

use chrono::DateTime;

use crate::{
    ApplicationRef, AssociationKey, AssociationKind, Capability, CapabilityLevel, ChangeOutcome,
    ChangePlan, ChangeResult, Confidence, CoreError, DiagnosticCheck, ObservedAssociation,
    PlatformAdapter, PlatformCapabilities, PlatformKind,
};

type ApplyHandler = dyn Fn(&ChangePlan) -> Result<ChangeResult, CoreError> + Send + Sync;

#[derive(Clone)]
pub struct MockPlatformAdapter {
    capabilities: PlatformCapabilities,
    apps: Vec<ApplicationRef>,
    associations: Vec<ObservedAssociation>,
    checks: Vec<DiagnosticCheck>,
    native_affected_keys: Option<Vec<String>>,
    warnings: Vec<String>,
    apply_handler: Option<Arc<ApplyHandler>>,
    settings_result: Option<ChangeResult>,
}

impl Default for MockPlatformAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl MockPlatformAdapter {
    pub fn new() -> Self {
        let unsupported = Capability {
            read: true,
            write: CapabilityLevel::Unsupported,
            notes: None,
        };
        Self {
            capabilities: PlatformCapabilities {
                platform: PlatformKind::Other("mock".into()),
                os_version: "fixture".into(),
                discovery: true,
                file_associations: unsupported.clone(),
                protocol_handlers: unsupported,
                notes: Vec::new(),
            },
            apps: Vec::new(),
            associations: Vec::new(),
            checks: Vec::new(),
            native_affected_keys: None,
            warnings: Vec::new(),
            apply_handler: None,
            settings_result: None,
        }
    }

    pub fn with_platform(mut self, platform: PlatformKind, os_version: impl Into<String>) -> Self {
        self.capabilities.platform = platform;
        self.capabilities.os_version = os_version.into();
        self
    }

    pub fn with_capabilities(mut self, capabilities: PlatformCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_app(mut self, app: ApplicationRef) -> Self {
        self.apps.push(app);
        self
    }

    pub fn with_association(mut self, association: ObservedAssociation) -> Self {
        self.associations.push(association);
        self
    }

    pub fn with_check(mut self, check: DiagnosticCheck) -> Self {
        self.checks.push(check);
        self
    }

    pub fn with_plan_details(
        mut self,
        native_affected_keys: Vec<String>,
        warnings: Vec<String>,
    ) -> Self {
        self.native_affected_keys = Some(native_affected_keys);
        self.warnings = warnings;
        self
    }

    pub fn with_apply_handler(
        mut self,
        handler: impl Fn(&ChangePlan) -> Result<ChangeResult, CoreError> + Send + Sync + 'static,
    ) -> Self {
        self.apply_handler = Some(Arc::new(handler));
        self
    }

    pub fn with_settings_result(mut self, result: ChangeResult) -> Self {
        self.settings_result = Some(result);
        self
    }

    pub fn association(
        key: AssociationKey,
        handler: Option<ApplicationRef>,
    ) -> ObservedAssociation {
        ObservedAssociation {
            key,
            category: None,
            description: None,
            native_type: None,
            handler,
            source: "mock".into(),
            observed_at: DateTime::UNIX_EPOCH,
            confidence: Confidence::High,
        }
    }
}

impl PlatformAdapter for MockPlatformAdapter {
    fn platform(&self) -> PlatformKind {
        self.capabilities.platform.clone()
    }

    fn capabilities(&self) -> Result<PlatformCapabilities, CoreError> {
        Ok(self.capabilities.clone())
    }

    fn list_apps(&self) -> Result<Vec<ApplicationRef>, CoreError> {
        Ok(self.apps.clone())
    }

    fn list_associations(&self) -> Result<Vec<ObservedAssociation>, CoreError> {
        Ok(self.associations.clone())
    }

    fn get_default(&self, key: &AssociationKey) -> Result<ObservedAssociation, CoreError> {
        self.associations
            .iter()
            .find(|association| association.key == *key)
            .cloned()
            .ok_or_else(|| CoreError::NotFound(key.value.clone()))
    }

    fn compatible_apps(&self, key: &AssociationKey) -> Result<Vec<ApplicationRef>, CoreError> {
        Ok(self
            .apps
            .iter()
            .filter(|app| {
                app.available
                    && (app.supported_types.is_empty()
                        || app
                            .supported_types
                            .iter()
                            .any(|value| value.eq_ignore_ascii_case(&key.value)))
            })
            .cloned()
            .collect())
    }

    fn plan_change(
        &self,
        key: &AssociationKey,
        app: &ApplicationRef,
    ) -> Result<ChangePlan, CoreError> {
        let capability = match key.kind {
            AssociationKind::Protocol => &self.capabilities.protocol_handlers,
            _ => &self.capabilities.file_associations,
        };
        let observed_before = match self.get_default(key) {
            Ok(observed) => Some(observed),
            Err(CoreError::NotFound(_)) => None,
            Err(error) => return Err(error),
        };
        Ok(ChangePlan {
            key: key.clone(),
            desired_handler: app.clone(),
            observed_before,
            native_affected_keys: self
                .native_affected_keys
                .clone()
                .unwrap_or_else(|| vec![key.value.clone()]),
            capability: capability.clone(),
            warnings: self.warnings.clone(),
        })
    }

    fn apply_change(&self, plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
        if let Some(handler) = &self.apply_handler {
            return handler(plan);
        }
        Ok(ChangeResult {
            outcome: ChangeOutcome::Unsupported,
            observed_after: None,
            error: Some("mock adapter is read-only".into()),
        })
    }

    fn verify(
        &self,
        key: &AssociationKey,
        expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError> {
        let observed = self.get_default(key)?;
        let matches = observed
            .handler
            .as_ref()
            .is_some_and(|handler| handler.native_id == expected.native_id);
        Ok(ChangeResult {
            outcome: if matches {
                ChangeOutcome::Verified
            } else {
                ChangeOutcome::Conflict
            },
            observed_after: Some(observed),
            error: (!matches).then(|| "observed handler differs from expected".into()),
        })
    }

    fn open_system_settings(
        &self,
        _key: Option<&AssociationKey>,
    ) -> Result<ChangeResult, CoreError> {
        if let Some(result) = &self.settings_result {
            return Ok(result.clone());
        }
        Ok(ChangeResult {
            outcome: ChangeOutcome::Unsupported,
            observed_after: None,
            error: Some("mock adapter has no settings UI".into()),
        })
    }

    fn doctor_checks(&self) -> Vec<DiagnosticCheck> {
        self.checks.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_supports_defaults_and_verification() {
        let app = ApplicationRef {
            portable_alias: Some("vscode".into()),
            native_id: "code.desktop".into(),
            name: "Editor".into(),
            executable_path: None,
            version: None,
            available: true,
            supported_types: vec!["md".into()],
        };
        let key = AssociationKey::extension("md");
        let adapter = MockPlatformAdapter::new()
            .with_app(app.clone())
            .with_association(MockPlatformAdapter::association(
                key.clone(),
                Some(app.clone()),
            ));
        assert_eq!(adapter.compatible_apps(&key).unwrap(), vec![app.clone()]);
        assert_eq!(
            adapter.verify(&key, &app).unwrap().outcome,
            ChangeOutcome::Verified
        );
        assert!(matches!(
            adapter.get_default(&AssociationKey::extension("pdf")),
            Err(CoreError::NotFound(_))
        ));
        assert_eq!(
            adapter.open_system_settings(Some(&key)).unwrap().outcome,
            ChangeOutcome::Unsupported
        );
    }
}
