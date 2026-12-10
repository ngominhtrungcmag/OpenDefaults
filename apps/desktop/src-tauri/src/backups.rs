//! Snapshot storage (app data dir) and profile import/export commands. Plans are held server-side and single-use.
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Instant,
};

use opendefaults_core::{HistoryLog, PlatformAdapter, Profile, RestorePlan};
use serde::Serialize;
use tauri::{AppHandle, Manager, State, Window};

use super::{AppState, CommandError, NativeAdapter, PLAN_CAPACITY, PLAN_TTL};

const MAX_PROFILE_BYTES: u64 = 8 << 20;

#[derive(Debug, Serialize, PartialEq)]
pub struct BackupInfo {
    id: String,
    name: String,
    created_at: String,
    entries: usize,
}

#[derive(Debug, Serialize)]
pub struct PreparedRestore {
    plan_id: String,
    plan: RestorePlan,
}

fn io_error(path: &Path) -> impl Fn(io::Error) -> CommandError + '_ {
    move |error| CommandError::new("platform_error", format!("{}: {error}", path.display()))
}

pub(crate) fn read_profile(path: &Path) -> Result<Profile, CommandError> {
    let mut text = String::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_PROFILE_BYTES + 1).read_to_string(&mut text))
        .map_err(io_error(path))?;
    if text.len() as u64 > MAX_PROFILE_BYTES {
        return Err(CommandError::new(
            "invalid_input",
            "profile file is too large",
        ));
    }
    Ok(Profile::parse(&text)?)
}

fn info(id: String, profile: &Profile) -> BackupInfo {
    BackupInfo {
        id,
        name: profile.name.clone(),
        created_at: profile.created_at.to_rfc3339(),
        entries: profile.entries.len(),
    }
}

// Only canonical UUIDs name snapshot files, so an id can never escape the backup directory.
pub(crate) fn snapshot_path(dir: &Path, id: &str) -> Result<PathBuf, CommandError> {
    uuid::Uuid::parse_str(id)
        .ok()
        .filter(|parsed| parsed.to_string() == id)
        .map(|_| dir.join(format!("{id}.json")))
        .ok_or_else(|| CommandError::new("invalid_input", "invalid snapshot id"))
}

fn list(dir: &Path) -> Result<Vec<BackupInfo>, CommandError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io_error(dir)(error)),
    };
    let mut backups: Vec<BackupInfo> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let id = path.file_stem()?.to_str()?.to_owned();
            // Unreadable or foreign files are skipped rather than failing the whole list.
            let profile = read_profile(&snapshot_path(dir, &id).ok()?).ok()?;
            Some(info(id, &profile))
        })
        .collect();
    backups.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(backups)
}

fn store(dir: &Path, profile: &Profile) -> Result<BackupInfo, CommandError> {
    let id = uuid::Uuid::new_v4().to_string();
    fs::create_dir_all(dir).map_err(io_error(dir))?;
    let path = snapshot_path(dir, &id)?;
    fs::write(&path, profile.to_json()?).map_err(io_error(&path))?;
    Ok(info(id, profile))
}

fn remove(dir: &Path, id: &str) -> Result<(), CommandError> {
    let path = snapshot_path(dir, id)?;
    fs::remove_file(&path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => CommandError::new("not_found", "snapshot not found"),
        _ => io_error(&path)(error),
    })
}

pub(crate) fn backup_dir(app: &AppHandle) -> Result<PathBuf, CommandError> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("backups"))
        .map_err(|error| CommandError::new("platform_error", error.to_string()))
}

impl<A: PlatformAdapter + 'static> AppState<A> {
    pub(crate) fn prepare_restore(
        &self,
        plan: RestorePlan,
    ) -> Result<PreparedRestore, CommandError> {
        let mut plans = self
            .pending_restores
            .lock()
            .map_err(super::plan_store_error)?;
        let now = Instant::now();
        plans.retain(|_, (_, created)| now.duration_since(*created) < PLAN_TTL);
        if plans.len() >= PLAN_CAPACITY {
            return Err(CommandError::new(
                "platform_error",
                "The restore plan store is full; try again after a plan expires",
            ));
        }
        let plan_id = uuid::Uuid::new_v4().to_string();
        plans.insert(plan_id.clone(), (plan.clone(), now));
        Ok(PreparedRestore { plan_id, plan })
    }

    fn apply_prepared_restore(
        &self,
        plan_id: &str,
        history: Option<&HistoryLog>,
    ) -> Result<RestorePlan, CommandError> {
        let (plan, _) = self
            .pending_restores
            .lock()
            .map_err(super::plan_store_error)?
            .remove(plan_id)
            .filter(|(_, created)| created.elapsed() < PLAN_TTL)
            .ok_or_else(|| {
                CommandError::new(
                    "plan_expired",
                    "The restore plan is unavailable; preview the restore again",
                )
            })?;
        let report = self.service.apply_restore(&plan);
        if let Some(history) = history {
            history.record_restore(&report);
        }
        Ok(report)
    }
}

