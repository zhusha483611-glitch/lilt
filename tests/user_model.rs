use lilt::model::song::AudioQuality;
use lilt::model::user::{Language, Theme, User, UserPreferences, UserRole};

#[test]
fn user_and_preferences_keep_literals_and_camel_case() {
    let stored = serde_json::json!({
        "id": "user-1",
        "username": "listener",
        "email": "listener@example.test",
        "nickname": "Listener",
        "createdAt": "2026-01-01T00:00:00Z",
        "role": "user",
        "preferences": {
            "theme": "system",
            "quality": "flac",
            "language": "zh-CN",
            "autoPlay": true,
            "showLyrics": false
        }
    });
    let user: User = serde_json::from_value(stored.clone()).unwrap();

    assert_eq!(serde_json::to_value(user).unwrap(), stored);
    assert_eq!(serde_json::to_value(Theme::Dark).unwrap(), "dark");
    assert_eq!(serde_json::to_value(Language::EnUs).unwrap(), "en-US");
    assert_eq!(serde_json::to_value(UserRole::Admin).unwrap(), "admin");
    assert_eq!(serde_json::to_value(AudioQuality::K320).unwrap(), "320k");
}

#[test]
fn user_optional_fields_are_omitted_when_absent() {
    let user = User {
        id: "u".to_owned(),
        username: "name".to_owned(),
        email: None,
        avatar: None,
        nickname: None,
        created_at: "date".to_owned(),
        role: UserRole::User,
        preferences: UserPreferences {
            theme: Theme::Light,
            quality: AudioQuality::K128,
            language: Language::ZhCn,
            auto_play: false,
            show_lyrics: true,
        },
    };

    let encoded = serde_json::to_value(user).unwrap();
    assert!(encoded.get("email").is_none());
    assert!(encoded.get("avatar").is_none());
}
