#[path = "../src/playback/resource.rs"]
mod resource;

use resource::{
    has_song_runtime_url, is_probably_url, is_remote_http_url, to_file_url_from_local_path,
};

#[test]
fn local_paths_become_file_urls_with_uri_encoding() {
    assert_eq!(
        to_file_url_from_local_path(Some(r"C:\Music\track name.flac")),
        Some("file:///C:/Music/track%20name.flac".to_owned())
    );
    assert_eq!(
        to_file_url_from_local_path(Some("/music/歌 曲.flac")),
        Some("file:///music/%E6%AD%8C%20%E6%9B%B2.flac".to_owned())
    );
}

#[test]
fn file_url_is_returned_without_normalizing_its_contents() {
    assert_eq!(
        to_file_url_from_local_path(Some("FILE:///music/a%20b.flac")),
        Some("FILE:///music/a%20b.flac".to_owned())
    );
}

#[test]
fn empty_or_absent_local_paths_have_no_file_url() {
    assert_eq!(to_file_url_from_local_path(None), None);
    assert_eq!(to_file_url_from_local_path(Some("")), None);
}

#[test]
fn url_checks_keep_distinct_syntax_and_remote_http_rules() {
    assert!(is_probably_url("  //cdn.example.test/audio  "));
    assert!(is_probably_url("file:///music/track.flac"));
    assert!(!is_probably_url("music/track.flac"));
    assert!(is_remote_http_url("https://music.example.test/track"));
    assert!(is_remote_http_url("HTTP://music.example.test/track"));
    assert!(!is_remote_http_url(" https://music.example.test/track"));
}

#[test]
fn runtime_song_url_accepts_any_probable_url_scheme() {
    assert!(has_song_runtime_url(Some("file:///music/track.flac")));
    assert!(has_song_runtime_url(Some("//cdn.example.test/audio")));
    assert!(!has_song_runtime_url(Some("local/track.flac")));
    assert!(!has_song_runtime_url(None));
}
