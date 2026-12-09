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
    well_known_types, ApplicationRef, AssociationKey, AssociationKind, AssociationRole, Capability,
    CapabilityLevel, ChangeOutcome, ChangePlan, ChangeResult, Confidence, CoreError,
    DiagnosticCheck, ObservedAssociation, PlatformAdapter, PlatformCapabilities, PlatformKind,
};

use crate::pending::{marker_path, read_marker, MarkerLock};
use crate::{info_plist::parse_info_plist, typed_key, MacOsAdapter};

const WRITE_UNSUPPORTED: &str = "changing defaults requires macOS 12 or later";
const APP_MISSING: &str = "could not resolve the target application's .app bundle";
const PENDING_CONFLICT: &str =
    "Another default-application change for this type is still pending OS completion";
const REQUESTED: &str =
    "macOS has not reported completion of this change. Verify again after it finishes";
const SHARED_TYPE_WARNING: &str = "This change affects every extension mapped to the same UTType";
const DECLARED_TYPE_REQUIRED: &str =
    "This association has no declared UTType. Choose a registered extension, MIME type or UTType";

fn capability(protocol: bool, limitation: Option<&str>) -> Capability {
    let modern = available!(macos = 12.0);
    let limitation = if modern {
        limitation
    } else {
        Some(WRITE_UNSUPPORTED)
    };
    Capability {
        read: protocol || modern,
        write: if limitation.is_some() {
            CapabilityLevel::Unsupported
        } else {
            CapabilityLevel::DirectWrite
        },
        notes: Some(limitation.unwrap_or(if protocol {
            "macOS may prompt for consent to change the handler for a URL scheme"
        } else {
            "macOS may prompt for consent. Changing a shared UTType affects all extensions mapped to it"
        }).into()),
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

fn has_specific_role(key: &AssociationKey) -> bool {
    matches!(
        key.role,
        Some(AssociationRole::Viewer | AssociationRole::Editor | AssociationRole::Shell)
    )
}

fn observed_matches(before: &ObservedAssociation, current: &ObservedAssociation) -> bool {
    match (handler_id(before), handler_id(current)) {
        (Some(before), Some(current)) => before.eq_ignore_ascii_case(current),
        (None, None) => true,
        _ => false,
    }
}

fn scope_conflict(current: ObservedAssociation) -> ChangeResult {
    change_result(
        ChangeOutcome::Conflict,
        Some(current),
        "The native association or its affected scope changed. Refresh and preview again",
    )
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
    Protocol {
        scheme: String,
        url: Retained<NSURL>,
    },
}

impl WorkspaceQuery {
    fn resolve(key: &AssociationKey) -> Result<Option<Self>, CoreError> {
        let key = typed_key(&key.kind, &key.value)?;
        autoreleasepool(|_| {
            if key.kind == AssociationKind::Protocol {
                let address = if key.value == "mailto" {
                    "mailto:opendefaults@example.com".into()
                } else {
                    format!("{}://example.com", key.value)
                };
                return NSURL::URLWithString(&NSString::from_str(&address))
                    .map(|url| {
                        Some(Self::Protocol {
                            scheme: key.value,
                            url,
                        })
                    })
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
            } else if key.value.contains('/') {
                UTType::typeWithMIMEType(&value)
            } else {
                UTType::typeWithIdentifier(&value)
            };
            Ok(kind.map(Self::ContentType))
        })
    }

    fn native_key(&self) -> String {
        match self {
            Self::ContentType(kind) => kind.identifier().to_string(),
            Self::Protocol { scheme, .. } => scheme.clone(),
        }
    }

    fn for_write<'a>(
        key: &AssociationKey,
        query: Option<&'a Self>,
    ) -> Result<&'a Self, &'static str> {
        if has_specific_role(key) {
            return Err("macOS only changes the shared default. Preview this association without a specific role");
        }
        match query {
            Some(Self::Protocol { scheme, .. }) if scheme == "file" => {
                Err("The file URL scheme has no single writable default on macOS. Choose to change a file type instead")
            }
            Some(Self::ContentType(kind)) if !kind.isDeclared() => Err(DECLARED_TYPE_REQUIRED),
            Some(query) => Ok(query),
            None => Err(DECLARED_TYPE_REQUIRED),
        }
    }
}

fn affected_keys(
    key: &AssociationKey,
    query: Option<&WorkspaceQuery>,
    native_key: Option<&str>,
) -> Vec<String> {
    let mut affected = BTreeSet::from([key.value.clone()]);
    affected.extend(native_key.map(str::to_owned));
    if let Some(WorkspaceQuery::ContentType(kind)) = query {
        autoreleasepool(|_| {
            // The framework exports a process-lifetime NSString for this tag class.
            let tag = unsafe { UTTagClassFilenameExtension };
            if let Some(extensions) = kind.tags().objectForKey(tag) {
                affected.extend(extensions.iter().map(|ext| ext.to_string()));
            }
        });
    }
    affected.into_iter().collect()
}

fn bundle_url(app: &ApplicationRef) -> Result<Retained<NSURL>, CoreError> {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .URLForApplicationWithBundleIdentifier(&NSString::from_str(&app.native_id))
            .ok_or_else(|| CoreError::NotFound(APP_MISSING.into()))
    })
}

