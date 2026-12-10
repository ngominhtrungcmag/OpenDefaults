//! Default Guard (opt-in): compares current defaults with a baseline snapshot on an interval and on demand.
//! It only reports drift; restoring always goes through the restore preview/confirm flow.
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use opendefaults_core::{DriftItem, DriftStatus, OpenDefaultsService, PlatformAdapter};
use serde::{Deserialize, Serialize};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{TrayIcon, TrayIconBuilder},
    AppHandle, Emitter, Manager, State, Window, WindowEvent,
};

use super::{
    backups::{backup_dir, read_profile, snapshot_path, PreparedRestore},
    AppState, CommandError, NativeAdapter,
};

pub const MIN_INTERVAL_MINUTES: u32 = 1;
pub const MAX_INTERVAL_MINUTES: u32 = 24 * 60;
const TICK: Duration = Duration::from_secs(15);
const STATUS_EVENT: &str = "guard-status";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardSettings {
    pub enabled: bool,
    pub baseline_id: Option<String>,
    pub interval_minutes: u32,
}

impl Default for GuardSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            baseline_id: None,
            interval_minutes: 10,
        }
    }
}

impl GuardSettings {
    fn validate(&self) -> Result<(), CommandError> {
        if !(MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(&self.interval_minutes) {
            return Err(CommandError::new(
                "invalid_input",
                format!("interval must be {MIN_INTERVAL_MINUTES}-{MAX_INTERVAL_MINUTES} minutes"),
            ));
        }
        if let Some(id) = &self.baseline_id {
            snapshot_path(Path::new(""), id)?;
        }
        if self.enabled && self.baseline_id.is_none() {
            return Err(CommandError::new(
                "invalid_input",
                "choose a baseline snapshot before enabling Default Guard",
            ));
        }
        Ok(())
    }

    /// Missing, unreadable or invalid files fall back to the safe default: Guard off.
    fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .filter(|settings| settings.validate().is_ok())
            .unwrap_or_default()
    }

    fn save(&self, path: &Path) -> Result<(), CommandError> {
        let io = |e: std::io::Error| CommandError::new("platform_error", e.to_string());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| CommandError::new("platform_error", e.to_string()))?;
        fs::write(path, json).map_err(io)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GuardStatus {
    pub checked_at: Option<String>,
    pub drifted: Vec<DriftItem>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GuardView {
    settings: GuardSettings,
    status: GuardStatus,
}

#[derive(Default)]
pub struct GuardState {
    settings: Mutex<GuardSettings>,
    status: Mutex<GuardStatus>,
    last_run: Mutex<Option<Instant>>,
    status_item: Mutex<Option<MenuItem<tauri::Wry>>>,
    toggle_item: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Pure scheduling rule, clock injected: due when never run or a full interval has elapsed.
fn is_due(last_run: Option<Instant>, now: Instant, interval_minutes: u32) -> bool {
    last_run.is_none_or(|last| {
        now.saturating_duration_since(last) >= Duration::from_secs(u64::from(interval_minutes) * 60)
    })
}

/// Drift that needs the user's attention: everything except keys still matching the baseline.
fn check_baseline<A: PlatformAdapter>(
    service: &OpenDefaultsService<A>,
    dir: &Path,
    baseline_id: &str,
) -> Result<Vec<DriftItem>, CommandError> {
    let profile = read_profile(&snapshot_path(dir, baseline_id)?)?;
    Ok(service
        .check_drift(&profile)?
        .into_iter()
        .filter(|item| item.status != DriftStatus::Unchanged)
        .collect())
}

fn summary(status: &GuardStatus) -> String {
    match (&status.error, status.drifted.len()) {
        (Some(error), _) => format!("Default Guard: check failed ({error})"),
        (None, 0) => "Default Guard: no drift".into(),
        (None, n) => format!(
            "Default Guard: {n} default{} drifted",
            if n == 1 { "" } else { "s" }
        ),
    }
}

fn guard_path(app: &AppHandle) -> Result<PathBuf, CommandError> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("guard.json"))
        .map_err(|error| CommandError::new("platform_error", error.to_string()))
}

fn publish(app: &AppHandle) {
    let guard = app.state::<GuardState>();
    let status = lock(&guard.status).clone();
    let text = summary(&status);
    if let Some(tray) = app.tray_by_id("guard") {
        let _ = tray.set_tooltip(Some(&text));
    }
    if let Some(item) = lock(&guard.status_item).as_ref() {
        let _ = item.set_text(&text);
    }
    if let Some(item) = lock(&guard.toggle_item).as_ref() {
        let _ = item.set_checked(lock(&guard.settings).enabled);
    }
    let _ = app.emit(
        STATUS_EVENT,
        GuardView {
            settings: lock(&guard.settings).clone(),
            status,
        },
    );
}

/// Runs one check against the baseline and records the outcome; blocking.
fn run_check(app: &AppHandle) -> GuardView {
    let guard = app.state::<GuardState>();
    let settings = lock(&guard.settings).clone();
    let state = app.state::<AppState<NativeAdapter>>();
    let result = match (&settings.baseline_id, backup_dir(app)) {
        (None, _) => Err(CommandError::new(
            "invalid_input",
            "no baseline snapshot chosen",
        )),
        (Some(id), Ok(dir)) => check_baseline(&state.service, &dir, id),
        (Some(_), Err(error)) => Err(error),
    };
    let mut status = GuardStatus {
        checked_at: Some(chrono::Utc::now().to_rfc3339()),
        ..GuardStatus::default()
    };
    match result {
        Ok(drifted) => status.drifted = drifted,
        Err(error) => status.error = Some(error.message),
    }
    *lock(&guard.status) = status.clone();
    *lock(&guard.last_run) = Some(Instant::now());
    publish(app);
    GuardView { settings, status }
}

fn spawn_scheduler(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(TICK);
        let guard = app.state::<GuardState>();
        let (enabled, interval) = {
            let settings = lock(&guard.settings);
            (settings.enabled, settings.interval_minutes)
        };
        if enabled && is_due(*lock(&guard.last_run), Instant::now(), interval) {
            run_check(&app);
        }
    });
}

