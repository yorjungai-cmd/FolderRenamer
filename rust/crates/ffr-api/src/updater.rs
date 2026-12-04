use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ffr_core::updater::{
    expected_sha256, is_newer_version, normalize_version, sha256_file, UpdateError, UpdateInfo,
    EXE_NAME_TEMPLATE, GITHUB_API_VERSION,
};
use futures_util::StreamExt;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

pub const GITHUB_API_BASE: &str = "https://api.github.com";

#[derive(Deserialize)]
struct GitHubRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: String,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Clone, Deserialize)]
struct GitHubAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn build_client(timeout_s: u64) -> Result<reqwest::Client, UpdateError> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_s.max(1)))
        .build()
        .map_err(|e| UpdateError::Message(e.to_string()))
}

pub async fn check_for_update(
    current_version: &str,
    owner: &str,
    repo: &str,
    timeout_s: u64,
) -> Result<UpdateInfo, UpdateError> {
    check_for_update_with_base_url(GITHUB_API_BASE, current_version, owner, repo, timeout_s).await
}

pub async fn check_for_update_with_base_url(
    base_url: &str,
    current_version: &str,
    owner: &str,
    repo: &str,
    timeout_s: u64,
) -> Result<UpdateInfo, UpdateError> {
    let client = build_client(timeout_s)?;
    let url = format!(
        "{}/repos/{owner}/{repo}/releases/latest",
        base_url.trim_end_matches('/')
    );
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", GITHUB_API_VERSION)
        .header("User-Agent", "FolderFileRenamer-Updater")
        .send()
        .await
        .map_err(|e| UpdateError::Message(e.to_string()))?;

    if resp.status().as_u16() == 404 {
        return Ok(UpdateInfo {
            current_version: current_version.to_string(),
            latest_version: current_version.to_string(),
            update_available: false,
            release_url: String::new(),
            asset_url: String::new(),
            asset_name: String::new(),
            asset_size: 0,
            notes: String::new(),
            checksum_url: String::new(),
            message: "No GitHub release is available yet.".to_string(),
        });
    }
    if !resp.status().is_success() {
        return Err(UpdateError::Message(format!("HTTP {}", resp.status().as_u16())));
    }

    let release: GitHubRelease = resp
        .json()
        .await
        .map_err(|e| UpdateError::Message(e.to_string()))?;
    let latest_version = normalize_version(&release.tag_name)?;
    let update_available = is_newer_version(&latest_version, current_version);
    let expected_asset_name = EXE_NAME_TEMPLATE.replace("{version}", &latest_version);

    let asset = release
        .assets
        .iter()
        .find(|a| a.name == expected_asset_name)
        .cloned();
    if update_available && asset.is_none() {
        return Err(UpdateError::Message(format!(
            "No Windows EXE asset named {expected_asset_name} was found in the latest release."
        )));
    }
    let checksum_name = format!("{expected_asset_name}.sha256");
    let checksum = release.assets.iter().find(|a| a.name == checksum_name);

    Ok(UpdateInfo {
        current_version: current_version.to_string(),
        latest_version,
        update_available,
        release_url: release.html_url,
        asset_url: asset
            .as_ref()
            .map(|a| a.browser_download_url.clone())
            .unwrap_or_default(),
        asset_name: asset.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
        asset_size: asset.as_ref().map(|a| a.size).unwrap_or(0),
        notes: release.body.unwrap_or_default(),
        checksum_url: checksum
            .map(|c| c.browser_download_url.clone())
            .unwrap_or_default(),
        message: if update_available {
            String::new()
        } else {
            "You are already running the latest version.".to_string()
        },
    })
}