impl MacOsAdapter {
    fn observe(
        &self,
        key: &AssociationKey,
        query: Option<&WorkspaceQuery>,
    ) -> Result<ObservedAssociation, CoreError> {
        let (native_type, handler) = autoreleasepool(|_| {
            let Some(query) = query else {
                return Ok((None, None));
            };
            let native_type = Some(query.native_key());
            #[cfg(test)]
            if let Some(handler) = &self.observed_handler {
                return Ok((native_type, Some(handler())));
            }
            let workspace = NSWorkspace::sharedWorkspace();
            let url = match query {
                WorkspaceQuery::ContentType(kind) => {
                    workspace.URLForApplicationToOpenContentType(kind)
                }
                WorkspaceQuery::Protocol { url, .. } => workspace.URLForApplicationToOpenURL(url),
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

    fn verify_query(
        &self,
        key: &AssociationKey,
        query: Option<&WorkspaceQuery>,
        expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError> {
        let path = query.and_then(|query| {
            let dir = pending_directory(self).ok()?;
            let native_key = autoreleasepool(|_| query.native_key());
            Some(marker_path(
                &dir,
                key.kind == AssociationKind::Protocol,
                &native_key,
            ))
        });
        let sample_pending = || -> Result<bool, CoreError> {
            let Some(path) = &path else {
                return Ok(false);
            };
            Ok(read_marker(path)?.is_some_and(|marker| {
                marker
                    .expected_native_id
                    .eq_ignore_ascii_case(&expected.native_id)
                    && marker.is_active()
            }))
        };

        // The callback can remove the marker while the handler is being read.
        let pending_before = sample_pending();
        let observed = self.observe(key, query)?;
        if handler_matches(&observed, &expected.native_id) {
            return Ok(ChangeResult {
                outcome: ChangeOutcome::Verified,
                observed_after: Some(observed),
                error: None,
            });
        }
        if pending_before? || sample_pending()? {
            return Ok(change_result(
                ChangeOutcome::Requested,
                Some(observed),
                REQUESTED,
            ));
        }
        Ok(if observed.handler.is_none() {
            change_result(
                ChangeOutcome::Unknown,
                Some(observed),
                "NSWorkspace did not report a default handler",
            )
        } else {
            change_result(
                ChangeOutcome::Conflict,
                Some(observed),
                "The observed default does not match the expected bundle identifier",
            )
        })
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
        let query = WorkspaceQuery::resolve(key)?;
        self.observe(key, query.as_ref())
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
                Some(WorkspaceQuery::Protocol { url, .. }) => {
                    workspace.URLsForApplicationsToOpenURL(&url)
                }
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
        let query = WorkspaceQuery::resolve(key)?;
        let observed_before = self.observe(key, query.as_ref())?;
        let affected = affected_keys(key, query.as_ref(), observed_before.native_type.as_deref());
        let protocol = key.kind == AssociationKind::Protocol;
        let has_shared_type = affected.len() > 1 && !protocol;
        Ok(ChangePlan {
            key: key.clone(),
            desired_handler: app.clone(),
            observed_before: Some(observed_before),
            native_affected_keys: affected,
            capability: capability(
                protocol,
                WorkspaceQuery::for_write(key, query.as_ref()).err(),
            ),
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
        let query = WorkspaceQuery::resolve(&plan.key)?;
        let canonical_key = match WorkspaceQuery::for_write(&plan.key, query.as_ref()) {
            Ok(query) => autoreleasepool(|_| query.native_key()),
            Err(reason) => {
                let current = self.observe(&plan.key, query.as_ref())?;
                return Ok(
                    if plan
                        .observed_before
                        .as_ref()
                        .is_some_and(|before| before.native_type != current.native_type)
                    {
                        scope_conflict(current)
                    } else {
                        change_result(ChangeOutcome::Unsupported, Some(current), reason)
                    },
                );
            }
        };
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
        let query = WorkspaceQuery::resolve(&plan.key)?;
        let current = self.observe(&plan.key, query.as_ref())?;
        let Some((query, before)) = query.zip(plan.observed_before.as_ref()) else {
            return Ok(scope_conflict(current));
        };
        if current.native_type.as_deref() != Some(canonical_key.as_str())
            || current.native_type != before.native_type
            || WorkspaceQuery::for_write(&plan.key, Some(&query)).is_err()
            || affected_keys(&plan.key, Some(&query), Some(&canonical_key))
                != plan.native_affected_keys
        {
            return Ok(scope_conflict(current));
        }
        if !observed_matches(before, &current) {
            return Ok(change_result(
                ChangeOutcome::Conflict,
                Some(current),
                "Default changed since plan was prepared; refresh and preview again",
            ));
        }
        if lock.read()?.is_some_and(|marker| marker.is_active()) {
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
            match &query {
                WorkspaceQuery::ContentType(kind) => workspace
                    .setDefaultApplicationAtURL_toOpenContentType_completionHandler(
                        &application_url,
                        kind,
                        Some(&callback),
                    ),
                WorkspaceQuery::Protocol { scheme, .. } => workspace
                    .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                        &application_url,
                        &NSString::from_str(scheme),
                        Some(&callback),
                    ),
            }
        });

        match receiver.recv_timeout(Duration::from_secs(30)) {
            Err(_) => Ok(change_result(ChangeOutcome::Requested, None, REQUESTED)),
            Ok(Some(error)) => Ok(change_result(ChangeOutcome::Failed, None, error)),
            Ok(None) => {
                let verify = || self.verify_query(&plan.key, Some(&query), &plan.desired_handler);
                let result = verify()?;
                if result.outcome == ChangeOutcome::Verified {
                    Ok(result)
                } else {
                    std::thread::sleep(Duration::from_millis(150));
                    verify()
                }
            }
        }
    }

    fn verify(
        &self,
        key: &AssociationKey,
        expected: &ApplicationRef,
    ) -> Result<ChangeResult, CoreError> {
        if has_specific_role(key) {
            return Ok(change_result(
                ChangeOutcome::Unsupported,
                None,
                "macOS only verifies the shared default. Verify this association without a specific role",
            ));
        }
        let query = WorkspaceQuery::resolve(key)?;
        self.verify_query(key, query.as_ref(), expected)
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
    use opendefaults_core::AssociationRole;

    fn fixture_app(native_id: &str) -> ApplicationRef {
        ApplicationRef {
            portable_alias: None,
            native_id: native_id.into(),
            name: native_id.into(),
            executable_path: None,
            version: None,
            available: false,
            supported_types: Vec::new(),
        }
    }

    fn fixture_adapter(dir: &TestDir) -> MacOsAdapter {
        let mut adapter = MacOsAdapter::with_pending_dir(dir.0.clone());
        adapter.observed_handler = Some(Box::new(current_handler));
        adapter
    }

    fn current_handler() -> ApplicationRef {
        fixture_app("org.opendefaults.smoke-test.current")
    }

    fn missing_handler() -> ApplicationRef {
        fixture_app("org.opendefaults.smoke-test.uninstalled")
    }

    #[test]
    fn rejects_stale_native_identity_and_affected_scope() {
        let dir = TestDir::new();
        let adapter = fixture_adapter(&dir);
        let key = AssociationKey::protocol("https");
        let plan = adapter.plan_change(&key, &missing_handler()).unwrap();
        let before = plan.observed_before.as_ref().unwrap();

        let mut stale_identity = plan.clone();
        stale_identity.observed_before.as_mut().unwrap().native_type = Some("http".into());
        let mut stale_scope = plan.clone();
        stale_scope.native_affected_keys.pop().unwrap();
        let mut missing_preview = plan.clone();
        missing_preview.observed_before = None;

        for stale in [stale_identity, stale_scope, missing_preview] {
            let result = adapter.apply_change(&stale).unwrap();
            assert_eq!(result.outcome, ChangeOutcome::Conflict, "{result:?}");
            let observed = result.observed_after.unwrap();
            assert_eq!(observed.native_type, before.native_type);
            assert_eq!(observed.handler, before.handler);
        }

        let key = AssociationKey::content_type("org.opendefaults.smoke-test.undeclared-type");
        let mut lost_type = adapter.plan_change(&key, &missing_handler()).unwrap();
        lost_type.observed_before.as_mut().unwrap().native_type = Some(key.value);
        let result = adapter.apply_change(&lost_type).unwrap();
        assert_eq!(result.outcome, ChangeOutcome::Conflict);
        assert!(result.observed_after.unwrap().native_type.is_none());
    }

    #[test]
    fn active_marker_blocks_apply_even_when_its_handler_is_visible() {
        let dir = TestDir::new();
        let adapter = fixture_adapter(&dir);
        let key = AssociationKey::protocol("https");
        let plan = adapter.plan_change(&key, &missing_handler()).unwrap();
        let before = plan.observed_before.as_ref().unwrap();
        let path = marker_path(&dir.0, true, before.native_type.as_deref().unwrap());
        let lock = MarkerLock::acquire(&path).unwrap();
        let request = lock
            .reserve(&key.value, handler_id(before).unwrap())
            .unwrap()
            .unwrap();
        drop(lock);
        // Leave only the on-disk reservation, as seen by a second process.
        drop(request);

        let result = adapter.apply_change(&plan).unwrap();
        assert_eq!(result.outcome, ChangeOutcome::Conflict, "{result:?}");
        assert_eq!(result.error.as_deref(), Some(PENDING_CONFLICT));
    }

    #[test]
    fn verify_preserves_active_marker_and_reports_unresolved_requests() {
        let dir = TestDir::new();
        let adapter = fixture_adapter(&dir);
        let key = AssociationKey::extension("txt");
        let observed = adapter.get_default(&key).unwrap();
        let native_type = observed.native_type.as_deref().unwrap();
        let alias = AssociationKey::content_type(native_type);
        let app = observed.handler.as_ref().unwrap();
        let mut uppercase = app.clone();
        uppercase.native_id.make_ascii_uppercase();
        let path = marker_path(&dir.0, false, native_type);
        let lock = MarkerLock::acquire(&path).unwrap();
        let request = lock.reserve(&key.value, &app.native_id).unwrap().unwrap();
        drop(lock);

        assert_eq!(
            adapter.verify(&key, &uppercase).unwrap().outcome,
            ChangeOutcome::Verified
        );
        assert!(path.is_file());
        request.finish().unwrap();
        assert!(!path.exists());

        let missing = missing_handler();
        let lock = MarkerLock::acquire(&path).unwrap();
        let request = lock
            .reserve(&key.value, &missing.native_id)
            .unwrap()
            .unwrap();
        drop(lock);
        assert_eq!(
            adapter.verify(&alias, &missing).unwrap().outcome,
            ChangeOutcome::Requested
        );
        request.finish().unwrap();
        assert_eq!(
            adapter.verify(&alias, &missing).unwrap().outcome,
            ChangeOutcome::Conflict
        );
    }

    #[test]
    fn verify_rejects_role_specific_requests_without_readback() {
        let dir = TestDir::new();
        let adapter = fixture_adapter(&dir);
        let target = current_handler();
        for role in [
            AssociationRole::Viewer,
            AssociationRole::Editor,
            AssociationRole::Shell,
        ] {
            let key = AssociationKey {
                role: Some(role),
                ..AssociationKey::extension("txt")
            };
            let result = adapter.verify(&key, &target).unwrap();
            assert_eq!(result.outcome, ChangeOutcome::Unsupported);
            assert!(result.observed_after.is_none());
            assert!(result
                .error
                .as_deref()
                .unwrap()
                .contains("without a specific role"));
        }

        for role in [None, Some(AssociationRole::All)] {
            let key = AssociationKey {
                role,
                ..AssociationKey::extension("txt")
            };
            assert_eq!(
                adapter.verify(&key, &target).unwrap().outcome,
                ChangeOutcome::Verified
            );
        }
    }

    #[test]
    fn verify_keeps_requested_when_a_reservation_changes_during_readback() {
        let expected = missing_handler();
        for pending_before in [true, false] {
            let dir = TestDir::new();
            let mut adapter = fixture_adapter(&dir);
            let key = AssociationKey::extension("txt");
            let observed = adapter.get_default(&key).unwrap();
            let native_type = observed.native_type.as_deref().unwrap();
            let path = marker_path(&dir.0, false, native_type);
            let reserve = {
                let path = path.clone();
                let expected_id = expected.native_id.clone();
                move || {
                    MarkerLock::acquire(&path)
                        .unwrap()
                        .reserve("txt", &expected_id)
                        .unwrap()
                        .unwrap()
                }
            };
            let request = Mutex::new(pending_before.then(&reserve));
            adapter.observed_handler = Some(Box::new(move || {
                let mut request = request.lock().unwrap();
                if let Some(active) = request.take() {
                    active.finish().unwrap();
                } else {
                    *request = Some(reserve());
                }
                current_handler()
            }));

            let alias = AssociationKey::content_type(native_type);
            let result = adapter.verify(&alias, &expected).unwrap();
            assert_eq!(
                result.outcome,
                ChangeOutcome::Requested,
                "reservation active before read-back: {pending_before}"
            );
            assert_eq!(result.observed_after.unwrap().handler, observed.handler);
            assert_eq!(path.exists(), !pending_before);
        }
    }

    #[test]
    fn unsupported_write_inputs_have_actionable_outcomes() {
        let dir = TestDir::new();
        let adapter = MacOsAdapter::with_pending_dir(dir.0.clone());
        let target = missing_handler();
        let viewer = AssociationKey {
            role: Some(AssociationRole::Viewer),
            ..AssociationKey::extension("txt")
        };
        for (key, guidance) in [
            (viewer, "without a specific role"),
            (
                AssociationKey::protocol("file"),
                "change a file type instead",
            ),
            (
                AssociationKey::extension("opendefaults-unknown-smoke-test"),
                "declared UTType",
            ),
            (
                AssociationKey::content_type("org.opendefaults.smoke-test.undeclared-type"),
                "declared UTType",
            ),
        ] {
            let plan = adapter.plan_change(&key, &target).unwrap();
            assert_eq!(
                plan.capability.write,
                CapabilityLevel::Unsupported,
                "{key:?}"
            );
            assert!(plan.capability.notes.as_deref().unwrap().contains(guidance));
            let result = adapter.apply_change(&plan).unwrap();
            assert_eq!(result.outcome, ChangeOutcome::Unsupported, "{key:?}");
            assert!(result.error.as_deref().unwrap().contains(guidance));
        }
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    }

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
    fn verifies_without_home_but_rejects_apply() {
        const CHILD: &str = "OPENDEFAULTS_TEST_VERIFY_WITHOUT_HOME_CHILD";
        if std::env::var_os(CHILD).is_some() {
            assert!(std::env::var_os("HOME").is_none());
            let adapter = MacOsAdapter::new();
            let key = AssociationKey::protocol("https");
            let observed = adapter.get_default(&key).unwrap();
            assert_eq!(observed.native_type.as_deref(), Some("https"));
            let (expected, outcome) = match observed.handler {
                Some(app) => (app, ChangeOutcome::Verified),
                None => (missing_handler(), ChangeOutcome::Unknown),
            };
            let plan = adapter.plan_change(&key, &expected).unwrap();
            assert_eq!(
                adapter.apply_change(&plan).unwrap().outcome,
                ChangeOutcome::Unsupported
            );
            assert_eq!(adapter.verify(&key, &expected).unwrap().outcome, outcome);
            return;
        }

        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "macos::tests::verifies_without_home_but_rejects_apply",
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
        let native_type = before.native_type.as_deref().unwrap();
        let native_key = AssociationKey::content_type(native_type);
        assert_eq!(
            adapter.get_default(&native_key).unwrap().handler,
            before.handler
        );
        let mime = adapter
            .get_default(&AssociationKey::content_type("text/plain"))
            .unwrap();
        if native_type == "public.plain-text" {
            assert_eq!(mime.native_type, before.native_type);
        } else {
            assert!(mime.native_type.is_some());
        }
        let candidates = adapter.compatible_apps(&key).unwrap();
        if let Some(app) = &before.handler {
            assert_eq!(before.confidence, Confidence::High);
            assert!(candidates
                .iter()
                .any(|candidate| candidate.native_id == app.native_id));
            let mut expected = app.clone();
            expected.native_id.make_ascii_uppercase();
            assert_eq!(
                adapter.verify(&key, &expected).unwrap().outcome,
                ChangeOutcome::Verified
            );
        } else {
            assert_eq!(before.confidence, Confidence::Unknown);
        }

        let https = AssociationKey::protocol("https");
        let https_default = adapter.get_default(&https).unwrap();
        assert_eq!(https_default.native_type.as_deref(), Some("https"));
        let https_candidates = adapter.compatible_apps(&https).unwrap();
        if let Some(handler) = https_default.handler {
            assert!(https_candidates
                .iter()
                .any(|candidate| candidate.native_id == handler.native_id));
        }
        let associations = adapter.list_associations().unwrap();
        assert_eq!(associations.len(), well_known_types().len());
        assert!(associations
            .iter()
            .all(|association| association.source == "NSWorkspace"));

        let plan = adapter.plan_change(&key, &apps[0]).unwrap();
        assert_eq!(plan.desired_handler, apps[0]);
        assert_eq!(plan.observed_before.unwrap().handler, before.handler);
        assert!(plan
            .native_affected_keys
            .iter()
            .any(|key| key == native_type));
        assert_eq!(adapter.get_default(&key).unwrap().handler, before.handler);
        let expected = missing_handler();
        let outcome = if before.handler.is_some() {
            ChangeOutcome::Conflict
        } else {
            ChangeOutcome::Unknown
        };
        assert_eq!(adapter.verify(&key, &expected).unwrap().outcome, outcome);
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
        assert_eq!(
            adapter.verify(&unknown.key, &expected).unwrap().outcome,
            ChangeOutcome::Unknown
        );
    }
}
