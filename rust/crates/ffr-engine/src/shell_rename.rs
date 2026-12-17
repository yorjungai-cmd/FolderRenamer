use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::Local;
use ffr_api::deepl::DeepLProvider;
use ffr_api::openrouter::OpenRouterProvider;
use ffr_api::provider::TranslationProvider;
use ffr_core::audit::{join_stem_ext, number_parts_in_folder, split_ext};
use ffr_core::config::AppConfig;
use ffr_core::parser::{collect_japanese, parse_filename, reconstruct};
use ffr_core::rename_engine::{
    apply_renames, check_filesystem_conflicts, norm_path, safe_filename_length, RenameResult,
    RenameStatus,
};
use ffr_core::sanitizer::sanitize;
use ffr_core::session_store::{SessionData, SessionFileEntry, SessionStats, SessionStore};
use thiserror::Error;

#[derive(Debug, Error)]
#[error("{0}")]
pub struct ShellRenameError(pub String);

pub fn provider_from_config(config: &AppConfig) -> Option<Box<dyn TranslationProvider>> {
    if config.provider == "deepl" && !config.deepl_key.is_empty() {
        return Some(Box::new(DeepLProvider::new(
            &config.deepl_key,
            config.request_timeout_s,
        )));
    }
    if config.provider == "openrouter" && !config.openrouter_key.is_empty() {
        return Some(Box::new(OpenRouterProvider::new(
            &config.openrouter_key,
            &config.openrouter_model,
            config.request_timeout_s,
        )));
    }
    None
}

fn record_shell_session(
    results: &[RenameResult],
    config: &AppConfig,
    store: Option<&SessionStore>,
) {
    let renamed_only: Vec<&RenameResult> = results
        .iter()
        .filter(|r| r.status == RenameStatus::Renamed)
        .collect();
    if renamed_only.is_empty() {
        return;
    }

    let source_dirs: Vec<String> = results
        .iter()
        .filter_map(|r| {
            Path::new(&r.old_path)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let files: Vec<SessionFileEntry> = results
        .iter()
        .map(|r| SessionFileEntry {
            old_path: r.old_path.clone(),
            new_path: r.new_path.clone(),
            status: match r.status {
                RenameStatus::Renamed => "renamed".to_string(),
                RenameStatus::Failed => "failed".to_string(),
            },
            error: r.error.clone(),
            revert_status: None,
            extra: BTreeMap::new(),
        })
        .collect();

    let session = SessionData {
        timestamp: Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        provider: format!("shell:{}", config.provider),
        model: if config.provider == "openrouter" {
            Some(config.openrouter_model.clone())
        } else {
            None
        },
        source_dirs,
        files,
        stats: SessionStats {
            renamed: renamed_only.len(),
            failed: results
                .iter()
                .filter(|r| r.status == RenameStatus::Failed)
                .count(),
        },
        reverted: None,
        extra: Default::default(),
    };

    let default_store = SessionStore::default();
    let target_store = store.unwrap_or(&default_store);
    let _ = target_store.save_session(&session);
}

pub async fn build_shell_rename_target(
    source: &Path,
    config: &AppConfig,
    provider: Option<&dyn TranslationProvider>,
) -> Result<PathBuf, ShellRenameError> {
    let file_name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| ShellRenameError(format!("Invalid filename: {}", source.display())))?;
    let (raw_stem, ext) = split_ext(file_name);

    let segments = parse_filename(raw_stem);
    let japanese = collect_japanese(&segments);
    let mut translated = HashMap::new();
    if !japanese.is_empty() {
        let owned_provider;
        let active_provider: &dyn TranslationProvider = match provider {
            Some(p) => p,
            None => {
                owned_provider = provider_from_config(config)
                    .ok_or_else(|| ShellRenameError("No API key configured".to_string()))?;
                owned_provider.as_ref()
            }
        };
        let inputs: Vec<String> = japanese.iter().map(|(_, t)| t.clone()).collect();
        let texts = active_provider
            .translate(&inputs)
            .await
            .map_err(|e| ShellRenameError(e.to_string()))?;
        for (pos, (index, orig)) in japanese.into_iter().enumerate() {
            let val = texts.get(pos).cloned().unwrap_or(orig);
            translated.insert(index, val);
        }
    }

    let reconstructed = if translated.is_empty() {
        raw_stem.to_string()
    } else {
        reconstruct(&segments, &translated)
    };
    let numbered = number_parts_in_folder(source, &reconstructed);
    let sanitized = sanitize(&numbered, &config.sanitization, true)
        .trim()
        .to_string();
    let stem = safe_filename_length(&sanitized, ext, 255, config.max_filename_chars);
    if stem.is_empty() {
        return Err(ShellRenameError(
            "Target filename is empty after sanitization".to_string(),
        ));
    }
    let parent = source.parent().unwrap_or_else(|| Path::new(""));
    Ok(parent.join(join_stem_ext(&stem, ext)))
}

pub fn next_available_path(target: &Path, source: &Path) -> Result<PathBuf, ShellRenameError> {
    if !target.exists() || norm_path(target) == norm_path(source) {
        return Ok(target.to_path_buf());
    }
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| ShellRenameError("Invalid target filename".to_string()))?;
    let (base, ext) = split_ext(file_name);
    let parent = target.parent().unwrap_or_else(|| Path::new(""));

    for i in 2..1000 {
        let tag = format!("_{i}");
        let stem = safe_filename_length(base, &format!("{tag}{ext}"), 255, 0);
        let candidate = parent.join(format!("{stem}{tag}{ext}"));
        if !candidate.exists() || norm_path(&candidate) == norm_path(source) {
            return Ok(candidate);
        }
    }
    Err(ShellRenameError(
        "Could not find an available target filename".to_string(),
    ))
}