pub async fn download_update<F>(
    update_info: &UpdateInfo,
    target_dir: &Path,
    timeout_s: u64,
    cancel: &CancellationToken,
    mut on_progress: F,
) -> Result<PathBuf, UpdateError>
where
    F: FnMut(u64, u64),
{
    if !update_info.update_available
        || update_info.asset_url.is_empty()
        || update_info.asset_name.is_empty()
    {
        return Err(UpdateError::Message(
            "No update asset is available to download.".to_string(),
        ));
    }
    if update_info.checksum_url.is_empty() {
        return Err(UpdateError::Message(
            "No SHA256 checksum asset is available for this update.".to_string(),
        ));
    }

    fs::create_dir_all(target_dir)?;
    let safe_name = Path::new(&update_info.asset_name)
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| UpdateError::Message("Invalid update asset filename.".to_string()))?;
    if safe_name.is_empty() || safe_name == "." || safe_name == ".." {
        return Err(UpdateError::Message("Invalid update asset filename.".to_string()));
    }

    let output = target_dir.join(safe_name);
    let temp = target_dir.join(format!("{safe_name}.download"));

    let result = async {
        let client = build_client(timeout_s)?;
        let resp = client
            .get(&update_info.asset_url)
            .send()
            .await
            .map_err(|e| UpdateError::Message(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(UpdateError::Message(format!(
                "HTTP {}",
                resp.status().as_u16()
            )));
        }
        let total = resp.content_length().unwrap_or(update_info.asset_size);
        let mut bytes_read = 0u64;
        let mut file = fs::File::create(&temp)?;
        let mut stream = resp.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            if cancel.is_cancelled() {
                return Err(UpdateError::Message("Update download cancelled.".to_string()));
            }
            let chunk = chunk_res.map_err(|e| UpdateError::Message(e.to_string()))?;
            if chunk.is_empty() {
                continue;
            }
            file.write_all(&chunk)?;
            bytes_read += chunk.len() as u64;
            on_progress(bytes_read, total);
        }
        file.flush()?;
        drop(file);

        if cancel.is_cancelled() {
            return Err(UpdateError::Message("Update download cancelled.".to_string()));
        }

        let checksum_resp = client
            .get(&update_info.checksum_url)
            .send()
            .await
            .map_err(|e| UpdateError::Message(e.to_string()))?;
        if !checksum_resp.status().is_success() {
            return Err(UpdateError::Message(format!(
                "HTTP {}",
                checksum_resp.status().as_u16()
            )));
        }
        let checksum_text = checksum_resp
            .text()
            .await
            .map_err(|e| UpdateError::Message(e.to_string()))?;
        let expected = expected_sha256(&checksum_text)?;
        let actual = sha256_file(&temp)?;
        if actual != expected {
            return Err(UpdateError::Message(
                "Checksum verification failed.".to_string(),
            ));
        }

        fs::rename(&temp, &output)?;
        Ok(output.clone())
    }
    .await;

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn check_for_update_variants() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/yorjungai-cmd/FolderRenamer/releases/latest"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "tag_name": "v0.2.0",
                "html_url": "https://github.com/yorjungai-cmd/FolderRenamer/releases/tag/v0.2.0",
                "body": "Release notes",
                "assets": [
                    {"name": "FolderFileRenamer-v0.2.0.exe", "browser_download_url": "https://example.test/app.exe", "size": 1234},
                    {"name": "FolderFileRenamer-v0.2.0.exe.sha256", "browser_download_url": "https://example.test/app.exe.sha256", "size": 80}
                ]
            })))
            .mount(&server)
            .await;

        let info = check_for_update_with_base_url(
            &server.uri(),
            "0.1.0",
            "yorjungai-cmd",
            "FolderRenamer",
            10,
        )
        .await
        .unwrap();
        assert!(info.update_available);
        assert_eq!(info.latest_version, "0.2.0");
        assert_eq!(info.asset_name, "FolderFileRenamer-v0.2.0.exe");

        // Missing asset
        let missing_server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/yorjungai-cmd/FolderRenamer/releases/latest"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "tag_name": "v0.2.0",
                "html_url": "https://example.test",
                "assets": [{"name": "source.zip", "browser_download_url": "x", "size": 1}]
            })))
            .mount(&missing_server)
            .await;
        let err = check_for_update_with_base_url(
            &missing_server.uri(),
            "0.1.0",
            "yorjungai-cmd",
            "FolderRenamer",
            10,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("No Windows EXE asset"));

        // 404 no release
        let empty_server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/yorjungai-cmd/FolderRenamer/releases/latest"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&empty_server)
            .await;
        let none = check_for_update_with_base_url(
            &empty_server.uri(),
            "0.1.0",
            "yorjungai-cmd",
            "FolderRenamer",
            10,
        )
        .await
        .unwrap();
        assert!(!none.update_available);
        assert_eq!(none.message, "No GitHub release is available yet.");
    }

    #[tokio::test]
    async fn download_update_verifies_sha256_and_cancel() {
        let server = MockServer::start().await;
        let payload = b"new exe bytes";
        let digest = "859246c23ce49267759d2993722cf5732aa5df30ab8c01eb4b965aafad4669ed";

        Mock::given(method("GET"))
            .and(path("/app.exe"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(payload.as_slice()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/app.exe.sha256"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(format!("{digest}  FolderFileRenamer-v0.2.0.exe\n")),
            )
            .mount(&server)
            .await;

        let info = UpdateInfo {
            current_version: "0.1.0".into(),
            latest_version: "0.2.0".into(),
            update_available: true,
            release_url: "https://example.test/release".into(),
            asset_url: format!("{}/app.exe", server.uri()),
            asset_name: "FolderFileRenamer-v0.2.0.exe".into(),
            asset_size: payload.len() as u64,
            notes: String::new(),
            checksum_url: format!("{}/app.exe.sha256", server.uri()),
            message: String::new(),
        };

        let dir = tempdir().unwrap();
        let downloaded = download_update(
            &info,
            dir.path(),
            10,
            &CancellationToken::new(),
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(downloaded, dir.path().join("FolderFileRenamer-v0.2.0.exe"));
        assert_eq!(fs::read(&downloaded).unwrap(), payload);

        // Mismatch does not clobber existing
        let bad_server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/app.exe"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"corrupt".as_slice()))
            .mount(&bad_server)
            .await;
        Mock::given(method("GET"))
            .and(path("/app.exe.sha256"))
            .respond_with(ResponseTemplate::new(200).set_body_string("0".repeat(64)))
            .mount(&bad_server)
            .await;
        let bad_info = UpdateInfo {
            asset_url: format!("{}/app.exe", bad_server.uri()),
            checksum_url: format!("{}/app.exe.sha256", bad_server.uri()),
            ..info.clone()
        };
        let err = download_update(
            &bad_info,
            dir.path(),
            10,
            &CancellationToken::new(),
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("Checksum verification failed"));
        assert_eq!(fs::read(&downloaded).unwrap(), payload);
        assert!(!dir.path().join("FolderFileRenamer-v0.2.0.exe.download").exists());

        // Cancel flag
        let dir2 = tempdir().unwrap();
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        let err_cancel = download_update(&info, dir2.path(), 10, &cancelled, |_, _| {})
            .await
            .unwrap_err();
        assert!(err_cancel.to_string().contains("cancelled"));
        assert!(!dir2.path().join("FolderFileRenamer-v0.2.0.exe").exists());
    }
}
