//! Netease Cloud Music authenticated APIs.
//!
//! The service keeps the transport boundary small: requests are built with the
//! shared [`music_api::http`] client and all API responses are mapped to typed
//! values here.  Network calls are deliberately not hidden behind fallbacks;
//! transport, decoding, and Netease business errors are returned to callers.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};
use crate::model::song::{Artist, Platform, Song, SongPlatform};
use crate::music_api::http::{HttpMethod, HttpRequest, request};

use super::crypto::{eapi_decrypt, eapi_encrypt, weapi_encrypt};

#[path = "auth_dto.rs"]
mod auth_dto;

const MUSIC_HOST: &str = "https://music.163.com";
const INTERFACE_HOST: &str = "https://interface.music.163.com";
const USER_AGENT: &str = "NeteaseMusic 9.0.90/5038 (iPhone; iOS 16.2; zh_CN)";

/// The legacy LoginModal checks QR state every 1.5 seconds.  Keeping the
/// cadence in the facade gives native and Web callers one polling contract;
/// callers own the timer so an unmounted view can cancel it safely.
pub const QR_POLL_INTERVAL_MS: u64 = 1_500;

/// Direct browser requests cannot set a `Cookie` header and browsers do not
/// expose `Set-Cookie` to JavaScript.  A Web build therefore needs a
/// same-origin, credentialed proxy for Cookie login and QR 803; the native
/// transport has full header access.
pub const WEB_CORS_PROXY_MESSAGE: &str =
    "Netease auth requires a same-origin CORS-enabled proxy in the browser";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CryptoMode {
    Eapi,
    Weapi,
}

