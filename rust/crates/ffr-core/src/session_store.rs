use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::rename_engine::{move_single, norm_path};

pub const MAX_SESSIONS: usize = 50;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionFileEntry {
    pub old_path: String,
    pub new_path: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revert_status: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SessionStats {
    pub renamed: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionData {
    pub timestamp: String,
    pub provider: String,
    pub model: Option<String>,
    #[serde(default)]
    pub source_dirs: Vec<String>,
    #[serde(default)]
    pub files: Vec<SessionFileEntry>,
    #[serde(default)]
    pub stats: SessionStats,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverted: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub path: PathBuf,
    #[serde(flatten)]
    pub data: SessionData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RevertSummary {
    pub reverted: usize,
    pub skipped: usize,
    pub failed: usize,
}

#[derive(Debug, Clone)]
pub struct SessionStore {
    pub sessions_dir: PathBuf,
}

impl Default for SessionStore {
    fn default() -> Self {
        Self {
            sessions_dir: default_sessions_dir(),
        }
    }
}

pub fn default_sessions_dir() -> PathBuf {
    crate::config::default_config_dir().join("sessions")
}

fn write_json_atomic<T: Serialize>(path: &Path, data: &T) -> Result<(), SessionError> {
    let serialized = serde_json::to_string_pretty(data)?;
    let tmp_name = format!(
        "{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("session.json")
    );
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, serialized)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

impl SessionStore {
    pub fn new(sessions_dir: impl Into<PathBuf>) -> Self {
        Self {
            sessions_dir: sessions_dir.into(),
        }
    }

    fn ensure(&self) -> Result<(), SessionError> {
        fs::create_dir_all(&self.sessions_dir)?;
        Ok(())
    }

    pub fn save_session(&self, data: &SessionData) -> Result<PathBuf, SessionError> {
        self.ensure()?;
        let base_ts = Local::now().format("%Y%m%d_%H%M%S_%6f").to_string();
        let mut path = self.sessions_dir.join(format!("{base_ts}.json"));
        let mut counter = 1usize;
        while path.exists() {
            path = self
                .sessions_dir
                .join(format!("{base_ts}_{counter}.json"));
            counter += 1;
        }
        write_json_atomic(&path, data)?;
        self.prune()?;
        Ok(path)
    }

    pub fn list_sessions(&self) -> Result<Vec<SessionRecord>, SessionError> {
        self.ensure()?;
        let mut names: Vec<String> = fs::read_dir(&self.sessions_dir)?
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".json") {
                    Some(name)
                } else {
                    None
                }
            })
            .collect();
        names.sort_by(|a, b| b.cmp(a));

        let mut sessions = Vec::new();
        for name in names {
            let fpath = self.sessions_dir.join(&name);
            if let Ok(data) = self.load_session(&fpath) {
                sessions.push(SessionRecord { path: fpath, data });
            }
        }
        Ok(sessions)
    }

    pub fn load_session(&self, path: &Path) -> Result<SessionData, SessionError> {
        let text = fs::read_to_string(path)?;
        let data = serde_json::from_str(&text)?;
        Ok(data)
    }

    pub fn revert_session(&self, path: &Path) -> Result<RevertSummary, SessionError> {
        let mut data = self.load_session(path)?;
        let mut summary = RevertSummary::default();

        // Reverse of apply order: parent folders are restored before their contents.
        for entry in data.files.iter_mut().rev() {
            if entry.status != "renamed" {
                continue;
            }
            if entry.revert_status.as_deref() == Some("reverted") {
                summary.skipped += 1;
                continue;
            }
            let old_p = Path::new(&entry.old_path);
            let new_p = Path::new(&entry.new_path);
            if !new_p.exists() {
                entry.revert_status = Some("skipped".to_string());
                summary.skipped += 1;
                continue;
            }
            if old_p.exists() && norm_path(old_p) != norm_path(new_p) {
                entry.revert_status = Some("failed: original filename already exists".to_string());
                summary.failed += 1;
                continue;
            }
            match move_single(new_p, old_p) {
                Ok(()) => {
                    entry.revert_status = Some("reverted".to_string());
                    summary.reverted += 1;
                }
                Err(e) => {
                    entry.revert_status = Some(format!("failed: {e}"));
                    summary.failed += 1;
                }
            }
        }

        let renamed_entries: Vec<&SessionFileEntry> = data
            .files
            .iter()
            .filter(|e| e.status == "renamed")
            .collect();
        if !renamed_entries.is_empty()
            && renamed_entries
                .iter()
                .all(|e| e.revert_status.as_deref() == Some("reverted"))
        {
            data.reverted = Some(true);
        }
        write_json_atomic(path, &data)?;
        Ok(summary)
    }

    fn prune(&self) -> Result<(), SessionError> {
        let mut files: Vec<String> = fs::read_dir(&self.sessions_dir)?
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".json") {
                    Some(name)
                } else {
                    None
                }
            })
            .collect();
        files.sort();
        while files.len() > MAX_SESSIONS {
            let oldest = files.remove(0);
            let _ = fs::remove_file(self.sessions_dir.join(oldest));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;
    use tempfile::tempdir;

    fn make_session(old: &str, new: &str) -> SessionData {
        SessionData {
            timestamp: "2026-06-01T12:00:00".to_string(),
            provider: "deepl".to_string(),
            model: None,
            source_dirs: vec!["C:/".to_string()],
            files: vec![SessionFileEntry {
                old_path: old.to_string(),
                new_path: new.to_string(),
                status: "renamed".to_string(),
                error: None,
                revert_status: None,
                extra: BTreeMap::new(),
            }],
            stats: SessionStats {
                renamed: 1,
                failed: 0,
            },
            reverted: None,
            extra: Map::new(),
        }
    }

    #[test]
    fn save_list_and_load_sessions() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("sessions"));
        let p1 = store.save_session(&make_session("C:/a.mp4", "C:/b.mp4")).unwrap();
        assert!(p1.exists());

        thread::sleep(Duration::from_millis(5));
        let mut s2 = make_session("C:/c.mp4", "C:/d.mp4");
        s2.timestamp = "2026-06-01T12:01:00".to_string();
        let _p2 = store.save_session(&s2).unwrap();

        let list = store.list_sessions().unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].data.timestamp >= list[1].data.timestamp);

        let loaded = store.load_session(&p1).unwrap();
        assert_eq!(loaded.provider, "deepl");
        assert_eq!(loaded.files.len(), 1);
    }

    #[test]
    fn revert_renames_back_skips_missing_and_twice_and_protects_existing() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("sessions"));
        let old_file = dir.path().join("old.mp4");
        let new_file = dir.path().join("new.mp4");
        fs::write(&new_file, "original").unwrap();

        let sp = store
            .save_session(&make_session(
                &old_file.to_string_lossy(),
                &new_file.to_string_lossy(),
            ))
            .unwrap();
        let first = store.revert_session(&sp).unwrap();
        assert_eq!(
            first,
            RevertSummary {
                reverted: 1,
                skipped: 0,
                failed: 0
            }
        );
        assert!(old_file.exists());
        assert!(!new_file.exists());
        assert_eq!(store.load_session(&sp).unwrap().reverted, Some(true));

        fs::write(&new_file, "brand new").unwrap();
        let second = store.revert_session(&sp).unwrap();
        assert_eq!(
            second,
            RevertSummary {
                reverted: 0,
                skipped: 1,
                failed: 0
            }
        );
        assert_eq!(fs::read_to_string(&old_file).unwrap(), "original");
        assert_eq!(fs::read_to_string(&new_file).unwrap(), "brand new");

        // Missing file skips
        let gone_sp = store
            .save_session(&make_session(
                &dir.path().join("x.mp4").to_string_lossy(),
                &dir.path().join("gone.mp4").to_string_lossy(),
            ))
            .unwrap();
        assert_eq!(
            store.revert_session(&gone_sp).unwrap(),
            RevertSummary {
                reverted: 0,
                skipped: 1,
                failed: 0
            }
        );

        // Do not overwrite existing old_path
        let ex_old = dir.path().join("ex_old.mp4");
        let ex_new = dir.path().join("ex_new.mp4");
        fs::write(&ex_old, "unrelated").unwrap();
        fs::write(&ex_new, "renamed").unwrap();
        let ex_sp = store
            .save_session(&make_session(
                &ex_old.to_string_lossy(),
                &ex_new.to_string_lossy(),
            ))
            .unwrap();
        let res = store.revert_session(&ex_sp).unwrap();
        assert_eq!(
            res,
            RevertSummary {
                reverted: 0,
                skipped: 0,
                failed: 1
            }
        );
        assert_eq!(fs::read_to_string(&ex_old).unwrap(), "unrelated");
        assert_eq!(fs::read_to_string(&ex_new).unwrap(), "renamed");
    }

    #[test]
    fn prune_keeps_max_50() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("sessions"));
        for _ in 0..(MAX_SESSIONS + 5) {
            store
                .save_session(&make_session("C:/old.mp4", "C:/new.mp4"))
                .unwrap();
        }
        assert!(store.list_sessions().unwrap().len() <= MAX_SESSIONS);
    }
}
