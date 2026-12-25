use lilt::backup::restore::{
    map_backup_playlist_to_user_playlist, map_backup_song_to_library_song,
    map_backup_song_to_online_playlist_song, merge_backup_playlist_songs, merge_library_songs,
    resolve_restore_selection, summarize_restore_counts,
};
use lilt::model::backup::{
    BackupItemKey, BackupOnlinePlaylist, BackupSongRef, WebDavBackupData, WebDavBackupPayload,
};
use lilt::model::song::{Platform, Song, SongPlatform};

fn backup_song(source: &str, song_id: &str) -> BackupSongRef {
    BackupSongRef {
        source: source.to_owned(),
        song_id: song_id.to_owned(),
        added_at_ms: 0.0,
        name: None,
        artist: None,
        album: None,
        cover: None,
        duration_ms: None,
    }
}

fn library_song(id: &str, name: &str, artist: &str, album_id: Option<&str>) -> Song {
    Song {
        id: id.into(),
        name: name.into(),
        artist: artist.into(),
        artists: None,
        album: "Album".into(),
        album_id: album_id.map(str::to_owned),
        duration: 0.0,
        cover: None,
        url: None,
        lrc: None,
        platform: SongPlatform::Netease,
        quality: None,
        lx: None,
        local_path: None,
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

#[test]
fn maps_known_sources_and_uses_legacy_defaults() {
    let mut song = backup_song("wy", "song-1");
    song.duration_ms = Some(Some(1499.0));
    assert_eq!(
        map_backup_song_to_online_playlist_song(&song).unwrap(),
        lilt::model::catalog::OnlinePlaylistSong {
            id: "song-1".to_owned(),
            name: "未知歌曲".to_owned(),
            artist: "未知歌手".to_owned(),
            album: String::new(),
            duration: 1.0,
            cover: None,
            url: None,
            platform: Platform::Netease,
            types: vec![],
        }
    );
    assert_eq!(
        map_backup_song_to_library_song(&song).unwrap().platform,
        SongPlatform::Netease
    );
    assert!(map_backup_song_to_library_song(&backup_song("local", "x")).is_none());
}

#[test]
fn playlist_mapping_keeps_original_count_cover_and_external_platform_priority() {
    let mut first = backup_song("unsupported", "x");
    first.cover = Some(Some("cover.jpg".to_owned()));
    let mut second = backup_song("tx", "y");
    second.name = Some(Some("Track".to_owned()));
    let playlist = BackupOnlinePlaylist {
        id: "p".into(),
        name: "List".into(),
        description: None,
        songs: vec![first, second],
        external_source: Some(Some("kg".into())),
        external_type: None,
        external_id: None,
        created_at_ms: 10.0,
        updated_at_ms: 20.0,
    };
    let mapped =
        map_backup_playlist_to_user_playlist(&playlist, Platform::Migu, "fallback").unwrap();
    assert_eq!(mapped.source, Platform::Kugou);
    assert_eq!(mapped.songs.len(), 1);
    assert_eq!(mapped.cover.as_deref(), Some("cover.jpg"));
    assert_eq!(mapped.song_count, 2);
    assert_eq!(mapped.imported_at, "1970-01-01T00:00:00.020Z");
}

#[test]
fn merges_library_and_playlist_songs_in_preferred_order_with_fallback_fields() {
    let mut preferred = backup_song("wy", "id");
    preferred.name = Some(Some("Preferred".into()));
    let mut fallback = backup_song("wy", "id");
    fallback.artist = Some(Some("Artist".into()));
    let trailing = backup_song("tx", "next");
    let merged = merge_backup_playlist_songs(&[preferred], &[fallback, trailing]);
    assert_eq!(merged.len(), 2);
    assert_eq!(
        merged[0].name.as_ref().and_then(Option::as_deref),
        Some("Preferred")
    );
    assert_eq!(
        merged[0].artist.as_ref().and_then(Option::as_deref),
        Some("Artist")
    );
    assert_eq!(merged[1].song_id, "next");
    let mut preferred = library_song("id", "", "Preferred Artist", None);
    preferred.duration = 0.0;
    let fallback = library_song("id", "Fallback Name", "Fallback Artist", Some("album-id"));
    let library = merge_library_songs(&[preferred], &[fallback]);
    assert_eq!(library[0].name, "Fallback Name");
    assert_eq!(library[0].artist, "Preferred Artist");
    assert_eq!(library[0].album_id.as_deref(), Some("album-id"));
}

#[test]
fn duplicate_fallback_song_identity_uses_the_last_fallback_record() {
    let preferred = backup_song("wy", "id");
    let mut first = backup_song("wy", "id");
    first.artist = Some(Some("first".into()));
    let mut last = backup_song("wy", "id");
    last.artist = Some(Some("last".into()));

    let merged = merge_backup_playlist_songs(&[preferred], &[first, last]);

    assert_eq!(
        merged[0].artist.as_ref().and_then(Option::as_deref),
        Some("last")
    );
}

#[test]
fn duplicate_library_fallback_identity_uses_the_last_fallback_record() {
    let mut preferred = map_backup_song_to_library_song(&backup_song("wy", "id")).unwrap();
    preferred.artist.clear();
    let mut first = preferred.clone();
    first.artist = "first".into();
    let mut last = preferred.clone();
    last.artist = "last".into();

    let merged = merge_library_songs(&[preferred], &[first, last]);

    assert_eq!(merged[0].artist, "last");
}

fn backup(included_items: Option<Vec<BackupItemKey>>) -> WebDavBackupData {
    WebDavBackupData {
        schema_version: 1,
        created_at: String::new(),
        app_version: String::new(),
        platform: String::new(),
        included_items: included_items.map(Some),
        summary: None,
        data: WebDavBackupPayload {
            local_favorite_song_ids: vec![],
            local_playlists: vec![],
            online_favorites: vec![backup_song("wy", "favorite")],
            online_playlists: vec![BackupOnlinePlaylist {
                id: "playlist".into(),
                name: "Playlist".into(),
                description: None,
                songs: vec![backup_song("unsupported", "ignored")],
                external_source: None,
                external_type: None,
                external_id: None,
                created_at_ms: 0.0,
                updated_at_ms: 0.0,
            }],
            settings: vec![],
            netease_cookie: None,
            lx_sources: vec![],
            active_lx_source_id: None,
        },
    }
}

#[test]
fn restore_selection_defaults_to_available_items_and_intersects_requested_items() {
    let backup = backup(Some(vec![
        BackupItemKey::OnlineFavorites,
        BackupItemKey::LxSources,
    ]));
    let selection = resolve_restore_selection(&backup, None).unwrap();
    assert_eq!(
        selection.selected_items(),
        [BackupItemKey::OnlineFavorites, BackupItemKey::LxSources]
    );

    let requested = lilt::backup::BackupSelectionPatch {
        online_favorites: Some(false),
        online_playlists: Some(true),
        netease_cookie: Some(true),
        lx_sources: Some(true),
    };
    let selection = resolve_restore_selection(&backup, Some(&requested)).unwrap();
    assert_eq!(selection.selected_items(), [BackupItemKey::LxSources]);
}

#[test]
fn restore_selection_rejects_empty_available_or_requested_items() {
    assert_eq!(
        resolve_restore_selection(&backup(Some(vec![])), None).unwrap_err(),
        "该备份不包含桌面端可恢复的数据"
    );
    let requested = lilt::backup::BackupSelectionPatch {
        online_favorites: Some(false),
        online_playlists: Some(false),
        netease_cookie: Some(false),
        lx_sources: Some(false),
    };
    assert_eq!(
        resolve_restore_selection(&backup(None), Some(&requested)).unwrap_err(),
        "请至少选择一个恢复项目"
    );
}

#[test]
fn restore_counts_follow_selected_items_and_count_only_mappable_playlists() {
    let backup = backup(None);
    let counts = summarize_restore_counts(
        &backup,
        &lilt::backup::normalize_selection(None, true),
        Platform::Netease,
        "now",
    );
    assert_eq!(counts.online_favorites_count, 1);
    assert_eq!(counts.online_playlists_count, 1);
    assert_eq!(counts.lx_source_count, 0);
}
