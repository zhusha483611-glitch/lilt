//! Search route filter and result state, independent of Dioxus rendering.
//!
//! Request sequencing and async result application are owned by
//! [`crate::music_api::search::SearchController`].

use crate::domain::dislike_rules::{DislikeRuleSet, filter_disliked_songs};
use crate::model::catalog::{Album, PlaylistSummary, SearchResult};
use crate::model::song::{Platform, Song};
use crate::music_api::search::{AlbumSearchResult, PlaylistSearchResult};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SearchCategory {
    #[default]
    Songs,
    Playlists,
    Albums,
}

impl SearchCategory {
    pub const ALL: [Self; 3] = [Self::Songs, Self::Playlists, Self::Albums];

    pub fn label(self) -> &'static str {
        match self {
            Self::Songs => "歌曲",
            Self::Playlists => "歌单",
            Self::Albums => "专辑",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum SearchPlatformFilter {
    #[default]
    All,
    Single(Platform),
}

impl SearchPlatformFilter {
    pub const ALL_PLATFORMS: [Platform; 5] = [
        Platform::Netease,
        Platform::Qq,
        Platform::Kuwo,
        Platform::Kugou,
        Platform::Migu,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "all" => Some(Self::All),
            "netease" => Some(Self::Single(Platform::Netease)),
            "qq" => Some(Self::Single(Platform::Qq)),
            "kuwo" => Some(Self::Single(Platform::Kuwo)),
            "kugou" => Some(Self::Single(Platform::Kugou)),
            "migu" => Some(Self::Single(Platform::Migu)),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Single(platform) => platform_name(platform),
        }
    }
}

fn platform_name(platform: &Platform) -> &'static str {
    match platform {
        Platform::Netease => "netease",
        Platform::Qq => "qq",
        Platform::Kuwo => "kuwo",
        Platform::Kugou => "kugou",
        Platform::Migu => "migu",
    }
}

pub const ALL_PLATFORM_LIMIT: u64 = 8;
pub const SINGLE_PLATFORM_LIMIT: u64 = 20;

/// Limit per platform: aggregate search uses 8, single-platform uses 20.
pub fn search_limit(filter: &SearchPlatformFilter) -> u64 {
    match filter {
        SearchPlatformFilter::All => ALL_PLATFORM_LIMIT,
        SearchPlatformFilter::Single(_) => SINGLE_PLATFORM_LIMIT,
    }
}

/// Visible search state for the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchPageState {
    pub query: String,
    pub history: Vec<String>,
    pub platform: SearchPlatformFilter,
    pub category: SearchCategory,
    pub page: u64,
    pub is_searching: bool,
    pub has_more: bool,
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub playlists: Vec<PlaylistSummary>,
    pub total: u64,
    pub error: Option<String>,
}

impl SearchPageState {
    pub fn set_query(&mut self, query: &str) {
        self.query = query.trim().to_owned();
    }

    pub fn show_songs(&mut self, result: SearchResult, rules: &DislikeRuleSet) {
        let total = result.total;
        let has_more = result.has_more;
        let filtered = filter_disliked_songs(&result.songs, rules)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        self.songs = filtered;
        self.total = total;
        self.has_more = has_more;
        self.albums.clear();
        self.playlists.clear();
    }

    pub fn show_albums(&mut self, result: AlbumSearchResult) {
        self.total = result.total;
        self.has_more = result.has_more;
        self.albums = result.albums;
        self.songs.clear();
        self.playlists.clear();
    }

    pub fn show_playlists(&mut self, result: PlaylistSearchResult) {
        self.total = result.total;
        self.has_more = result.has_more;
        self.playlists = result.playlists;
        self.songs.clear();
        self.albums.clear();
    }

    pub fn append_songs(&mut self, result: SearchResult, rules: &DislikeRuleSet) {
        let new_songs = filter_disliked_songs(&result.songs, rules)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        for song in new_songs {
            if !self
                .songs
                .iter()
                .any(|existing| existing.id == song.id && existing.platform == song.platform)
            {
                self.songs.push(song);
            }
        }
        self.total = result.total;
        self.has_more = result.has_more;
    }

