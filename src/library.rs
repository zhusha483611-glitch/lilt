use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::catalog::{OnlinePlaylist, Playlist};
use crate::model::song::{Song, SongPlatform};

const RECENTLY_PLAYED_LIMIT: usize = 50;
const PLAY_HISTORY_LIMIT: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct UserLibraryState {
    pub favorites: Vec<Song>,
    pub favorite_sync_changes: std::collections::BTreeMap<String, FavoriteSyncChange>,
    pub local_favorites: Vec<Song>,
    pub playlists: Vec<Playlist>,
    pub local_playlists: Vec<Playlist>,
    pub online_playlists: Vec<OnlinePlaylist>,
    pub recently_played: Vec<Song>,
    pub play_history: Vec<Song>,
    pub playlist_section_order: Vec<String>,
}

impl Default for UserLibraryState {
    fn default() -> Self {
        Self {
            favorites: Vec::new(),
            favorite_sync_changes: std::collections::BTreeMap::new(),
            local_favorites: Vec::new(),
            playlists: Vec::new(),
            local_playlists: Vec::new(),
            online_playlists: Vec::new(),
            recently_played: Vec::new(),
            play_history: Vec::new(),
            playlist_section_order: vec![
                "custom".to_owned(),
                "local".to_owned(),
                "online".to_owned(),
            ],
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum FavoriteSyncChange {
    Add { song: Box<Song> },
    Remove,
}

/// Fields that may be changed on a user-created playlist.
///
/// `None` means that a field is left as-is.  For nullable fields, wrap the
/// desired value in `Some` (`Some(None)` clears the field).  Keeping this patch
/// type separate from [`Playlist`] prevents callers from accidentally
/// replacing persisted metadata when they only intend to rename a playlist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaylistUpdate {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub cover: Option<Option<String>>,
    pub songs: Option<Vec<Song>>,
    pub is_public: Option<bool>,
}

impl UserLibraryState {
    pub fn add_to_favorites(&mut self, song: Song) {
        if song.platform == SongPlatform::Local {
            replace_song_at_front(&mut self.local_favorites, song);
            return;
        }

        let key = favorite_key(&song);
        replace_song_at_front(&mut self.favorites, song.clone());
        self.favorite_sync_changes.insert(
            key,
            FavoriteSyncChange::Add {
                song: Box::new(song),
            },
        );
    }

    pub fn remove_from_favorites(&mut self, song_id: &str, platform: &SongPlatform) {
        if *platform == SongPlatform::Local {
            self.local_favorites
                .retain(|song| !has_identity(song, song_id, platform));
            return;
        }

        self.favorites
            .retain(|song| !has_identity(song, song_id, platform));
        self.favorite_sync_changes.insert(
            format!("{}:{song_id}", platform_name(platform)),
            FavoriteSyncChange::Remove,
        );
    }

    pub fn is_favorite(&self, song_id: &str, platform: &SongPlatform) -> bool {
        let songs = if *platform == SongPlatform::Local {
            &self.local_favorites
        } else {
            &self.favorites
        };
        songs
            .iter()
            .any(|song| has_identity(song, song_id, platform))
    }

    pub fn add_to_recently_played(&mut self, song: Song) {
        update_front_limited(&mut self.recently_played, song, RECENTLY_PLAYED_LIMIT);
    }

    pub fn add_to_play_history(&mut self, song: Song) {
        update_front_limited(&mut self.play_history, song, PLAY_HISTORY_LIMIT);
    }

    pub fn create_playlist(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        description: Option<&str>,
        now: impl Into<String>,
    ) -> Playlist {
        let playlist = empty_playlist(id, name, description, now);
        self.playlists.push(playlist.clone());
        playlist
    }

    pub fn create_local_playlist(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        description: Option<&str>,
        now: impl Into<String>,
    ) -> Playlist {
        let playlist = empty_playlist(id, name, description, now);
        self.local_playlists.push(playlist.clone());
        playlist
    }

    pub fn delete_playlist(&mut self, playlist_id: &str) {
        self.playlists.retain(|playlist| playlist.id != playlist_id);
    }

    pub fn delete_local_playlist(&mut self, playlist_id: &str) {
        self.local_playlists
            .retain(|playlist| playlist.id != playlist_id);
    }

    pub fn update_playlist(
        &mut self,
        playlist_id: &str,
        updates: PlaylistUpdate,
        now: &str,
    ) -> bool {
        update_playlist(&mut self.playlists, playlist_id, updates, now)
    }

    pub fn update_local_playlist(
        &mut self,
        playlist_id: &str,
        updates: PlaylistUpdate,
        now: &str,
    ) -> bool {
        update_playlist(&mut self.local_playlists, playlist_id, updates, now)
    }

    pub fn add_to_playlist(&mut self, playlist_id: &str, song: Song, now: &str) {
        add_song_to_playlist(&mut self.playlists, playlist_id, song, now);
    }

    pub fn add_to_local_playlist(&mut self, playlist_id: &str, song: Song, now: &str) {
        add_song_to_playlist(&mut self.local_playlists, playlist_id, song, now);
    }

    pub fn remove_from_playlist(
        &mut self,
        playlist_id: &str,
        song_id: &str,
        platform: &SongPlatform,
        now: &str,
    ) {
        remove_song_from_playlist(&mut self.playlists, playlist_id, song_id, platform, now);
    }

    pub fn remove_from_local_playlist(
        &mut self,
        playlist_id: &str,
        song_id: &str,
        platform: &SongPlatform,
        now: &str,
    ) {
        remove_song_from_playlist(
            &mut self.local_playlists,
            playlist_id,
            song_id,
            platform,
            now,
        );
    }

    pub fn reorder_playlists(&mut self, from_index: usize, to_index: usize) {
        reorder(&mut self.playlists, from_index, to_index);
    }

    pub fn reorder_local_playlists(&mut self, from_index: usize, to_index: usize) {
        reorder(&mut self.local_playlists, from_index, to_index);
    }

    pub fn reorder_online_playlists(&mut self, from_index: usize, to_index: usize) {
        reorder(&mut self.online_playlists, from_index, to_index);
    }

    /// Insert or update an online playlist by `sourceId` identity through the
    /// shared service rules; returns whether it was created or updated.
    pub fn upsert_online_playlist(
        &mut self,
        playlist: OnlinePlaylist,
    ) -> crate::services::online_playlists::UpsertAction {
        let playlist = sanitize_online_playlist(playlist);
        let action = crate::services::online_playlists::upsert_online_playlist(
            &mut self.online_playlists,
            playlist,
        );
        for item in &mut self.online_playlists {
            *item = sanitize_online_playlist(item.clone());
        }
        action
    }

    pub fn remove_online_playlist(&mut self, playlist_id: &str) -> bool {
        let before = self.online_playlists.len();
        self.online_playlists
            .retain(|playlist| playlist.id != playlist_id);
        self.online_playlists.len() != before
    }

    pub fn set_online_playlist_auto_update(&mut self, playlist_id: &str, enabled: bool) {
        if let Some(playlist) = self
            .online_playlists
            .iter_mut()
            .find(|playlist| playlist.id == playlist_id)
        {
            playlist.auto_update = Some(enabled);
            if enabled {
                playlist.last_sync_error = Some(None);
            }
        }
    }

    pub fn mark_online_playlist_sync_status(
        &mut self,
        playlist_id: &str,
        ok: bool,
        now_iso: &str,
        error: Option<&str>,
    ) {
        if let Some(playlist) = self
            .online_playlists
            .iter_mut()
            .find(|playlist| playlist.id == playlist_id)
        {
            crate::services::online_playlists::mark_sync_status(playlist, ok, now_iso, error);
        }
    }

    /// Move a playlist within the custom or local section.  Online playlists
    /// are not draggable between sections, matching the legacy store.
    pub fn move_playlist_between_sections(
        &mut self,
        from_section: &str,
        from_id: &str,
        to_section: &str,
        to_id: &str,
    ) -> bool {
        let sections = ["custom", "local"];
        if !sections.contains(&from_section) || !sections.contains(&to_section) {
            return false;
        }
        // The legacy store treats a same-section drag as a no-op.  Returning
        // before removing the item also keeps an invalid target from changing
        // the source list.
        if from_section == to_section {
            return false;
        }
        let target_contains_id = match to_section {
            "custom" => self.playlists.iter().any(|item| item.id == to_id),
            "local" => self.local_playlists.iter().any(|item| item.id == to_id),
            _ => false,
        };
        if !target_contains_id {
            return false;
        }
        let take = |playlists: &mut Vec<Playlist>, id: &str| -> Option<Playlist> {
            let index = playlists.iter().position(|playlist| playlist.id == id)?;
            Some(playlists.remove(index))
        };
        let playlist = match from_section {
            "custom" => take(&mut self.playlists, from_id),
            "local" => take(&mut self.local_playlists, from_id),
            _ => None,
        };
        let Some(playlist) = playlist else {
            return false;
        };
        let target = match to_section {
            "custom" => &mut self.playlists,
            "local" => &mut self.local_playlists,
            _ => unreachable!(),
        };
        match target.iter().position(|item| item.id == to_id) {
            Some(index) => target.insert(index, playlist),
            None => target.push(playlist),
        }
        true
    }

    pub fn reorder_sections(&mut self, from_index: usize, to_index: usize) {
        if from_index >= self.playlist_section_order.len()
            || to_index >= self.playlist_section_order.len()
        {
            return;
        }
        let item = self.playlist_section_order.remove(from_index);
        self.playlist_section_order.insert(to_index, item);
    }

    /// Convert an imported online playlist into a local playlist.  Runtime
    /// stream URLs are removed by the shared conversion rule before the new
    /// local entry is appended.
    pub fn convert_online_playlist_to_local(
        &mut self,
        online_playlist_id: &str,
        songs: &[Song],
        new_playlist_id: &str,
        now: &str,
    ) -> Option<Playlist> {
        let playlist = crate::services::online_playlists::convert_online_playlist_to_local(
            &mut self.online_playlists,
            online_playlist_id,
            songs,
            new_playlist_id,
            now,
        )?;
        self.local_playlists.push(playlist.clone());
        Some(playlist)
    }
}

impl UserLibraryState {
    /// Parse the persisted `user` store document (Zustand envelope or raw
    /// state), preserving legacy arrays when fields are missing.
    pub fn from_document(value: Option<&Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let raw = value.get("state").unwrap_or(value);
        let songs = |key: &str| -> Vec<Song> {
            raw.get(key)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| serde_json::from_value::<Song>(item.clone()).ok())
                        .collect()
                })
                .unwrap_or_default()
        };
        let playlists = |key: &str| -> Vec<Playlist> {
            raw.get(key)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| serde_json::from_value::<Playlist>(item.clone()).ok())
                        .collect()
                })
                .unwrap_or_default()
        };
        let online_playlists = raw
            .get("onlinePlaylists")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        serde_json::from_value::<OnlinePlaylist>(item.clone())
                            .ok()
                            .map(sanitize_online_playlist)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let favorite_sync_changes = raw
            .get("favoriteSyncChanges")
            .and_then(Value::as_object)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|(key, value)| {
                        serde_json::from_value::<FavoriteSyncChange>(value.clone())
                            .ok()
                            .map(|change| (key.clone(), change))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let playlist_section_order = raw
            .get("playlistSectionOrder")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|section| matches!(*section, "custom" | "local" | "online"))
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .filter(|sections| !sections.is_empty())
            .unwrap_or_else(|| vec!["custom".to_owned(), "local".to_owned(), "online".to_owned()]);
        Self {
            favorites: songs("favorites"),
            favorite_sync_changes,
            local_favorites: songs("localFavorites"),
            playlists: playlists("playlists"),
            local_playlists: playlists("localPlaylists"),
            online_playlists,
            recently_played: songs("recentlyPlayed"),
            play_history: songs("playHistory"),
            playlist_section_order,
        }
    }

    /// Serialize in the Zustand envelope shape used by the `user` document.
    pub fn to_document(&self) -> Value {
        serde_json::json!({
            "state": {
                "favorites": self.favorites,
                "favoriteSyncChanges": self.favorite_sync_changes,
                "localFavorites": self.local_favorites,
                "playlists": self.playlists,
                "localPlaylists": self.local_playlists,
            "onlinePlaylists": self
                .online_playlists
                .iter()
                .cloned()
                .map(sanitize_online_playlist)
                .collect::<Vec<_>>(),
                "recentlyPlayed": self.recently_played,
                "playHistory": self.play_history,
                "playlistSectionOrder": self.playlist_section_order,
            },
            "version": 0,
        })
    }
}

