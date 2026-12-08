use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use chrono::Utc;
use objc2::rc::{autoreleasepool, Retained};
use objc2::{available, sel};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSObjectProtocol, NSProcessInfo, NSString, NSURL};
use objc2_uniform_type_identifiers::{UTTagClassFilenameExtension, UTType};
use opendefaults_core::{
    well_known_types, ApplicationRef, AssociationKey, AssociationKind, Capability, CapabilityLevel,
    ChangeOutcome, ChangePlan, ChangeResult, Confidence, CoreError, DiagnosticCheck,
    ObservedAssociation, PlatformAdapter, PlatformCapabilities, PlatformKind,
};

use crate::{info_plist::parse_info_plist, typed_key, MacOsAdapter};

const READ_ONLY: &str = "write operations are not enabled in v0.1 (read-only foundation)";

fn read_only_capability(read: bool) -> Capability {
    Capability {
        read,
        write: CapabilityLevel::Unsupported,
        notes: Some(READ_ONLY.into()),
    }
}

fn unsupported_change() -> ChangeResult {
    ChangeResult {
        outcome: ChangeOutcome::Unsupported,
        observed_after: None,
        error: Some(READ_ONLY.into()),
    }
}

fn read_app(bundle: &Path) -> Result<ApplicationRef, CoreError> {
    let info = bundle.join("Contents/Info.plist");
    if !info.is_file() {
        return Err(CoreError::PlatformError(
            "application has no readable Info.plist file".into(),
        ));
    }
    let file = File::open(info).map_err(|error| {
        CoreError::PlatformError(format!("could not open application Info.plist: {error}"))
    })?;
    parse_info_plist(BufReader::new(file), bundle)
}

fn app_at_url(url: &NSURL) -> Result<ApplicationRef, CoreError> {
    let bundle = url.to_file_path().ok_or_else(|| {
        CoreError::PlatformError("NSWorkspace returned an invalid application bundle URL".into())
    })?;
    read_app(&bundle)
}

fn scan_bundles(dir: &Path, include_subdirs: bool, bundles: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let is_app = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
        if is_app {
            bundles.insert(path);
        } else if include_subdirs && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            scan_bundles(&path, false, bundles);
        }
    }
}

enum WorkspaceQuery {
    ContentType(Retained<UTType>),
    Protocol(Retained<NSURL>),
}

impl WorkspaceQuery {
    fn resolve(key: &AssociationKey) -> Result<Option<Self>, CoreError> {
        let key = typed_key(&key.kind, &key.value)?;
        if key.kind == AssociationKind::Protocol {
            let url = if key.value == "mailto" {
                "mailto:opendefaults@example.com".into()
            } else {
                format!("{}://example.com", key.value)
            };
            return NSURL::URLWithString(&NSString::from_str(&url))
                .map(|url| Some(Self::Protocol(url)))
                .ok_or_else(|| CoreError::InvalidInput("invalid protocol URL".into()));
        }
        if !available!(macos = 12.0) {
            return Err(CoreError::Unsupported(
                "content type queries require macOS 12 or later".into(),
            ));
        }
        let value = NSString::from_str(&key.value);
        let kind = if key.kind == AssociationKind::Extension {
            UTType::typeWithFilenameExtension(&value)
        } else {
            UTType::typeWithIdentifier(&value)
        };
        Ok(kind.map(Self::ContentType))
    }
}

impl PlatformAdapter for MacOsAdapter {
    fn platform(&self) -> PlatformKind {
        PlatformKind::MacOs
    }

    fn capabilities(&self) -> Result<PlatformCapabilities, CoreError> {
        let modern_queries = available!(macos = 12.0);
        Ok(PlatformCapabilities {
            platform: self.platform(),
            os_version: autoreleasepool(|_| {
                NSProcessInfo::processInfo()
                    .operatingSystemVersionString()
                    .to_string()
            }),
            discovery: true,
            file_associations: read_only_capability(modern_queries),
            protocol_handlers: read_only_capability(true),
            notes: if modern_queries {
                Vec::new()
            } else {
                vec![
                    "content type and compatible application queries require macOS 12 or later"
                        .into(),
                ]
            },
        })
    }

