use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use chrono::Utc;
use objc2::rc::{autoreleasepool, Retained};
use objc2::{available, sel};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSError, NSObjectProtocol, NSProcessInfo, NSString, NSURL};
use objc2_uniform_type_identifiers::{UTTagClassFilenameExtension, UTType};
use opendefaults_core::{
    well_known_types, ApplicationRef, AssociationKey, AssociationKind, Capability, CapabilityLevel,
    ChangeOutcome, ChangePlan, ChangeResult, Confidence, CoreError, DiagnosticCheck,
    ObservedAssociation, PlatformAdapter, PlatformCapabilities, PlatformKind,
};

use crate::pending::{marker_path, MarkerLock};
use crate::{info_plist::parse_info_plist, typed_key, MacOsAdapter};

const WRITE_UNSUPPORTED: &str = "changing defaults requires macOS 12 or later";
const APP_MISSING: &str = "could not resolve the target application's .app bundle";
const PENDING_CONFLICT: &str =
    "Another default-application change for this type is still pending OS completion";
const SHARED_TYPE_WARNING: &str = "This change affects every extension mapped to the same UTType";

fn capability(protocol: bool) -> Capability {
    let modern = available!(macos = 12.0);
    Capability {
        read: protocol || modern,
        write: if modern {
            CapabilityLevel::DirectWrite
        } else {
            CapabilityLevel::Unsupported
        },
        notes: Some(if !modern {
            WRITE_UNSUPPORTED
        } else if protocol {
            "macOS may prompt for consent to change the handler for a URL scheme"
        } else {
            "macOS may prompt for consent. Changing a shared UTType affects all extensions mapped to it"
        }.into()),
    }
}

fn change_result(
    outcome: ChangeOutcome,
    observed_after: Option<ObservedAssociation>,
    message: impl Into<String>,
) -> ChangeResult {
    ChangeResult {
        outcome,
        observed_after,
        error: Some(message.into()),
    }
}

fn handler_id(observed: &ObservedAssociation) -> Option<&str> {
    observed.handler.as_ref().map(|app| app.native_id.as_str())
}

fn handler_matches(observed: &ObservedAssociation, native_id: &str) -> bool {
    handler_id(observed).is_some_and(|id| id.eq_ignore_ascii_case(native_id))
}

fn observed_matches(before: &ObservedAssociation, current: &ObservedAssociation) -> bool {
    match (
        before.handler.as_ref().map(|app| app.native_id.as_str()),
        current.handler.as_ref().map(|app| app.native_id.as_str()),
    ) {
        (Some(before), Some(current)) => before.eq_ignore_ascii_case(current),
        (None, None) => true,
        _ => false,
    }
}

