//! Append-only change history: versioned JSON Lines in a caller-provided file, trimmed to the newest entries.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::redact::redact_diagnostic;
use crate::service::home_dir;
use crate::{
    AssociationKey, ChangeOutcome, ChangePlan, ChangeResult, CoreError, ProfileApp, ProfileEntry,
    RestorePlan, RestoreStatus,
};

pub const HISTORY_VERSION: u32 = 1;
pub const HISTORY_MAX_ENTRIES: usize = 1000;

static WRITE_LOCK: Mutex<()> = Mutex::new(());
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum HistorySource {
    Desktop,
    Cli,
    Restore,
}

/// One applied change. Handlers are redacted like profile entries (home paths replaced).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub version: u32,
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub key: AssociationKey,
    pub before: Option<ProfileApp>,
    pub after: Option<ProfileApp>,
    pub outcome: ChangeOutcome,
    pub source: HistorySource,
}

impl HistoryEntry {
    pub fn from_change(source: HistorySource, plan: &ChangePlan, result: &ChangeResult) -> Self {
        Self::from_change_with_home(source, plan, result, home_dir().as_deref())
    }

    fn from_change_with_home(
        source: HistorySource,
        plan: &ChangePlan,
        result: &ChangeResult,
        home: Option<&str>,
    ) -> Self {
        let app = |app: &crate::ApplicationRef| {
            let mut app = ProfileEntry::from_app(plan.key.clone(), app).application;
            app.native_id = redact_diagnostic(&app.native_id, home);
            app.name = redact_diagnostic(&app.name, home);
            app
        };
        let timestamp = Utc::now();
        Self {
            version: HISTORY_VERSION,
            id: format!(
                "{:x}-{}",
                timestamp.timestamp_micros(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            timestamp,
            key: plan.key.clone(),
            before: plan
                .observed_before
                .as_ref()
                .and_then(|before| before.handler.as_ref())
                .map(app),
            after: result
                .observed_after
                .as_ref()
                .and_then(|after| after.handler.as_ref())
                .or(Some(&plan.desired_handler))
                .map(app),
            outcome: result.outcome.clone(),
            source,
        }
    }
}

/// Shared per-user history file, so the desktop app and the CLI see each other's changes.
pub fn default_history_path() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
    };
    dir.map(|dir| dir.join("OpenDefaults").join("history.jsonl"))
}

#[derive(Debug, Clone)]
pub struct HistoryLog {
    path: PathBuf,
}

impl HistoryLog {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append one entry, then trim to the newest `HISTORY_MAX_ENTRIES`.
    pub fn append(&self, entry: &HistoryEntry) -> io::Result<()> {
        let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut line = serde_json::to_string(entry).map_err(io::Error::other)?;
        line.push('\n');
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?
            .write_all(line.as_bytes())?;
        if self.read_oldest_first().len() > HISTORY_MAX_ENTRIES {
            // shortcut: WRITE_LOCK is in-process only, so a desktop and a CLI append landing between
            // this re-read and the rename can still be lost; use an OS file lock when that matters.
            let mut entries = self.read_oldest_first();
            entries.drain(..entries.len().saturating_sub(HISTORY_MAX_ENTRIES));
            let text: String = entries
                .iter()
                .filter_map(|entry| serde_json::to_string(entry).ok())
                .map(|line| line + "\n")
                .collect();
            let tmp = self.path.with_extension("jsonl.tmp");
            fs::write(&tmp, text)?;
            fs::rename(&tmp, &self.path)?;
        }
        Ok(())
    }

    /// Recording is best effort: a history failure is logged and never fails the change.
    pub fn record(&self, source: HistorySource, plan: &ChangePlan, result: &ChangeResult) {
        let entry = HistoryEntry::from_change(source, plan, result);
        if let Err(error) = self.append(&entry) {
            eprintln!("opendefaults: could not record history: {error}");
        }
    }

    /// Record every restore item that was actually applied.
    pub fn record_restore(&self, report: &RestorePlan) {
        for item in &report.items {
            if let (RestoreStatus::Ready, Some(plan), Some(result)) =
                (&item.status, &item.plan, &item.result)
            {
                self.record(HistorySource::Restore, plan, result);
            }
        }
    }

    /// Newest first. Corrupt, unreadable or unknown-version lines are skipped; a missing file is empty.
    pub fn entries(&self) -> Vec<HistoryEntry> {
        let mut entries = self.read_oldest_first();
        entries.reverse();
        entries
    }