fn apply_settings(app: &AppHandle, settings: GuardSettings) -> Result<GuardView, CommandError> {
    settings.validate()?;
    settings.save(&guard_path(app)?)?;
    let guard = app.state::<GuardState>();
    *lock(&guard.settings) = settings.clone();
    // A changed baseline or an enable makes the previous result stale; re-check promptly.
    *lock(&guard.last_run) = None;
    *lock(&guard.status) = GuardStatus::default();
    publish(app);
    Ok(GuardView {
        settings,
        status: GuardStatus::default(),
    })
}

fn toggle_enabled(app: &AppHandle) {
    let mut settings = lock(&app.state::<GuardState>().settings).clone();
    settings.enabled = !settings.enabled;
    if apply_settings(app, settings).is_err() {
        // No baseline yet: stay off and send the user to Settings to choose one.
        publish(app);
        show_main(app);
    }
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Loads settings, builds the tray and starts the scheduler.
pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let guard = app.state::<GuardState>();
    if let Ok(path) = guard_path(app) {
        *lock(&guard.settings) = GuardSettings::load(&path);
    }
    let enabled = lock(&guard.settings).enabled;
    let status = MenuItem::with_id(
        app,
        "status",
        "Default Guard: not checked",
        false,
        None::<&str>,
    )?;
    let toggle = CheckMenuItem::with_id(app, "toggle", "Guard on", true, enabled, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &status,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "open", "Open OpenDefaults", true, None::<&str>)?,
            &MenuItem::with_id(app, "check", "Check now", true, None::<&str>)?,
            &toggle,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
        ],
    )?;
    *lock(&guard.status_item) = Some(status);
    *lock(&guard.toggle_item) = Some(toggle);
    let mut tray = TrayIconBuilder::with_id("guard")
        .tooltip("OpenDefaults")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "check" => {
                let app = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if lock(&app.state::<GuardState>().settings)
                        .baseline_id
                        .is_some()
                    {
                        run_check(&app);
                    } else {
                        show_main(&app);
                    }
                });
            }
            "toggle" => toggle_enabled(app),
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    let _tray: TrayIcon = tray.build(app)?;
    spawn_scheduler(app.clone());
    Ok(())
}

/// Closing the window keeps the app in the tray only while Guard is enabled.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        let guard = window.app_handle().state::<GuardState>();
        if window.label() == "main" && lock(&guard.settings).enabled {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}

fn require_main(window: &Window) -> Result<(), CommandError> {
    (window.label() == "main").then_some(()).ok_or_else(|| {
        CommandError::new(
            "forbidden",
            "This command is only available to the main window",
        )
    })
}

#[tauri::command]
pub fn get_guard(
    window: Window,
    app: AppHandle,
    guard: State<'_, GuardState>,
) -> Result<GuardView, CommandError> {
    require_main(&window)?;
    let _ = app;
    Ok(GuardView {
        settings: lock(&guard.settings).clone(),
        status: lock(&guard.status).clone(),
    })
}

#[tauri::command]
pub fn set_guard(
    window: Window,
    app: AppHandle,
    settings: GuardSettings,
) -> Result<GuardView, CommandError> {
    require_main(&window)?;
    apply_settings(&app, settings)
}