pub async fn shell_rename_path(
    path: &Path,
    config: &AppConfig,
    provider: Option<&dyn TranslationProvider>,
    store: Option<&SessionStore>,
    record_session: bool,
) -> Result<PathBuf, ShellRenameError> {
    if !path.is_file() {
        return Err(ShellRenameError(format!(
            "File not found: {}",
            path.display()
        )));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_lowercase()))
        .unwrap_or_default();
    let allowed = config
        .file_extensions
        .iter()
        .any(|e| e.eq_ignore_ascii_case(&ext));
    if !allowed {
        return Err(ShellRenameError(format!("Unsupported file type: {ext}")));
    }

    let mut target = build_shell_rename_target(path, config, provider).await?;
    if norm_path(path) == norm_path(&target) && path == target {
        return Ok(path.to_path_buf());
    }
    if !check_filesystem_conflicts(&[(path.to_path_buf(), target.clone())]).is_empty() {
        target = next_available_path(&target, path)?;
    }

    let results = apply_renames(&[(path.to_path_buf(), target)]);
    let result = results
        .into_iter()
        .next()
        .ok_or_else(|| ShellRenameError("Rename failed".to_string()))?;
    if result.status != RenameStatus::Renamed {
        return Err(ShellRenameError(
            result.error.unwrap_or_else(|| "Rename failed".to_string()),
        ));
    }
    if record_session {
        record_shell_session(
            &[RenameResult {
                old_path: result.old_path.clone(),
                new_path: result.new_path.clone(),
                status: RenameStatus::Renamed,
                error: None,
            }],
            config,
            store,
        );
    }
    Ok(PathBuf::from(result.new_path))
}

