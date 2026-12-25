//! Persisted Netease auth store state (the `auth` document).
//!
//! Mirrors `useAuthStore` in `src/stores/authStore.ts`: login state, cookie,
//! user data, cached daily recommendation / user playlist groups and the
//! cloud like-song ids.  The cloud like list is distinct from the app-level
//! favorites in [`crate::library::UserLibraryState`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NeteaseLoginType {
    Qr,
    Cookie,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseUserData {
    pub user_id: i64,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vip_type: Option<i32>,
}

#[cfg(not(target_arch = "wasm32"))]
impl From<&crate::netease::auth::NeteaseUserAccount> for NeteaseUserData {
    fn from(account: &crate::netease::auth::NeteaseUserAccount) -> Self {
        Self {
            user_id: account.user_id,
            nickname: account.nickname.clone(),
            avatar_url: account.avatar_url.clone(),
            signature: (!account.signature.is_empty()).then(|| account.signature.clone()),
            vip_type: (account.vip_type != 0).then_some(account.vip_type),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteasePlaylistSummaryData {
    pub id: Value,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribed: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseDailyRecommendData {
    #[serde(default)]
    pub timestamp: Option<i64>,
    #[serde(default)]
    pub songs: Vec<Value>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseUserPlaylistsData {
    #[serde(default)]
    pub user_id: i64,
    #[serde(default)]
    pub playlists: Vec<NeteasePlaylistSummaryData>,
    #[serde(default)]
    pub created_playlists: Vec<NeteasePlaylistSummaryData>,
    #[serde(default)]
    pub collected_playlists: Vec<NeteasePlaylistSummaryData>,
    #[serde(default)]
    pub last_updated: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseAuthDocumentState {
    #[serde(default)]
    pub is_logged_in: bool,
    #[serde(default)]
    pub login_type: Option<NeteaseLoginType>,
    #[serde(default)]
    pub user_data: Option<NeteaseUserData>,
    #[serde(default)]
    pub cookie: Option<String>,
    #[serde(default)]
    pub login_expire_time: Option<i64>,
    #[serde(default)]
    pub last_login_time: Option<i64>,
    #[serde(default)]
    pub daily_recommend: NeteaseDailyRecommendData,
    #[serde(default)]
    pub user_playlists: NeteaseUserPlaylistsData,
    #[serde(default)]
    pub like_song_ids: Vec<i64>,
}

impl NeteaseAuthDocumentState {
    pub fn from_document(value: Option<&Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let raw = value.get("state").unwrap_or(value);
        let mut state: Self = serde_json::from_value(raw.clone()).unwrap_or_default();
        state.normalize();
        state
    }

    pub fn to_document(&self) -> Value {
        serde_json::json!({
            "state": self,
            "version": 0,
        })
    }

    fn normalize(&mut self) {
        if self
            .cookie
            .as_deref()
            .is_some_and(|cookie| cookie.trim().is_empty())
        {
            self.cookie = None;
        }
        if self.cookie.is_none() {
            self.is_logged_in = false;
            self.user_data = None;
        }
        if let Some(cookie) = &mut self.cookie {
            *cookie = cookie.trim().to_owned();
        }
        self.like_song_ids.sort_unstable();
        self.like_song_ids.dedup();
    }

    /// Apply a successful login (`setLoginData` in the legacy store).
    pub fn set_login_data(
        &mut self,
        user_data: NeteaseUserData,
        cookie: impl Into<String>,
        login_type: NeteaseLoginType,
        expire_time: Option<i64>,
        now_ms: i64,
    ) {
        self.is_logged_in = true;
        self.user_data = Some(user_data);
        self.cookie = Some(cookie.into());
        self.login_type = Some(login_type);
        self.login_expire_time = expire_time;
        self.last_login_time = Some(now_ms);
    }

    pub fn logout(&mut self) {
        *self = Self::default();
    }

    pub fn update_user_data(&mut self, patch: NeteaseUserData) {
        if let Some(current) = &mut self.user_data {
            current.nickname = patch.nickname;
            current.avatar_url = patch.avatar_url;
            current.signature = patch.signature;
            current.vip_type = patch.vip_type;
        }
    }

    pub fn is_like_song(&self, id: i64) -> bool {
        self.like_song_ids.contains(&id)
    }

    pub fn set_like_song_ids(&mut self, ids: Vec<i64>) {
        self.like_song_ids = ids;
        self.normalize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn auth_document_round_trips_and_normalizes_cookie_and_likes() {
        let state = NeteaseAuthDocumentState::from_document(Some(&json!({
            "state": {
                "isLoggedIn": true,
                "loginType": "cookie",
                "cockie": null,
                "cookie": "  MUSIC_U=abc; __csrf=1  ",
                "userData": {"userId": 42, "nickname": "Me", "avatarUrl": "https://example.test/a.png", "vipType": 11},
                "likeSongIds": [3, 1, 3, 2],
                "dailyRecommend": {"timestamp": 1000, "songs": []},
                "userPlaylists": {"userId": 42, "playlists": [], "createdPlaylists": [], "collectedPlaylists": [], "lastUpdated": null}
            }
        })));
        assert_eq!(state.cookie.as_deref(), Some("MUSIC_U=abc; __csrf=1"));
        assert!(state.is_logged_in);
        assert_eq!(state.like_song_ids, vec![1, 2, 3]);
        assert_eq!(state.user_data.as_ref().unwrap().user_id, 42);
        assert_eq!(state.login_type, Some(NeteaseLoginType::Cookie));

        let restored = NeteaseAuthDocumentState::from_document(Some(&state.to_document()));
        assert_eq!(restored, state);
    }

    #[test]
    fn missing_or_blank_cookie_forces_logged_out_state() {
        let state = NeteaseAuthDocumentState::from_document(Some(&json!({
            "state": {
                "isLoggedIn": true,
                "cookie": "   ",
                "userData": {"userId": 1, "nickname": "x", "avatarUrl": ""}
            }
        })));
        assert!(!state.is_logged_in);
        assert!(state.cookie.is_none());
        assert!(state.user_data.is_none());
    }

    #[test]
    fn login_logout_update_and_likes_match_legacy_store() {
        let mut state = NeteaseAuthDocumentState::default();
        state.set_login_data(
            NeteaseUserData {
                user_id: 7,
                nickname: "Nick".to_owned(),
                avatar_url: "https://example.test/7.png".to_owned(),
                signature: None,
                vip_type: None,
            },
            "MUSIC_U=token",
            NeteaseLoginType::Qr,
            Some(999),
            1234,
        );
        assert!(state.is_logged_in);
        assert_eq!(state.last_login_time, Some(1234));
        assert_eq!(state.login_expire_time, Some(999));
        state.set_like_song_ids(vec![5, 4, 5]);
        assert!(state.is_like_song(5));
        assert_eq!(state.like_song_ids, vec![4, 5]);
        state.update_user_data(NeteaseUserData {
            user_id: 7,
            nickname: "New".to_owned(),
            avatar_url: "https://example.test/new.png".to_owned(),
            signature: Some("hi".to_owned()),
            vip_type: Some(1),
        });
        assert_eq!(state.user_data.as_ref().unwrap().nickname, "New");
        state.logout();
        assert_eq!(state, NeteaseAuthDocumentState::default());
    }

    #[test]
    fn user_account_maps_into_user_data() {
        let account = crate::netease::auth::NeteaseUserAccount {
            user_id: 9,
            nickname: "N".to_owned(),
            avatar_url: "A".to_owned(),
            signature: String::new(),
            vip_type: 0,
        };
        let data = NeteaseUserData::from(&account);
        assert_eq!(data.user_id, 9);
        assert_eq!(data.signature, None);
        assert_eq!(data.vip_type, None);
    }
}
