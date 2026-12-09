mod resolver;

#[cfg(not(target_os = "windows"))]
#[path = "stub.rs"]
mod native;
#[cfg(target_os = "windows")]
#[path = "windows_impl.rs"]
mod native;

pub use resolver::{
    ApplicationRegistration, ProgIdMetadata, ShellAssociationQuery, WindowsRegistrySnapshot,
};

use opendefaults_core::{
    well_known_types, ApplicationRef, AssociationKey, Capability, CapabilityLevel, ChangeOutcome,
    ChangePlan, ChangeResult, CoreError, ObservedAssociation, PlatformAdapter,
    PlatformCapabilities, PlatformKind,
};
use resolver::{observe, query_key, resolve_compatible_apps, unconfirmed};

const SETTINGS_NOTE: &str =
    "OpenDefaults opens ms-settings:defaultapps for guided changes and never modifies protected UserChoice entries or bypasses UCPD.";

#[derive(Default)]
pub struct WindowsAdapter {
    fixture: Option<(WindowsRegistrySnapshot, Box<dyn ShellAssociationQuery>)>,
}

impl WindowsAdapter {
    /// Creates the live adapter. Discovery returns an unsupported error off Windows.
    pub fn new() -> Self {
        Self::default()
    }

    /// Supplies registry and shell data explicitly to exercise discovery on any platform.
    pub fn from_snapshot(
        snapshot: WindowsRegistrySnapshot,
        shell: impl ShellAssociationQuery + 'static,
    ) -> Self {
        Self {
            fixture: Some((snapshot, Box::new(shell))),
        }
    }
}

impl PlatformAdapter for WindowsAdapter {
    fn platform(&self) -> PlatformKind {
        PlatformKind::Windows
    }

    fn capabilities(&self) -> Result<PlatformCapabilities, CoreError> {
        let os_version = if self.fixture.is_some() {
            "fixture".into()
        } else {
            native::os_version()?
        };
        Ok(PlatformCapabilities {
            platform: self.platform(),
            os_version,
            discovery: true,
            file_associations: guided_capability(),
            protocol_handlers: guided_capability(),
            notes: Vec::new(),
        })
    }

    fn list_apps(&self) -> Result<Vec<ApplicationRef>, CoreError> {
        match &self.fixture {
            Some((snapshot, _)) => Ok(snapshot.list_apps()),
            None => Ok(native::read_discovery(None)?.list_apps()),
        }
    }

    fn list_associations(&self) -> Result<Vec<ObservedAssociation>, CoreError> {
        well_known_types()
            .iter()
            .map(|entry| {
                let key = AssociationKey {
                    kind: entry.kind.clone(),
                    value: entry.value.into(),
                    role: None,
                };
                match self.get_default(&key) {
                    Err(CoreError::PlatformError(detail)) => Ok(unconfirmed(&key, &detail)),
                    result => result,
                }
            })
            .collect()
    }

    fn get_default(&self, key: &AssociationKey) -> Result<ObservedAssociation, CoreError> {
        query_key(key)?;
        match &self.fixture {
            Some((snapshot, shell)) => {
                let value = shell.query_current_default(key)?;
                Ok(observe(snapshot, key, value.as_deref()))
            }
            None => native::get_default(key),
        }
    }

    fn compatible_apps(&self, key: &AssociationKey) -> Result<Vec<ApplicationRef>, CoreError> {
        let query = query_key(key)?;
        match &self.fixture {
            Some((snapshot, _)) => Ok(resolve_compatible_apps(snapshot, key)),
            None => Ok(resolve_compatible_apps(
                &native::read_discovery(Some((&key.kind, &query)))?,
                key,
            )),
        }
    }

    fn plan_change(
        &self,
        key: &AssociationKey,
        app: &ApplicationRef,
    ) -> Result<ChangePlan, CoreError> {
        Ok(ChangePlan {
            key: key.clone(),
            desired_handler: app.clone(),
            observed_before: Some(self.get_default(key)?),
            native_affected_keys: vec![query_key(key)?],
            capability: guided_capability(),
            warnings: vec!["Confirming opens Windows Settings (ms-settings:defaultapps). Select the default app there, then return to OpenDefaults and click Verify.".into()],
        })
    }

    fn apply_change(&self, plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
        self.open_system_settings(Some(&plan.key))
    }

    fn verify(
        &self,
        key: &AssociationKey,
        expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError> {
        let observed = match self.get_default(key) {
            Err(CoreError::PlatformError(detail)) => unconfirmed(key, &detail),
            result => result?,
        };
        let (outcome, error) = match observed.native_type.as_deref() {
            Some(actual) if actual.eq_ignore_ascii_case(&expected.native_id) => {
                (ChangeOutcome::Verified, None)
            }
            Some(_) => (ChangeOutcome::Conflict, None),
            None => (ChangeOutcome::Unknown, Some(observed.source.clone())),
        };
        Ok(ChangeResult {
            outcome,
            observed_after: Some(observed),
            error,
        })
    }

    fn open_system_settings(
        &self,
        key: Option<&AssociationKey>,
    ) -> Result<ChangeResult, CoreError> {
        let observed_after = if let Some(key) = key {
            match self.get_default(key) {
                Ok(observed) => Some(observed),
                Err(CoreError::PlatformError(detail)) => Some(unconfirmed(key, &detail)),
                Err(CoreError::Unsupported(_)) => {
                    query_key(key)?;
                    None
                }
                Err(error) => return Err(error),
            }
        } else {
            None
        };
        let (outcome, message) = if self.fixture.is_some() {
            (
                ChangeOutcome::PendingUser,
                "Guided Windows Settings preview: select the default app in Windows Settings, then click Verify.".into(),
            )
        } else {
            match native::open_default_apps_settings() {
                Ok(()) => (
                    ChangeOutcome::PendingUser,
                    "Opened Windows Default Apps settings (ms-settings:defaultapps). Select the app there, then return and click Verify.".into(),
                ),
                Err(error @ CoreError::Unsupported(_)) => {
                    (ChangeOutcome::Unsupported, error.to_string())
                }
                Err(error) => (ChangeOutcome::Failed, error.to_string()),
            }
        };
        Ok(ChangeResult {
            outcome,
            observed_after,
            error: Some(message),
        })
    }
}

fn guided_capability() -> Capability {
    Capability {
        read: true,
        write: CapabilityLevel::GuidedWrite,
        notes: Some(SETTINGS_NOTE.into()),
    }
}