pub async fn shell_rename_paths(
    paths: &[PathBuf],
    config: &AppConfig,
    provider: Option<&dyn TranslationProvider>,
    store: Option<&SessionStore>,
) -> Result<Vec<PathBuf>, ShellRenameError> {
    let owned_provider = if provider.is_none() {
        provider_from_config(config)
    } else {
        None
    };
    let active_provider = provider.or(owned_provider.as_deref());

    let mut renamed_paths = Vec::new();
    let mut session_entries = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    for path in paths {
        match shell_rename_path(path, config, active_provider, store, false).await {
            Ok(new_path) => {
                renamed_paths.push(new_path.clone());
                if norm_path(path) != norm_path(&new_path) {
                    session_entries.push(RenameResult {
                        old_path: path.to_string_lossy().into_owned(),
                        new_path: new_path.to_string_lossy().into_owned(),
                        status: RenameStatus::Renamed,
                        error: None,
                    });
                }
            }
            Err(e) => {
                errors.push(e.0.clone());
                session_entries.push(RenameResult {
                    old_path: path.to_string_lossy().into_owned(),
                    new_path: path.to_string_lossy().into_owned(),
                    status: RenameStatus::Failed,
                    error: Some(e.0),
                });
            }
        }
    }

    record_shell_session(&session_entries, config, store);
    if !errors.is_empty() {
        return Err(ShellRenameError(errors.join("\n")));
    }
    Ok(renamed_paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use ffr_api::provider::{ApiError, ConnectionTestResult};
    use ffr_core::config::SanitizationConfig;
    use std::fs;
    use tempfile::tempdir;

    struct FakeProvider;

    #[async_trait]
    impl TranslationProvider for FakeProvider {
        async fn translate(&self, texts: &[String]) -> Result<Vec<String>, ApiError> {
            Ok(texts
                .iter()
                .map(|t| {
                    if t == "田中美久" {
                        "Tanaka Miku".to_string()
                    } else {
                        t.clone()
                    }
                })
                .collect())
        }

        async fn test_connection(&self) -> ConnectionTestResult {
            ConnectionTestResult {
                ok: true,
                message: "ok".into(),
                quota: None,
            }
        }
    }

    #[tokio::test]
    async fn build_target_translates_sanitizes_and_trims() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("SSIS-123 田中美久:file.mp4");
        let cfg = AppConfig {
            file_extensions: vec![".mp4".into()],
            max_filename_chars: 18,
            sanitization: SanitizationConfig {
                remove_illegal: true,
                ..Default::default()
            },
            ..Default::default()
        };

        let target = build_shell_rename_target(&source, &cfg, Some(&FakeProvider))
            .await
            .unwrap();
        assert_eq!(target.file_name().unwrap().to_str().unwrap(), "SSIS-123 Tanaka.mp4");
    }

    #[tokio::test]
    async fn shell_rename_adds_suffix_when_target_exists() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("sessions"));
        let source = dir.path().join("田中美久.mp4");
        fs::write(&source, "x").unwrap();
        fs::write(dir.path().join("Tanaka Miku.mp4"), "existing").unwrap();
        let cfg = AppConfig {
            file_extensions: vec![".mp4".into()],
            ..Default::default()
        };

        let renamed = shell_rename_path(&source, &cfg, Some(&FakeProvider), Some(&store), true)
            .await
            .unwrap();
        assert_eq!(renamed, dir.path().join("Tanaka Miku_2.mp4"));
        assert_eq!(fs::read_to_string(&renamed).unwrap(), "x");
        assert!(!source.exists());
    }

    #[tokio::test]
    async fn shell_rename_without_api_when_no_japanese_and_rejects_unsupported() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("sessions"));
        let source = dir.path().join("bad  name.cbz");
        fs::write(&source, "x").unwrap();
        let cfg = AppConfig {
            file_extensions: vec![".cbz".into()],
            sanitization: SanitizationConfig {
                collapse_spaces: true,
                ..Default::default()
            },
            ..Default::default()
        };

        let renamed = shell_rename_path(&source, &cfg, None, Some(&store), true)
            .await
            .unwrap();
        assert_eq!(renamed, dir.path().join("bad name.cbz"));

        let bad_ext = dir.path().join("田中美久.txt");
        fs::write(&bad_ext, "x").unwrap();
        let err = shell_rename_path(
            &bad_ext,
            &AppConfig {
                file_extensions: vec![".mp4".into()],
                ..Default::default()
            },
            Some(&FakeProvider),
            Some(&store),
            true,
        )
        .await
        .unwrap_err();
        assert!(err.0.contains("Unsupported file type"));
    }

    #[tokio::test]
    async fn shell_rename_paths_handles_multiple_and_continues_after_error() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("sessions"));
        let first = dir.path().join("田中美久.mp4");
        let second = dir.path().join("bad  name.cbz");
        fs::write(&first, "a").unwrap();
        fs::write(&second, "b").unwrap();

        let cfg = AppConfig {
            file_extensions: vec![".mp4".into(), ".cbz".into()],
            sanitization: SanitizationConfig {
                collapse_spaces: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let renamed = shell_rename_paths(&[first, second], &cfg, Some(&FakeProvider), Some(&store))
            .await
            .unwrap();
        assert_eq!(
            renamed,
            vec![
                dir.path().join("Tanaka Miku.mp4"),
                dir.path().join("bad name.cbz")
            ]
        );
        let sessions = store.list_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].data.stats.renamed, 2);

        let dir2 = tempdir().unwrap();
        let store2 = SessionStore::new(dir2.path().join("sessions"));
        let bad = dir2.path().join("unsupported.txt");
        let good = dir2.path().join("田中美久.mp4");
        fs::write(&bad, "skip").unwrap();
        fs::write(&good, "ok").unwrap();
        let err = shell_rename_paths(
            &[bad, good],
            &AppConfig {
                file_extensions: vec![".mp4".into()],
                ..Default::default()
            },
            Some(&FakeProvider),
            Some(&store2),
        )
        .await
        .unwrap_err();
        assert!(err.0.contains("Unsupported"));
        assert_eq!(
            fs::read_to_string(dir2.path().join("Tanaka Miku.mp4")).unwrap(),
            "ok"
        );
    }
}
