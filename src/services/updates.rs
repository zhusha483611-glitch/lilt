//! GitHub Release update checks, ported from `src/services/githubUpdate.ts`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(not(target_arch = "wasm32"))]
use crate::error::AppError;
use crate::error::AppResult;
use crate::services::{APP_VERSION, GITHUB_REPO};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubUpdateInfo {
    pub has_update: bool,
    pub latest_version: String,
    pub release_notes: Vec<String>,
    pub download_url: String,
    pub release_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct GithubRelease {
    #[serde(default)]
    tag_name: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GithubReleaseAsset>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct GithubReleaseAsset {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    browser_download_url: Option<String>,
}

fn normalize_version(value: &str) -> String {
    let trimmed = value.trim();
    trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed)
        .to_owned()
}

fn parse_version_parts(value: &str) -> Vec<u64> {
    let normalized = normalize_version(value);
    let digits: String = normalized
        .chars()
        .skip_while(|character| !character.is_ascii_digit())
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    let parts: Vec<u64> = digits
        .split('.')
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .collect();
    if parts.is_empty() { vec![0] } else { parts }
}

/// Compare two versions the same way `compareVersions` does.  Returns a
/// negative number when `left < right`, zero when equal, positive otherwise.
pub fn compare_versions(left: &str, right: &str) -> i64 {
    let a = parse_version_parts(left);
    let b = parse_version_parts(right);
    let length = a.len().max(b.len());
    for index in 0..length {
        let left_part = a.get(index).copied().unwrap_or(0) as i64;
        let right_part = b.get(index).copied().unwrap_or(0) as i64;
        if left_part != right_part {
            return left_part - right_part;
        }
    }
    0
}

fn parse_release_notes(body: Option<&str>) -> Vec<String> {
    let notes: Vec<String> = body
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(30)
        .map(str::to_owned)
        .collect();
    if notes.is_empty() {
        vec!["查看 GitHub Release 获取更新内容。".to_owned()]
    } else {
        notes
    }
}

/// Asset hints for a platform.  Mirrors `getPlatformAssetHints`.
pub fn platform_asset_hints(platform: &str) -> Vec<&'static str> {
    match platform {
        "macos" | "darwin" => vec!["arm64.dmg", "x64.dmg", ".dmg", ".zip"],
        "linux" => vec![".appimage", ".deb"],
        _ => vec![".exe"],
    }
}

fn pick_download_url(release: &GithubRelease, platform: &str) -> String {
    let hints = platform_asset_hints(platform);
    for hint in hints {
        if let Some(matched) = release.assets.iter().find(|asset| {
            asset
                .name
                .as_deref()
                .is_some_and(|name| name.to_ascii_lowercase().contains(hint))
                && asset
                    .browser_download_url
                    .as_deref()
                    .is_some_and(|url| !url.is_empty())
        }) && let Some(url) = &matched.browser_download_url
        {
            return url.clone();
        }
    }
    release
        .assets
        .iter()
        .find_map(|asset| {
            asset
                .browser_download_url
                .clone()
                .filter(|url| !url.is_empty())
        })
        .or_else(|| release.html_url.clone().filter(|url| !url.is_empty()))
        .unwrap_or_else(|| format!("https://github.com/{GITHUB_REPO}/releases"))
}

/// Map a parsed GitHub release JSON object into update info.  Pure function so
/// the mapping can be exercised without network access.
pub fn map_release_info(
    release: &Value,
    current_version: &str,
    platform: &str,
) -> GithubUpdateInfo {
    let release: GithubRelease = serde_json::from_value(release.clone()).unwrap_or_default();
    let latest_version = normalize_version(
        release
            .tag_name
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .or(release.name.as_deref())
            .unwrap_or_default(),
    );
    let release_url = release
        .html_url
        .clone()
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| format!("https://github.com/{GITHUB_REPO}/releases"));
    if latest_version.is_empty() {
        return GithubUpdateInfo {
            has_update: false,
            latest_version: current_version.to_owned(),
            release_notes: Vec::new(),
            download_url: release_url.clone(),
            release_url,
            published_at: release.published_at,
        };
    }
    GithubUpdateInfo {
        has_update: compare_versions(&latest_version, current_version) > 0,
        latest_version,
        release_notes: parse_release_notes(release.body.as_deref()),
        download_url: pick_download_url(&release, platform),
        release_url,
        published_at: release.published_at,
    }
}

