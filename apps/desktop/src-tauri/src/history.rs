//! Change history commands. Undo only builds a normal plan; applying goes through `apply_change`.
use opendefaults_core::{default_history_path, HistoryEntry, HistoryLog};
use tauri::{AppHandle, Manager, State, Window};

use super::{AppState, CommandError, NativeAdapter, PreparedPlan};

pub(crate) fn log(app: &AppHandle) -> Result<HistoryLog, CommandError> {
    // Shared with the CLI; the app data dir is only a fallback.
    if let Some(path) = default_history_path() {
        return Ok(HistoryLog::new(path));
    }
    app.path()
        .app_data_dir()
        .map(|dir| HistoryLog::new(dir.join("history.jsonl")))
        .map_err(|error| CommandError::new("platform_error", error.to_string()))
}

#[tauri::command]
pub async fn list_history(
    window: Window,
    app: AppHandle,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<Vec<HistoryEntry>, CommandError> {
    let log = log(&app)?;
    state
        .dispatch(window.label(), move |_| Ok(log.entries()))
        .await
}

#[tauri::command]
pub async fn plan_undo(
    window: Window,
    app: AppHandle,
    id: String,
    state: State<'_, AppState<NativeAdapter>>,
) -> Result<PreparedPlan, CommandError> {
    let log = log(&app)?;
    state
        .dispatch(window.label(), move |state| {
            state.store_plan(state.service.plan_undo(&log.find(&id)?)?)
        })
        .await
}

#[cfg(test)]
mod tests {
    use opendefaults_core::{
        mock::MockPlatformAdapter, ApplicationRef, AssociationKey, CapabilityLevel, ChangeOutcome,
        ChangeResult, HistorySource, PlatformAdapter,
    };

    use super::*;

    fn editor(id: &str) -> ApplicationRef {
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

    #[test]
    fn applied_changes_are_recorded_and_undo_is_a_plan_not_a_change() {
        let key = AssociationKey::extension("md");
        let adapter = MockPlatformAdapter::new();
        let mut capabilities = adapter.capabilities().unwrap();
        capabilities.file_associations.write = CapabilityLevel::DirectWrite;
        let state = AppState::new(
            adapter
                .with_capabilities(capabilities)
                .with_app(editor("old.desktop"))
                .with_app(editor("new.desktop"))
                .with_association(MockPlatformAdapter::association(
                    key.clone(),
                    Some(editor("old.desktop")),
                ))
                .with_apply_handler(|_| {
                    Ok(ChangeResult {
                        outcome: ChangeOutcome::Verified,
                        observed_after: None,
                        error: None,
                    })
                }),
        );
        let path = std::env::temp_dir().join(format!("od-desktop-history-{}", std::process::id()));
        let log = HistoryLog::new(path.join("history.jsonl"));
        let prepared = state.prepare_plan(&key, "new.desktop").unwrap();
        state.apply_plan(&prepared.plan_id, Some(&log)).unwrap();

        let entries = log.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].source, HistorySource::Desktop);
        let undo = state
            .store_plan(state.service.plan_undo(&entries[0]).unwrap())
            .unwrap();
        assert_eq!(undo.plan.desired_handler.native_id, "old.desktop");
        assert_eq!(log.entries().len(), 1, "planning must not record");
        std::fs::remove_dir_all(path).unwrap();
    }
}
