use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use opendefaults_core::{
    ApplicationRef, AssociationKey, ChangeOutcome, ChangePlan, ChangeResult, CoreError,
    DoctorReport, HistoryLog, HistorySource, ObservedAssociation, OpenDefaultsService,
    PlatformAdapter, PlatformCapabilities, PlatformKind, RestorePlan,
};
mod backups;
mod guard;
mod history;
mod setup;

use serde::Serialize;
use tauri::{AppHandle, State, Window};

#[cfg(target_os = "linux")]
use opendefaults_platform_linux::LinuxAdapter as NativeAdapter;
#[cfg(target_os = "macos")]
use opendefaults_platform_macos::MacOsAdapter as NativeAdapter;
#[cfg(target_os = "windows")]
use opendefaults_platform_windows::WindowsAdapter as NativeAdapter;

const PLAN_TTL: Duration = Duration::from_secs(15 * 60);
const PLAN_CAPACITY: usize = 256;

#[derive(Debug, Serialize)]
struct CommandError {
    code: String,
    message: String,
}

impl CommandError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<CoreError> for CommandError {
    fn from(error: CoreError) -> Self {
        let code = match &error {
            CoreError::InvalidInput(_) => "invalid_input",
            CoreError::NotFound(_) => "not_found",
            CoreError::Unsupported(_) => "unsupported",
            CoreError::PlatformError(_) => "platform_error",
            CoreError::Ambiguous(_) => "ambiguous",
        };
        Self::new(code, error.to_string())
    }
}

#[derive(Debug, Serialize)]
struct PreparedPlan {
    plan_id: String,
    plan: ChangePlan,
}

struct PreparedEntry {
    plan: ChangePlan,
    created_at: Instant,
}

struct AppState<A: PlatformAdapter> {
    platform: PlatformKind,
    service: Arc<OpenDefaultsService<A>>,
    pending_plans: Arc<Mutex<HashMap<String, PreparedEntry>>>,
    pending_restores: Arc<Mutex<HashMap<String, (RestorePlan, Instant)>>>,
}

impl<A: PlatformAdapter + 'static> AppState<A> {
    fn new(adapter: A) -> Self {
        Self {
            platform: adapter.platform(),
            service: Arc::new(OpenDefaultsService::new(adapter)),
            pending_plans: Arc::new(Mutex::new(HashMap::new())),
            pending_restores: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub(crate) async fn dispatch<T: Send + 'static>(
        &self,
        window_label: &str,
        operation: impl FnOnce(Self) -> Result<T, CommandError> + Send + 'static,
    ) -> Result<T, CommandError> {
        if window_label != "main" {
            return Err(CommandError::new(
                "forbidden",
                "This command is only available to the main window",
            ));
        }
        let state = Self {
            platform: self.platform.clone(),
            service: Arc::clone(&self.service),
            pending_plans: Arc::clone(&self.pending_plans),
            pending_restores: Arc::clone(&self.pending_restores),
        };
        tauri::async_runtime::spawn_blocking(move || operation(state))
            .await
            .map_err(|_| {
                CommandError::new("platform_error", "The platform task did not complete")
            })?
    }

    fn prepare_plan(
        &self,
        key: &AssociationKey,
        app_query: &str,
    ) -> Result<PreparedPlan, CommandError> {
        self.store_plan(self.service.plan_change(key, app_query)?)
    }

    fn store_plan(&self, plan: ChangePlan) -> Result<PreparedPlan, CommandError> {
        let mut plans = self.pending_plans.lock().map_err(plan_store_error)?;
        let now = Instant::now();
        plans.retain(|_, entry| now.duration_since(entry.created_at) < PLAN_TTL);
        if plans.len() >= PLAN_CAPACITY {
            return Err(CommandError::new(
                "platform_error",
                "The change plan store is full; try again after a plan expires",
            ));
        }
        let plan_id = uuid::Uuid::new_v4().to_string();
        plans.insert(
            plan_id.clone(),
            PreparedEntry {
                plan: plan.clone(),
                created_at: now,
            },
        );
        Ok(PreparedPlan { plan_id, plan })
    }

    fn apply_plan(
        &self,
        plan_id: &str,
        history: Option<&HistoryLog>,
    ) -> Result<ChangeResult, CommandError> {
        let entry = self
            .pending_plans
            .lock()
            .map_err(plan_store_error)?
            .remove(plan_id)
            .filter(|entry| entry.created_at.elapsed() < PLAN_TTL)
            .ok_or_else(|| {
                CommandError::new(
                    "plan_expired",
                    "The change plan is unavailable; prepare a new plan",
                )
            })?;
        let result = self.service.apply_change(&entry.plan)?;
        if let Some(history) = history {
            history.record(HistorySource::Desktop, &entry.plan, &result);
        }
        Ok(result)
    }

    fn verify(
        &self,
        key: &AssociationKey,
        expected: &ApplicationRef,
        expected_native_type: Option<&str>,
    ) -> Result<ChangeResult, CoreError> {
        if expected.native_id.trim().is_empty() || expected.native_id.chars().any(char::is_control)
        {
            return Err(CoreError::InvalidInput(
                "invalid expected handler native ID".into(),
            ));
        }
        let mut result = self.service.verify(key, expected)?;
        if let Some(expected_type) = expected_native_type
            .filter(|_| matches!(self.platform, PlatformKind::MacOs | PlatformKind::Linux))
        {
            match result
                .observed_after
                .as_ref()
                .and_then(|row| row.native_type.as_deref())
            {
                Some(actual_type) if actual_type == expected_type => {}
                Some(actual_type) => {
                    result.outcome = ChangeOutcome::Conflict;
                    result.error = Some(format!(
                        "The preview targeted {expected_type}. The association now maps to {actual_type}. Prepare a new change to review the current scope."
                    ));
                }
                None => {
                    result.outcome = ChangeOutcome::Unknown;
                    result.error = Some(
                        "The current native type could not be determined. Refresh and verify again.".into(),
                    );
                }
            }
        }
        Ok(result)
    }
}