    pub fn find(&self, id: &str) -> Result<HistoryEntry, CoreError> {
        self.entries()
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| CoreError::NotFound(format!("history entry {id:?}")))
    }

    fn read_oldest_first(&self) -> Vec<HistoryEntry> {
        fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<HistoryEntry>(line).ok())
            .filter(|entry| entry.version == HISTORY_VERSION)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockPlatformAdapter;
    use crate::{
        ApplicationRef, Capability, CapabilityLevel, ObservedAssociation, OpenDefaultsService,
        PlatformCapabilities, PlatformKind,
    };

    fn app(id: &str) -> ApplicationRef {
        ApplicationRef {
            portable_alias: None,
            native_id: id.into(),
            name: id.into(),
            executable_path: None,
            version: None,
            available: true,
            supported_types: Vec::new(),
        }
    }

    fn plan(before: Option<&str>, after: &str) -> ChangePlan {
        ChangePlan {
            key: AssociationKey::extension("md"),
            desired_handler: app(after),
            observed_before: before.map(|id| {
                MockPlatformAdapter::association(AssociationKey::extension("md"), Some(app(id)))
            }),
            native_affected_keys: Vec::new(),
            capability: Capability {
                read: true,
                write: CapabilityLevel::DirectWrite,
                notes: None,
            },
            warnings: Vec::new(),
        }
    }

    fn done() -> ChangeResult {
        ChangeResult {
            outcome: ChangeOutcome::Verified,
            observed_after: None,
            error: None,
        }
    }

    fn log() -> (tempdir::Dir, HistoryLog) {
        let dir = tempdir::Dir::new();
        let log = HistoryLog::new(dir.0.join("nested").join("history.jsonl"));
        (dir, log)
    }

    // Minimal temp dir so core needs no new dev-dependency.
    mod tempdir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                let path = std::env::temp_dir().join(format!(
                    "opendefaults-history-{}-{}",
                    std::process::id(),
                    super::SEQUENCE.fetch_add(1, super::Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&path).unwrap();
                Self(path)
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn appends_and_lists_newest_first() {
        let (_dir, log) = log();
        assert!(log.entries().is_empty());
        log.record(HistorySource::Cli, &plan(Some("a"), "b"), &done());
        log.record(HistorySource::Desktop, &plan(None, "c"), &done());
        let entries = log.entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].after.as_ref().unwrap().native_id, "c");
        assert!(entries[0].before.is_none());
        assert_eq!(entries[1].before.as_ref().unwrap().native_id, "a");
        assert_eq!(entries[1].source, HistorySource::Cli);
        assert_ne!(entries[0].id, entries[1].id);
        assert_eq!(log.find(&entries[1].id).unwrap(), entries[1]);
        assert!(matches!(log.find("nope"), Err(CoreError::NotFound(_))));
    }

    #[test]
    fn trims_oldest_beyond_the_limit() {
        let (_dir, log) = log();
        for index in 0..HISTORY_MAX_ENTRIES + 5 {
            log.record(
                HistorySource::Cli,
                &plan(None, &format!("app{index}")),
                &done(),
            );
        }
        let entries = log.entries();
        assert_eq!(entries.len(), HISTORY_MAX_ENTRIES);
        assert_eq!(entries[0].after.as_ref().unwrap().native_id, "app1004");
        assert_eq!(
            entries.last().unwrap().after.as_ref().unwrap().native_id,
            "app5"
        );
    }

    #[test]
    fn corrupt_and_foreign_lines_are_skipped() {
        let (_dir, log) = log();
        log.record(HistorySource::Cli, &plan(None, "a"), &done());
        let mut text = fs::read_to_string(log.path()).unwrap();
        text.push_str("not json\n{\"version\":99}\n");
        fs::write(log.path(), text).unwrap();
        log.record(HistorySource::Cli, &plan(None, "b"), &done());
        assert_eq!(log.entries().len(), 2);
    }

    #[test]
    fn recording_never_fails_the_change() {
        let dir = tempdir::Dir::new();
        // The log path is a directory, so appending must fail; record only logs.
        HistoryLog::new(&dir.0).record(HistorySource::Cli, &plan(None, "a"), &done());
    }

    #[test]
    fn redacts_home_paths() {
        let mut result = done();
        result.observed_after = Some(MockPlatformAdapter::association(
            AssociationKey::extension("md"),
            Some(app("/home/me/bin/ed")),
        ));
        let entry = HistoryEntry::from_change_with_home(
            HistorySource::Cli,
            &plan(Some("/home/me/bin/old"), "x"),
            &result,
            Some("/home/me"),
        );
        assert_eq!(entry.before.unwrap().native_id, "~/bin/old");
        assert_eq!(entry.after.unwrap().native_id, "~/bin/ed");
    }

    #[test]
    fn undo_plans_a_normal_change_back_to_the_before_handler() {
        let direct = Capability {
            read: true,
            write: CapabilityLevel::DirectWrite,
            notes: None,
        };
        let service = OpenDefaultsService::new(
            MockPlatformAdapter::new()
                .with_capabilities(PlatformCapabilities {
                    platform: PlatformKind::Other("mock".into()),
                    os_version: "fixture".into(),
                    discovery: true,
                    file_associations: direct.clone(),
                    protocol_handlers: direct,
                    notes: Vec::new(),
                })
                .with_app(app("old"))
                .with_app(app("new"))
                .with_association(MockPlatformAdapter::association(
                    AssociationKey::extension("md"),
                    Some(app("new")),
                )),
        );
        let entry = |before: Option<&str>| {
            HistoryEntry::from_change(HistorySource::Cli, &plan(before, "new"), &done())
        };
        let undo = service.plan_undo(&entry(Some("old"))).unwrap();
        assert_eq!(undo.desired_handler.native_id, "old");
        assert_eq!(
            undo.observed_before
                .and_then(|o: ObservedAssociation| o.handler)
                .unwrap()
                .native_id,
            "new"
        );
        assert!(matches!(
            service.plan_undo(&entry(Some("gone"))),
            Err(CoreError::NotFound(message)) if message.contains("gone")
        ));
        assert!(matches!(
            service.plan_undo(&entry(None)),
            Err(CoreError::InvalidInput(_))
        ));
    }
}
