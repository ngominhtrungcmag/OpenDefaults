use crate::{
    ApplicationRef, AssociationKey, ChangePlan, ChangeResult, CoreError, DiagnosticCheck,
    ObservedAssociation, PlatformCapabilities, PlatformKind,
};

pub trait PlatformAdapter: Send + Sync {
    fn platform(&self) -> PlatformKind;
    fn capabilities(&self) -> Result<PlatformCapabilities, CoreError>;
    fn list_apps(&self) -> Result<Vec<ApplicationRef>, CoreError>;
    fn list_associations(&self) -> Result<Vec<ObservedAssociation>, CoreError>;
    fn get_default(&self, key: &AssociationKey) -> Result<ObservedAssociation, CoreError>;
    fn compatible_apps(&self, key: &AssociationKey) -> Result<Vec<ApplicationRef>, CoreError>;
    /// Observe current state and prepare a plan without making changes.
    fn plan_change(
        &self,
        key: &AssociationKey,
        app: &ApplicationRef,
    ) -> Result<ChangePlan, CoreError>;
    fn apply_change(&self, plan: &ChangePlan) -> Result<ChangeResult, CoreError>;
    fn verify(
        &self,
        key: &AssociationKey,
        expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError>;
    fn open_system_settings(&self, key: Option<&AssociationKey>)
        -> Result<ChangeResult, CoreError>;
    fn doctor_checks(&self) -> Vec<DiagnosticCheck> {
        Vec::new()
    }
}
