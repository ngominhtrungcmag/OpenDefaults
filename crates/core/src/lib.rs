pub mod adapter;
pub mod catalog;
pub mod drift;
pub mod error;
pub mod history;
pub mod models;
pub mod profile;
pub mod redact;
pub mod service;

#[cfg(any(test, feature = "test-support"))]
pub mod mock;

pub use adapter::PlatformAdapter;
pub use catalog::{infer_portable_alias, resolve_app_query, well_known_types, WellKnownType};
pub use drift::*;
pub use error::CoreError;
pub use history::*;
pub use models::*;
pub use profile::*;
pub use redact::redact_home_path;
pub use service::OpenDefaultsService;
