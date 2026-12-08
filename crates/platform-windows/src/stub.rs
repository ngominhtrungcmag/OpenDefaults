use crate::WindowsRegistrySnapshot;
use opendefaults_core::{AssociationKey, AssociationKind, CoreError, ObservedAssociation};

pub(crate) fn os_version() -> Result<String, CoreError> {
    unsupported()
}

pub(crate) fn get_default(_key: &AssociationKey) -> Result<ObservedAssociation, CoreError> {
    unsupported()
}

pub fn open_default_apps_settings() -> Result<(), CoreError> {
    Err(CoreError::Unsupported(
        "Windows Default Apps settings require Windows".into(),
    ))
}

pub(crate) fn read_discovery(
    _query: Option<(&AssociationKind, &str)>,
) -> Result<WindowsRegistrySnapshot, CoreError> {
    unsupported()
}

fn unsupported<T>() -> Result<T, CoreError> {
    Err(CoreError::Unsupported(
        "Windows discovery requires Windows".into(),
    ))
}
