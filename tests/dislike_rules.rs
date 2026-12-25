use lilt::domain::dislike_rules::{
    filter_disliked_songs, format_dislike_rule, is_disliked_song, parse_dislike_rules,
};
use lilt::model::song::{Song, SongPlatform};

fn song(name: &str, artist: &str) -> Song {
    Song {
        id: name.to_owned(),
        name: name.to_owned(),
        artist: artist.to_owned(),
        artists: None,
        album: String::new(),
        album_id: None,
        duration: 0.0,
        cover: None,
        url: None,
        lrc: None,
        platform: SongPlatform::Local,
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
fn parsing_normalizes_names_and_deduplicates_rules() {
    let parsed = parse_dislike_rules("Song@Singer\nsong@singer\n SONG @ SINGER \n\nSolo\n@Voice");

    assert_eq!(parsed.rules, "song@singer\nsolo\n@voice");
    assert_eq!(parsed.count(), 3);
}

#[test]
fn matching_supports_song_singer_and_pair_rules() {
    let rules = parse_dislike_rules("Track\n@Singer\nOther@Artist");

    assert!(is_disliked_song("track", "Someone", &rules));
    assert!(is_disliked_song("Another", "singer", &rules));
    assert!(is_disliked_song("other", "artist", &rules));
    assert!(!is_disliked_song("other", "someone", &rules));
}

#[test]
fn format_keeps_display_case_and_escapes_rule_separator() {
    assert_eq!(
        format_dislike_rule(Some(" Track@Live "), Some(" Singer ")),
        "Track#Live@Singer"
    );
    assert_eq!(format_dislike_rule(None, Some(" Singer ")), "@Singer");
    assert_eq!(format_dislike_rule(Some("  "), None), "");
}

#[test]
fn extra_rule_parts_are_ignored_like_typescript_split_destructuring() {
    let parsed = parse_dislike_rules("Track@Singer@ignored");

    assert!(is_disliked_song("track", "singer", &parsed));
    assert_eq!(parsed.rules, "track@singer");
}

#[test]
fn filtering_preserves_input_order_and_returns_all_songs_when_empty() {
    let songs = vec![
        song("keep", "artist"),
        song("blocked", "artist"),
        song("also keep", "artist"),
    ];
    let rules = parse_dislike_rules("blocked");
    let filtered = filter_disliked_songs(&songs, &rules);

    assert_eq!(
        filtered
            .iter()
            .map(|song| song.name.as_str())
            .collect::<Vec<_>>(),
        vec!["keep", "also keep"]
    );
    let empty = parse_dislike_rules("");
    assert_eq!(filter_disliked_songs(&songs, &empty).len(), songs.len());
}