fn pending_directory(adapter: &MacOsAdapter) -> Result<PathBuf, CoreError> {
    if let Some(dir) = &adapter.pending_dir {
        return Ok(dir.clone());
    }
    let home = std::env::var_os("HOME")
        .filter(|home| Path::new(home).is_absolute())
        .ok_or_else(|| {
            CoreError::Unsupported(
                "HOME must be an absolute user directory for safe pending-change tracking".into(),
            )
        })?;
    Ok(Path::new(&home).join("Library/Caches/org.opendefaults/pending"))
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

fn canonical_marker_key(query: &WorkspaceQuery) -> Result<String, CoreError> {
    match query {
        WorkspaceQuery::ContentType(kind) => Ok(kind.identifier().to_string()),
        WorkspaceQuery::Protocol(url) => url
            .scheme()
            .map(|scheme| scheme.to_string().to_ascii_lowercase())
            .ok_or_else(|| CoreError::InvalidInput("protocol URL has no scheme".into())),
    }
}

fn bundle_url(app: &ApplicationRef) -> Result<Retained<NSURL>, CoreError> {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .URLForApplicationWithBundleIdentifier(&NSString::from_str(&app.native_id))
            .ok_or_else(|| CoreError::NotFound(APP_MISSING.into()))
    })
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
            file_associations: Capability {
                read: modern_queries,
                write: if modern_queries {
                    CapabilityLevel::DirectWrite
                } else {
                    CapabilityLevel::Unsupported
                },
                notes: (!modern_queries).then(|| WRITE_UNSUPPORTED.into()),
            },
            protocol_handlers: Capability {
                read: true,
                write: if modern_queries {
                    CapabilityLevel::DirectWrite
                } else {
                    CapabilityLevel::Unsupported
                },
                notes: (!modern_queries).then(|| WRITE_UNSUPPORTED.into()),
            },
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
        let has_shared_type = affected.len() > 1 && key.kind != AssociationKind::Protocol;
        Ok(ChangePlan {
            key: key.clone(),
            desired_handler: app.clone(),
            observed_before: Some(observed_before),
            native_affected_keys: affected.into_iter().collect(),
            capability: capability(key.kind == AssociationKind::Protocol),
            warnings: {
                let mut warnings = Vec::new();
                if has_shared_type {
                    warnings.push(SHARED_TYPE_WARNING.into());
                }
                if bundle_url(app).is_err() {
                    warnings.push(APP_MISSING.into());
                }
                warnings
            },
        })
    }

    fn apply_change(&self, plan: &ChangePlan) -> Result<ChangeResult, CoreError> {
        if !available!(macos = 12.0) {
            return Ok(change_result(
                ChangeOutcome::Unsupported,
                None,
                WRITE_UNSUPPORTED,
            ));
        }
        let query = WorkspaceQuery::resolve(&plan.key)?
            .ok_or_else(|| CoreError::Unsupported("association has no native type".into()))?;
        let canonical_key = canonical_marker_key(&query)?;
        let is_protocol = plan.key.kind == AssociationKind::Protocol;
        let dir = match pending_directory(self) {
            Ok(dir) => dir,
            Err(error) => {
                return Ok(change_result(
                    ChangeOutcome::Unsupported,
                    None,
                    error.to_string(),
                ));
            }
        };
        let path = marker_path(&dir, is_protocol, &canonical_key);
        let lock = MarkerLock::acquire(&path)?;
        let current = self.get_default(&plan.key)?;
        if plan
            .observed_before
            .as_ref()
            .is_some_and(|before| !observed_matches(before, &current))
        {
            return Ok(change_result(
                ChangeOutcome::Conflict,
                Some(current),
                "Default changed since plan was prepared; refresh and preview again",
            ));
        }
        if lock.read()?.is_some_and(|marker| {
            !handler_matches(&current, &marker.expected_native_id) && marker.is_active()
        }) {
            return Ok(change_result(
                ChangeOutcome::Conflict,
                Some(current),
                PENDING_CONFLICT,
            ));
        }
        let application_url = match bundle_url(&plan.desired_handler) {
            Ok(url) => url,
            Err(error) => {
                return Ok(change_result(
                    ChangeOutcome::Failed,
                    Some(current),
                    error.to_string(),
                ));
            }
        };
        let Some(request) = lock.reserve(&plan.key.value, &plan.desired_handler.native_id)? else {
            return Ok(change_result(
                ChangeOutcome::Conflict,
                Some(current),
                PENDING_CONFLICT,
            ));
        };
        drop(lock);

        let (sender, receiver) = mpsc::channel();
        // Keep the reservation with the completion block if the caller times out.
        let request = Mutex::new(Some(request));
        let callback = RcBlock::new(move |error: *mut NSError| {
            let request = request
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take();
            let Some(request) = request else {
                return;
            };
            let callback_error = if error.is_null() {
                None
            } else {
                Some(unsafe { (*error).localizedDescription().to_string() })
            };
            let cleanup_error = request.finish().err();
            let message = callback_error.or_else(|| cleanup_error.map(|error| error.to_string()));
            let _ = sender.send(message);
        });
        autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            match query {
                WorkspaceQuery::ContentType(kind) => workspace
                    .setDefaultApplicationAtURL_toOpenContentType_completionHandler(
                        &application_url,
                        &kind,
                        Some(&callback),
                    ),
                WorkspaceQuery::Protocol(_) => workspace
                    .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                        &application_url,
                        &NSString::from_str(&canonical_key),
                        Some(&callback),
                    ),
            }
        });

        match receiver.recv_timeout(Duration::from_secs(30)) {
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(change_result(
                ChangeOutcome::PendingUser,
                Some(current),
                "macOS is waiting for user consent to complete the change",
            )),
            Err(mpsc::RecvTimeoutError::Disconnected) => Ok(change_result(
                ChangeOutcome::Unknown,
                Some(current),
                "macOS did not report the result of the change",
            )),
            Ok(Some(error)) => Ok(change_result(ChangeOutcome::Failed, Some(current), error)),
            Ok(None) => {
                let result = self.verify(&plan.key, &plan.desired_handler)?;
                if result.outcome == ChangeOutcome::Verified {
                    Ok(result)
                } else {
                    std::thread::sleep(Duration::from_millis(150));
                    self.verify(&plan.key, &plan.desired_handler)
                }
            }
        }
    }

    fn verify(
        &self,
        key: &AssociationKey,
        expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError> {
        let observed = self.get_default(key)?;
        let matches = handler_matches(&observed, &expected.native_id);
        if let Some(native_key) = observed.native_type.as_deref().filter(|_| matches) {
            if let Ok(dir) = pending_directory(self) {
                let path = marker_path(&dir, key.kind == AssociationKind::Protocol, native_key);
                if path.is_file() {
                    if let Ok(lock) = MarkerLock::acquire(&path) {
                        if let Ok(Some(marker)) = lock.read() {
                            if marker.target_key.eq_ignore_ascii_case(&key.value)
                                && marker
                                    .expected_native_id
                                    .eq_ignore_ascii_case(&expected.native_id)
                                && self.get_default(key).is_ok_and(|current| {
                                    handler_matches(&current, &expected.native_id)
                                })
                            {
                                let _ = lock.remove_if_matches(&marker.request_id);
                            }
                        }
                    }
                }
            }
        }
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
        if !available!(macos = 12.0) {
            return Ok(change_result(
                ChangeOutcome::Unsupported,
                None,
                WRITE_UNSUPPORTED,
            ));
        }
        let url = NSURL::URLWithString(&NSString::from_str("x-apple.systempreferences:"))
            .ok_or_else(|| CoreError::InvalidInput("invalid System Settings URL".into()))?;
        let opened = autoreleasepool(|_| NSWorkspace::sharedWorkspace().openURL(&url));
        Ok(if opened {
            change_result(
                ChangeOutcome::PendingUser,
                None,
                "System Settings was opened for the default application change",
            )
        } else {
            change_result(
                ChangeOutcome::Failed,
                None,
                "could not open System Settings",
            )
        })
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
    use super::*;
    use crate::pending::TestDir;

    #[test]
    fn pending_directory_rejects_invalid_home() {
        const CHILD: &str = "OPENDEFAULTS_TEST_PENDING_DIRECTORY_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let error = pending_directory(&MacOsAdapter::new()).unwrap_err();
            assert!(matches!(
                error,
                CoreError::Unsupported(message)
                    if message == "HOME must be an absolute user directory for safe pending-change tracking"
            ));
            let dir = PathBuf::from("test-pending");
            let adapter = MacOsAdapter::with_pending_dir(dir.clone());
            assert_eq!(pending_directory(&adapter).unwrap(), dir);
            return;
        }

        let test_binary = std::env::current_exe().unwrap();
        for home in [None, Some(""), Some("relative-home")] {
            let mut command = std::process::Command::new(&test_binary);
            command
                .args([
                    "--exact",
                    "macos::tests::pending_directory_rejects_invalid_home",
                ])
                .env(CHILD, "1");
            if let Some(home) = home {
                command.env("HOME", home);
            } else {
                command.env_remove("HOME");
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "HOME={home:?}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn verifies_real_default_without_home_but_rejects_apply() {
        const CHILD: &str = "OPENDEFAULTS_TEST_VERIFY_WITHOUT_HOME_CHILD";
        if std::env::var_os(CHILD).is_some() {
            assert!(std::env::var_os("HOME").is_none());
            let adapter = MacOsAdapter::new();
            let key = AssociationKey::extension("txt");
            let expected = adapter
                .get_default(&key)
                .unwrap()
                .handler
                .expect("macOS has a plain text handler");
            let plan = adapter.plan_change(&key, &expected).unwrap();
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Unsupported
            );
            assert_eq!(
                adapter.verify(&key, &expected).unwrap().outcome,
                ChangeOutcome::Verified
            );
            return;
        }

        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "macos::tests::verifies_real_default_without_home_but_rejects_apply",
            ])
            .env(CHILD, "1")
            .env_remove("HOME")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn discovers_apps_and_inspects_real_defaults_read_only() {
        let dir = TestDir::new();
        let adapter = MacOsAdapter::with_pending_dir(dir.0.clone());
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
            CapabilityLevel::DirectWrite
        );
        assert_eq!(
            capabilities.protocol_handlers.write,
            CapabilityLevel::DirectWrite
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
        assert_eq!(plan.capability.write, CapabilityLevel::DirectWrite);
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