fn plan_store_error<T>(_: std::sync::PoisonError<T>) -> CommandError {
    CommandError::new("platform_error", "The change plan store is unavailable")
}

#[tauri::command]
async fn get_capabilities(
    window: Window,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<PlatformCapabilities, CommandError> {
    state
        .dispatch(window.label(), |state| Ok(state.service.capabilities()?))
        .await
}

#[tauri::command]
async fn list_apps(
    window: Window,
    filter: Option<String>,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<Vec<ApplicationRef>, CommandError> {
    state
        .dispatch(window.label(), move |state| {
            Ok(state.service.list_apps(filter.as_deref())?)
        })
        .await
}

#[tauri::command]
async fn list_associations(
    window: Window,
    category: Option<String>,
    search: Option<String>,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<Vec<ObservedAssociation>, CommandError> {
    state
        .dispatch(window.label(), move |state| {
            Ok(state
                .service
                .list_associations(category.as_deref(), search.as_deref())?)
        })
        .await
}

#[tauri::command]
async fn get_default(
    window: Window,
    key: AssociationKey,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<ObservedAssociation, CommandError> {
    state
        .dispatch(window.label(), move |state| {
            Ok(state.service.get_default(&key)?)
        })
        .await
}

#[tauri::command]
async fn compatible_apps(
    window: Window,
    key: AssociationKey,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<Vec<ApplicationRef>, CommandError> {
    state
        .dispatch(window.label(), move |state| {
            Ok(state.service.compatible_apps(&key)?)
        })
        .await
}

#[tauri::command]
async fn plan_change(
    window: Window,
    key: AssociationKey,
    app_query: String,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<PreparedPlan, CommandError> {
    state
        .dispatch(window.label(), move |state| {
            state.prepare_plan(&key, &app_query)
        })
        .await
}

#[tauri::command]
async fn apply_change(
    window: Window,
    app: AppHandle,
    plan_id: String,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<ChangeResult, CommandError> {
    let history = history::log(&app)?;
    state
        .dispatch(window.label(), move |state| {
            state.apply_plan(&plan_id, Some(&history))
        })
        .await
}

#[tauri::command]
async fn verify_change(
    window: Window,
    key: AssociationKey,
    expected: ApplicationRef,
    expected_native_type: Option<String>,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<ChangeResult, CommandError> {
    state
        .dispatch(window.label(), move |state| {
            Ok(state.verify(&key, &expected, expected_native_type.as_deref())?)
        })
        .await
}

#[tauri::command]
async fn open_system_settings(
    window: Window,
    key: Option<AssociationKey>,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<ChangeResult, CommandError> {
    state
        .dispatch(window.label(), move |state| {
            Ok(state.service.open_system_settings(key.as_ref())?)
        })
        .await
}

#[tauri::command]
async fn get_doctor(
    window: Window,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<DoctorReport, CommandError> {
    state
        .dispatch(window.label(), |state| Ok(state.service.doctor()?))
        .await
}

pub fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::new(NativeAdapter::new()))
        .manage(setup::SetupState::default())
        .manage(guard::GuardState::default())
        .setup(|app| Ok(guard::setup(app.handle())?))
        .on_window_event(guard::on_window_event)
        .invoke_handler(tauri::generate_handler![
            get_capabilities,
            list_apps,
            list_associations,
            get_default,
            compatible_apps,
            plan_change,
            apply_change,
            verify_change,
            open_system_settings,
            get_doctor,
            backups::list_backups,
            backups::create_backup,
            backups::delete_backup,
            backups::plan_restore_backup,
            backups::plan_restore_file,
            backups::apply_restore,
            backups::export_profile,
            history::list_history,
            history::plan_undo,
            guard::get_guard,
            guard::set_guard,
            guard::check_guard_now,
            guard::plan_restore_drift,
            setup::run_setup,
            setup::cancel_setup
        ])
        .run(tauri::generate_context!())
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendefaults_core::{mock::MockPlatformAdapter, CapabilityLevel};
    use tauri::async_runtime::block_on;

    fn app(id: &str) -> ApplicationRef {
        ApplicationRef {
            portable_alias: Some("editor".into()),
            native_id: id.into(),
            name: "Editor".into(),
            executable_path: None,
            version: None,
            available: true,
            supported_types: vec!["md".into()],
        }
    }

    #[test]
    fn maps_core_errors_to_stable_command_codes() {
        for (error, code) in [
            (CoreError::InvalidInput("bad".into()), "invalid_input"),
            (CoreError::NotFound("missing".into()), "not_found"),
            (CoreError::Unsupported("no".into()), "unsupported"),
            (CoreError::PlatformError("io".into()), "platform_error"),
            (CoreError::Ambiguous("many".into()), "ambiguous"),
        ] {
            let message = error.to_string();
            let payload = serde_json::to_value(CommandError::from(error)).unwrap();
            assert_eq!(
                payload,
                serde_json::json!({ "code": code, "message": message })
            );
        }
    }

    #[test]
    fn plans_are_single_use_and_apply_exact_plan() {
        let key = AssociationKey::extension("md");
        let editor = app("editor.desktop");
        let adapter = MockPlatformAdapter::new();
        let mut capabilities = adapter.capabilities().unwrap();
        capabilities.file_associations.write = CapabilityLevel::DirectWrite;
        let adapter = adapter
            .with_capabilities(capabilities)
            .with_app(editor.clone())
            .with_association(MockPlatformAdapter::association(key.clone(), None));
        let original_plan = adapter.plan_change(&key, &editor).unwrap();
        let expected_plan = original_plan.clone();
        let state = AppState::new(adapter.with_apply_handler(move |plan| {
            assert_eq!(plan, &expected_plan);
            Ok(ChangeResult {
                outcome: ChangeOutcome::Verified,
                observed_after: None,
                error: None,
            })
        }));

        let mut preview =
            block_on(state.dispatch("main", move |state| state.prepare_plan(&key, "editor")))
                .unwrap();
        assert_eq!(preview.plan, original_plan);
        preview.plan.desired_handler.native_id = "other.desktop".into();
        let plan_id = preview.plan_id.clone();
        let result =
            block_on(state.dispatch("main", move |state| state.apply_plan(&plan_id, None)));
        assert_eq!(result.unwrap().outcome, ChangeOutcome::Verified);
        for plan_id in [preview.plan_id, "unknown".into()] {
            let result =
                block_on(state.dispatch("main", move |state| state.apply_plan(&plan_id, None)));
            assert_eq!(result.unwrap_err().code, "plan_expired");
        }
    }

    #[test]
    fn rejects_expired_plans_and_purges_them_when_preparing() {
        let key = AssociationKey::extension("md");
        let adapter = MockPlatformAdapter::new().with_app(app("editor.desktop"));
        let state = AppState::new(adapter);
        let mut plan_ids = Vec::new();
        for _ in 0..PLAN_CAPACITY {
            plan_ids.push(state.prepare_plan(&key, "editor").unwrap().plan_id);
        }
        assert!(state.prepare_plan(&key, "editor").is_err());

        let apply = &plan_ids[0];
        let purge = &plan_ids[1];
        {
            let mut plans = state.pending_plans.lock().unwrap();
            for plan_id in [apply, purge] {
                plans.get_mut(plan_id).unwrap().created_at -= PLAN_TTL;
            }
        }
        assert_eq!(
            state.apply_plan(apply, None).unwrap_err().code,
            "plan_expired"
        );
        let new_plan = state.prepare_plan(&key, "editor").unwrap();
        let plans = state.pending_plans.lock().unwrap();
        assert_eq!(plans.len(), PLAN_CAPACITY - 1);
        assert!(!plans.contains_key(purge));
        assert!(plans.contains_key(&new_plan.plan_id));
    }

    #[test]
    fn denies_other_windows_before_dispatching() {
        let state = AppState::new(MockPlatformAdapter::new());
        let result = block_on(state.dispatch::<()>("secondary", |_| panic!("dispatched")));
        assert_eq!(result.unwrap_err().code, "forbidden");
    }

    #[test]
    fn verify_checks_previewed_native_scope_on_direct_write_platforms() {
        let key = AssociationKey::extension("md");
        let editor = app("editor");
        for platform in [
            PlatformKind::MacOs,
            PlatformKind::Linux,
            PlatformKind::Windows,
        ] {
            for (actual_type, scoped_outcome) in [
                (Some("previewed"), ChangeOutcome::Verified),
                (Some("remapped"), ChangeOutcome::Conflict),
                (None, ChangeOutcome::Unknown),
            ] {
                let mut observation =
                    MockPlatformAdapter::association(key.clone(), Some(editor.clone()));
                observation.native_type = actual_type.map(str::to_owned);
                let state = AppState::new(
                    MockPlatformAdapter::new()
                        .with_platform(platform.clone(), "test")
                        .with_association(observation.clone()),
                );
                let result = state.verify(&key, &editor, Some("previewed")).unwrap();
                let outcome = if platform == PlatformKind::Windows {
                    ChangeOutcome::Verified
                } else {
                    scoped_outcome
                };
                assert_eq!(result.outcome, outcome, "{platform:?}, {actual_type:?}");
                assert_eq!(result.observed_after, Some(observation));
                assert_eq!(result.error.is_some(), outcome != ChangeOutcome::Verified);
            }
        }
    }

    #[test]
    fn verify_and_open_settings_delegate_to_service() {
        let key = AssociationKey::extension("md");
        let editor = app("editor.desktop");
        let adapter = MockPlatformAdapter::new()
            .with_platform(PlatformKind::MacOs, "test")
            .with_association(MockPlatformAdapter::association(
                key.clone(),
                Some(editor.clone()),
            ))
            .with_settings_result(ChangeResult {
                outcome: ChangeOutcome::PendingUser,
                observed_after: None,
                error: None,
            });
        let state = AppState::new(adapter);
        let verified =
            block_on(state.dispatch("main", move |state| Ok(state.verify(&key, &editor, None)?)));
        assert_eq!(verified.unwrap().outcome, ChangeOutcome::Verified);
        let settings = block_on(state.dispatch("main", |state| {
            Ok(state.service.open_system_settings(None)?)
        }));
        assert_eq!(settings.unwrap().outcome, ChangeOutcome::PendingUser);
    }
}