fn empty_playlist(
    id: impl Into<String>,
    name: impl Into<String>,
    description: Option<&str>,
    now: impl Into<String>,
) -> Playlist {
    let now = now.into();
    Playlist {
        id: id.into(),
        name: name.into(),
        description: Some(description.unwrap_or_default().to_owned()),
        cover: Some(String::new()),
        creator: None,
        songs: Vec::new(),
        song_count: 0,
        play_count: None,
        platform: None,
        created_at: now.clone(),
        updated_at: now,
        is_public: false,
    }
}

fn update_playlist(
    playlists: &mut [Playlist],
    playlist_id: &str,
    updates: PlaylistUpdate,
    now: &str,
) -> bool {
    let Some(playlist) = playlists
        .iter_mut()
        .find(|playlist| playlist.id == playlist_id)
    else {
        return false;
    };
    if let Some(name) = updates.name {
        playlist.name = name;
    }
    if let Some(description) = updates.description {
        playlist.description = description;
    }
    let explicit_cover = updates.cover;
    if let Some(cover) = explicit_cover.clone() {
        playlist.cover = cover;
    }
    if let Some(songs) = updates.songs {
        playlist.songs = songs;
        playlist.song_count = playlist.songs.len() as u64;
        if explicit_cover.is_none() {
            let existing_cover = playlist.cover.clone().filter(|cover| !cover.is_empty());
            playlist.cover = existing_cover
                .or_else(|| playlist.songs.first().and_then(|song| song.cover.clone()))
                .or_else(|| Some(String::new()));
        }
    }
    if let Some(is_public) = updates.is_public {
        playlist.is_public = is_public;
    }
    playlist.updated_at = now.to_owned();
    true
}