    pub fn reset_results(&mut self) {
        self.songs.clear();
        self.albums.clear();
        self.playlists.clear();
        self.total = 0;
        self.has_more = false;
        self.page = 1;
        self.error = None;
    }

    pub fn visible_song_count(&self) -> usize {
        self.songs.len()
    }

    pub fn has_results(&self) -> bool {
        !self.songs.is_empty() || !self.albums.is_empty() || !self.playlists.is_empty()
    }
}

/// Interleave per-platform buckets so aggregate results alternate platforms,
/// mirroring `interleavePlatformBuckets`.
pub fn interleave_songs(results: Vec<crate::model::catalog::PlatformSearchResult>) -> Vec<Song> {
    let mut buckets: Vec<std::collections::VecDeque<Song>> = results
        .into_iter()
        .map(|bucket| bucket.songs.into_iter().collect())
        .collect();
    let mut out = Vec::new();
    loop {
        let mut progressed = false;
        for bucket in &mut buckets {
            if let Some(song) = bucket.pop_front() {
                out.push(song);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(
        id: &str,
        name: &str,
        artist: &str,
        platform: crate::model::song::SongPlatform,
    ) -> Song {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": name, "artist": artist, "album": "AL",
            "duration": 100.0, "platform": platform
        }))
        .unwrap()
    }

    #[test]
    fn search_state_filters_disliked_songs_and_keeps_pagination() {
        let mut state = SearchPageState::default();
        state.set_query("  hello  ");
        let rules = crate::domain::dislike_rules::parse_dislike_rules("bad@artist");
        let result = SearchResult {
            songs: vec![
                song("1", "Good", "artist", crate::model::song::SongPlatform::Qq),
                song("2", "bad", "artist", crate::model::song::SongPlatform::Qq),
            ],
            artists: None,
            albums: None,
            playlists: None,
            has_more: true,
            total: 40,
        };
        state.show_songs(result, &rules);
        assert_eq!(state.songs.len(), 1);
        assert_eq!(state.songs[0].name, "Good");
        assert!(state.has_more);
        assert_eq!(state.total, 40);
        state.append_songs(
            SearchResult {
                songs: vec![
                    song("1", "Good", "artist", crate::model::song::SongPlatform::Qq),
                    song("3", "New", "artist", crate::model::song::SongPlatform::Qq),
                ],
                artists: None,
                albums: None,
                playlists: None,
                has_more: false,
                total: 40,
            },
            &rules,
        );
        assert_eq!(state.songs.len(), 2);
        assert_eq!(state.songs[1].id, "3");
    }

    #[test]
    fn platform_filter_round_trips_and_limits() {
        assert_eq!(
            SearchPlatformFilter::from_name("all"),
            Some(SearchPlatformFilter::All)
        );
        assert_eq!(
            SearchPlatformFilter::from_name("qq"),
            Some(SearchPlatformFilter::Single(Platform::Qq))
        );
        assert_eq!(SearchPlatformFilter::from_name("spotify"), None);
        assert_eq!(search_limit(&SearchPlatformFilter::All), 8);
        assert_eq!(
            search_limit(&SearchPlatformFilter::Single(Platform::Netease)),
            20
        );
        assert_eq!(SearchCategory::default(), SearchCategory::Songs);
        assert_eq!(SearchCategory::Albums.label(), "专辑");
    }

    #[test]
    fn aggregate_interleaves_platform_buckets() {
        let songs = interleave_songs(vec![
            crate::model::catalog::PlatformSearchResult {
                platform: Platform::Qq,
                songs: vec![
                    song("q1", "q1", "a", crate::model::song::SongPlatform::Qq),
                    song("q2", "q2", "a", crate::model::song::SongPlatform::Qq),
                ],
            },
            crate::model::catalog::PlatformSearchResult {
                platform: Platform::Netease,
                songs: vec![song(
                    "n1",
                    "n1",
                    "a",
                    crate::model::song::SongPlatform::Netease,
                )],
            },
        ]);
        assert_eq!(
            songs.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["q1", "n1", "q2"]
        );
    }
}