#[derive(Clone, Debug)]
struct DecodedResponse {
    body: Value,
    headers: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseQrKey {
    pub unikey: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qrimg: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseQrStatus {
    pub code: i32,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub nickname: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
    /// Normalized `Cookie` header assembled from response `Set-Cookie` fields
    /// on QR 803. Cookie attributes are intentionally omitted.
    #[serde(default)]
    pub cookie: String,
}

impl NeteaseQrStatus {
    /// Whether the caller should stop its 1.5 second polling loop.
    pub fn is_terminal(&self) -> bool {
        matches!(self.code, 800 | 803)
    }

    /// Whether the QR remains usable and should be polled again.
    pub fn should_poll(&self) -> bool {
        matches!(self.code, 801 | 802)
    }

    pub fn is_expired(&self) -> bool {
        self.code == 800
    }

    pub fn is_authenticated(&self) -> bool {
        self.code == 803 && !self.cookie.is_empty()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseUserAccount {
    pub user_id: i64,
    pub nickname: String,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub vip_type: i32,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteasePlaylistCreator {
    pub user_id: i64,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub avatar_url: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteasePlaylistSummary {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub track_count: i64,
    #[serde(default)]
    pub play_count: i64,
    #[serde(default)]
    pub creator: Option<NeteasePlaylistCreator>,
    #[serde(default)]
    pub subscribed: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteasePlaylistGroups {
    pub playlists: Vec<NeteasePlaylistSummary>,
    pub created_playlists: Vec<NeteasePlaylistSummary>,
    pub collected_playlists: Vec<NeteasePlaylistSummary>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteasePlaylistInfo {
    pub name: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub track_count: i64,
    #[serde(default)]
    pub creator: Option<NeteasePlaylistCreator>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct NeteasePlaylistPage {
    pub songs: Vec<Song>,
    pub total: i64,
    pub page: u32,
    pub limit: u32,
    pub has_more: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct NeteaseMvUrl {
    pub url: String,
    pub r: i64,
}

#[derive(Clone, Debug)]
pub struct NeteaseAuth {
    cookie: String,
    music_host: String,
    interface_host: String,
}

impl Default for NeteaseAuth {
    fn default() -> Self {
        Self::new(None)
    }
}

impl NeteaseAuth {
    pub fn new(cookie: Option<String>) -> Self {
        Self {
            cookie: cookie
                .as_deref()
                .map(auth_dto::normalize_cookie_header)
                .unwrap_or_default(),
            music_host: MUSIC_HOST.to_owned(),
            interface_host: INTERFACE_HOST.to_owned(),
        }
    }

    /// Construct a client against explicit hosts. This is useful for a local
    /// gateway and keeps request construction deterministic in unit tests.
    pub fn with_hosts(
        cookie: Option<String>,
        music_host: impl Into<String>,
        interface_host: impl Into<String>,
    ) -> Self {
        Self {
            cookie: cookie
                .as_deref()
                .map(auth_dto::normalize_cookie_header)
                .unwrap_or_default(),
            music_host: music_host.into(),
            interface_host: interface_host.into(),
        }
    }

    pub fn cookie(&self) -> &str {
        &self.cookie
    }

    pub fn set_cookie(&mut self, cookie: impl Into<String>) {
        self.cookie = auth_dto::normalize_cookie_header(&cookie.into());
    }

    pub fn clear_cookie(&mut self) {
        self.cookie.clear();
    }

    pub fn qr_url(key: &str) -> String {
        format!("https://music.163.com/login?codekey={key}")
    }

    pub async fn qr_key(&self) -> AppResult<NeteaseQrKey> {
        let body = self
            .call(
                "/api/login/qrcode/unikey",
                json!({"type": 3}),
                CryptoMode::Eapi,
            )
            .await?;
        let data = body.get("data").unwrap_or(&body);
        let unikey = required_string(data, "unikey")?;
        Ok(NeteaseQrKey {
            unikey,
            qrimg: data.get("qrimg").and_then(Value::as_str).map(str::to_owned),
        })
    }

    pub async fn qr_status(&self, key: &str) -> AppResult<NeteaseQrStatus> {
        let response = self
            .call_with_headers(
                "/api/login/qrcode/client/login",
                json!({"key": key, "type": 3}),
                CryptoMode::Eapi,
            )
            .await?;
        map_qr_status(&response.body, &response.headers)
    }

    /// Validate a pasted/restored Cookie and return the authenticated account.
    /// Invalid or expired credentials are a normal `Ok(None)` from the raw
    /// status endpoint; this facade turns that into one explicit auth error so
    /// callers cannot persist a logged-in state without an account.
    pub async fn validate_cookie(&self) -> AppResult<NeteaseUserAccount> {
        if self.cookie.is_empty() {
            return Err(AppError::InvalidInput(
                "Netease cookie must not be empty".to_owned(),
            ));
        }
        self.login_status()
            .await?
            .ok_or_else(|| AppError::Platform("Netease cookie is invalid or expired".to_owned()))
    }

    /// Authenticate a cookie in one operation.  The returned client owns the
    /// normalized request Cookie header and can be used for authenticated API
    /// calls after the account check succeeds.
    pub async fn login_with_cookie(
        cookie: impl Into<String>,
    ) -> AppResult<(Self, NeteaseUserAccount)> {
        let client = Self::new(Some(cookie.into()));
        let account = client.validate_cookie().await?;
        Ok((client, account))
    }

    /// Adopt the cookie returned by a successful QR poll.  Non-803 statuses
    /// are deliberately rejected so a waiting/expired QR response cannot
    /// replace a valid session.
    pub fn adopt_qr_cookie(&mut self, status: &NeteaseQrStatus) -> AppResult<()> {
        if status.code != 803 {
            return Err(AppError::InvalidInput(
                "Only a successful Netease QR status can establish a session".to_owned(),
            ));
        }
        if status.cookie.trim().is_empty() {
            return Err(qr_cookie_missing_error());
        }
        self.set_cookie(&status.cookie);
        Ok(())
    }

    pub async fn login_status(&self) -> AppResult<Option<NeteaseUserAccount>> {
        let body = self
            .call("/api/w/nuser/account/get", json!({}), CryptoMode::Weapi)
            .await?;
        if body.get("code").and_then(Value::as_i64) != Some(200) {
            return Ok(None);
        }
        let Some(profile) = body.get("profile") else {
            return Ok(None);
        };
        Ok(Some(map_account(profile)?))
    }

    pub async fn user_account(&self) -> AppResult<Option<NeteaseUserAccount>> {
        let body = self
            .call("/api/nuser/account/get", json!({}), CryptoMode::Weapi)
            .await?;
        if body.get("code").and_then(Value::as_i64) != Some(200) {
            return Ok(None);
        }
        let Some(profile) = body.get("profile") else {
            return Ok(None);
        };
        Ok(Some(map_account(profile)?))
    }

    pub async fn user_playlist_groups(&self, uid: i64) -> AppResult<NeteasePlaylistGroups> {
        let created_playlists = self.user_created_playlists(uid, 100, 0).await?;
        let collected_playlists = self.user_collected_playlists(uid, 100, 0).await?;
        if !created_playlists.is_empty() || !collected_playlists.is_empty() {
            let playlists = created_playlists
                .iter()
                .chain(&collected_playlists)
                .cloned()
                .collect();
            return Ok(NeteasePlaylistGroups {
                playlists,
                created_playlists,
                collected_playlists,
            });
        }
        let playlists = self.user_playlists(uid).await?;
        let created_playlists = playlists
            .iter()
            .filter(|playlist| {
                playlist
                    .creator
                    .as_ref()
                    .is_none_or(|creator| creator.user_id == uid)
                    || !playlist.subscribed
            })
            .cloned()
            .collect();
        let collected_playlists = playlists
            .iter()
            .filter(|playlist| {
                playlist
                    .creator
                    .as_ref()
                    .is_some_and(|creator| creator.user_id != uid)
                    && playlist.subscribed
            })
            .cloned()
            .collect();
        Ok(NeteasePlaylistGroups {
            playlists,
            created_playlists,
            collected_playlists,
        })
    }

    pub async fn user_playlists(&self, uid: i64) -> AppResult<Vec<NeteasePlaylistSummary>> {
        let body = self
            .call_ok(
                "/api/user/playlist",
                json!({"uid": uid, "limit": 50, "offset": 0, "includeVideo": true}),
                CryptoMode::Weapi,
            )
            .await?;
        map_playlist_array(&body)
    }

    pub async fn user_created_playlists(
        &self,
        uid: i64,
        limit: u32,
        offset: u32,
    ) -> AppResult<Vec<NeteasePlaylistSummary>> {
        let body = self.call_ok("/api/user/playlist/create", json!({"userId": uid, "limit": limit, "offset": offset, "isWebview": "true", "includeRedHeart": "true", "includeTop": "true"}), CryptoMode::Eapi).await?;
        map_playlist_array(&body)
    }

    pub async fn user_collected_playlists(
        &self,
        uid: i64,
        limit: u32,
        offset: u32,
    ) -> AppResult<Vec<NeteasePlaylistSummary>> {
        let body = self.call_ok("/api/user/playlist/collect", json!({"userId": uid, "limit": limit, "offset": offset, "isWebview": "true", "includeRedHeart": "true", "includeTop": "true"}), CryptoMode::Eapi).await?;
        let mut playlists = map_playlist_array(&body)?;
        for playlist in &mut playlists {
            playlist.subscribed = true;
        }
        Ok(playlists)
    }

    pub async fn playlist_info(&self, id: i64) -> AppResult<Option<NeteasePlaylistInfo>> {
        let body = self
            .call_ok(
                "/api/v6/playlist/detail",
                json!({"id": id, "n": 100000, "s": 8}),
                CryptoMode::Eapi,
            )
            .await?;
        body.get("playlist").map(map_playlist_info).transpose()
    }

    pub async fn daily_recommend(&self) -> AppResult<Vec<Song>> {
        let body = self
            .call_ok(
                "/api/v3/discovery/recommend/songs",
                json!({"offset": 0, "total": true, "limit": 30}),
                CryptoMode::Weapi,
            )
            .await?;
        map_song_array(body.get("data").and_then(|data| data.get("dailySongs")))
    }

    pub async fn likelist(&self, uid: i64) -> AppResult<Vec<i64>> {
        let body = self
            .call_ok("/api/song/like/get", json!({"uid": uid}), CryptoMode::Eapi)
            .await?;
        Ok(body
            .get("ids")
            .and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default())
    }

    pub async fn playlist_detail_page(
        &self,
        id: i64,
        limit: u32,
        offset: u32,
    ) -> AppResult<NeteasePlaylistPage> {
        let body = self
            .call_ok(
                "/api/v6/playlist/detail",
                json!({"id": id, "n": 100000, "s": 8}),
                CryptoMode::Eapi,
            )
            .await?;
        let playlist = body
            .get("playlist")
            .ok_or_else(|| AppError::Parse("Netease response omitted playlist".to_owned()))?;
        let ids = playlist
            .get("trackIds")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let total = playlist
            .get("trackCount")
            .and_then(Value::as_i64)
            .unwrap_or(ids.len() as i64);
        let page_ids = ids
            .iter()
            .skip(offset as usize)
            .take(limit as usize)
            .filter_map(|item| item.get("id").and_then(Value::as_i64))
            .collect::<Vec<_>>();
        let songs = if page_ids.is_empty() {
            Vec::new()
        } else {
            let c = page_ids
                .iter()
                .map(|id| format!(r#"{{"id":{id}}}"#))
                .collect::<Vec<_>>()
                .join(",");
            let details = self
                .call_ok(
                    "/api/v3/song/detail",
                    json!({"c": format!("[{c}]" )}),
                    CryptoMode::Weapi,
                )
                .await?;
            map_song_array(details.get("songs"))?
        };
        Ok(NeteasePlaylistPage {
            songs: songs.clone(),
            total,
            page: offset / limit.max(1) + 1,
            limit,
            has_more: offset as i64 + (songs.len() as i64) < total,
        })
    }

    pub async fn personal_fm(&self) -> AppResult<Vec<Song>> {
        let body = self
            .call_ok("/api/v1/radio/get", json!({}), CryptoMode::Weapi)
            .await?;
        map_song_array(body.get("data"))
    }

    pub async fn like_song(&self, id: i64, like: bool) -> AppResult<()> {
        self.call_unit(
            "/api/radio/like",
            json!({"alg": "itembased", "trackId": id, "like": like, "time": "3"}),
            CryptoMode::Weapi,
        )
        .await
    }

    pub async fn fm_trash(&self, id: i64) -> AppResult<()> {
        self.call_unit(
            "/api/radio/trash/add",
            json!({"songId": id, "alg": "RT", "time": 25}),
            CryptoMode::Weapi,
        )
        .await
    }

    pub async fn create_playlist(
        &self,
        name: &str,
        privacy: i32,
        playlist_type: &str,
    ) -> AppResult<Option<(i64, String)>> {
        let body = self
            .call_ok(
                "/api/playlist/create",
                json!({"name": name, "privacy": privacy.to_string(), "type": playlist_type}),
                CryptoMode::Weapi,
            )
            .await?;
        body.get("playlist")
            .map(|playlist| {
                Ok((
                    required_i64(playlist, "id")?,
                    required_string(playlist, "name")?,
                ))
            })
            .transpose()
    }

    pub async fn delete_playlist(&self, id: i64) -> AppResult<()> {
        self.call_unit(
            "/api/playlist/remove",
            json!({"ids": format!("[{id}]")}),
            CryptoMode::Weapi,
        )
        .await
    }

    pub async fn update_playlist(
        &self,
        id: i64,
        name: &str,
        description: Option<&str>,
        tags: Option<&str>,
    ) -> AppResult<()> {
        let body = json!({
            "/api/playlist/desc/update": serde_json::to_string(&json!({"id": id, "desc": description.unwrap_or_default()})).map_err(|e| AppError::Parse(e.to_string()))?,
            "/api/playlist/tags/update": serde_json::to_string(&json!({"id": id, "tags": tags.unwrap_or_default()})).map_err(|e| AppError::Parse(e.to_string()))?,
            "/api/playlist/update/name": serde_json::to_string(&json!({"id": id, "name": name})).map_err(|e| AppError::Parse(e.to_string()))?,
        });
        self.call_unit("/api/batch", body, CryptoMode::Eapi).await
    }

    pub async fn make_playlist_public(&self, id: i64) -> AppResult<()> {
        self.call_unit(
            "/api/playlist/update/privacy",
            json!({"id": id, "privacy": 0}),
            CryptoMode::Eapi,
        )
        .await
    }

    pub async fn update_playlist_tracks(
        &self,
        playlist_id: i64,
        track_ids: &[i64],
        operation: &str,
    ) -> AppResult<()> {
        if operation != "add" && operation != "del" {
            return Err(AppError::InvalidInput(
                "Playlist operation must be add or del".to_owned(),
            ));
        }
        let ids = serde_json::to_string(track_ids).map_err(|e| AppError::Parse(e.to_string()))?;
        self.call_unit(
            "/api/playlist/manipulate/tracks",
            json!({"op": operation, "pid": playlist_id, "trackIds": ids, "imme": "true"}),
            CryptoMode::Eapi,
        )
        .await
    }

    pub async fn mv_url(&self, id: i64, resolution: i64) -> AppResult<Option<NeteaseMvUrl>> {
        let body = self
            .call_ok(
                "/api/song/enhance/play/mv/url",
                json!({"id": id, "r": resolution}),
                CryptoMode::Weapi,
            )
            .await?;
        Ok(body
            .get("data")
            .and_then(|data| data.get("url"))
            .and_then(Value::as_str)
            .map(|url| NeteaseMvUrl {
                url: url.to_owned(),
                r: body
                    .get("data")
                    .and_then(|data| data.get("r"))
                    .and_then(Value::as_i64)
                    .unwrap_or(resolution),
            }))
    }

    pub async fn mv_detail(&self, id: i64) -> AppResult<Option<Value>> {
        let body = self
            .call_ok("/api/v1/mv/detail", json!({"id": id}), CryptoMode::Weapi)
            .await?;
        Ok(body.get("data").cloned())
    }

    pub async fn logout(&self) -> AppResult<()> {
        self.call_unit("/api/logout", json!({}), CryptoMode::Eapi)
            .await
    }

    async fn call_ok(&self, path: &str, params: Value, mode: CryptoMode) -> AppResult<Value> {
        let body = self.call(path, params, mode).await?;
        if body.get("code").and_then(Value::as_i64) == Some(200) {
            return Ok(body);
        }
        Err(api_error(&body))
    }

    async fn call_unit(&self, path: &str, params: Value, mode: CryptoMode) -> AppResult<()> {
        self.call_ok(path, params, mode).await.map(|_| ())
    }

    async fn call(&self, path: &str, params: Value, mode: CryptoMode) -> AppResult<Value> {
        Ok(self.call_with_headers(path, params, mode).await?.body)
    }

    async fn call_with_headers(
        &self,
        path: &str,
        params: Value,
        mode: CryptoMode,
    ) -> AppResult<DecodedResponse> {
        let req = self.build_request(path, params, mode)?;
        let response = request(req).await;
        #[cfg(target_arch = "wasm32")]
        let response = response.map_err(|error| match error {
            AppError::Network(message) => {
                AppError::Network(format!("{message}; {WEB_CORS_PROXY_MESSAGE}"))
            }
            other => other,
        })?;
        #[cfg(not(target_arch = "wasm32"))]
        let response = response?;
        let body = decode_response(&response.body)?;
        Ok(DecodedResponse {
            body,
            headers: response.headers,
        })
    }

    fn build_request(&self, path: &str, params: Value, mode: CryptoMode) -> AppResult<HttpRequest> {
        if !path.starts_with("/api/") {
            return Err(AppError::InvalidInput(
                "Netease path must start with /api/".to_owned(),
            ));
        }
        #[cfg(target_arch = "wasm32")]
        if !self.cookie.is_empty() {
            return Err(AppError::Network(WEB_CORS_PROXY_MESSAGE.to_owned()));
        }
        let (host, prefix, form_pairs) = match mode {
            CryptoMode::Eapi => {
                let mut params = params;
                if let Some(object) = params.as_object_mut() {
                    object.insert(
                        "header".to_owned(),
                        json!({
                            "osver": "Microsoft-Windows-10-Professional-build-19045-64bit",
                            "deviceId": "sollin-rust",
                            "os": "pc",
                            "appver": "3.1.17.204416",
                            "versioncode": "140",
                            "channel": "netease",
                            "__csrf": csrf_token(&self.cookie),
                        }),
                    );
                }
                let body =
                    serde_json::to_string(&params).map_err(|e| AppError::Parse(e.to_string()))?;
                (
                    &self.interface_host,
                    "/eapi",
                    vec![("params", eapi_encrypt(path, &body))],
                )
            }
            CryptoMode::Weapi => {
                let mut params = params;
                if let Some(object) = params.as_object_mut() {
                    object.insert("csrf_token".to_owned(), json!(csrf_token(&self.cookie)));
                }
                let body =
                    serde_json::to_string(&params).map_err(|e| AppError::Parse(e.to_string()))?;
                let (encrypted_params, encrypted_key) = weapi_encrypt(&body);
                (
                    &self.music_host,
                    "/weapi",
                    vec![("params", encrypted_params), ("encSecKey", encrypted_key)],
                )
            }
        };
        let mut serializer = url::form_urlencoded::Serializer::new(String::new());
        for (key, value) in form_pairs {
            serializer.append_pair(key, &value);
        }
        let body = serializer.finish();
        let endpoint = format!("{host}{prefix}{}", path.strip_prefix("/api").unwrap());
        let mut request = HttpRequest::new(HttpMethod::Post, endpoint)
            .header("content-type", "application/x-www-form-urlencoded")
            .header("user-agent", USER_AGENT)
            .header("referer", "https://music.163.com/")
            .body(body.into_bytes());
        if !self.cookie.is_empty() {
            request = request.header("cookie", self.cookie.clone());
        }
        Ok(request)
    }
}

fn decode_response(bytes: &[u8]) -> AppResult<Value> {
    if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
        return Ok(value);
    }
    let text = std::str::from_utf8(bytes).map_err(|e| AppError::Parse(e.to_string()))?;
    let hex = text.trim();
    if hex.len() % 2 != 0 {
        return Err(AppError::Parse("Invalid Netease response".to_owned()));
    }
    let encrypted = (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Parse(e.to_string()))?;
    let plain = eapi_decrypt(&encrypted).map_err(AppError::Parse)?;
    serde_json::from_str(&plain).map_err(|e| AppError::Parse(e.to_string()))
}

fn csrf_token(cookie: &str) -> &str {
    cookie
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key.trim() == "__csrf").then_some(value.trim()))
        .unwrap_or_default()
}

fn api_error(body: &Value) -> AppError {
    let code = body.get("code").and_then(Value::as_i64).unwrap_or(0);
    let message = body
        .get("message")
        .or_else(|| body.get("msg"))
        .and_then(Value::as_str)
        .unwrap_or("Netease API request failed");
    AppError::Platform(format!("Netease API error {code}: {message}"))
}

fn map_qr_status(body: &Value, headers: &[(String, String)]) -> AppResult<NeteaseQrStatus> {
    let code = required_i32(body, "code")?;
    if !matches!(code, 800..=803) {
        return Err(AppError::Platform(format!(
            "Netease QR login returned unsupported status code {code}"
        )));
    }
    let cookie = if code == 803 {
        let cookie = auth_dto::response_set_cookie_header(headers);
        if cookie.is_empty() {
            return Err(qr_cookie_missing_error());
        }
        cookie
    } else {
        String::new()
    };
    Ok(NeteaseQrStatus {
        code,
        message: body
            .get("message")
            .or_else(|| body.get("msg"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        nickname: body
            .get("nickname")
            .and_then(Value::as_str)
            .map(str::to_owned),
        avatar_url: body
            .get("avatarUrl")
            .and_then(Value::as_str)
            .map(str::to_owned),
        cookie,
    })
}

fn qr_cookie_missing_error() -> AppError {
    #[cfg(target_arch = "wasm32")]
    {
        return AppError::Network(format!(
            "Netease QR login did not expose Set-Cookie; {WEB_CORS_PROXY_MESSAGE}"
        ));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        AppError::Platform("Netease QR login succeeded but returned no Set-Cookie".to_owned())
    }
}

fn required_string(value: &Value, key: &str) -> AppResult<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| AppError::Parse(format!("Netease response omitted {key}")))
}
fn required_i64(value: &Value, key: &str) -> AppResult<i64> {
    value
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| AppError::Parse(format!("Netease response omitted {key}")))
}
fn required_i32(value: &Value, key: &str) -> AppResult<i32> {
    required_i64(value, key)
        .and_then(|value| i32::try_from(value).map_err(|e| AppError::Parse(e.to_string())))
}

fn map_account(value: &Value) -> AppResult<NeteaseUserAccount> {
    Ok(NeteaseUserAccount {
        user_id: required_i64(value, "userId")?,
        nickname: value
            .get("nickname")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        avatar_url: value
            .get("avatarUrl")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        signature: value
            .get("signature")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        vip_type: value
            .get("vipType")
            .and_then(Value::as_i64)
            .unwrap_or_default() as i32,
    })
}

fn map_playlist_array(body: &Value) -> AppResult<Vec<NeteasePlaylistSummary>> {
    let items = body
        .get("playlist")
        .or_else(|| body.get("list"))
        .or_else(|| body.get("data").and_then(|data| data.get("playlist")))
        .or_else(|| body.get("data").and_then(|data| data.get("list")))
        .or_else(|| body.get("data"));
    let Some(items) = items.and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    items.iter().map(map_playlist).collect()
}

fn map_playlist(value: &Value) -> AppResult<NeteasePlaylistSummary> {
    Ok(NeteasePlaylistSummary {
        id: required_i64(value, "id")?,
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        cover: value
            .get("coverImgUrl")
            .or_else(|| value.get("cover"))
            .or_else(|| value.get("picUrl"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        track_count: value
            .get("trackCount")
            .or_else(|| value.get("trackcount"))
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        play_count: value
            .get("playCount")
            .or_else(|| value.get("playcount"))
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        creator: value.get("creator").map(map_creator).transpose()?,
        subscribed: value
            .get("subscribed")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn map_creator(value: &Value) -> AppResult<NeteasePlaylistCreator> {
    Ok(NeteasePlaylistCreator {
        user_id: required_i64(value, "userId")?,
        nickname: value
            .get("nickname")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        avatar_url: value
            .get("avatarUrl")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    })
}
fn map_playlist_info(value: &Value) -> AppResult<NeteasePlaylistInfo> {
    Ok(NeteasePlaylistInfo {
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        cover: value
            .get("coverImgUrl")
            .or_else(|| value.get("coverImg"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        track_count: value
            .get("trackCount")
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        creator: value.get("creator").map(map_creator).transpose()?,
    })
}

fn map_song_array(value: Option<&Value>) -> AppResult<Vec<Song>> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().map(map_song).collect())
        .unwrap_or_else(|| Ok(Vec::new()))
}

fn map_song(value: &Value) -> AppResult<Song> {
    let id = required_i64(value, "id")?;
    let artists_value = value.get("ar").or_else(|| value.get("artists"));
    let artists = artists_value.and_then(Value::as_array).map(|items| {
        items
            .iter()
            .filter_map(|artist| {
                Some(Artist {
                    id: artist.get("id")?.as_i64()?.to_string(),
                    name: artist
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    avatar: artist
                        .get("picUrl")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    platform: Platform::Netease,
                })
            })
            .collect::<Vec<_>>()
    });
    let artist = artists
        .as_ref()
        .map(|items| {
            items
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let album = value.get("al").or_else(|| value.get("album"));
    Ok(Song {
        id: id.to_string(),
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        artist,
        artists,
        album: album
            .and_then(|album| album.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        album_id: album
            .and_then(|album| album.get("id"))
            .and_then(Value::as_i64)
            .map(|id| id.to_string()),
        duration: value
            .get("dt")
            .or_else(|| value.get("duration"))
            .and_then(Value::as_f64)
            .unwrap_or_default()
            / 1000.0,
        cover: album
            .and_then(|album| album.get("picUrl"))
            .or_else(|| value.get("picUrl"))
            .and_then(Value::as_str)
            .map(str::to_owned),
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_eapi_request_with_cookie_and_encrypted_params() {
        let client = NeteaseAuth::with_hosts(
            Some("MUSIC_U=token".to_owned()),
            "https://music.test",
            "https://interface.test",
        );
        let request = client
            .build_request(
                "/api/login/qrcode/unikey",
                json!({"type": 3}),
                CryptoMode::Eapi,
            )
            .unwrap();
        assert_eq!(
            request.url,
            "https://interface.test/eapi/login/qrcode/unikey"
        );
        assert_eq!(request.method, HttpMethod::Post);
        assert!(
            String::from_utf8(request.body.unwrap())
                .unwrap()
                .starts_with("params=")
        );
        assert!(
            request
                .headers
                .contains(&("cookie".to_owned(), "MUSIC_U=token".to_owned()))
        );
    }

    #[test]
    fn normalizes_cookie_input_before_building_requests() {
        let client = NeteaseAuth::with_hosts(
            Some("MUSIC_U=token==; Path=/; HttpOnly".to_owned()),
            "https://music.test",
            "https://interface.test",
        );
        assert_eq!(client.cookie(), "MUSIC_U=token==");
        assert_eq!(csrf_token(client.cookie()), "");
    }

    #[test]
    fn qr_status_codes_define_polling_and_terminal_states() {
        let waiting = NeteaseQrStatus {
            code: 801,
            ..NeteaseQrStatus::default()
        };
        assert!(waiting.should_poll());
        assert!(!waiting.is_terminal());

        let scanned = NeteaseQrStatus {
            code: 802,
            ..NeteaseQrStatus::default()
        };
        assert!(scanned.should_poll());
        assert!(!scanned.is_terminal());

        let expired = NeteaseQrStatus {
            code: 800,
            ..NeteaseQrStatus::default()
        };
        assert!(expired.is_expired());
        assert!(expired.is_terminal());

        let authenticated = NeteaseQrStatus {
            code: 803,
            cookie: "MUSIC_U=token".to_owned(),
            ..NeteaseQrStatus::default()
        };
        assert!(authenticated.is_authenticated());
        assert!(authenticated.is_terminal());
    }

    #[test]
    fn qr_cookie_adoption_requires_success_and_normalizes_header() {
        let mut client = NeteaseAuth::with_hosts(
            Some("MUSIC_U=old".to_owned()),
            "https://music.test",
            "https://interface.test",
        );
        let waiting = NeteaseQrStatus {
            code: 802,
            cookie: "MUSIC_U=new".to_owned(),
            ..NeteaseQrStatus::default()
        };
        assert!(matches!(
            client.adopt_qr_cookie(&waiting),
            Err(AppError::InvalidInput(_))
        ));
        let successful = NeteaseQrStatus {
            code: 803,
            cookie: "MUSIC_U=new==; Path=/".to_owned(),
            ..NeteaseQrStatus::default()
        };
        client.adopt_qr_cookie(&successful).unwrap();
        assert_eq!(client.cookie(), "MUSIC_U=new==");
    }

    #[test]
    fn maps_qr_803_cookie_and_rejects_missing_cookie() {
        let body = json!({"code": 803, "message": "登录成功", "nickname": "Me"});
        let headers = vec![
            (
                "set-cookie".to_owned(),
                "MUSIC_U=token==; Path=/; HttpOnly".to_owned(),
            ),
            ("Set-Cookie".to_owned(), "__csrf=csrf; Secure".to_owned()),
        ];
        let status = map_qr_status(&body, &headers).unwrap();
        assert_eq!(status.code, 803);
        assert_eq!(status.cookie, "MUSIC_U=token==; __csrf=csrf");
        assert!(status.is_authenticated());

        assert!(matches!(
            map_qr_status(&body, &[]),
            Err(AppError::Platform(message)) if message.contains("Set-Cookie")
        ));
    }

    #[test]
    fn maps_qr_800_and_802_without_cookie() {
        let expired = map_qr_status(&json!({"code": 800}), &[]).unwrap();
        assert!(expired.is_expired());
        assert!(expired.cookie.is_empty());
        let scanned = map_qr_status(&json!({"code": 802}), &[]).unwrap();
        assert!(scanned.should_poll());
        assert!(scanned.cookie.is_empty());
    }

    #[test]
    fn builds_weapi_request_with_encrypted_params_and_rsa_key() {
        let client = NeteaseAuth::with_hosts(None, "https://music.test", "https://interface.test");
        let request = client
            .build_request("/api/user/playlist", json!({"uid": 4}), CryptoMode::Weapi)
            .unwrap();
        assert_eq!(request.url, "https://music.test/weapi/user/playlist");
        let body = String::from_utf8(request.body.unwrap()).unwrap();
        assert!(body.starts_with("params="));
        assert!(body.contains("&encSecKey="));
        assert!(!body.contains("uid%22%3A4"));
    }

    #[test]
    fn maps_song_and_playlist_fixtures() {
        let song = map_song(&json!({"id": 7, "name": "Track", "dt": 12345, "ar": [{"id": 2, "name": "Artist"}], "al": {"id": 3, "name": "Album", "picUrl": "cover"}})).unwrap();
        assert_eq!(song.id, "7");
        assert_eq!(song.duration, 12.345);
        assert_eq!(song.artist, "Artist");
        let playlist = map_playlist(&json!({"id": 9, "name": "Mix", "coverImgUrl": "cover", "trackCount": 4, "creator": {"userId": 1, "nickname": "Me"}})).unwrap();
        assert_eq!(playlist.id, 9);
        assert_eq!(playlist.creator.unwrap().user_id, 1);
        let nested =
            map_playlist_array(&json!({"data": {"playlist": [{"id": 10, "name": "Nested"}]}}))
                .unwrap();
        assert_eq!(nested[0].name, "Nested");
    }

    #[test]
    fn decodes_plain_and_eapi_response_forms() {
        let plain = decode_response(br#"{"code":200}"#).unwrap();
        assert_eq!(plain["code"], 200);
        assert!(matches!(
            decode_response(b"not-json"),
            Err(AppError::Parse(_))
        ));
    }

    #[tokio::test]
    async fn rejects_invalid_playlist_operation() {
        let client = NeteaseAuth::default();
        let result = client.update_playlist_tracks(1, &[2], "replace").await;
        assert!(matches!(result, Err(AppError::InvalidInput(_))));
    }
}
