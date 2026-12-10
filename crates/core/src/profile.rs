use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    infer_portable_alias, ApplicationRef, AssociationKey, ChangePlan, ChangeResult, CoreError,
    PlatformKind,
};

pub const PROFILE_VERSION: u32 = 1;
const MAX_ENTRIES: usize = 20_000;

/// Versioned, declarative snapshot/profile. Holds no secrets or commands; unknown fields are rejected.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub name: String,
    pub platform: PlatformKind,
    pub os_version: String,
    pub created_at: DateTime<Utc>,
    pub entries: Vec<ProfileEntry>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProfileEntry {
    pub key: AssociationKey,
    pub application: ProfileApp,
}

/// Portable alias is preferred across platforms; the native ID is kept for same-platform restores.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProfileApp {
    pub portable_alias: Option<String>,
    pub native_id: String,
    pub name: String,
}

impl Profile {
    pub fn parse(json: &str) -> Result<Self, CoreError> {
        let profile: Self = serde_json::from_str(json)
            .map_err(|error| CoreError::InvalidInput(format!("invalid profile: {error}")))?;
        profile.validate()?;
        Ok(profile)
    }

    pub fn to_json(&self) -> Result<String, CoreError> {
        serde_json::to_string_pretty(self)
            .map_err(|error| CoreError::PlatformError(error.to_string()))
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        let bad = |detail: String| Err(CoreError::InvalidInput(detail));
        if self.version != PROFILE_VERSION {
            return bad(format!("unsupported profile version {}", self.version));
        }
        if self.entries.len() > MAX_ENTRIES {
            return bad("profile has too many entries".into());
        }
        for (index, entry) in self.entries.iter().enumerate() {
            entry.key.validate()?;
            let id = entry.application.native_id.trim();
            if id.is_empty() || id.chars().any(char::is_control) {
                return bad(format!("entry {index}: invalid application native ID"));
            }
            if self.entries[..index]
                .iter()
                .any(|other| other.key == entry.key)
            {
                return bad(format!("duplicate association {:?}", entry.key.value));
            }
        }
        Ok(())
    }
}

