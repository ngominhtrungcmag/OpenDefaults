use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{well_known_types, CoreError};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum PlatformKind {
    Windows,
    MacOs,
    Linux,
    Other(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum AssociationKind {
    Extension,
    ContentType,
    Protocol,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum AssociationRole {
    Viewer,
    Editor,
    Shell,
    All,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AssociationKey {
    pub kind: AssociationKind,
    pub value: String,
    pub role: Option<AssociationRole>,
}

impl AssociationKey {
    pub fn extension(ext: impl AsRef<str>) -> Self {
        let ext = ext.as_ref().trim();
        Self::new(
            AssociationKind::Extension,
            ext.strip_prefix('.').unwrap_or(ext),
        )
    }

    pub fn protocol(scheme: impl AsRef<str>) -> Self {
        let scheme = scheme.as_ref().trim();
        Self::new(
            AssociationKind::Protocol,
            scheme.strip_suffix(':').unwrap_or(scheme),
        )
    }

    pub fn content_type(mime_or_uttype: impl AsRef<str>) -> Self {
        Self::new(AssociationKind::ContentType, mime_or_uttype.as_ref().trim())
    }

    pub fn parse(input: impl AsRef<str>) -> Result<Self, CoreError> {
        let input = input.as_ref().trim();
        let key = if input.starts_with('.') {
            Self::extension(input)
        } else if input.ends_with(':')
            || well_known_types().iter().any(|entry| {
                entry.kind == AssociationKind::Protocol && entry.value.eq_ignore_ascii_case(input)
            })
        {
            Self::protocol(input)
        } else if input.contains(['/', '.']) {
            Self::content_type(input)
        } else {
            Self::extension(input)
        };
        key.validate()?;
        Ok(key)
    }

    fn new(kind: AssociationKind, value: &str) -> Self {
        Self {
            kind,
            value: value.to_ascii_lowercase(),
            role: None,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), CoreError> {
        let valid = match self.kind {
            AssociationKind::Extension => self.value.split('.').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"+-_".contains(&c))
            }),
            AssociationKind::Protocol => {
                self.value
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphabetic)
                    && self
                        .value
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))
            }
            AssociationKind::ContentType => match self.value.split_once('/') {
                Some((top, sub)) => [top, sub].iter().all(|part| {
                    part.as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphanumeric)
                        && part
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&c))
                }),
                None => {
                    self.value.contains('.')
                        && self.value.split('.').all(|part| {
                            !part.is_empty()
                                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                        })
                }
            },
        };
        if valid {
            Ok(())
        } else {
            Err(CoreError::InvalidInput(format!(
                "invalid {:?} association key",
                self.kind
            )))
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ApplicationRef {
    pub portable_alias: Option<String>,
    pub native_id: String,
    pub name: String,
    pub executable_path: Option<String>,
    pub version: Option<String>,
    pub available: bool,
    pub supported_types: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Confidence {
    High,
    Medium,
    Low,
    Unknown,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ObservedAssociation {
    pub key: AssociationKey,
    pub category: Option<String>,
    pub description: Option<String>,
    pub native_type: Option<String>,
    pub handler: Option<ApplicationRef>,
    pub source: String,
    pub observed_at: DateTime<Utc>,
    pub confidence: Confidence,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum CapabilityLevel {
    Read,
    DirectWrite,
    GuidedWrite,
    Unsupported,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Capability {
    pub read: bool,
    pub write: CapabilityLevel,
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PlatformCapabilities {
    pub platform: PlatformKind,
    pub os_version: String,
    pub discovery: bool,
    pub file_associations: Capability,
    pub protocol_handlers: Capability,
    pub notes: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ChangePlan {
    pub key: AssociationKey,
    pub desired_handler: ApplicationRef,
    pub observed_before: Option<ObservedAssociation>,
    pub native_affected_keys: Vec<String>,
    pub capability: Capability,
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum ChangeOutcome {
    Requested,
    PendingUser,
    Verified,
    Failed,
    Unsupported,
    Conflict,
    Unknown,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ChangeResult {
    pub outcome: ChangeOutcome,
    pub observed_after: Option<ObservedAssociation>,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DoctorReport {
    pub platform: PlatformKind,
    pub os_version: String,
    pub capabilities: PlatformCapabilities,
    pub checks: Vec<DiagnosticCheck>,
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CoreError;

    #[test]
    fn parses_and_normalizes_typed_keys() {
        for (input, kind, value) in [
            (" .MD ", AssociationKind::Extension, "md"),
            ("md", AssociationKind::Extension, "md"),
            (".HTTPS", AssociationKind::Extension, "https"),
            ("HTTPS", AssociationKind::Protocol, "https"),
            ("https:", AssociationKind::Protocol, "https"),
            ("git+ssh:", AssociationKind::Protocol, "git+ssh"),
            (
                "Text/Markdown",
                AssociationKind::ContentType,
                "text/markdown",
            ),
            (
                "public.plain-text",
                AssociationKind::ContentType,
                "public.plain-text",
            ),
        ] {
            assert_eq!(
                AssociationKey::parse(input).unwrap(),
                AssociationKey {
                    kind,
                    value: value.into(),
                    role: None,
                }
            );
        }
    }

    #[test]
    fn rejects_invalid_keys() {
        for input in [
            "",
            " ",
            ".",
            "..md",
            ":",
            "1scheme:",
            "https://example.org",
            "text/",
            "text/*",
            "text/markdown; charset=utf-8",
            "/tmp/a",
            "a\\b",
            "bad value",
            "public..type",
            "bad\0value",
        ] {
            assert!(
                matches!(
                    AssociationKey::parse(input),
                    Err(CoreError::InvalidInput(_))
                ),
                "{input:?}"
            );
        }
    }
}
