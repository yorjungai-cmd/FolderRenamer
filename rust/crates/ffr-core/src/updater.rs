use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const GITHUB_API_VERSION: &str = "2022-11-28";
pub const EXE_NAME_TEMPLATE: &str = "FolderFileRenamer-v{version}.exe";

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("{0}")]
    Message(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub asset_url: String,
    pub asset_name: String,
    pub asset_size: u64,
    pub notes: String,
    pub checksum_url: String,
    pub message: String,
}

fn version_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^v?(\d+)\.(\d+)\.(\d+)$").expect("valid version regex"))
}

fn sha256_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b[a-fA-F0-9]{64}\b").expect("valid sha256 regex"))
}

pub fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let caps = version_re().captures(version.trim())?;
    let major = caps.get(1)?.as_str().parse().ok()?;
    let minor = caps.get(2)?.as_str().parse().ok()?;
    let patch = caps.get(3)?.as_str().parse().ok()?;
    Some((major, minor, patch))
}

pub fn normalize_version(version: &str) -> Result<String, UpdateError> {
    let (major, minor, patch) = parse_version(version)
        .ok_or_else(|| UpdateError::Message(format!("Invalid version tag: {version}")))?;
    Ok(format!("{major}.{minor}.{patch}"))
}

pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(cand), Some(curr)) => cand > curr,
        _ => false,
    }
}

pub fn expected_sha256(checksum_text: &str) -> Result<String, UpdateError> {
    let m = sha256_re().find(checksum_text).ok_or_else(|| {
        UpdateError::Message("Checksum file does not contain a valid SHA256 digest.".to_string())
    })?;
    Ok(m.as_str().to_lowercase())
}

pub fn sha256_file(path: &Path) -> Result<String, UpdateError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn version_comparison_matches_python() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("latest", "0.1.0"));
        assert_eq!(normalize_version("v0.2.14").unwrap(), "0.2.14");
    }

    #[test]
    fn sha256_helpers() {
        let digest = "859246c23ce49267759d2993722cf5732aa5df30ab8c01eb4b965aafad4669ed";
        assert_eq!(
            expected_sha256(&format!("{digest}  FolderFileRenamer-v0.2.0.exe\n")).unwrap(),
            digest
        );
        let dir = tempdir().unwrap();
        let file = dir.path().join("payload.bin");
        std::fs::write(&file, b"new exe bytes").unwrap();
        assert_eq!(sha256_file(&file).unwrap(), digest);
    }
}