impl ProfileEntry {
    pub(crate) fn from_app(key: AssociationKey, app: &ApplicationRef) -> Self {
        Self {
            key,
            application: ProfileApp {
                portable_alias: app
                    .portable_alias
                    .clone()
                    .or_else(|| infer_portable_alias(&app.native_id, &app.name).map(Into::into)),
                native_id: app.native_id.clone(),
                name: app.name.clone(),
            },
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum RestoreStatus {
    /// A plan exists and a change would be requested.
    Ready,
    AlreadySet,
    /// No installed application matches the profile entry; nothing is installed.
    MissingApp,
    /// The entry matches more than one installed application.
    Conflict,
    Error,
}

/// One profile entry's plan; after `apply_restore` also its own result, so one failure never aborts the batch.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RestoreItem {
    pub key: AssociationKey,
    pub status: RestoreStatus,
    pub plan: Option<ChangePlan>,
    pub result: Option<ChangeResult>,
    pub message: Option<String>,
}

impl RestoreItem {
    /// True when the entry needs no further action (verified, already set, or a read-only dry-run plan).
    pub fn is_ok(&self) -> bool {
        match (&self.status, &self.result) {
            (RestoreStatus::AlreadySet, _) | (RestoreStatus::Ready, None) => true,
            (RestoreStatus::Ready, Some(result)) => {
                result.outcome == crate::ChangeOutcome::Verified
            }
            _ => false,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RestorePlan {
    pub profile_name: String,
    pub items: Vec<RestoreItem>,
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use super::*;
    use crate::mock::MockPlatformAdapter;
    use crate::{
        Capability, CapabilityLevel, ChangeOutcome, OpenDefaultsService, PlatformCapabilities,
    };

    fn app(id: &str, alias: Option<&str>) -> ApplicationRef {
        ApplicationRef {
            portable_alias: alias.map(Into::into),
            native_id: id.into(),
            name: id.into(),
            executable_path: None,
            version: None,
            available: true,
            supported_types: Vec::new(),
        }
    }

    fn adapter(apps: &[ApplicationRef], defaults: &[(&str, &str)]) -> MockPlatformAdapter {
        let direct = Capability {
            read: true,
            write: CapabilityLevel::DirectWrite,
            notes: None,
        };
        let mut adapter = MockPlatformAdapter::new().with_capabilities(PlatformCapabilities {
            platform: PlatformKind::Other("mock".into()),
            os_version: "fixture".into(),
            discovery: true,
            file_associations: direct.clone(),
            protocol_handlers: direct,
            notes: Vec::new(),
        });
        for app in apps {
            adapter = adapter.with_app(app.clone());
        }
        for (ext, id) in defaults {
            let handler = apps.iter().find(|a| a.native_id == *id).cloned();
            adapter = adapter.with_association(MockPlatformAdapter::association(
                AssociationKey::extension(ext),
                handler,
            ));
        }
        adapter
    }

    fn entry(ext: &str, id: &str, alias: Option<&str>) -> ProfileEntry {
        ProfileEntry::from_app(AssociationKey::extension(ext), &app(id, alias))
    }

    fn profile(entries: Vec<ProfileEntry>) -> Profile {
        Profile {
            version: PROFILE_VERSION,
            name: "t".into(),
            platform: PlatformKind::Other("mock".into()),
            os_version: "fixture".into(),
            created_at: chrono::DateTime::UNIX_EPOCH,
            entries,
        }
    }

    #[test]
    fn snapshot_round_trips_and_validates() {
        let vscode = app("code.desktop", Some("vscode"));
        let service = OpenDefaultsService::new(adapter(
            &[vscode],
            &[("md", "code.desktop"), ("txt", "none")],
        ));
        let snapshot = service.capture_profile("snap").unwrap();
        assert_eq!(snapshot.entries.len(), 1); // txt has no handler
        assert_eq!(
            snapshot.entries[0].application.portable_alias.as_deref(),
            Some("vscode")
        );
        assert_eq!(
            Profile::parse(&snapshot.to_json().unwrap()).unwrap(),
            snapshot
        );

        let mut bad = snapshot.clone();
        bad.version = 2;
        assert!(Profile::parse(&bad.to_json().unwrap()).is_err());
        let dup = profile(vec![entry("md", "a", None), entry("md", "b", None)]);
        assert!(dup.validate().is_err());
        assert!(Profile::parse(r#"{"version":1,"extra":1}"#).is_err());
    }

    #[test]
    fn capture_redacts_home_paths() {
        let mut exe = app("/home/me/bin/ed", None);
        exe.name = "Ed in /home/me/bin".into();
        let service = OpenDefaultsService::new(adapter(&[exe], &[("md", "/home/me/bin/ed")]));
        let json = service
            .capture_profile_with_home("s", Some("/home/me"))
            .unwrap()
            .to_json()
            .unwrap();
        assert!(!json.contains("/home/me"), "{json}");
    }

    #[test]
    fn dry_run_plans_without_applying_and_reports_missing_and_conflict() {
        let applied = Arc::new(AtomicUsize::new(0));
        let counter = applied.clone();
        let apps = [
            app("code.desktop", Some("vscode")),
            app("a.desktop", Some("dup")),
            app("b.desktop", Some("dup")),
            app("old.desktop", None),
        ];
        let adapter = adapter(&apps, &[("md", "old.desktop"), ("rs", "code.desktop")])
            .with_apply_handler(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                unreachable!()
            });
        let service = OpenDefaultsService::new(adapter);
        let plan = service
            .plan_restore(&profile(vec![
                entry("md", "other.desktop", Some("vscode")), // alias fallback
                entry("rs", "code.desktop", None),            // already set
                entry("c", "gone.desktop", Some("ghost")),    // missing
                entry("h", "x.desktop", Some("dup")),         // ambiguous
            ]))
            .unwrap();
        let statuses: Vec<_> = plan.items.iter().map(|i| i.status.clone()).collect();
        assert_eq!(
            statuses,
            [
                RestoreStatus::Ready,
                RestoreStatus::AlreadySet,
                RestoreStatus::MissingApp,
                RestoreStatus::Conflict
            ]
        );
        assert_eq!(applied.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn apply_reports_partial_failure_per_key() {
        let apps = [
            app("a.desktop", None),
            app("b.desktop", None),
            app("c.desktop", None),
        ];
        let adapter = adapter(&apps, &[("bad", "-"), ("guided", "-"), ("good", "-")])
            .with_apply_handler(|plan| match plan.key.value.as_str() {
                "bad" => Err(CoreError::PlatformError("boom".into())),
                "guided" => Ok(crate::ChangeResult {
                    outcome: ChangeOutcome::PendingUser,
                    observed_after: None,
                    error: None,
                }),
                _ => Ok(crate::ChangeResult {
                    outcome: ChangeOutcome::Verified,
                    observed_after: None,
                    error: None,
                }),
            });
        let service = OpenDefaultsService::new(adapter);
        let plan = service
            .plan_restore(&profile(vec![
                entry("bad", "a.desktop", None),
                entry("guided", "b.desktop", None),
                entry("good", "c.desktop", None),
                entry("gone", "zzz.desktop", None),
            ]))
            .unwrap();
        let report = service.apply_restore(&plan);
        let ok: Vec<_> = report.items.iter().map(RestoreItem::is_ok).collect();
        assert_eq!(ok, [false, false, true, false]);
        assert_eq!(report.items[0].status, RestoreStatus::Error);
        assert_eq!(
            report.items[0].message.as_deref(),
            Some("platform error: boom")
        );
        assert_eq!(
            report.items[1].result.as_ref().unwrap().outcome,
            ChangeOutcome::PendingUser
        );
        assert_eq!(report.items[3].status, RestoreStatus::MissingApp);
    }
}