#[tauri::command]
pub async fn check_guard_now(window: Window, app: AppHandle) -> Result<GuardView, CommandError> {
    require_main(&window)?;
    if lock(&app.state::<GuardState>().settings)
        .baseline_id
        .is_none()
    {
        return Err(CommandError::new(
            "invalid_input",
            "choose a baseline snapshot first",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || run_check(&app))
        .await
        .map_err(|_| CommandError::new("platform_error", "The check did not complete"))
}

/// Restore preview scoped to the keys that drifted from the baseline; nothing is applied here.
#[tauri::command]
pub async fn plan_restore_drift(
    window: Window,
    app: AppHandle,
    state: State<'_, AppState<NativeAdapter>>,
    guard: State<'_, GuardState>,
) -> Result<PreparedRestore, CommandError> {
    let baseline = lock(&guard.settings).baseline_id.clone();
    let keys: Vec<_> = lock(&guard.status)
        .drifted
        .iter()
        .map(|item| item.key.clone())
        .collect();
    let dir = backup_dir(&app)?;
    state
        .dispatch(window.label(), move |state| {
            let id = baseline
                .ok_or_else(|| CommandError::new("invalid_input", "no baseline snapshot chosen"))?;
            let mut profile = read_profile(&snapshot_path(&dir, &id)?)?;
            profile.entries.retain(|entry| keys.contains(&entry.key));
            state.prepare_restore(state.service.plan_restore(&profile)?)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendefaults_core::{mock::MockPlatformAdapter, ApplicationRef, AssociationKey};

    const ID: &str = "11111111-1111-4111-8111-111111111111";

    fn app(id: &str) -> ApplicationRef {
        ApplicationRef {
            portable_alias: None,
            native_id: id.into(),
            name: id.into(),
            executable_path: None,
            version: None,
            available: true,
            supported_types: vec![],
        }
    }

    fn settings(enabled: bool, id: Option<&str>, minutes: u32) -> GuardSettings {
        GuardSettings {
            enabled,
            baseline_id: id.map(Into::into),
            interval_minutes: minutes,
        }
    }

    #[test]
    fn settings_validate_bounds_baseline_and_enable_rules() {
        assert!(GuardSettings::default().validate().is_ok());
        assert!(settings(true, Some(ID), 10).validate().is_ok());
        for bad in [
            settings(false, None, 0),
            settings(false, None, MAX_INTERVAL_MINUTES + 1),
            settings(false, Some("../x"), 10),
            settings(true, None, 10),
        ] {
            assert_eq!(bad.validate().unwrap_err().code, "invalid_input", "{bad:?}");
        }
    }

    #[test]
    fn load_falls_back_to_guard_off_and_round_trips() {
        let dir = std::env::temp_dir().join(format!("od-guard-{}", uuid::Uuid::new_v4()));
        let path = dir.join("guard.json");
        assert_eq!(GuardSettings::load(&path), GuardSettings::default());
        let saved = settings(true, Some(ID), 30);
        saved.save(&path).unwrap();
        assert_eq!(GuardSettings::load(&path), saved);
        for bad in [
            "not json",
            r#"{"enabled":true,"baseline_id":null,"interval_minutes":10}"#,
            r#"{"enabled":false,"baseline_id":null,"interval_minutes":0}"#,
            r#"{"enabled":false,"baseline_id":null,"interval_minutes":5,"extra":1}"#,
        ] {
            fs::write(&path, bad).unwrap();
            assert_eq!(
                GuardSettings::load(&path),
                GuardSettings::default(),
                "{bad}"
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scheduling_uses_the_injected_clock() {
        let start = Instant::now();
        assert!(is_due(None, start, 10));
        assert!(!is_due(Some(start), start + Duration::from_secs(599), 10));
        assert!(is_due(Some(start), start + Duration::from_secs(600), 10));
        assert!(!is_due(Some(start + Duration::from_secs(5)), start, 10));
    }

    #[test]
    fn check_reports_only_drifted_keys_and_never_changes_defaults() {
        let (md, txt) = (
            AssociationKey::extension("md"),
            AssociationKey::extension("txt"),
        );
        let adapter = |md_app: &str| {
            OpenDefaultsService::new(
                MockPlatformAdapter::new()
                    .with_app(app("a"))
                    .with_app(app("b"))
                    .with_association(MockPlatformAdapter::association(
                        md.clone(),
                        Some(app(md_app)),
                    ))
                    .with_association(MockPlatformAdapter::association(
                        txt.clone(),
                        Some(app("a")),
                    )),
            )
        };
        let service = adapter("a");
        let dir = std::env::temp_dir().join(format!("od-guard-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            snapshot_path(&dir, ID).unwrap(),
            service.capture_profile("Base").unwrap().to_json().unwrap(),
        )
        .unwrap();
        assert!(check_baseline(&service, &dir, ID).unwrap().is_empty());
        let service = adapter("b"); // same baseline file, md now defaults to another app
        let drifted = check_baseline(&service, &dir, ID).unwrap();
        assert_eq!(drifted.len(), 1);
        assert_eq!(drifted[0].key, md);
        assert!(matches!(drifted[0].status, DriftStatus::Changed { .. }));
        assert_eq!(
            check_baseline(&service, &dir, "../x").unwrap_err().code,
            "invalid_input"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn summary_describes_each_state() {
        assert_eq!(summary(&GuardStatus::default()), "Default Guard: no drift");
        let failed = GuardStatus {
            error: Some("boom".into()),
            ..GuardStatus::default()
        };
        assert!(summary(&failed).contains("boom"));
    }
}