#[tauri::command]
pub async fn list_backups(
    window: Window,
    app: AppHandle,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<Vec<BackupInfo>, CommandError> {
    let dir = backup_dir(&app)?;
    state.dispatch(window.label(), move |_| list(&dir)).await
}

#[tauri::command]
pub async fn create_backup(
    window: Window,
    app: AppHandle,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<BackupInfo, CommandError> {
    let dir = backup_dir(&app)?;
    state
        .dispatch(window.label(), move |state| {
            store(&dir, &state.service.capture_profile("Snapshot")?)
        })
        .await
}

#[tauri::command]
pub async fn delete_backup(
    window: Window,
    app: AppHandle,
    id: String,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<(), CommandError> {
    let dir = backup_dir(&app)?;
    state
        .dispatch(window.label(), move |_| remove(&dir, &id))
        .await
}

#[tauri::command]
pub async fn plan_restore_backup(
    window: Window,
    app: AppHandle,
    id: String,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<PreparedRestore, CommandError> {
    let dir = backup_dir(&app)?;
    state
        .dispatch(window.label(), move |state| {
            let profile = read_profile(&snapshot_path(&dir, &id)?)?;
            state.prepare_restore(state.service.plan_restore(&profile)?)
        })
        .await
}

#[tauri::command]
pub async fn plan_restore_file(
    window: Window,
    path: String,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<PreparedRestore, CommandError> {
    state
        .dispatch(window.label(), move |state| {
            let profile = read_profile(Path::new(&path))?;
            state.prepare_restore(state.service.plan_restore(&profile)?)
        })
        .await
}

#[tauri::command]
pub async fn apply_restore(
    window: Window,
    app: AppHandle,
    plan_id: String,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<RestorePlan, CommandError> {
    let history = super::history::log(&app)?;
    state
        .dispatch(window.label(), move |state| {
            state.apply_prepared_restore(&plan_id, Some(&history))
        })
        .await
}

/// Writes the current defaults to a user-chosen file; returns the entry count.
#[tauri::command]
pub async fn export_profile(
    window: Window,
    path: String,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<usize, CommandError> {
    state
        .dispatch(window.label(), move |state| {
            let profile = state.service.capture_profile("Exported defaults")?;
            fs::write(&path, profile.to_json()?).map_err(io_error(Path::new(&path)))?;
            Ok(profile.entries.len())
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendefaults_core::{
        mock::MockPlatformAdapter, ApplicationRef, AssociationKey, ChangeOutcome,
    };

    fn editor() -> ApplicationRef {
        ApplicationRef {
            portable_alias: None,
            native_id: "editor.desktop".into(),
            name: "Editor".into(),
            executable_path: None,
            version: None,
            available: true,
            supported_types: vec![],
        }
    }

    fn state() -> AppState<MockPlatformAdapter> {
        let key = AssociationKey::extension("md");
        AppState::new(
            MockPlatformAdapter::new()
                .with_app(editor())
                .with_association(MockPlatformAdapter::association(key, Some(editor()))),
        )
    }

    fn temp_dir() -> PathBuf {
        std::env::temp_dir().join(format!("od-backups-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn snapshots_round_trip_and_reject_unsafe_ids() {
        let (dir, state) = (temp_dir(), state());
        assert_eq!(list(&dir).unwrap(), vec![]);
        let created = store(&dir, &state.service.capture_profile("Snapshot").unwrap()).unwrap();
        assert_eq!(created.entries, 1);
        fs::write(dir.join("notes.json"), "{}").unwrap();
        assert_eq!(
            list(&dir).unwrap(),
            vec![info(
                created.id.clone(),
                &read_profile(&snapshot_path(&dir, &created.id).unwrap()).unwrap()
            )]
        );
        for bad in ["../x", "x", &created.id.to_uppercase()] {
            assert_eq!(
                remove(&dir, bad).unwrap_err().code,
                "invalid_input",
                "{bad}"
            );
        }
        remove(&dir, &created.id).unwrap();
        assert_eq!(remove(&dir, &created.id).unwrap_err().code, "not_found");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_profile_validates_and_limits_size() {
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.json");
        fs::write(&big, vec![b' '; MAX_PROFILE_BYTES as usize + 1]).unwrap();
        assert_eq!(read_profile(&big).unwrap_err().code, "invalid_input");
        let bad = dir.join("bad.json");
        fs::write(&bad, "{\"version\":1}").unwrap();
        assert_eq!(read_profile(&bad).unwrap_err().code, "invalid_input");
        assert_eq!(
            read_profile(&dir.join("none.json")).unwrap_err().code,
            "platform_error"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn restore_plans_are_single_use() {
        let state = state();
        let profile = state.service.capture_profile("Snapshot").unwrap();
        let prepared = state
            .prepare_restore(state.service.plan_restore(&profile).unwrap())
            .unwrap();
        let report = state
            .apply_prepared_restore(&prepared.plan_id, None)
            .unwrap();
        assert_eq!(report.items.len(), 1);
        assert_ne!(
            report.items[0].result.as_ref().map(|r| r.outcome.clone()),
            Some(ChangeOutcome::Failed)
        );
        assert_eq!(
            state
                .apply_prepared_restore(&prepared.plan_id, None)
                .unwrap_err()
                .code,
            "plan_expired"
        );
    }
}
