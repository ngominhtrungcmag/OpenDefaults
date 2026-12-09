#[cfg(any(target_os = "macos", test))]
mod info_plist;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod pending;
#[cfg(not(target_os = "macos"))]
mod stub;

#[cfg(any(target_os = "macos", test))]
use opendefaults_core::{AssociationKey, AssociationKind, CoreError};

#[derive(Default)]
pub struct MacOsAdapter {
    #[cfg(target_os = "macos")]
    pending_dir: Option<std::path::PathBuf>,
    #[cfg(all(target_os = "macos", test))]
    observed_handler: Option<Box<dyn Fn() -> opendefaults_core::ApplicationRef + Send + Sync>>,
}

impl MacOsAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(all(target_os = "macos", test))]
    fn with_pending_dir(dir: std::path::PathBuf) -> Self {
        Self {
            pending_dir: Some(dir),
            ..Self::default()
        }
    }
}

#[cfg(any(target_os = "macos", test))]
fn typed_key(kind: &AssociationKind, value: &str) -> Result<AssociationKey, CoreError> {
    let value = value.trim();
    let input = match kind {
        AssociationKind::Extension => format!(".{}", value.strip_prefix('.').unwrap_or(value)),
        AssociationKind::ContentType => value.into(),
        AssociationKind::Protocol => format!("{}:", value.strip_suffix(':').unwrap_or(value)),
    };
    let key = AssociationKey::parse(input)?;
    if &key.kind != kind {
        return Err(CoreError::InvalidInput(format!(
            "invalid {kind:?} association key"
        )));
    }
    Ok(key)
}
