//! GitHub Issue comment announcements, ported from
//! `src/services/githubAnnouncement.ts`.
//!
//! Only comments authored by the configured login are announcements.  They are
//! sorted newest-first, and a dismissed fingerprint (`id:updatedAt`) is kept in
//! localStorage/native storage under `sollin-dismissed-github-announcement`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::services::{
    GITHUB_ANNOUNCEMENT_AUTHOR, GITHUB_ANNOUNCEMENT_ISSUE_NUMBER, GITHUB_ANNOUNCEMENT_REPO,
};

pub const GITHUB_ANNOUNCEMENT_STORAGE_KEY: &str = "sollin-dismissed-github-announcement";
/// The first page is always fetched and at most nine of the newest pages are
/// added to it.  This keeps startup bounded even when the issue has a long
/// comment history.
pub const MAX_COMMENT_PAGES: u64 = 10;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubAnnouncement {
    pub id: String,
    pub body: String,
    pub html_url: String,
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

impl GithubAnnouncement {
    /// Stable fingerprint used to record a dismissal.
    pub fn fingerprint(&self) -> String {
        format!(
            "{}:{}",
            self.id,
            self.updated_at
                .as_deref()
                .filter(|value| !value.is_empty())
                .or(self.created_at.as_deref())
                .unwrap_or_default()
        )
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
struct GithubIssueComment {
    #[serde(default)]
    id: Option<f64>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    user: Option<GithubCommentUser>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct GithubCommentUser {
    #[serde(default)]
    login: Option<String>,
}

fn normalize_login(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

/// Parse the `rel="last"` page number from a GitHub `Link` header.
pub fn parse_last_page(link_header: Option<&str>) -> u64 {
    let Some(link) = link_header else {
        return 1;
    };
    for part in link.split(',') {
        if !part.to_ascii_lowercase().contains("rel=\"last\"") {
            continue;
        }
        let Some(parameters) = part.split(';').next() else {
            continue;
        };
        let Some(query) = parameters
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>')
            .split_once('?')
            .map(|(_, query)| query)
        else {
            continue;
        };
        for pair in query.split('&') {
            let Some((name, value)) = pair.split_once('=') else {
                continue;
            };
            if name != "page" {
                continue;
            }
            if let Ok(page) = value.trim_end_matches('>').parse::<u64>()
                && page > 0
            {
                return page;
            }
        }
    }
    1
}

fn parse_date(value: Option<&str>) -> i64 {
    value
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .map(|time| time.timestamp_millis())
        .unwrap_or(0)
}

pub fn build_comments_url(owner: &str, repo: &str, issue_number: u64, page: u64) -> String {
    let owner = url::form_urlencoded::byte_serialize(owner.as_bytes()).collect::<String>();
    let repo = url::form_urlencoded::byte_serialize(repo.as_bytes()).collect::<String>();
    format!(
        "https://api.github.com/repos/{owner}/{repo}/issues/{issue_number}/comments?per_page=100&page={page}"
    )
}

fn parse_repo(repo: &str) -> Option<(&str, &str)> {
    let mut parts = repo.trim().split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    if owner.is_empty() || name.is_empty() || parts.next().is_some() {
        return None;
    }
    Some((owner, name))
}

/// Map raw GitHub comments into sorted author announcements.
pub fn map_announcement_comments(
    comments: &[Value],
    issue_number: u64,
    author_login: &str,
) -> Vec<GithubAnnouncement> {
    let author = normalize_login(author_login);
    if author.is_empty() {
        return Vec::new();
    }
    let parsed: Vec<GithubIssueComment> = comments
        .iter()
        .filter_map(|value| serde_json::from_value(value.clone()).ok())
        .collect();
    let mut announcements: Vec<GithubAnnouncement> = parsed
        .into_iter()
        .filter(|comment| {
            comment
                .user
                .as_ref()
                .and_then(|user| user.login.as_deref())
                .is_some_and(|login| normalize_login(login) == author)
        })
        .filter_map(|comment| {
            let id = comment.id?;
            let body = comment.body.unwrap_or_default().trim().to_owned();
            if body.is_empty() {
                return None;
            }
            Some(GithubAnnouncement {
                id: format!("{}", id as i64),
                body,
                html_url: comment
                    .html_url
                    .filter(|url| !url.is_empty())
                    .unwrap_or_else(|| {
                        format!(
                            "https://github.com/{GITHUB_ANNOUNCEMENT_REPO}/issues/{issue_number}"
                        )
                    }),
                author: comment
                    .user
                    .and_then(|user| user.login)
                    .unwrap_or_else(|| author_login.to_owned()),
                created_at: comment.created_at,
                updated_at: comment.updated_at,
            })
        })
        .collect();
    announcements.sort_by(|left, right| {
        let right_time =
            parse_date(right.updated_at.as_deref()).max(parse_date(right.created_at.as_deref()));
        let left_time =
            parse_date(left.updated_at.as_deref()).max(parse_date(left.created_at.as_deref()));
        right_time.cmp(&left_time)
    });
    announcements
}

/// Pages to fetch: page 1 plus the last `MAX_COMMENT_PAGES - 1` pages.
pub fn pages_to_fetch(last_page: u64) -> Vec<u64> {
    let mut pages = vec![1];
    // Keep page one plus the newest `MAX_COMMENT_PAGES - 1` pages.  For
    // example, a 12-page issue reads 1 and 4..=12 (10 requests total).
    let first_extra = last_page.saturating_sub(MAX_COMMENT_PAGES - 2).max(2);
    for page in first_extra..=last_page {
        if !pages.contains(&page) {
            pages.push(page);
        }
    }
    pages
}

/// Return a value suitable for the announcement dismissal storage key.
///
/// The browser implementation stores one fingerprint as a string.  Parsing
/// also accepts the array form so a future caller can keep a history without
/// changing the read contract.
pub fn dismissed_fingerprint(announcement: &GithubAnnouncement) -> String {
    announcement.fingerprint()
}

/// Read the dismissed fingerprint list from a raw storage string.  Corrupt or
/// missing values yield an empty list so a stale dismissal never blocks new
/// announcements.
pub fn parse_dismissed_fingerprints(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw.filter(|value| !value.trim().is_empty()) else {
        return Vec::new();
    };
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::String(value)) => vec![value],
        Ok(Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

/// Find the first announcement that has not been dismissed.
pub fn select_visible_announcement<'a>(
    announcements: &'a [GithubAnnouncement],
    dismissed: &[String],
) -> Option<&'a GithubAnnouncement> {
    announcements.iter().find(|announcement| {
        !dismissed
            .iter()
            .any(|value| value == &announcement.fingerprint())
    })
}

#[cfg(target_arch = "wasm32")]
pub async fn fetch_announcement_history() -> AppResult<Vec<GithubAnnouncement>> {
    if GITHUB_ANNOUNCEMENT_ISSUE_NUMBER == 0 {
        return Ok(Vec::new());
    }
    let (owner, repo) = parse_repo(GITHUB_ANNOUNCEMENT_REPO)
        .ok_or_else(|| AppError::InvalidInput("公告仓库配置无效".to_owned()))?;
    let (mut comments, last_page) = fetch_browser_page(owner, repo, 1).await?;
    for page in pages_to_fetch(last_page)
        .into_iter()
        .filter(|page| *page != 1)
    {
        let (page_comments, _) = fetch_browser_page(owner, repo, page).await?;
        comments.extend(page_comments);
    }
    Ok(map_announcement_comments(
        &comments,
        GITHUB_ANNOUNCEMENT_ISSUE_NUMBER,
        GITHUB_ANNOUNCEMENT_AUTHOR,
    ))
}

#[cfg(target_arch = "wasm32")]
async fn fetch_browser_page(owner: &str, repo: &str, page: u64) -> AppResult<(Vec<Value>, u64)> {
    let url = build_comments_url(owner, repo, GITHUB_ANNOUNCEMENT_ISSUE_NUMBER, page);
    let request = crate::music_api::http::HttpRequest::get(url)
        .header("accept", "application/vnd.github+json");
    let response = crate::music_api::http::request(request).await?;
    let value: Value = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(format!("GitHub 公告获取失败：{error}")))?;
    let comments = value.as_array().cloned().unwrap_or_default();
    let link = response
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("link"))
        .map(|(_, value)| value.as_str());
    Ok((comments, parse_last_page(link)))
}

#[cfg(not(target_arch = "wasm32"))]
async fn fetch_page(
    owner: &str,
    repo: &str,
    issue_number: u64,
    page: u64,
) -> AppResult<(Vec<Value>, u64)> {
    let url = build_comments_url(owner, repo, issue_number, page);
    let request = crate::music_api::http::HttpRequest::get(url)
        .header("accept", "application/vnd.github+json")
        .header("user-agent", "lilt-music");
    let response = crate::music_api::http::request(request).await?;
    let value: Value = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(format!("GitHub 公告获取失败：{error}")))?;
    let comments = value.as_array().cloned().unwrap_or_default();
    let link = response
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("link"))
        .map(|(_, value)| value.as_str());
    Ok((comments, parse_last_page(link)))
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_announcement_history() -> AppResult<Vec<GithubAnnouncement>> {
    if GITHUB_ANNOUNCEMENT_ISSUE_NUMBER == 0 {
        return Ok(Vec::new());
    }
    let (owner, repo) = parse_repo(GITHUB_ANNOUNCEMENT_REPO)
        .ok_or_else(|| AppError::InvalidInput("公告仓库配置无效".to_owned()))?;
    let (first_comments, last_page) =
        fetch_page(owner, repo, GITHUB_ANNOUNCEMENT_ISSUE_NUMBER, 1).await?;
    let pages = pages_to_fetch(last_page);
    let mut comments = first_comments;
    for page in pages.into_iter().filter(|page| *page != 1) {
        let (page_comments, _) =
            fetch_page(owner, repo, GITHUB_ANNOUNCEMENT_ISSUE_NUMBER, page).await?;
        comments.extend(page_comments);
    }
    Ok(map_announcement_comments(
        &comments,
        GITHUB_ANNOUNCEMENT_ISSUE_NUMBER,
        GITHUB_ANNOUNCEMENT_AUTHOR,
    ))
}

pub async fn fetch_announcement() -> AppResult<Option<GithubAnnouncement>> {
    Ok(fetch_announcement_history().await?.into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_author_comments_become_announcements_and_are_sorted_newest_first() {
        let comments = vec![
            serde_json::json!({"id": 1, "body": "old", "created_at": "2026-01-01T00:00:00Z", "user": {"login": "RyderWe"}}),
            serde_json::json!({"id": 2, "body": "new", "created_at": "2026-02-01T00:00:00Z", "updated_at": "2026-03-01T00:00:00Z", "user": {"login": " RYDERWE "}}),
            serde_json::json!({"id": 3, "body": "other", "user": {"login": "someone"}}),
            serde_json::json!({"id": 5, "body": "   ", "user": {"login": "ryderwe"}}),
        ];
        let announcements = map_announcement_comments(&comments, 1, "ryderwe");
        assert_eq!(announcements.len(), 2);
        assert_eq!(announcements[0].id, "2");
        assert_eq!(announcements[0].body, "new");
        assert_eq!(announcements[0].fingerprint(), "2:2026-03-01T00:00:00Z");
        assert_eq!(announcements[1].body, "old");
        assert_eq!(
            announcements[1].html_url,
            "https://github.com/zhusha483611-glitch/lilt/issues/1"
        );
    }

    #[test]
    fn dismissed_fingerprints_hide_the_matching_announcement_only() {
        let announcements = vec![
            GithubAnnouncement {
                id: "2".to_owned(),
                body: "new".to_owned(),
                html_url: String::new(),
                author: "ryderwe".to_owned(),
                created_at: Some("2026-01-01T00:00:00Z".to_owned()),
                updated_at: None,
            },
            GithubAnnouncement {
                id: "1".to_owned(),
                body: "old".to_owned(),
                html_url: String::new(),
                author: "ryderwe".to_owned(),
                created_at: Some("2026-01-01T00:00:00Z".to_owned()),
                updated_at: None,
            },
        ];
        let dismissed = parse_dismissed_fingerprints(Some(r#"["2:2026-01-01T00:00:00Z"]"#));
        assert_eq!(dismissed, vec!["2:2026-01-01T00:00:00Z"]);
        assert_eq!(
            select_visible_announcement(&announcements, &dismissed)
                .unwrap()
                .id,
            "1"
        );
        assert!(parse_dismissed_fingerprints(Some("bad json")).is_empty());
        assert!(parse_dismissed_fingerprints(None).is_empty());
        assert_eq!(
            parse_dismissed_fingerprints(Some(r#""\u0061:b""#)),
            vec!["a:b"]
        );
    }

    #[test]
    fn last_page_parsing_and_page_window_match_the_legacy_service() {
        assert_eq!(parse_last_page(None), 1);
        assert_eq!(
            parse_last_page(Some(
                "<https://api.github.com/x?per_page=100&page=2>; rel=\"next\", <https://api.github.com/x?per_page=100&page=12>; rel=\"last\""
            )),
            12
        );
        assert_eq!(pages_to_fetch(1), vec![1]);
        assert_eq!(pages_to_fetch(3), vec![1, 2, 3]);
        assert_eq!(pages_to_fetch(11), vec![1, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
        assert_eq!(pages_to_fetch(12), vec![1, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        assert_eq!(pages_to_fetch(12).len(), MAX_COMMENT_PAGES as usize);
    }

    #[test]
    fn comments_url_escapes_owner_and_repo() {
        assert_eq!(
            build_comments_url("a b", "c/d", 1, 2),
            "https://api.github.com/repos/a+b/c%2Fd/issues/1/comments?per_page=100&page=2"
        );
    }
}
