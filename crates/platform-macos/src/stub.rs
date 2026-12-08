use opendefaults_core::{
    ApplicationRef, AssociationKey, ChangePlan, ChangeResult, CoreError, ObservedAssociation,
    PlatformAdapter, PlatformCapabilities, PlatformKind,
};

use crate::MacOsAdapter;

fn unsupported<T>() -> Result<T, CoreError> {
    Err(CoreError::Unsupported(
        "macOS is required for this adapter".into(),
    ))
}

impl PlatformAdapter for MacOsAdapter {
    fn platform(&self) -> PlatformKind {
        PlatformKind::MacOs
    }

    fn capabilities(&self) -> Result<PlatformCapabilities, CoreError> {
        unsupported()
    }

    fn list_apps(&self) -> Result<Vec<ApplicationRef>, CoreError> {
        unsupported()
    }

    fn list_associations(&self) -> Result<Vec<ObservedAssociation>, CoreError> {
        unsupported()
    }

    fn get_default(&self, _key: &AssociationKey) -> Result<ObservedAssociation, CoreError> {
        unsupported()
    }

    fn compatible_apps(&self, _key: &AssociationKey) -> Result<Vec<ApplicationRef>, CoreError> {
        unsupported()
    }

    fn plan_change(
        &self,
        _key: &AssociationKey,
        _app: &ApplicationRef,
    ) -> Result<ChangePlan, CoreError> {
        unsupported()
    }

    fn apply_change(&self, _plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
        unsupported()
    }

    fn verify(
        &self,
        _key: &AssociationKey,
        _expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError> {
        unsupported()
    }

    fn open_system_settings(
        &self,
        _key: Option<&AssociationKey>,
    ) -> Result<ChangeResult, CoreError> {
        unsupported()
    }
}
