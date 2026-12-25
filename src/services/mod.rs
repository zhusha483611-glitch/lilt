//! Cross-cutting application services migrated from `src/services/`:
//! GitHub release checks, GitHub issue announcements, local-only analytics and
//! the 12-hour online playlist refresh.  Startup failures here never block the
//! app: callers receive `Result` values and decide whether to surface them.

pub mod analytics;
pub mod announcements;
pub mod hydration;
pub mod library_application;
pub mod online_playlist_contract;
pub mod online_playlist_refresh;
pub mod online_playlists;
pub mod startup;
pub mod updates;

pub const APP_VERSION: &str = "1.3.8";
pub const GITHUB_REPO: &str = "zhusha483611-glitch/lilt";
pub const GITHUB_ANNOUNCEMENT_REPO: &str = "zhusha483611-glitch/lilt";
pub const GITHUB_ANNOUNCEMENT_ISSUE_NUMBER: u64 = 1;
pub const GITHUB_ANNOUNCEMENT_AUTHOR: &str = "zhusha483611-glitch";