    fn list_apps(&self) -> Result<Vec<ApplicationRef>, CoreError> {
        let mut bundles = BTreeSet::new();
        for dir in [
            "/Applications",
            "/System/Applications",
            "/System/Applications/Utilities",
        ] {
            scan_bundles(Path::new(dir), true, &mut bundles);
        }
        if let Some(home) = std::env::var_os("HOME").filter(|home| Path::new(home).is_absolute()) {
            scan_bundles(&Path::new(&home).join("Applications"), true, &mut bundles);
        }
        let mut apps = BTreeMap::new();
        for app in bundles.iter().filter_map(|bundle| read_app(bundle).ok()) {
            apps.entry(app.native_id.to_ascii_lowercase())
                .or_insert(app);
        }
        Ok(apps.into_values().collect())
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
                let mut observed = self.get_default(&key)?;
                observed.category = Some(entry.category.into());
                observed.description = Some(entry.description.into());
                Ok(observed)
            })
            .collect()
    }

    fn get_default(&self, key: &AssociationKey) -> Result<ObservedAssociation, CoreError> {
        let (native_type, handler) = autoreleasepool(|_| {
            let query = WorkspaceQuery::resolve(key)?;
            let workspace = NSWorkspace::sharedWorkspace();
            let (native_type, url) = match query {
                Some(WorkspaceQuery::ContentType(kind)) => (
                    Some(kind.identifier().to_string()),
                    workspace.URLForApplicationToOpenContentType(&kind),
                ),
                Some(WorkspaceQuery::Protocol(url)) => (
                    url.scheme().map(|scheme| scheme.to_string()),
                    workspace.URLForApplicationToOpenURL(&url),
                ),
                None => (None, None),
            };
            Ok::<_, CoreError>((native_type, url.as_deref().map(app_at_url).transpose()?))
        })?;
        let confidence = if handler.is_some() {
            Confidence::High
        } else {
            Confidence::Unknown
        };
        Ok(ObservedAssociation {
            key: key.clone(),
            category: None,
            description: None,
            native_type,
            handler,
            source: "NSWorkspace".into(),
            observed_at: Utc::now(),
            confidence,
        })
    }

    fn compatible_apps(&self, key: &AssociationKey) -> Result<Vec<ApplicationRef>, CoreError> {
        if !available!(macos = 12.0) {
            return Err(CoreError::Unsupported(
                "compatible application queries require macOS 12 or later".into(),
            ));
        }
        autoreleasepool(|_| {
            let query = WorkspaceQuery::resolve(key)?;
            let workspace = NSWorkspace::sharedWorkspace();
            let urls = match query {
                Some(WorkspaceQuery::ContentType(kind)) => {
                    workspace.URLsForApplicationsToOpenContentType(&kind)
                }
                Some(WorkspaceQuery::Protocol(url)) => workspace.URLsForApplicationsToOpenURL(&url),
                None => return Ok(Vec::new()),
            };
            let mut seen = HashSet::new();
            Ok(urls
                .iter()
                .filter_map(|url| app_at_url(&url).ok())
                .filter(|app| seen.insert(app.native_id.to_ascii_lowercase()))
                .collect())
        })
    }

    fn plan_change(
        &self,
        key: &AssociationKey,
        app: &ApplicationRef,
    ) -> Result<ChangePlan, CoreError> {
        let observed_before = self.get_default(key)?;
        let mut affected = BTreeSet::from([key.value.clone()]);
        if let Some(native_type) = &observed_before.native_type {
            affected.insert(native_type.clone());
            if key.kind != AssociationKind::Protocol {
                autoreleasepool(|_| {
                    if let Some(kind) = UTType::typeWithIdentifier(&NSString::from_str(native_type))
                    {
                        // The framework exports a process-lifetime NSString for this tag class.
                        let tag = unsafe { UTTagClassFilenameExtension };
                        if let Some(extensions) = kind.tags().objectForKey(tag) {
                            affected.extend(extensions.iter().map(|ext| ext.to_string()));
                        }
                    }
                });
            }
        }
        Ok(ChangePlan {
            key: key.clone(),
            desired_handler: app.clone(),
            observed_before: Some(observed_before),
            native_affected_keys: affected.into_iter().collect(),
            capability: read_only_capability(true),
            warnings: vec![READ_ONLY.into()],
        })
    }

    fn apply_change(&self, _plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
        Ok(unsupported_change())
    }

    fn verify(
        &self,
        key: &AssociationKey,
        expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError> {
        let observed = self.get_default(key)?;
        let matches = observed
            .handler
            .as_ref()
            .is_some_and(|handler| handler.native_id.eq_ignore_ascii_case(&expected.native_id));
        Ok(ChangeResult {
            outcome: if matches {
                ChangeOutcome::Verified
            } else {
                ChangeOutcome::Failed
            },
            observed_after: Some(observed),
            error: (!matches).then(|| {
                "the observed default does not match the expected bundle identifier".into()
            }),
        })
    }

    fn open_system_settings(
        &self,
        _key: Option<&AssociationKey>,
    ) -> Result<ChangeResult, CoreError> {
        Ok(unsupported_change())
    }

    fn doctor_checks(&self) -> Vec<DiagnosticCheck> {
        let applications = fs::read_dir("/Applications");
        let workspace = autoreleasepool(|_| {
            NSWorkspace::sharedWorkspace().respondsToSelector(sel!(URLForApplicationToOpenURL:))
        });
        let count = self.list_apps().map(|apps| apps.len());
        vec![
            DiagnosticCheck {
                name: "/Applications".into(),
                ok: applications.is_ok(),
                detail: applications.map_or_else(
                    |error| error.to_string(),
                    |_| "application directory is readable".into(),
                ),
            },
            DiagnosticCheck {
                name: "NSWorkspace".into(),
                ok: workspace,
                detail: if workspace {
                    "application URL lookup is available"
                } else {
                    "application URL lookup is unavailable"
                }
                .into(),
            },
            DiagnosticCheck {
                name: "Discovered applications".into(),
                ok: count.as_ref().is_ok_and(|count| *count > 0),
                detail: count.map_or_else(
                    |error| error.to_string(),
                    |count| format!("found {count} application bundles"),
                ),
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::MacOsAdapter;
    use opendefaults_core::{
        well_known_types, AssociationKey, CapabilityLevel, ChangeOutcome, Confidence, CoreError,
        PlatformAdapter, PlatformKind,
    };

    #[test]
    fn discovers_apps_and_inspects_real_defaults_read_only() {
        let adapter = MacOsAdapter::new();
        let apps = adapter.list_apps().unwrap();
        assert!(!apps.is_empty());
        assert!(apps
            .iter()
            .any(|app| app.native_id.starts_with("com.apple.")));
        let capabilities = adapter.capabilities().unwrap();
        assert_eq!(capabilities.platform, PlatformKind::MacOs);
        assert!(!capabilities.os_version.is_empty());
        assert!(capabilities.file_associations.read && capabilities.protocol_handlers.read);
        assert_eq!(
            capabilities.file_associations.write,
            CapabilityLevel::Unsupported
        );
        assert_eq!(
            capabilities.protocol_handlers.write,
            CapabilityLevel::Unsupported
        );

        let key = AssociationKey::extension("txt");
        let before = adapter.get_default(&key).unwrap();
        assert_eq!(before.confidence, Confidence::High);
        let native_type = before.native_type.as_deref().unwrap();
        let app = before
            .handler
            .as_ref()
            .expect("macOS has a plain text handler");
        assert_eq!(
            adapter
                .get_default(&AssociationKey::content_type(native_type))
                .unwrap()
                .handler,
            before.handler
        );
        assert!(adapter
            .compatible_apps(&key)
            .unwrap()
            .iter()
            .any(|candidate| candidate.native_id == app.native_id));
        let https = AssociationKey::protocol("https");
        assert!(adapter.get_default(&https).unwrap().handler.is_some());
        assert!(!adapter.compatible_apps(&https).unwrap().is_empty());
        let associations = adapter.list_associations().unwrap();
        assert_eq!(associations.len(), well_known_types().len());
        assert!(associations
            .iter()
            .all(|association| association.source == "NSWorkspace"));

        let target = apps
            .iter()
            .find(|candidate| candidate.native_id != app.native_id)
            .unwrap_or(app);
        let plan = adapter.plan_change(&key, target).unwrap();
        assert_eq!(&plan.desired_handler, target);
        assert_eq!(plan.observed_before.unwrap().handler, before.handler);
        assert!(plan
            .native_affected_keys
            .iter()
            .any(|key| key == native_type));
        assert_eq!(plan.capability.write, CapabilityLevel::Unsupported);
        assert_eq!(adapter.get_default(&key).unwrap().handler, before.handler);
        let mut expected = app.clone();
        expected.native_id.make_ascii_uppercase();
        assert_eq!(
            adapter.verify(&key, &expected).unwrap().outcome,
            ChangeOutcome::Verified
        );
        expected.native_id = "org.example.missing".into();
        assert_eq!(
            adapter.verify(&key, &expected).unwrap().outcome,
            ChangeOutcome::Failed
        );
        assert!(adapter.doctor_checks().iter().all(|check| check.ok));
        assert!(matches!(
            adapter.get_default(&AssociationKey::protocol("https://example.com")),
            Err(CoreError::InvalidInput(_))
        ));
        let unknown = adapter
            .get_default(&AssociationKey::content_type(
                "org.opendefaults.smoke-test.undeclared-type",
            ))
            .unwrap();
        assert!(unknown.handler.is_none());
        assert_eq!(unknown.confidence, Confidence::Unknown);
    }
}
