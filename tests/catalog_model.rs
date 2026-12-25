use lilt::model::catalog::{
    AggregateSearchResult, Album, AlbumDetail, OnlinePlaylist, OnlinePlaylistSong,
    PaginatedSongsResult, Playlist, PlaylistDetail, PlaylistSortOption, PlaylistSummary,
    PlaylistTagGroup, PlaylistTagInfo, PlaylistTagItem, RecommendPlaylist, RecommendPlaylistPage,
    SearchResult, Toplist,
};
use lilt::model::song::{Platform, Song, SongPlatform};

fn song() -> Song {
    serde_json::from_value(serde_json::json!({
        "id": "s1",
        "name": "Song",
        "artist": "Artist",
        "album": "Album",
        "duration": 120.0,
        "platform": "netease"
    }))
    .unwrap()
}

#[test]
fn album_and_album_detail_keep_nested_songs_and_optional_fields() {
    let album: Album = serde_json::from_value(serde_json::json!({
        "id": "a1",
        "name": "Album",
        "artist": "Artist",
        "artistId": "ar1",
        "platform": "netease",
        "songs": []
    }))
    .unwrap();
    assert_eq!(serde_json::to_value(album).unwrap()["artistId"], "ar1");

    let detail: AlbumDetail = serde_json::from_value(serde_json::json!({
        "id": "a1",
        "name": "Album",
        "artist": "Artist",
        "description": "Description",
        "platform": "netease",
        "songs": [{
            "id": "s1", "name": "Song", "artist": "Artist", "album": "Album",
            "duration": 120.0, "platform": "netease"
        }]
    }))
    .unwrap();
    assert_eq!(detail.songs.len(), 1);
    assert_eq!(
        serde_json::to_value(detail).unwrap()["description"],
        "Description"
    );
}

#[test]
fn playlist_and_summary_keep_the_existing_shape() {
    let playlist: Playlist = serde_json::from_value(serde_json::json!({
        "id": "p1", "name": "Playlist", "songs": [], "songCount": 0,
        "createdAt": "2026-01-01", "updatedAt": "2026-01-02", "isPublic": false,
        "platform": "netease"
    }))
    .unwrap();
    let encoded = serde_json::to_value(playlist).unwrap();
    assert_eq!(encoded["songCount"], 0);
    assert_eq!(encoded["isPublic"], false);
    assert!(encoded.get("playCount").is_none());

    let summary: PlaylistSummary = serde_json::from_value(serde_json::json!({
        "id": "p1", "name": "Playlist", "creator": "User", "trackCount": 3,
        "platform": "netease"
    }))
    .unwrap();
    assert_eq!(serde_json::to_value(summary).unwrap()["trackCount"], 3);
}

#[test]
fn online_playlist_preserves_optional_nullable_fields() {
    let stored = serde_json::json!({
        "id": "local-online-1", "sourceId": "remote-1", "source": "qq", "name": "Playlist",
        "songs": [], "songCount": 0, "importedAt": "2026-01-01", "externalType": null,
        "lastSyncedAt": null, "lastSyncError": "network"
    });
    let playlist: OnlinePlaylist = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(serde_json::to_value(playlist).unwrap(), stored);

    let missing: OnlinePlaylist = serde_json::from_value(serde_json::json!({
        "id": "local-online-1", "sourceId": "remote-1", "source": "qq", "name": "Playlist",
        "songs": [], "songCount": 0, "importedAt": "2026-01-01"
    }))
    .unwrap();
    assert!(
        serde_json::to_value(missing)
            .unwrap()
            .get("externalType")
            .is_none()
    );
}

#[test]
fn online_playlist_song_keeps_quality_string_values() {
    let stored = serde_json::json!({
        "id": "s1", "name": "Song", "artist": "Artist", "album": "Album",
        "duration": 120.0, "platform": "qq", "types": ["flac", "320k", "128k"]
    });
    let song: OnlinePlaylistSong = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(serde_json::to_value(song).unwrap(), stored);
}

