use lilt::model::lyrics_comments::{
    LyricData, LyricWord, SongComment, SongCommentPage, SongCommentUser,
};
use lilt::model::song::LxSourcePlatform;

#[test]
fn lyric_word_and_data_keep_millisecond_fields() {
    let stored = serde_json::json!({
        "startTime": 1000.0,
        "endTime": 2500.0,
        "text": "word"
    });
    let word: LyricWord = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(serde_json::to_value(word).unwrap(), stored);

    let lyric: LyricData = serde_json::from_value(serde_json::json!({
        "lyric": "line", "tlyric": "translation", "rlyric": "romanized"
    }))
    .unwrap();
    let encoded = serde_json::to_value(lyric).unwrap();
    assert_eq!(encoded["tlyric"], "translation");
    assert!(encoded.get("lxlyric").is_none());
}

#[test]
fn comment_user_and_comment_keep_nested_replies() {
    let stored = serde_json::json!({
        "id": "c1",
        "rootId": "root",
        "text": "Comment",
        "time": 1700000000,
        "timeStr": "date",
        "images": ["image"],
        "likedCount": 4,
        "liked": true,
        "replyNum": 1,
        "user": {"id": "u1", "name": "Listener"},
        "reply": [{"id":"c2","text":"Reply","user":{"name":"Someone"}}]
    });
    let comment: SongComment = serde_json::from_value(stored.clone()).unwrap();
    let encoded = serde_json::to_value(comment).unwrap();
    assert_eq!(encoded["time"].as_f64(), Some(1_700_000_000.0));
    assert_eq!(encoded["reply"][0]["text"], stored["reply"][0]["text"]);
    assert_eq!(encoded["rootId"], stored["rootId"]);

    let user: SongCommentUser =
        serde_json::from_value(serde_json::json!({"name":"Listener"})).unwrap();
    assert!(serde_json::to_value(user).unwrap().get("id").is_none());
}

#[test]
fn comment_page_uses_legacy_lx_source_literals() {
    let page = SongCommentPage {
        source: LxSourcePlatform::Wy,
        comments: Vec::new(),
        total: 0,
        page: 1,
        limit: 20,
        max_page: 0,
    };
    let encoded = serde_json::to_value(page).unwrap();
    assert_eq!(encoded["source"], "wy");
    assert_eq!(encoded["maxPage"], 0);
}