fn add_song_to_playlist(playlists: &mut [Playlist], playlist_id: &str, song: Song, now: &str) {
    let Some(playlist) = playlists
        .iter_mut()
        .find(|playlist| playlist.id == playlist_id)
    else {
        return;
    };
    if playlist
        .songs
        .iter()
        .any(|existing| existing.id == song.id && existing.platform == song.platform)
    {
        return;
    }

    playlist.songs.push(song.clone());
    playlist.song_count = playlist.songs.len() as u64;
    if playlist.cover.as_deref().unwrap_or_default().is_empty() {
        playlist.cover = Some(song.cover.unwrap_or_default());
    }
    playlist.updated_at = now.to_owned();
}

fn remove_song_from_playlist(
    playlists: &mut [Playlist],
    playlist_id: &str,
    song_id: &str,
    platform: &SongPlatform,
    now: &str,
) {
    let Some(playlist) = playlists
        .iter_mut()
        .find(|playlist| playlist.id == playlist_id)
    else {
        return;
    };
    playlist
        .songs
        .retain(|song| !has_identity(song, song_id, platform));
    playlist.song_count = playlist.songs.len() as u64;
    playlist.cover = Some(
        playlist
            .songs
            .first()
            .and_then(|song| song.cover.clone())
            .unwrap_or_default(),
    );
    playlist.updated_at = now.to_owned();
}

