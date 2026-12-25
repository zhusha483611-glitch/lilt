use lilt::domain::playlist_source::{
    get_online_playlist_browse_path, resolve_playlist_source_label,
};

#[test]
fn online_playlist_browse_path_encodes_id_as_a_uri_component() {
    assert_eq!(
        get_online_playlist_browse_path("我的 歌单/1?"),
        "/my-online-playlist/%E6%88%91%E7%9A%84%20%E6%AD%8C%E5%8D%95%2F1%3F"
    );
    assert_eq!(
        get_online_playlist_browse_path("AZaz09-_.!~*'()"),
        "/my-online-playlist/AZaz09-_.!~*'()"
    );
}

#[test]
fn explicit_queue_name_has_priority_and_is_trimmed() {
    assert_eq!(
        resolve_playlist_source_label(Some("favorites"), Some("  自定义名称  ")),
        Some("自定义名称".to_owned())
    );
    assert_eq!(
        resolve_playlist_source_label(Some("favorites"), Some("  ")),
        Some("我喜欢的音乐".to_owned())
    );
}

#[test]
fn built_in_and_prefix_queue_ids_use_the_existing_labels() {
    let cases = [
        ("local-favorites", "本地收藏"),
        ("daily-recommend", "每日推荐"),
        ("recent", "最近播放"),
        ("local-library", "本地音乐"),
        ("personal-fm", "私人 FM"),
        ("netease-new-songs", "新歌速递"),
        ("netease-search", "搜索结果"),
        ("queue", "播放队列"),
        ("search-anything", "搜索结果"),
        ("netease-intelligence-1", "心动模式"),
        ("netease-playlist-2", "网易云歌单"),
        ("online-playlist-3", "在线歌单"),
        ("my-online-playlist-4", "在线歌单"),
        ("online-album-5", "专辑"),
        ("album-6", "专辑"),
        ("artist-7", "歌手"),
        ("toplist-8", "排行榜"),
        ("local-album-9", "本地专辑"),
        ("local-artist-10", "本地歌手"),
        ("local_playlist_11", "本地歌单"),
    ];

    for (id, label) in cases {
        assert_eq!(
            resolve_playlist_source_label(Some(id), None),
            Some(label.to_owned())
        );
    }
}

#[test]
fn empty_and_unknown_queue_ids_have_no_label() {
    assert_eq!(resolve_playlist_source_label(None, None), None);
    assert_eq!(resolve_playlist_source_label(Some(""), None), None);
    assert_eq!(resolve_playlist_source_label(Some("unknown"), None), None);
}
