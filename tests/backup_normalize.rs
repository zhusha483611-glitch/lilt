use lilt::backup::normalize::{
    derive_online_favorites_for_backup, map_platform_to_backup_source, merge_backup_favorites,
    merge_backup_playlist_songs, normalize_online_playlist, normalize_song_ref,
    resolve_backup_timestamp,
};
use lilt::model::{backup::BackupSongRef, song::SongPlatform};
use serde_json::json;

fn song(source: &str, song_id: &str, added_at_ms: f64, name: Option<&str>) -> BackupSongRef {
    BackupSongRef {
        source: source.to_owned(),
        song_id: song_id.to_owned(),
        added_at_ms,
        name: Some(name.map(str::to_owned)),
        artist: Some(None),
        album: Some(None),
        cover: Some(None),
        duration_ms: Some(None),
    }
}

#[test]
fn normalizes_platform_aliases_ids_timestamps_and_duration() {
    let normalized = normalize_song_ref(
        &json!({
            "platform": "qq",
            "id": "  song-1 ",
            "importedAt": "2024-01-02T03:04:05Z",
            "duration": 12.3455,
            "name": "  Name  ",
            "artist": "   "
        }),
        100.0,
    )
    .unwrap();

    assert_eq!(normalized.source, "tx");
    assert_eq!(normalized.song_id, "song-1");
    assert_eq!(normalized.added_at_ms, 1_704_164_645_000.0);
    assert_eq!(normalized.duration_ms, Some(Some(12_346.0)));
    assert_eq!(normalized.name, Some(Some("  Name  ".to_owned())));
    assert_eq!(normalized.artist, Some(None));
}

#[test]
fn parses_year_and_year_month_strings_before_integer_fallback() {
    assert_eq!(
        resolve_backup_timestamp(&[Some(&json!("2024"))], 0.0),
        1_704_067_200_000.0
    );
    assert_eq!(
        resolve_backup_timestamp(&[Some(&json!("2024-12"))], 0.0),
        1_733_011_200_000.0
    );
}

#[test]
fn source_alias_falls_back_to_platform_but_local_and_unknown_values_are_rejected() {
    let normalized = normalize_song_ref(
        &json!({
            "source": "unknown",
            "platform": "netease",
            "songId": " 42 ",
            "addedAtMs": "123tail"
        }),
        9.0,
    )
    .unwrap();
    assert_eq!(normalized.source, "wy");
    assert_eq!(normalized.added_at_ms, 123.0);
    assert!(normalize_song_ref(&json!({"platform":"local", "id":"1"}), 9.0).is_none());
    assert!(normalize_song_ref(&json!({"source":"future", "id":"1"}), 9.0).is_none());
    assert!(normalize_song_ref(&json!({"source":"wy", "id":"  "}), 9.0).is_none());
}

#[test]
fn normalizes_playlist_aliases_and_uses_distinct_created_updated_priority() {
    let playlist = normalize_online_playlist(
        &json!({
            "id":"list-1", "name":"  Mix ", "source":"tx", "sourceId":"remote-1",
            "type":"playlist", "importedAt":"2024-01-01T00:00:00Z",
            "updatedAt":"2024-01-03T00:00:00Z", "createdAtMs": 10, "updatedAtMs": 20,
            "songs":[{"source":"wy", "id":"1"}, null]
        }),
        50.0,
    )
    .unwrap();

    assert_eq!(playlist.id, "list-1");
    assert_eq!(playlist.name, "Mix");
    assert_eq!(playlist.external_source, Some(Some("tx".to_owned())));
    assert_eq!(playlist.external_type, Some(Some("playlist".to_owned())));
    assert_eq!(playlist.external_id, Some(Some("remote-1".to_owned())));
    assert_eq!(playlist.created_at_ms, 10.0);
    assert_eq!(playlist.updated_at_ms, 20.0);
    assert_eq!(playlist.songs.len(), 1);
}

#[test]
fn maps_all_supported_song_platforms_and_derives_netease_favorites_once() {
    assert_eq!(
        map_platform_to_backup_source(&SongPlatform::Netease),
        Some("wy")
    );
    assert_eq!(map_platform_to_backup_source(&SongPlatform::Qq), Some("tx"));
    assert_eq!(
        map_platform_to_backup_source(&SongPlatform::Kuwo),
        Some("kw")
    );
    assert_eq!(
        map_platform_to_backup_source(&SongPlatform::Kugou),
        Some("kg")
    );
    assert_eq!(
        map_platform_to_backup_source(&SongPlatform::Migu),
        Some("mg")
    );
    assert_eq!(map_platform_to_backup_source(&SongPlatform::Local), None);

    let derived =
        derive_online_favorites_for_backup(&[7, 7], &[song("tx", "2", 1.0, Some("qq"))], 50.0);
    assert_eq!(
        derived
            .iter()
            .map(|item| item.song_id.as_str())
            .collect::<Vec<_>>(),
        vec!["7", "2"]
    );
    assert_eq!(derived[0].added_at_ms, 50.0);

    let exact_identity = derive_online_favorites_for_backup(
        &[7],
        &[song("wy", "007", 1.0, Some("not the same ID string"))],
        50.0,
    );
    assert_eq!(exact_identity[0].song_id, "7");
    assert_eq!(exact_identity[0].name, Some(None));

    let duplicate_raw = derive_online_favorites_for_backup(
        &[7],
        &[
            song("wy", "7", 1.0, Some("first")),
            song("wy", "7", 2.0, Some("last")),
        ],
        50.0,
    );
    assert_eq!(duplicate_raw[0].name, Some(Some("last".to_owned())));
}

#[test]
fn preferred_favorites_keep_order_and_fall_back_to_missing_metadata() {
    let merged = merge_backup_favorites(
        &[
            song("wy", "1", 0.0, None),
            song("tx", "2", 20.0, Some("preferred")),
        ],
        &[
            song("wy", "1", 10.0, Some("fallback")),
            song("kg", "3", 30.0, Some("extra")),
        ],
        99.0,
    );

    assert_eq!(
        merged
            .iter()
            .map(|item| item.song_id.as_str())
            .collect::<Vec<_>>(),
        vec!["1", "2", "3"]
    );
    assert_eq!(merged[0].added_at_ms, 10.0);
    assert_eq!(merged[0].name, Some(Some("fallback".to_owned())));
    assert_eq!(merged[1].name, Some(Some("preferred".to_owned())));
}

#[test]
fn playlist_song_merge_keeps_preferred_order_then_adds_unmatched_fallbacks() {
    let merged = merge_backup_playlist_songs(
        &[
            song("wy", "1", 0.0, Some("primary")),
            song("tx", "2", 2.0, None),
        ],
        &[
            song("wy", "1", 1.0, Some("fallback")),
            song("kg", "3", 3.0, Some("extra")),
        ],
        99.0,
    );

    assert_eq!(
        merged
            .iter()
            .map(|item| item.song_id.as_str())
            .collect::<Vec<_>>(),
        vec!["1", "2", "3"]
    );
    assert_eq!(merged[0].added_at_ms, 1.0);
    assert_eq!(merged[0].name, Some(Some("primary".to_owned())));
    assert_eq!(merged[1].added_at_ms, 2.0);
}
