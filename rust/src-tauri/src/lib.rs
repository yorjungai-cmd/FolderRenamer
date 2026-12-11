use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Local;
use ffr_api::deepl::DeepLProvider;
use ffr_api::openrouter::OpenRouterProvider;
use ffr_api::provider::{ConnectionTestResult, TranslationProvider};
use ffr_api::updater::{check_for_update, download_update};
use ffr_core::audit::{
    apply_post_translation_safety, audit_paths, inspect_files, split_ext, trim_all_for_preview,
    trim_filename_for_preview, validate_manual_filename, FilenameIssue, PostTranslationSafety,
    ScannedFileInspection, TrimRowInput,
};
use ffr_core::config::{AppConfig, SanitizationConfig};
use ffr_core::metadata::{APP_VERSION, GITHUB_OWNER, GITHUB_REPO};
use ffr_core::parser::{collect_cjk, parse_filename, reconstruct, Segment};
use ffr_core::rename_engine::{
    apply_renames, check_conflicts, check_filesystem_conflicts, check_missing_sources, norm_path,
    RenameResult, RenameStatus,
};
use ffr_core::sanitizer::sanitize;
use ffr_core::session_store::{SessionData, SessionFileEntry, SessionStats, SessionStore};
use ffr_core::updater::UpdateInfo;
use ffr_engine::scanner::scan_paths;
use ffr_engine::shell_rename::provider_from_config;
use ffr_engine::translator::{process_jobs, TranslationEvent, TranslationJob};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::{mpsc, Mutex};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub segments: Mutex<HashMap<String, Vec<Segment>>>,
    pub active_scan_cancel: Mutex<Option<CancellationToken>>,
    pub active_translation_cancel: Arc<Mutex<Option<CancellationToken>>>,
    pub active_update_cancel: Mutex<Option<CancellationToken>>,
}

#[derive(Serialize)]
pub struct AppInfo {
    pub version: String,
    pub github_owner: String,
    pub github_repo: String,
}

#[derive(Serialize)]
pub struct ValidateFilenameResult {
    pub valid: bool,
    pub reason: String,
}

#[derive(Serialize)]
pub struct QueuedRowDto {
    pub path: String,
    pub original_name: String,
}

#[derive(Serialize)]
pub struct PrepareTranslationResponse {
    pub started: bool,
    pub total_jobs: usize,
    pub no_op_paths: Vec<String>,
    pub queued_rows: Vec<QueuedRowDto>,
}

#[derive(Clone, Serialize)]
struct TranslationStatusPayload {
    file_id: String,
    status: String,
}