#[test]
fn search_result_and_aggregate_result_keep_platform_grouping() {
    let result: SearchResult = serde_json::from_value(serde_json::json!({
        "songs": [{"id":"s1","name":"Song","artist":"Artist","album":"Album","duration":120.0,"platform":"netease"}],
        "hasMore": true, "total": 10
    }))
    .unwrap();
    assert_eq!(result.songs.len(), 1);
    assert_eq!(serde_json::to_value(result).unwrap()["hasMore"], true);

    let aggregate: AggregateSearchResult = serde_json::from_value(serde_json::json!({
        "keyword": "song", "total": 1,
        "results": [{"platform":"netease","songs":[]}]
    }))
    .unwrap();
    assert_eq!(aggregate.results[0].platform, Platform::Netease);
}

#[test]
fn toplist_and_recommendation_types_round_trip() {
    let toplist: Toplist = serde_json::from_value(serde_json::json!({
        "id":"top-1", "name":"Top", "platform":"netease", "updateTime":"daily"
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(toplist).unwrap()["updateTime"],
        "daily"
    );

    let recommend: RecommendPlaylist = serde_json::from_value(serde_json::json!({
        "id":"p1", "name":"Playlist", "cover":"cover", "platform":"netease"
    }))
    .unwrap();
    assert_eq!(serde_json::to_value(recommend).unwrap()["cover"], "cover");

    let page: RecommendPlaylistPage = serde_json::from_value(serde_json::json!({
        "playlists":[], "total":0, "page":1, "limit":20, "hasMore":false
    }))
    .unwrap();
    assert_eq!(page.limit, 20);
}

#[test]
fn playlist_sort_and_tag_types_keep_camel_case() {
    let sort: PlaylistSortOption =
        serde_json::from_value(serde_json::json!({"id":"hot","name":"Hot"})).unwrap();
    assert_eq!(serde_json::to_value(sort).unwrap()["name"], "Hot");

    let tag = PlaylistTagItem {
        id: "tag".to_owned(),
        name: "Mood".to_owned(),
        parent_id: Some("root".to_owned()),
        parent_name: Some("Root".to_owned()),
        platform: Platform::Netease,
    };
    let encoded = serde_json::to_value(tag).unwrap();
    assert_eq!(encoded["parentId"], "root");

    let group: PlaylistTagGroup =
        serde_json::from_value(serde_json::json!({"name":"Mood","list":[]})).unwrap();
    assert_eq!(
        serde_json::to_value(group).unwrap()["list"],
        serde_json::json!([])
    );

    let info: PlaylistTagInfo = serde_json::from_value(serde_json::json!({
        "hotTag":[], "tags":[{"name":"Mood","list":[]}], "platform":"qq"
    }))
    .unwrap();
    assert_eq!(serde_json::to_value(info).unwrap()["platform"], "qq");
}

#[test]
fn playlist_detail_and_paginated_songs_keep_info() {
    let detail: PlaylistDetail = serde_json::from_value(serde_json::json!({
        "id":"p1", "name":"Playlist", "description":"Description", "cover":"cover",
        "author":"User", "songs":[], "platform":"netease"
    }))
    .unwrap();
    let result: PaginatedSongsResult = serde_json::from_value(serde_json::json!({
        "songs":[], "total":0, "page":1, "limit":50, "hasMore":false,
        "info": serde_json::to_value(detail).unwrap()
    }))
    .unwrap();
    assert_eq!(result.info.unwrap().author, "User");
}

#[test]
fn local_playlist_platform_remains_optional() {
    let playlist: Playlist = serde_json::from_value(serde_json::json!({
        "id":"p1", "name":"Local", "songs":[], "songCount":0,
        "createdAt":"date", "updatedAt":"date", "isPublic":false
    }))
    .unwrap();
    assert_eq!(playlist.platform, None);
    let _ = song();
    let _ = SongPlatform::Local;
}
