use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

pub const CONFIG_VERSION: u32 = 2;
pub const VIDEO_EXTENSIONS: &[&str] = &[
    ".mp4", ".mkv", ".avi", ".ts", ".wmv", ".flv", ".mov", ".iso", ".m2ts",
];
pub const DEFAULT_EXTRA_EXTENSIONS: &[&str] = &[".cbz", ".cbr"];
pub const DEFAULT_OPENROUTER_MODEL: &str = "google/gemini-2.5-flash";

const DPAPI_PREFIX: &str = "dpapi:";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub fn default_video_extensions() -> Vec<String> {
    VIDEO_EXTENSIONS.iter().map(|s| (*s).to_string()).collect()
}

pub fn default_file_extensions() -> Vec<String> {
    VIDEO_EXTENSIONS
        .iter()
        .chain(DEFAULT_EXTRA_EXTENSIONS.iter())
        .map(|s| (*s).to_string())
        .collect()
}

pub fn default_config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("FolderFileRenamer")
}

pub fn default_config_file() -> PathBuf {
    default_config_dir().join("config.json")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SanitizationConfig {
    pub remove_illegal: bool,
    pub remove_emoji: bool,
    pub strip_dots_spaces: bool,
    pub normalize_fullwidth: bool,
    pub remove_control_chars: bool,
    pub collapse_spaces: bool,
    pub strip_leading_symbols: bool,
    pub remove_foreign_symbols: bool,
    pub remove_ad_phrases: bool,
    pub replacement_char: String,
}

impl Default for SanitizationConfig {
    fn default() -> Self {
        Self {
            remove_illegal: true,
            remove_emoji: true,
            strip_dots_spaces: true,
            normalize_fullwidth: true,
            remove_control_chars: false,
            collapse_spaces: false,
            strip_leading_symbols: false,
            remove_foreign_symbols: false,
            remove_ad_phrases: true,
            replacement_char: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickFixConfig {
    pub fix_long_names: bool,
    pub fix_trailing_dots_spaces: bool,
    pub fix_hidden_leading_dot: bool,
    pub fix_reserved_names: bool,
    pub fix_illegal_chars: bool,
    pub fix_unreadable_chars: bool,
    pub fix_emoji: bool,
    pub fix_fullwidth: bool,
    pub fix_repeated_spaces: bool,
    pub remove_trailing_tags: bool,
    pub fix_leading_symbols: bool,
    pub fix_foreign_symbols: bool,
    pub fix_ad_phrases: bool,
    /// User words/characters removed from every name (literal, case-insensitive).
    /// This and the prefix/suffix live only while the app runs: never saved to disk.
    pub remove_words: Vec<String>,
    /// Text added before / after every file stem (folders are left alone).
    pub add_prefix: String,
    pub add_suffix: String,
}

impl Default for QuickFixConfig {
    fn default() -> Self {
        Self {
            fix_long_names: true,
            fix_trailing_dots_spaces: true,
            fix_hidden_leading_dot: true,
            fix_reserved_names: true,
            fix_illegal_chars: true,
            fix_unreadable_chars: true,
            fix_emoji: true,
            fix_fullwidth: true,
            fix_repeated_spaces: true,
            remove_trailing_tags: false,
            fix_leading_symbols: false,
            fix_foreign_symbols: false,
            fix_ad_phrases: true,
            remove_words: Vec::new(),
            add_prefix: String::new(),
            add_suffix: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub config_version: u32,
    pub provider: String,
    pub deepl_key: String,
    pub openrouter_key: String,
    pub openrouter_model: String,
    pub batch_delay_ms: u64,
    pub request_timeout_s: u64,
    pub file_extensions: Vec<String>,
    pub scan_subdirectories: bool,
    pub rename_folders: bool,
    pub max_filename_chars: usize,
    pub sanitization: SanitizationConfig,
    pub quick_fix: QuickFixConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            provider: "deepl".to_string(),
            deepl_key: String::new(),
            openrouter_key: String::new(),
            openrouter_model: DEFAULT_OPENROUTER_MODEL.to_string(),
            batch_delay_ms: 200,
            request_timeout_s: 30,
            file_extensions: default_file_extensions(),
            scan_subdirectories: true,
            rename_folders: true,
            max_filename_chars: 0,
            sanitization: SanitizationConfig::default(),
            quick_fix: QuickFixConfig::default(),
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        Self::load_from(&default_config_file())
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        self.save_to(&default_config_file())
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw_text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw_text) else {
            return Self::default();
        };

        let raw_version = map
            .get("config_version")
            .and_then(|v| v.as_i64())
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(1);

        let mut cfg = Self::default();
        if let Some(v) = get_string(&map, "provider") {
            cfg.provider = v;
        }
        if let Some(v) = get_string(&map, "deepl_key") {
            cfg.deepl_key = unprotect_secret(&v);
        }
        if let Some(v) = get_string(&map, "openrouter_key") {
            cfg.openrouter_key = unprotect_secret(&v);
        }
        if let Some(v) = get_string(&map, "openrouter_model") {
            cfg.openrouter_model = v;
        }
        if let Some(v) = map.get("batch_delay_ms").and_then(|v| v.as_u64()) {
            cfg.batch_delay_ms = v;
        }
        if let Some(v) = map.get("request_timeout_s").and_then(|v| v.as_u64()) {
            cfg.request_timeout_s = v;
        }
        if let Some(arr) = map.get("file_extensions").and_then(|v| v.as_array()) {
            let exts: Option<Vec<String>> = arr
                .iter()
                .map(|item| item.as_str().map(str::to_string))
                .collect();
            if let Some(list) = exts {
                cfg.file_extensions = list;
            }
        }
        if let Some(v) = map.get("scan_subdirectories").and_then(|v| v.as_bool()) {
            cfg.scan_subdirectories = v;
        }
        if let Some(v) = map.get("rename_folders").and_then(|v| v.as_bool()) {
            cfg.rename_folders = v;
        }
        if let Some(v) = map
            .get("max_filename_chars")
            .and_then(|v| v.as_u64())
            .and_then(|v| usize::try_from(v).ok())
        {
            cfg.max_filename_chars = v;
        }
        if let Some(Value::Object(san_map)) = map.get("sanitization") {
            cfg.sanitization = parse_sanitization(san_map);
        }
        if let Some(Value::Object(qf_map)) = map.get("quick_fix") {
            cfg.quick_fix = parse_quick_fix(qf_map);
        }

        if raw_version < 2 && cfg.file_extensions == default_video_extensions() {
            cfg.file_extensions = default_file_extensions();
        }
        cfg.config_version = CONFIG_VERSION;
        cfg
    }

    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let mut payload = self.clone();
        payload.config_version = CONFIG_VERSION;
        payload.deepl_key = protect_secret(&self.deepl_key);
        payload.openrouter_key = protect_secret(&self.openrouter_key);
        payload.quick_fix.remove_words.clear();
        payload.quick_fix.add_prefix.clear();
        payload.quick_fix.add_suffix.clear();

        let serialized = serde_json::to_string_pretty(&payload)?;
        let tmp_name = format!(
            "{}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config.json")
        );
        let tmp_path = path.with_file_name(tmp_name);
        fs::write(&tmp_path, serialized)?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    }
}

fn get_string(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

fn parse_sanitization(map: &Map<String, Value>) -> SanitizationConfig {
    let mut cfg = SanitizationConfig::default();
    if let Some(v) = map.get("remove_illegal").and_then(|v| v.as_bool()) {
        cfg.remove_illegal = v;
    }
    if let Some(v) = map.get("remove_emoji").and_then(|v| v.as_bool()) {
        cfg.remove_emoji = v;
    }
    if let Some(v) = map.get("strip_dots_spaces").and_then(|v| v.as_bool()) {
        cfg.strip_dots_spaces = v;
    }
    if let Some(v) = map.get("normalize_fullwidth").and_then(|v| v.as_bool()) {
        cfg.normalize_fullwidth = v;
    }
    if let Some(v) = map.get("remove_control_chars").and_then(|v| v.as_bool()) {
        cfg.remove_control_chars = v;
    }
    if let Some(v) = map.get("collapse_spaces").and_then(|v| v.as_bool()) {
        cfg.collapse_spaces = v;
    }
    if let Some(v) = map.get("strip_leading_symbols").and_then(|v| v.as_bool()) {
        cfg.strip_leading_symbols = v;
    }
    if let Some(v) = map.get("remove_foreign_symbols").and_then(|v| v.as_bool()) {
        cfg.remove_foreign_symbols = v;
    }
    if let Some(v) = map.get("remove_ad_phrases").and_then(|v| v.as_bool()) {
        cfg.remove_ad_phrases = v;
    }
    if let Some(v) = get_string(map, "replacement_char") {
        cfg.replacement_char = v;
    }
    cfg
}

fn parse_quick_fix(map: &Map<String, Value>) -> QuickFixConfig {
    let mut cfg = QuickFixConfig::default();
    if let Some(v) = map.get("fix_long_names").and_then(|v| v.as_bool()) {
        cfg.fix_long_names = v;
    }
    if let Some(v) = map.get("fix_trailing_dots_spaces").and_then(|v| v.as_bool()) {
        cfg.fix_trailing_dots_spaces = v;
    }
    if let Some(v) = map.get("fix_hidden_leading_dot").and_then(|v| v.as_bool()) {
        cfg.fix_hidden_leading_dot = v;
    }
    if let Some(v) = map.get("fix_reserved_names").and_then(|v| v.as_bool()) {
        cfg.fix_reserved_names = v;
    }
    if let Some(v) = map.get("fix_illegal_chars").and_then(|v| v.as_bool()) {
        cfg.fix_illegal_chars = v;
    }
    if let Some(v) = map.get("fix_unreadable_chars").and_then(|v| v.as_bool()) {
        cfg.fix_unreadable_chars = v;
    }
    if let Some(v) = map.get("fix_emoji").and_then(|v| v.as_bool()) {
        cfg.fix_emoji = v;
    }
    if let Some(v) = map.get("fix_fullwidth").and_then(|v| v.as_bool()) {
        cfg.fix_fullwidth = v;
    }
    if let Some(v) = map.get("fix_repeated_spaces").and_then(|v| v.as_bool()) {
        cfg.fix_repeated_spaces = v;
    }
    if let Some(v) = map.get("remove_trailing_tags").and_then(|v| v.as_bool()) {
        cfg.remove_trailing_tags = v;
    }
    if let Some(v) = map.get("fix_leading_symbols").and_then(|v| v.as_bool()) {
        cfg.fix_leading_symbols = v;
    }
    if let Some(v) = map.get("fix_foreign_symbols").and_then(|v| v.as_bool()) {
        cfg.fix_foreign_symbols = v;
    }
    if let Some(v) = map.get("fix_ad_phrases").and_then(|v| v.as_bool()) {
        cfg.fix_ad_phrases = v;
    }
    cfg
}

#[cfg(windows)]
pub fn protect_secret(value: &str) -> String {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    if value.is_empty() || value.starts_with(DPAPI_PREFIX) {
        return value.to_string();
    }
    let raw = value.as_bytes();
    let Ok(len) = u32::try_from(raw.len()) else {
        return value.to_string();
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: len,
        pbData: raw.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: `in_blob` points to valid UTF-8 bytes for `raw.len()`; `out_blob` is initialized
    // and freed via `LocalFree` when `CryptProtectData` returns non-zero.
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            null(),
            null(),
            null_mut(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return value.to_string();
    }
    let result = unsafe {
        let encrypted = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let encoded = BASE64_STANDARD.encode(encrypted);
        LocalFree(out_blob.pbData as _);
        format!("{DPAPI_PREFIX}{encoded}")
    };
    result
}

#[cfg(not(windows))]
pub fn protect_secret(value: &str) -> String {
    value.to_string()
}

#[cfg(windows)]
pub fn unprotect_secret(value: &str) -> String {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    if value.is_empty() {
        return String::new();
    }
    let Some(b64) = value.strip_prefix(DPAPI_PREFIX) else {
        return value.to_string();
    };
    let Ok(raw) = BASE64_STANDARD.decode(b64) else {
        return String::new();
    };
    let Ok(len) = u32::try_from(raw.len()) else {
        return String::new();
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: len,
        pbData: raw.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: `in_blob` points to decoded cipher bytes; `out_blob` is freed via `LocalFree`.
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            null_mut(),
            null(),
            null_mut(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return String::new();
    }
    unsafe {
        let decrypted = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let text = String::from_utf8(decrypted.to_vec()).unwrap_or_default();
        LocalFree(out_blob.pbData as _);
        text
    }
}

#[cfg(not(windows))]
pub fn unprotect_secret(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    if value.starts_with(DPAPI_PREFIX) {
        return String::new();
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn default_config_matches_v2_defaults() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.provider, "deepl");
        assert_eq!(cfg.batch_delay_ms, 200);
        assert!(cfg.sanitization.remove_illegal);
        assert!(cfg.sanitization.remove_emoji);
        assert!(cfg.file_extensions.contains(&".mp4".to_string()));
        assert!(cfg.file_extensions.contains(&".cbz".to_string()));
        assert!(cfg.file_extensions.contains(&".cbr".to_string()));
    }

    #[test]
    fn load_migrates_old_default_file_extensions() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let payload = serde_json::json!({ "file_extensions": default_video_extensions() });
        fs::write(&path, payload.to_string()).unwrap();

        let cfg = AppConfig::load_from(&path);
        assert!(cfg.file_extensions.contains(&".cbz".to_string()));
        assert!(cfg.file_extensions.contains(&".cbr".to_string()));
    }

    #[test]
    fn load_preserves_custom_file_extensions() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, r#"{"file_extensions": [".mp4"]}"#).unwrap();

        let cfg = AppConfig::load_from(&path);
        assert_eq!(cfg.file_extensions, vec![".mp4"]);
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut cfg = AppConfig {
            deepl_key: "test-key".to_string(),
            ..Default::default()
        };
        cfg.quick_fix.remove_trailing_tags = true;
        cfg.quick_fix.fix_emoji = false;
        cfg.save_to(&path).unwrap();

        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded.deepl_key, "test-key");
        assert!(loaded.quick_fix.remove_trailing_tags);
        assert!(!loaded.quick_fix.fix_emoji);
    }

    #[test]
    fn one_session_options_are_never_saved_or_loaded() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut cfg = AppConfig::default();
        cfg.quick_fix.remove_words = vec!["[SAMPLE]".into()];
        cfg.quick_fix.add_prefix = "Taxi_".into();
        cfg.quick_fix.add_suffix = "_EN".into();
        cfg.save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("Taxi_") && !text.contains("SAMPLE") && !text.contains("_EN"));

        // Values left in an older config file are ignored too.
        fs::write(&path, r#"{"quick_fix": {"add_prefix": "Old_", "remove_words": ["x"]}}"#).unwrap();
        let loaded = AppConfig::load_from(&path);
        assert!(loaded.quick_fix.add_prefix.is_empty());
        assert!(loaded.quick_fix.remove_words.is_empty());
    }

    #[test]
    fn load_returns_default_on_missing_and_corrupt_file() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("nonexistent.json");
        assert_eq!(AppConfig::load_from(&missing).provider, "deepl");

        let corrupt = dir.path().join("corrupt.json");
        fs::write(&corrupt, "not json").unwrap();
        assert_eq!(AppConfig::load_from(&corrupt).provider, "deepl");
    }

    #[test]
    fn v2_config_preserves_video_only_extensions() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let payload = serde_json::json!({
            "config_version": CONFIG_VERSION,
            "file_extensions": default_video_extensions(),
        });
        fs::write(&path, payload.to_string()).unwrap();

        let cfg = AppConfig::load_from(&path);
        assert_eq!(cfg.file_extensions, default_video_extensions());
    }

    #[test]
    fn dpapi_protects_keys_on_windows_and_reads_legacy_plaintext() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(
            &path,
            r#"{"deepl_key": "legacy-plain:fx", "sanitization": null, "quick_fix": null}"#,
        )
        .unwrap();

        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded.deepl_key, "legacy-plain:fx");
        loaded.save_to(&path).unwrap();

        let raw_text = fs::read_to_string(&path).unwrap();
        if cfg!(windows) {
            assert!(!raw_text.contains("legacy-plain:fx"));
            assert!(raw_text.contains("dpapi:"));
        }
        let reloaded = AppConfig::load_from(&path);
        assert_eq!(reloaded.deepl_key, "legacy-plain:fx");
    }
}