#[derive(Clone, Serialize)]
struct TranslationResultPayload {
    file_id: String,
    raw_translated_stem: Option<String>,
    translated_name: Option<String>,
    full_path_len: Option<usize>,
    path_still_too_long: Option<bool>,
    notes: Vec<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
pub struct ReformatItem {
    pub path: String,
    pub raw_translated_stem: String,
}

#[derive(Debug, Serialize)]
pub struct ReformattedResult {
    pub path: String,
    pub translated_name: String,
    pub full_path_len: usize,
    pub path_still_too_long: bool,
    pub notes: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
struct TranslationErrorPayload {
    file_id: String,
    message: String,
}

#[derive(Clone, Serialize)]
struct TranslationProgressPayload {
    done: usize,
    total: usize,
}

#[derive(Deserialize)]
pub struct ApplyPair {
    pub old_path: String,
    pub new_name: String,
}

#[derive(Debug, Serialize)]
pub struct ApplyRenamesResponse {
    pub kind: String,
    pub messages: Vec<String>,
    pub results: Vec<RenameResult>,
    pub renamed_count: usize,
    pub failed_count: usize,
}

#[derive(Serialize)]
pub struct SessionSummaryDto {
    pub path: String,
    pub timestamp: String,
    pub provider: String,
    pub model: Option<String>,
    pub renamed_count: usize,
    pub failed_count: usize,
    pub reverted: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct SessionInspectEntry {
    pub old_path: String,
    pub new_path: String,
    pub state: String,
}

#[derive(Debug, Serialize)]
pub struct SessionInspectDto {
    pub path: String,
    pub timestamp: String,
    pub provider: String,
    pub total_renamed: usize,
    pub already_reverted: usize,
    pub missing: usize,
    pub blocked: usize,
    pub revertible: usize,
    pub entries: Vec<SessionInspectEntry>,
    pub truncated_count: usize,
}

#[derive(Serialize)]
pub struct RevertedPairDto {
    pub new_path: String,
    pub old_path: String,
}

#[derive(Serialize)]
pub struct RevertSessionResponse {
    pub reverted: usize,
    pub skipped: usize,
    pub failed: usize,
    pub reverted_pairs: Vec<RevertedPairDto>,
}

#[derive(Clone, Serialize)]
struct UpdateProgressPayload {
    current: u64,
    total: u64,
}

#[tauri::command]
fn get_app_info() -> AppInfo {
    AppInfo {
        version: APP_VERSION.to_string(),
        github_owner: GITHUB_OWNER.to_string(),
        github_repo: GITHUB_REPO.to_string(),
    }
}

#[tauri::command]
async fn get_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    let cfg = state.config.lock().await;
    Ok(cfg.clone())
}

#[tauri::command]
async fn save_config(config: AppConfig, state: State<'_, AppState>) -> Result<(), String> {
    config.save().map_err(|e| e.to_string())?;
    *state.config.lock().await = config;
    Ok(())
}

#[tauri::command]
fn preview_sanitize(samples: Vec<String>, sanitization: SanitizationConfig) -> Vec<String> {
    samples
        .iter()
        .map(|s| sanitize(s, &sanitization, true))
        .collect()
}

#[tauri::command]
async fn test_deepl_connection(
    api_key: String,
    timeout_s: u64,
) -> Result<ConnectionTestResult, String> {
    let provider = DeepLProvider::new(api_key, timeout_s);
    Ok(provider.test_connection().await)
}

#[tauri::command]
async fn test_openrouter_connection(
    api_key: String,
    model: String,
    timeout_s: u64,
) -> Result<ConnectionTestResult, String> {
    let provider = OpenRouterProvider::new(api_key, model, timeout_s);
    Ok(provider.test_connection().await)
}

#[tauri::command]
async fn list_openrouter_models(api_key: String, timeout_s: u64) -> Result<Vec<String>, String> {
    let provider = OpenRouterProvider::new(api_key, "", timeout_s);
    provider.list_models().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn scan_paths_cmd(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let cfg = state.config.lock().await.clone();
    let token = CancellationToken::new();
    {
        let mut guard = state.active_scan_cancel.lock().await;
        if let Some(prev) = guard.replace(token.clone()) {
            prev.cancel();
        }
    }

    let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let exts = cfg.file_extensions;
    let subdirs = cfg.scan_subdirectories;
    let folders = cfg.rename_folders;

    let found = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        scan_paths(&path_bufs, &exts, subdirs, folders, &token, |p| {
            out.push(p.to_string_lossy().into_owned());
        });
        out
    })
    .await
    .map_err(|e| e.to_string())?;

