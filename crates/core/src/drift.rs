use serde::{Deserialize, Serialize};

use crate::{
    ApplicationRef, AssociationKey, CoreError, OpenDefaultsService, PlatformAdapter, Profile,
    ProfileApp,
};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum DriftStatus {
    Unchanged,
    Changed {
        expected: ProfileApp,
        actual: Box<ApplicationRef>,
    },
    /// The key currently has no observed default handler.
    MissingDefault,
    /// The expected application is not installed (or not available).
    AppUnavailable,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DriftItem {
    pub key: AssociationKey,
    pub status: DriftStatus,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum BrokenReason {
    /// The platform reports the handler as unavailable.
    Unavailable,
    /// The handler's native ID matches no installed application.
    NotInstalled,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BrokenHandler {
    pub key: AssociationKey,
    pub handler: ApplicationRef,
    pub reason: BrokenReason,
}

fn same_app(app: &ApplicationRef, expected: &ProfileApp) -> bool {
    app.native_id.eq_ignore_ascii_case(&expected.native_id)
        || expected
            .portable_alias
            .as_deref()
            .is_some_and(|alias| app.portable_alias.as_deref() == Some(alias))
}

impl<A: PlatformAdapter> OpenDefaultsService<A> {
    /// Read-only: compare every profile entry with the current default for its key.
    pub fn check_drift(&self, profile: &Profile) -> Result<Vec<DriftItem>, CoreError> {
        profile.validate()?;
        let apps = self.adapter.list_apps()?;
        let observed = self.adapter.list_associations()?;
        Ok(profile
            .entries
            .iter()
            .map(|entry| {
                let expected = &entry.application;
                let status = if !apps.iter().any(|a| a.available && same_app(a, expected)) {
                    DriftStatus::AppUnavailable
                } else {
                    let handler = observed
                        .iter()
                        .find(|o| o.key == entry.key)
                        .and_then(|o| o.handler.as_ref());
                    match handler {
                        None => DriftStatus::MissingDefault,
                        Some(app) if same_app(app, expected) => DriftStatus::Unchanged,
                        Some(app) => DriftStatus::Changed {
                            expected: expected.clone(),
                            actual: Box::new(app.clone()),
                        },
                    }
                };
                DriftItem {
                    key: entry.key.clone(),
                    status,
                }
            })
            .collect())
    }

    /// Read-only: current defaults whose handler is unavailable or no longer installed.
    /// Limit: relies on `list_apps`; an adapter that cannot enumerate every handler yields false positives.
    pub fn find_broken_handlers(&self) -> Result<Vec<BrokenHandler>, CoreError> {
        let apps = self.adapter.list_apps()?;
        Ok(self
            .adapter
            .list_associations()?
            .into_iter()
            .filter_map(|o| {
                let handler = o.handler?;
                let reason = if !handler.available {
                    BrokenReason::Unavailable
                } else if !apps
                    .iter()
                    .any(|a| a.native_id.eq_ignore_ascii_case(&handler.native_id))
                {
                    BrokenReason::NotInstalled
                } else {
                    return None;
                };
                Some(BrokenHandler {
                    key: o.key,
                    handler,
                    reason,
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockPlatformAdapter;
    use crate::{PlatformKind, ProfileEntry, PROFILE_VERSION};

    fn app(id: &str, alias: Option<&str>, available: bool) -> ApplicationRef {
        ApplicationRef {
            portable_alias: alias.map(Into::into),
            native_id: id.into(),
            name: id.into(),
            executable_path: None,
            version: None,
            available,
            supported_types: vec![],
        }
    }

    fn entry(ext: &str, id: &str, alias: Option<&str>) -> ProfileEntry {
        ProfileEntry {
            key: AssociationKey::extension(ext),
            application: ProfileApp {
                portable_alias: alias.map(Into::into),
                native_id: id.into(),
                name: id.into(),
            },
        }
    }

    fn profile(entries: Vec<ProfileEntry>) -> Profile {
        Profile {
            version: PROFILE_VERSION,
            name: "p".into(),
            platform: PlatformKind::Linux,
            os_version: "t".into(),
            created_at: chrono::Utc::now(),
            entries,
        }
    }

    fn assoc(ext: &str, handler: Option<ApplicationRef>) -> crate::ObservedAssociation {
        MockPlatformAdapter::association(AssociationKey::extension(ext), handler)
    }

    #[test]
    fn drift_reports_each_status() {
        let adapter = MockPlatformAdapter::new()
            .with_app(app("code", Some("vscode"), true))
            .with_app(app("vim", None, true))
            .with_association(assoc("md", Some(app("code", Some("vscode"), true))))
            .with_association(assoc("rs", Some(app("vim", None, true))))
            .with_association(assoc("txt", None));
        let items = OpenDefaultsService::new(adapter)
            .check_drift(&profile(vec![
                entry("md", "CODE", None),
                entry("rs", "code", Some("vscode")),
                entry("txt", "code", None),
                entry("c", "gone", None),
            ]))
            .unwrap();
        let statuses: Vec<_> = items.into_iter().map(|i| i.status).collect();
        assert_eq!(statuses[0], DriftStatus::Unchanged);
        assert!(
            matches!(&statuses[1], DriftStatus::Changed { actual, .. } if actual.native_id == "vim")
        );
        assert_eq!(statuses[2], DriftStatus::MissingDefault);
        assert_eq!(statuses[3], DriftStatus::AppUnavailable);
    }

    #[test]
    fn broken_handlers_found_by_availability_and_install() {
        let adapter = MockPlatformAdapter::new()
            .with_app(app("ok", None, true))
            .with_app(app("off", None, false))
            .with_association(assoc("a", Some(app("ok", None, true))))
            .with_association(assoc("b", Some(app("off", None, false))))
            .with_association(assoc("c", Some(app("removed", None, true))))
            .with_association(assoc("d", None));
        let broken = OpenDefaultsService::new(adapter)
            .find_broken_handlers()
            .unwrap();
        let found: Vec<_> = broken
            .iter()
            .map(|b| (b.key.value.as_str(), b.reason.clone()))
            .collect();
        assert_eq!(
            found,
            [
                ("b", BrokenReason::Unavailable),
                ("c", BrokenReason::NotInstalled)
            ]
        );
    }
}