fn replace_song_at_front(songs: &mut Vec<Song>, song: Song) {
    songs.retain(|existing| existing.id != song.id || existing.platform != song.platform);
    songs.insert(0, song);
}

fn update_front_limited(songs: &mut Vec<Song>, song: Song, limit: usize) {
    replace_song_at_front(songs, song);
    songs.truncate(limit);
}

fn has_identity(song: &Song, song_id: &str, platform: &SongPlatform) -> bool {
    song.id == song_id && &song.platform == platform
}

fn favorite_key(song: &Song) -> String {
    format!("{}:{}", platform_name(&song.platform), song.id)
}

fn platform_name(platform: &SongPlatform) -> &'static str {
    match platform {
        SongPlatform::Netease => "netease",
        SongPlatform::Kuwo => "kuwo",
        SongPlatform::Qq => "qq",
        SongPlatform::Kugou => "kugou",
        SongPlatform::Migu => "migu",
        SongPlatform::Local => "local",
    }
}

fn reorder<T>(items: &mut Vec<T>, from_index: usize, to_index: usize) {
    if from_index >= items.len() || to_index >= items.len() || from_index == to_index {
        return;
    }
    let item = items.remove(from_index);
    items.insert(to_index, item);
}

/// Keep the persisted online-playlist boundary hydration-safe.  Provider
/// responses may contain gateway covers and short-lived stream URLs; the old
/// store persisted a usable cover fallback but never persisted those URLs.
fn sanitize_online_playlist(mut playlist: OnlinePlaylist) -> OnlinePlaylist {
    for song in &mut playlist.songs {
        song.url = None;
    }
    let current_cover = playlist.cover.as_deref().unwrap_or_default();
    if (current_cover.is_empty()
        || crate::services::online_playlists::is_gateway_cover_url(current_cover))
        && let Some(cover) = playlist.songs.iter().find_map(|song| song.cover.clone())
    {
        playlist.cover = Some(cover);
    }
    playlist.song_count = playlist.songs.len() as u64;
    playlist
}