    *state.active_scan_cancel.lock().await = None;
    Ok(found)
}

#[tauri::command]
async fn cancel_active_tasks(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(tok) = state.active_scan_cancel.lock().await.take() {
        tok.cancel();
    }
    if let Some(tok) = state.active_translation_cancel.lock().await.take() {
        tok.cancel();
    }
    Ok(())
}

#[tauri::command]
async fn audit_filenames(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Vec<FilenameIssue>, String> {
    let cfg = state.config.lock().await.clone();
    tokio::task::spawn_blocking(move || audit_paths(&paths, &cfg))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn inspect_queued_files(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Vec<ScannedFileInspection>, String> {
    let cfg = state.config.lock().await.clone();
    tokio::task::spawn_blocking(move || inspect_files(&paths, &cfg))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_length_limit(
    max_filename_chars: usize,
    state: State<'_, AppState>,
) -> Result<AppConfig, String> {
    let mut guard = state.config.lock().await;
    guard.max_filename_chars = max_filename_chars;
    guard.save().map_err(|e| e.to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
async fn reformat_translated_names(
    items: Vec<ReformatItem>,
    state: State<'_, AppState>,
) -> Result<Vec<ReformattedResult>, String> {
    let cfg = state.config.lock().await.clone();
    tokio::task::spawn_blocking(move || reformat_translated_names_impl(&items, &cfg))
        .await
        .map_err(|e| e.to_string())
}

pub fn reformat_translated_names_impl(
    items: &[ReformatItem],
    config: &AppConfig,
) -> Vec<ReformattedResult> {
    items
        .iter()
        .map(|item| {
            let p = Path::new(&item.path);
            match apply_post_translation_safety(p, &item.raw_translated_stem, config) {
                Ok(safe) => ReformattedResult {
                    path: item.path.clone(),
                    translated_name: safe.safe_name,
                    full_path_len: safe.full_path_len,
                    path_still_too_long: safe.path_still_too_long,
                    notes: safe.notes,
                    error: None,
                },
                Err(err) => ReformattedResult {
                    path: item.path.clone(),
                    translated_name: String::new(),
                    full_path_len: 0,
                    path_still_too_long: false,
                    notes: Vec::new(),
                    error: Some(err),
                },
            }
        })
        .collect()
}

pub struct BuiltTranslation {
    pub raw_stem: String,
    pub safety: PostTranslationSafety,
}

pub fn build_translated_filename(
    file_id: &str,
    segments: &[Segment],
    indices: &[usize],
    translated: &[String],
    config: &AppConfig,
) -> Result<BuiltTranslation, String> {
    let mut map = HashMap::new();
    for (idx, val) in indices.iter().zip(translated.iter()) {
        map.insert(*idx, val.clone());
    }
    let reconstructed = reconstruct(segments, &map);
    let safety = apply_post_translation_safety(Path::new(file_id), &reconstructed, config)?;
    Ok(BuiltTranslation {
        raw_stem: reconstructed,
        safety,
    })
}

#[allow(clippy::too_many_arguments)]
fn spawn_translation_task(
    app: AppHandle,
    provider: Arc<dyn TranslationProvider>,
    jobs: Vec<TranslationJob>,
    segments_by_file: HashMap<String, Vec<Segment>>,
    config: AppConfig,
    batch_size: usize,
    delay_ms: u64,
    max_texts: usize,
    cancel: CancellationToken,
    state_cancel: Option<Arc<Mutex<Option<CancellationToken>>>>,
) {
    tauri::async_runtime::spawn(async move {
        let (tx, mut rx) = mpsc::unbounded_channel::<TranslationEvent>();
        let worker_cancel = cancel.clone();
        let worker_jobs = jobs;
        let worker_handle = tokio::spawn(async move {
            process_jobs(
                &worker_jobs,
                provider.as_ref(),
                batch_size,
                delay_ms,
                max_texts,
                &worker_cancel,
                |ev| {
                    let _ = tx.send(ev);
                },
            )
            .await;
        });

        while let Some(ev) = rx.recv().await {
            match ev {
                TranslationEvent::Status { file_id, status } => {
                    let _ = app.emit(
                        "translation:status",
                        TranslationStatusPayload { file_id, status },
                    );
                }
                TranslationEvent::Result {
                    file_id,
                    segment_indices,
                    translated,
                } => {
                    let outcome = match segments_by_file.get(&file_id) {
                        Some(segs) => build_translated_filename(
                            &file_id,
                            segs,
                            &segment_indices,
                            &translated,
                            &config,
                        ),
                        None => Err("Missing parsed filename segments".to_string()),
                    };
                    match outcome {
                        Ok(built) => {
                            let _ = app.emit(
                                "translation:result",
                                TranslationResultPayload {
                                    file_id,
                                    raw_translated_stem: Some(built.raw_stem),
                                    translated_name: Some(built.safety.safe_name),
                                    full_path_len: Some(built.safety.full_path_len),
                                    path_still_too_long: Some(built.safety.path_still_too_long),
                                    notes: built.safety.notes,
                                    error: None,
                                },
                            );
                        }
                        Err(err) => {
                            let _ = app.emit(
                                "translation:result",
                                TranslationResultPayload {
                                    file_id,
                                    raw_translated_stem: None,
                                    translated_name: None,
                                    full_path_len: None,
                                    path_still_too_long: None,
                                    notes: Vec::new(),
                                    error: Some(err),
                                },
                            );
                        }
                    }
                }
                TranslationEvent::Error { file_id, message } => {
                    let _ = app.emit(
                        "translation:error",
                        TranslationErrorPayload { file_id, message },
                    );
                }
                TranslationEvent::Progress { done, total } => {
                    let _ = app.emit(
                        "translation:progress",
                        TranslationProgressPayload { done, total },
                    );
                }
                TranslationEvent::Eta { seconds } => {
                    let _ = app.emit("translation:eta", seconds);
                }
            }
        }

        let _ = worker_handle.await;
        if let Some(cancel_slot) = state_cancel {
            *cancel_slot.lock().await = None;
        }
        let _ = app.emit("translation:finished", ());
    });
}

#[tauri::command]
async fn start_translation(
    paths: Vec<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrepareTranslationResponse, String> {
    {
        let guard = state.active_translation_cancel.lock().await;
        if let Some(tok) = guard.as_ref() {
            if !tok.is_cancelled() {
                return Err("A translation batch is already running.".to_string());
            }
        }
    }

    let cfg = state.config.lock().await.clone();
    let provider: Arc<dyn TranslationProvider> = provider_from_config(&cfg)
        .map(Arc::from)
        .ok_or_else(|| "Configure an API key in Settings before translating.".to_string())?;

    let mut no_op_paths = Vec::new();
    let mut queued_rows = Vec::new();
    let mut jobs = Vec::new();
    let mut local_segments = HashMap::new();

    for fp in paths {
        let file_name = Path::new(&fp)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&fp)
            .to_string();
        let (stem, _) = split_ext(&file_name);
        let segs = parse_filename(stem);
        let cjk = collect_cjk(&segs);
        if cjk.is_empty() {
            no_op_paths.push(fp);
            continue;
        }
        local_segments.insert(fp.clone(), segs);
        queued_rows.push(QueuedRowDto {
            path: fp.clone(),
            original_name: file_name,
        });
        jobs.push(TranslationJob {
            file_id: fp,
            japanese_segments: cjk.iter().map(|(_, t)| t.clone()).collect(),
            segment_indices: cjk.iter().map(|(i, _)| *i).collect(),
        });
    }

    if jobs.is_empty() {
        return Ok(PrepareTranslationResponse {
            started: false,
            total_jobs: 0,
            no_op_paths,
            queued_rows,
        });
    }

    {
        let mut seg_store = state.segments.lock().await;
        for (k, v) in &local_segments {
            seg_store.insert(k.clone(), v.clone());
        }
    }

    let is_deepl = cfg.provider == "deepl";
    let batch_size = if is_deepl { 50 } else { 5 };
    let max_texts = if is_deepl { 50 } else { 20 };
    let delay_ms = cfg.batch_delay_ms;
    let total_jobs = jobs.len();
    let cancel = CancellationToken::new();
    *state.active_translation_cancel.lock().await = Some(cancel.clone());

    spawn_translation_task(
        app,
        provider,
        jobs,
        local_segments,
        cfg,
        batch_size,
        delay_ms,
        max_texts,
        cancel,
        Some(Arc::clone(&state.active_translation_cancel)),
    );

    Ok(PrepareTranslationResponse {
        started: true,
        total_jobs,
        no_op_paths,
        queued_rows,
    })
}

#[tauri::command]
async fn retry_single_file(
    path: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let cfg = state.config.lock().await.clone();
    let provider: Arc<dyn TranslationProvider> = provider_from_config(&cfg)
        .map(Arc::from)
        .ok_or_else(|| "Configure an API key in Settings before retrying.".to_string())?;

    let segs = {
        let mut seg_store = state.segments.lock().await;
        if let Some(existing) = seg_store.get(&path) {
            existing.clone()
        } else {
            let file_name = Path::new(&path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&path);
            let (stem, _) = split_ext(file_name);
            let parsed = parse_filename(stem);
            seg_store.insert(path.clone(), parsed.clone());
            parsed
        }
    };

    let cjk = collect_cjk(&segs);
    if cjk.is_empty() {
        return Ok(());
    }
    let mut local_segments = HashMap::new();
    local_segments.insert(path.clone(), segs);

    let job = TranslationJob {
        file_id: path,
        japanese_segments: cjk.iter().map(|(_, t)| t.clone()).collect(),
        segment_indices: cjk.iter().map(|(i, _)| *i).collect(),
    };

    spawn_translation_task(
        app,
        provider,
        vec![job],
        local_segments,
        cfg,
        1,
        0,
        50,
        CancellationToken::new(),
        None,
    );
    Ok(())
}

#[tauri::command]
fn validate_filename(filename: String) -> ValidateFilenameResult {
    match validate_manual_filename(&filename) {
        Ok(()) => ValidateFilenameResult {
            valid: true,
            reason: String::new(),
        },
        Err(reason) => ValidateFilenameResult {
            valid: false,
            reason,
        },
    }
}

#[tauri::command]
async fn trim_single_filename(
    filename: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let cfg = state.config.lock().await;
    Ok(trim_filename_for_preview(&filename, cfg.max_filename_chars))
}

#[tauri::command]
async fn trim_all_filenames(
    rows: Vec<TrimRowInput>,
    state: State<'_, AppState>,
) -> Result<HashMap<String, String>, String> {
    let cfg = state.config.lock().await;
    Ok(trim_all_for_preview(&rows, cfg.max_filename_chars))
}

pub fn apply_approved_renames_impl(
    pairs: &[ApplyPair],
    mode: &str,
    skip_missing: bool,
    config: &AppConfig,
    store: &SessionStore,
) -> ApplyRenamesResponse {
    if pairs.is_empty() {
        return ApplyRenamesResponse {
            kind: "empty".to_string(),
            messages: Vec::new(),
            results: Vec::new(),
            renamed_count: 0,
            failed_count: 0,
        };
    }

    let mut invalid = Vec::new();
    for p in pairs {
        if let Err(reason) = validate_manual_filename(&p.new_name) {
            invalid.push(format!("{:?}: {}", p.new_name, reason));
        }
    }
    if !invalid.is_empty() {
        return ApplyRenamesResponse {
            kind: "invalid_filenames".to_string(),
            messages: invalid,
            results: Vec::new(),
            renamed_count: 0,
            failed_count: 0,
        };
    }

    let mut renames: Vec<(PathBuf, PathBuf)> = pairs
        .iter()
        .map(|p| {
            let old = PathBuf::from(&p.old_path);
            let new = old
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .join(&p.new_name);
            (old, new)
        })
        .collect();

    let conflicts = check_conflicts(&renames);
    if !conflicts.is_empty() {
        return ApplyRenamesResponse {
            kind: "conflicts".to_string(),
            messages: vec![format!(
                "{} output names conflict. Resolve them before applying.",
                conflicts.len()
            )],
            results: Vec::new(),
            renamed_count: 0,
            failed_count: 0,
        };
    }

    let fs_conflicts = check_filesystem_conflicts(&renames);
    if !fs_conflicts.is_empty() {
        return ApplyRenamesResponse {
            kind: "filesystem_conflicts".to_string(),
            messages: vec![format!(
                "{} target filenames already exist on disk. Edit the translations to use unique names before applying.",
                fs_conflicts.len()
            )],
            results: Vec::new(),
            renamed_count: 0,
            failed_count: 0,
        };
    }

    let missing = check_missing_sources(&renames);
    if !missing.is_empty() {
        if !skip_missing {
            return ApplyRenamesResponse {
                kind: "missing_sources".to_string(),
                messages: vec![format!(
                    "{} source files not found. Skip and continue?",
                    missing.len()
                )],
                results: Vec::new(),
                renamed_count: 0,
                failed_count: 0,
            };
        }
        let missing_set: HashSet<PathBuf> = missing.into_iter().collect();
        renames.retain(|(o, _)| !missing_set.contains(o));
    }

    if renames.is_empty() {
        return ApplyRenamesResponse {
            kind: "empty".to_string(),
            messages: Vec::new(),
            results: Vec::new(),
            renamed_count: 0,
            failed_count: 0,
        };
    }

    let results = apply_renames(&renames);
    let renamed_count = results
        .iter()
        .filter(|r| r.status == RenameStatus::Renamed)
        .count();
    let failed_count = results
        .iter()
        .filter(|r| r.status == RenameStatus::Failed)
        .count();

    if renamed_count > 0 {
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
            provider: if mode == "issues" {
                "quick-fix".to_string()
            } else {
                config.provider.clone()
            },
            model: if mode != "issues" && config.provider == "openrouter" {
                Some(config.openrouter_model.clone())
            } else {
                None
            },
            source_dirs,
            files,
            stats: SessionStats {
                renamed: renamed_count,
                failed: failed_count,
            },
            reverted: None,
            extra: Default::default(),
        };
        let _ = store.save_session(&session);
    }

    ApplyRenamesResponse {
        kind: "applied".to_string(),
        messages: Vec::new(),
        results,
        renamed_count,
        failed_count,
    }
}

#[tauri::command]
async fn apply_approved_renames(
    pairs: Vec<ApplyPair>,
    mode: String,
    skip_missing: bool,
    state: State<'_, AppState>,
) -> Result<ApplyRenamesResponse, String> {
    let cfg = state.config.lock().await.clone();
    tokio::task::spawn_blocking(move || {
        apply_approved_renames_impl(&pairs, &mode, skip_missing, &cfg, &SessionStore::default())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_rename_sessions() -> Result<Vec<SessionSummaryDto>, String> {
    let store = SessionStore::default();
    let sessions = store.list_sessions().map_err(|e| e.to_string())?;
    Ok(sessions
        .into_iter()
        .map(|s| {
            let renamed_count = if s.data.stats.renamed > 0 || !s.data.files.is_empty() {
                s.data.stats.renamed.max(
                    s.data
                        .files
                        .iter()
                        .filter(|f| f.status == "renamed")
                        .count(),
                )
            } else {
                0
            };
            SessionSummaryDto {
                path: s.path.to_string_lossy().into_owned(),
                timestamp: s.data.timestamp,
                provider: s.data.provider,
                model: s.data.model,
                renamed_count,
                failed_count: s.data.stats.failed,
                reverted: s.data.reverted.unwrap_or(false),
            }
        })
        .collect())
}

pub fn inspect_session_impl(store: &SessionStore, path: &Path) -> Result<SessionInspectDto, String> {
    let data = store.load_session(path).map_err(|e| e.to_string())?;
    let renamed: Vec<&SessionFileEntry> =
        data.files.iter().filter(|f| f.status == "renamed").collect();

    let mut already_reverted = 0usize;
    let mut missing = 0usize;
    let mut blocked = 0usize;
    let mut revertible = 0usize;
    let mut all_entries = Vec::with_capacity(renamed.len());

    for entry in &renamed {
        if entry.revert_status.as_deref() == Some("reverted") {
            already_reverted += 1;
            all_entries.push(SessionInspectEntry {
                old_path: entry.old_path.clone(),
                new_path: entry.new_path.clone(),
                state: "reverted".to_string(),
            });
            continue;
        }
        let new_p = Path::new(&entry.new_path);
        let old_p = Path::new(&entry.old_path);
        if !new_p.exists() {
            missing += 1;
            all_entries.push(SessionInspectEntry {
                old_path: entry.old_path.clone(),
                new_path: entry.new_path.clone(),
                state: "missing".to_string(),
            });
        } else if old_p.exists() && norm_path(old_p) != norm_path(new_p) {
            blocked += 1;
            all_entries.push(SessionInspectEntry {
                old_path: entry.old_path.clone(),
                new_path: entry.new_path.clone(),
                state: "blocked".to_string(),
            });
        } else {
            revertible += 1;
            all_entries.push(SessionInspectEntry {
                old_path: entry.old_path.clone(),
                new_path: entry.new_path.clone(),
                state: "ready".to_string(),
            });
        }
    }

    let total_renamed = renamed.len();
    let truncated_count = all_entries.len().saturating_sub(300);
    all_entries.truncate(300);

    Ok(SessionInspectDto {
        path: path.to_string_lossy().into_owned(),
        timestamp: data.timestamp,
        provider: data.provider,
        total_renamed,
        already_reverted,
        missing,
        blocked,
        revertible,
        entries: all_entries,
        truncated_count,
    })
}

#[tauri::command]
fn inspect_session(session_path: String) -> Result<SessionInspectDto, String> {
    inspect_session_impl(&SessionStore::default(), Path::new(&session_path))
}

#[tauri::command]
fn revert_rename_session(session_path: String) -> Result<RevertSessionResponse, String> {
    let store = SessionStore::default();
    let path = Path::new(&session_path);
    let summary = store.revert_session(path).map_err(|e| e.to_string())?;
    let updated = store.load_session(path).map_err(|e| e.to_string())?;
    let reverted_pairs = updated
        .files
        .into_iter()
        .filter(|e| e.revert_status.as_deref() == Some("reverted"))
        .map(|e| RevertedPairDto {
            new_path: e.new_path,
            old_path: e.old_path,
        })
        .collect();

    Ok(RevertSessionResponse {
        reverted: summary.reverted,
        skipped: summary.skipped,
        failed: summary.failed,
        reverted_pairs,
    })
}

#[tauri::command]
async fn check_for_updates_cmd() -> Result<UpdateInfo, String> {
    check_for_update(APP_VERSION, GITHUB_OWNER, GITHUB_REPO, 10)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn download_update_cmd(
    update_info: UpdateInfo,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let cancel = CancellationToken::new();
    {
        let mut guard = state.active_update_cancel.lock().await;
        if let Some(prev) = guard.replace(cancel.clone()) {
            prev.cancel();
        }
    }

    let downloads_dir = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Downloads");

    let res = download_update(&update_info, &downloads_dir, 60, &cancel, |current, total| {
        let _ = app.emit("update:progress", UpdateProgressPayload { current, total });
    })
    .await;

    *state.active_update_cancel.lock().await = None;
    res.map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cancel_update_download(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(tok) = state.active_update_cancel.lock().await.take() {
        tok.cancel();
    }
    Ok(())
}

#[tauri::command]
fn open_folder_in_explorer(path: String) -> Result<(), String> {
    let target = Path::new(&path);
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("explorer");
        if target.is_file() {
            cmd.arg(format!("/select,{}", target.display()));
        } else {
            let dir = target.parent().unwrap_or(target);
            cmd.arg(dir);
        }
        cmd.spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        let _ = target;
    }
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String, app: AppHandle) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Unsupported URL scheme".to_string());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

#[cfg(windows)]
fn show_error_dialog(message: &str) {
    use std::ffi::OsStr;
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

    let msg: Vec<u16> = OsStr::new(message).encode_wide().chain(once(0)).collect();
    let title: Vec<u16> = OsStr::new("Folder File Renamer")
        .encode_wide()
        .chain(once(0))
        .collect();
    // SAFETY: null-terminated UTF-16 slices remain valid for the duration of MessageBoxW.
    unsafe {
        MessageBoxW(null_mut(), msg.as_ptr(), title.as_ptr(), MB_ICONERROR);
    }
}

#[cfg(not(windows))]
fn show_error_dialog(message: &str) {
    eprintln!("{message}");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(not(debug_assertions))]
    {
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            show_error_dialog(&format!("Unexpected startup error:\n{info}"));
            prev_hook(info);
        }));
    }

    let initial_config = AppConfig::load();
    let state = AppState {
        config: Mutex::new(initial_config),
        ..Default::default()
    };

    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
    }));

    if let Err(e) = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            get_app_info,
            get_config,
            save_config,
            preview_sanitize,
            test_deepl_connection,
            test_openrouter_connection,
            list_openrouter_models,
            scan_paths_cmd,
            cancel_active_tasks,
            audit_filenames,
            inspect_queued_files,
            set_length_limit,
            reformat_translated_names,
            start_translation,
            retry_single_file,
            validate_filename,
            trim_single_filename,
            trim_all_filenames,
            apply_approved_renames,
            list_rename_sessions,
            inspect_session,
            revert_rename_session,
            check_for_updates_cmd,
            download_update_cmd,
            cancel_update_download,
            open_folder_in_explorer,
            open_external_url,
        ])
        .run(tauri::generate_context!())
    {
        show_error_dialog(&format!("Failed to start Folder File Renamer:\n{e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn apply_approved_renames_checks_conflicts_missing_and_saves_session() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("sessions"));
        let f1 = dir.path().join("a.mp4");
        let f2 = dir.path().join("b.mp4");
        fs::write(&f1, "1").unwrap();
        fs::write(&f2, "2").unwrap();

        let dup = apply_approved_renames_impl(
            &[
                ApplyPair {
                    old_path: f1.to_string_lossy().into_owned(),
                    new_name: "same.mp4".into(),
                },
                ApplyPair {
                    old_path: f2.to_string_lossy().into_owned(),
                    new_name: "same.mp4".into(),
                },
            ],
            "translate",
            false,
            &AppConfig::default(),
            &store,
        );
        assert_eq!(dup.kind, "conflicts");

        let missing_res = apply_approved_renames_impl(
            &[
                ApplyPair {
                    old_path: dir.path().join("gone.mp4").to_string_lossy().into_owned(),
                    new_name: "x.mp4".into(),
                },
                ApplyPair {
                    old_path: f1.to_string_lossy().into_owned(),
                    new_name: "a_renamed.mp4".into(),
                },
            ],
            "issues",
            false,
            &AppConfig::default(),
            &store,
        );
        assert_eq!(missing_res.kind, "missing_sources");

        let applied = apply_approved_renames_impl(
            &[
                ApplyPair {
                    old_path: dir.path().join("gone.mp4").to_string_lossy().into_owned(),
                    new_name: "x.mp4".into(),
                },
                ApplyPair {
                    old_path: f1.to_string_lossy().into_owned(),
                    new_name: "a_renamed.mp4".into(),
                },
            ],
            "issues",
            true,
            &AppConfig::default(),
            &store,
        );
        assert_eq!(applied.kind, "applied");
        assert_eq!(applied.renamed_count, 1);
        assert!(dir.path().join("a_renamed.mp4").exists());

        let sessions = store.list_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].data.provider, "quick-fix");

        let inspected = inspect_session_impl(&store, &sessions[0].path).unwrap();
        assert_eq!(inspected.revertible, 1);
        assert_eq!(inspected.entries[0].state, "ready");
    }

    #[test]
    fn post_translation_safety_and_reformat_enforces_path_symbols_and_toggle() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("한국어_テスト_中文.mp4");
        let segs = parse_filename("한국어_テスト_中文");
        let cjk = collect_cjk(&segs);
        let translated: Vec<String> = cjk
            .iter()
            .map(|_| "The Mysterious Journey: of the Crystal Valley of Shadows?".to_string())
            .collect();
        let indices: Vec<usize> = cjk.iter().map(|(i, _)| *i).collect();

        let cfg = AppConfig {
            max_filename_chars: 100,
            ..Default::default()
        };
        let built = build_translated_filename(
            &file.to_string_lossy(),
            &segs,
            &indices,
            &translated,
            &cfg,
        )
        .unwrap();
        assert!(!built.safety.safe_name.contains(':'));
        assert!(!built.safety.safe_name.contains('?'));
        assert!(built.safety.safe_name.chars().count() < 100);
        assert!(built.safety.full_path_len < 260);

        let tighter = AppConfig {
            max_filename_chars: 40,
            ..Default::default()
        };
        let reformatted = reformat_translated_names_impl(
            &[ReformatItem {
                path: file.to_string_lossy().into_owned(),
                raw_translated_stem: built.raw_stem,
            }],
            &tighter,
        );
        assert!(reformatted[0].error.is_none());
        assert!(reformatted[0].translated_name.chars().count() < 40);
    }
}
