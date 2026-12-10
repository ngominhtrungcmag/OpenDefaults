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
    /// The handler is absent from the key's compatible applications.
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
        let observed = self.adapter.list_associations()?;
        // The global inventory misses handlers, so it is only a fallback for per-key candidates.
        let inventory = std::cell::OnceCell::new();
        Ok(profile
            .entries
            .iter()
            .map(|entry| {
                let expected = &entry.application;
                let handler = observed
                    .iter()
                    .find(|o| o.key == entry.key)
                    .and_then(|o| o.handler.as_ref());
                let status = match handler {
                    Some(app) if same_app(app, expected) => DriftStatus::Unchanged,
                    _ => {
                        let installed = match self.adapter.compatible_apps(&entry.key) {
                            Ok(apps) => apps,
                            Err(_) => inventory
                                .get_or_init(|| self.adapter.list_apps().unwrap_or_default())
                                .clone(),
                        }
                        .iter()
                        .any(|a| a.available && same_app(a, expected));
                        match handler {
                            _ if !installed => DriftStatus::AppUnavailable,
                            None => DriftStatus::MissingDefault,
                            Some(app) => DriftStatus::Changed {
                                expected: expected.clone(),
                                actual: Box::new(app.clone()),
                            },
                        }
                    }
                };
                DriftItem {
                    key: entry.key.clone(),
                    status,
                }
            })
            .collect())
    }

    /// Read-only: current defaults the platform reports unavailable, or absent from their key's candidates.
    /// `NotInstalled` is skipped when per-key lookup fails; the global app list is too incomplete to judge.
    pub fn find_broken_handlers(&self) -> Result<Vec<BrokenHandler>, CoreError> {
        Ok(self
            .adapter
            .list_associations()?
            .into_iter()
            .filter_map(|o| {
                let handler = o.handler?;
                let reason = if !handler.available {
                    BrokenReason::Unavailable
                } else if self.adapter.compatible_apps(&o.key).is_ok_and(|apps| {
                    !apps
                        .iter()
                        .any(|a| a.native_id.eq_ignore_ascii_case(&handler.native_id))
                }) {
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

    #[test]
    fn handler_missing_from_inventory_is_still_unchanged() {
        // Per-key candidates (compatible_apps) are the source of truth, not list_apps.
        struct NoInventory(MockPlatformAdapter);
        impl PlatformAdapter for NoInventory {
            fn platform(&self) -> PlatformKind {
                self.0.platform()
            }
            fn capabilities(&self) -> Result<crate::PlatformCapabilities, CoreError> {
                self.0.capabilities()
            }
            fn list_apps(&self) -> Result<Vec<ApplicationRef>, CoreError> {
                Ok(vec![])
            }
            fn list_associations(&self) -> Result<Vec<crate::ObservedAssociation>, CoreError> {
                self.0.list_associations()
            }
            fn get_default(
                &self,
                k: &AssociationKey,
            ) -> Result<crate::ObservedAssociation, CoreError> {
                self.0.get_default(k)
            }
            fn compatible_apps(
                &self,
                k: &AssociationKey,
            ) -> Result<Vec<ApplicationRef>, CoreError> {
                self.0.compatible_apps(k)
            }
            fn plan_change(
                &self,
                k: &AssociationKey,
                a: &ApplicationRef,
            ) -> Result<crate::ChangePlan, CoreError> {
                self.0.plan_change(k, a)
            }
            fn apply_change(
                &self,
                p: &crate::ChangePlan,
            ) -> Result<crate::ChangeResult, CoreError> {
                self.0.apply_change(p)
            }
            fn verify(
                &self,
                k: &AssociationKey,
                a: &ApplicationRef,
            ) -> Result<crate::ChangeResult, CoreError> {
                self.0.verify(k, a)
            }
            fn open_system_settings(
                &self,
                k: Option<&AssociationKey>,
            ) -> Result<crate::ChangeResult, CoreError> {
                self.0.open_system_settings(k)
            }
        }
        let inner = MockPlatformAdapter::new()
            .with_app(app("code", None, true))
            .with_association(assoc("md", Some(app("code", None, true))))
            .with_association(assoc("rs", Some(app("vim", None, true))));
        let service = OpenDefaultsService::new(NoInventory(inner));
        let items = service
            .check_drift(&profile(vec![
                entry("md", "code", None),
                entry("rs", "code", None),
            ]))
            .unwrap();
        assert_eq!(items[0].status, DriftStatus::Unchanged);
        assert!(matches!(items[1].status, DriftStatus::Changed { .. }));
        // Handler absent from list_apps but present in candidates is not broken.
        assert!(service
            .find_broken_handlers()
            .unwrap()
            .iter()
            .all(|b| b.key.value != "md"));
    }
}