#[cfg(test)]
mod persistence_tests {
    use super::*;
    use serde_json::json;

    fn song(id: &str) -> Song {
        serde_json::from_value(json!({
            "id": id,
            "name": id,
            "artist": "a",
            "album": "al",
            "duration": 1.0,
            "platform": "netease"
        }))
        .unwrap()
    }

    #[test]
    fn library_document_round_trips_all_persisted_fields() {
        let mut library = UserLibraryState::default();
        library.add_to_favorites(song("fav"));
        let playlist =
            library.create_playlist("pl_1", "Mine", Some("desc"), "2024-01-01T00:00:00Z");
        library.add_to_playlist("pl_1", song("s1"), "2024-01-01T00:00:00Z");
        library.add_to_recently_played(song("r1"));
        library.add_to_play_history(song("h1"));
        let document = library.to_document();
        assert_eq!(document["version"], 0);
        assert_eq!(document["state"]["favorites"][0]["id"], "fav");
        assert_eq!(document["state"]["playlists"][0]["songs"][0]["id"], "s1");
        let restored = UserLibraryState::from_document(Some(&document));
        assert_eq!(restored, library);
        assert_eq!(restored.playlists[0].id, playlist.id);
    }

    #[test]
    fn missing_sections_keep_defaults_and_unknown_sections_are_dropped() {
        let restored = UserLibraryState::from_document(Some(&json!({
            "state": {
                "favorites": [{"id":"x","name":"x","artist":"a","album":"b","duration":1.0,"platform":"qq"}],
                "playlistSectionOrder": ["online", "bogus", "custom"]
            }
        })));
        assert_eq!(restored.favorites.len(), 1);
        assert_eq!(restored.playlist_section_order, vec!["online", "custom"]);
        assert!(restored.playlists.is_empty());
        assert!(restored.online_playlists.is_empty());
        assert_eq!(
            UserLibraryState::from_document(None),
            UserLibraryState::default()
        );
    }

    #[test]
    fn moving_playlist_same_section_or_to_missing_target_is_a_no_op() {
        let first = Playlist {
            id: "first".to_owned(),
            name: "First".to_owned(),
            description: None,
            cover: None,
            creator: None,
            songs: Vec::new(),
            song_count: 0,
            play_count: None,
            platform: None,
            created_at: "now".to_owned(),
            updated_at: "now".to_owned(),
            is_public: false,
        };
        let second = Playlist {
            id: "second".to_owned(),
            ..first.clone()
        };
        let mut library = UserLibraryState {
            playlists: vec![first.clone(), second],
            local_playlists: vec![first.clone()],
            ..UserLibraryState::default()
        };
        let original = library.clone();
        assert!(!library.move_playlist_between_sections("custom", "first", "custom", "second"));
        assert_eq!(library, original);
        assert!(!library.move_playlist_between_sections("custom", "first", "local", "missing"));
        assert_eq!(library, original);
        assert!(library.move_playlist_between_sections("custom", "first", "local", "first"));
        assert_eq!(library.local_playlists[0].id, "first");
        assert_eq!(library.playlists.len(), 1);
    }

    #[test]
    fn update_playlist_recomputes_song_count_and_cover() {
        let mut library = UserLibraryState::default();
        library.create_playlist("p", "old", None, "before");
        assert!(library.update_playlist(
            "p",
            PlaylistUpdate {
                name: Some("new".to_owned()),
                songs: Some(vec![song("one")]),
                ..PlaylistUpdate::default()
            },
            "after"
        ));
        assert_eq!(library.playlists[0].name, "new");
        assert_eq!(library.playlists[0].song_count, 1);
        assert_eq!(library.playlists[0].cover.as_deref(), Some(""));
        assert_eq!(library.playlists[0].updated_at, "after");
    }
}