/// Fetch and parse the latest release.  Network failure is returned so the
/// startup caller can log and keep the current version.
#[cfg(not(target_arch = "wasm32"))]
pub async fn check_github_update(
    current_version: &str,
    platform: &str,
) -> AppResult<GithubUpdateInfo> {
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let request = crate::music_api::http::HttpRequest::get(url)
        .header("accept", "application/vnd.github+json")
        .header("user-agent", "lilt-music");
    let response = crate::music_api::http::request(request).await?;
    let value: Value = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(format!("GitHub Release 检查失败：{error}")))?;
    Ok(map_release_info(&value, current_version, platform))
}

/// Web build: fetch through the browser instead of the native client.
#[cfg(target_arch = "wasm32")]
pub async fn check_github_update(
    current_version: &str,
    platform: &str,
) -> AppResult<GithubUpdateInfo> {
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let value = crate::music_api::fetch_browser_json(&url).await?;
    Ok(map_release_info(&value, current_version, platform))
}

pub async fn check_current_update() -> AppResult<GithubUpdateInfo> {
    check_github_update(APP_VERSION, std::env::consts::OS).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_numerically_and_ignore_a_v_prefix() {
        assert!(compare_versions("1.3.9", "1.3.8") > 0);
        assert_eq!(compare_versions("v1.3.8", "1.3.8"), 0);
        assert!(compare_versions("1.3.7", "1.3.8") < 0);
        assert!(compare_versions("1.4", "1.3.9") > 0);
        assert!(compare_versions("2.0.0", "1.9.9") > 0);
        assert!(compare_versions("", "1.0") <= 0);
    }

    #[test]
    fn release_mapping_selects_platform_asset_and_notes() {
        let release = serde_json::json!({
            "tag_name": "v1.4.0",
            "body": "fix one\n\nnew feature",
            "html_url": "https://github.com/zhusha483611-glitch/lilt/releases/tag/v1.4.0",
            "published_at": "2026-12-01T00:00:00Z",
            "assets": [
                {"name": "Lilt-Setup-1.4.0.exe", "browser_download_url": "https://example.test/setup.exe"},
                {"name": "Lilt-1.4.0.AppImage", "browser_download_url": "https://example.test/app.AppImage"}
            ]
        });
        let linux = map_release_info(&release, "1.3.8", "linux");
        assert!(linux.has_update);
        assert_eq!(linux.latest_version, "1.4.0");
        assert_eq!(linux.download_url, "https://example.test/app.AppImage");
        assert_eq!(linux.release_notes, vec!["fix one", "new feature"]);
        assert_eq!(linux.published_at.as_deref(), Some("2026-12-01T00:00:00Z"));

        let windows = map_release_info(&release, "1.3.8", "windows");
        assert_eq!(windows.download_url, "https://example.test/setup.exe");
    }

    #[test]
    fn no_newer_version_and_missing_assets_fall_back_to_release_page() {
        let release = serde_json::json!({
            "tag_name": "v1.3.8",
            "html_url": "https://example.test/release",
            "assets": []
        });
        let info = map_release_info(&release, "1.3.8", "linux");
        assert!(!info.has_update);
        assert_eq!(info.download_url, "https://example.test/release");
        assert_eq!(
            info.release_notes,
            vec!["查看 GitHub Release 获取更新内容。"]
        );

        let missing_version = map_release_info(&serde_json::json!({}), "1.3.8", "linux");
        assert!(!missing_version.has_update);
        assert_eq!(missing_version.latest_version, "1.3.8");
        assert!(missing_version.release_notes.is_empty());
    }
}
