//! Domain-facing request and result DTOs for authenticated Netease actions.
//!
//! The transport and response decoding remain owned by [`super::auth`].  These
//! values describe page-level intent and result shapes without duplicating the
//! wire encryption or auth transport behavior.

use serde::{Deserialize, Serialize};

use super::auth::{NeteaseMvUrl, NeteasePlaylistPage as AuthNeteasePlaylistPage};
use crate::model::song::Song;

/// A playlist metadata edit.  Empty optional fields are sent as empty strings
/// by the domain facade, matching the legacy `/api/batch` request.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteasePlaylistEditRequest {
    pub id: i64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<String>,
}

impl NeteasePlaylistEditRequest {
    pub fn new(
        id: i64,
        name: impl Into<String>,
        description: Option<String>,
        tags: Option<String>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            description,
            tags,
        }
    }
}

/// The two operations accepted by Netease's playlist track endpoint.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NeteasePlaylistTrackOperation {
    Add,
    #[serde(rename = "del")]
    Delete,
}

impl NeteasePlaylistTrackOperation {
    pub(crate) const fn as_api_value(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Delete => "del",
        }
    }
}

/// Add or remove one or more tracks in a cloud playlist.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteasePlaylistTrackEditRequest {
    pub playlist_id: i64,
    pub track_ids: Vec<i64>,
    pub operation: NeteasePlaylistTrackOperation,
}

impl NeteasePlaylistTrackEditRequest {
    pub fn new(
        playlist_id: i64,
        track_ids: Vec<i64>,
        operation: NeteasePlaylistTrackOperation,
    ) -> Self {
        Self {
            playlist_id,
            track_ids,
            operation,
        }
    }
}

/// A cloud like/unlike operation.  Application-local favorites deliberately
/// use a separate state and are not represented by this DTO.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseLikeRequest {
    pub song_id: i64,
    pub like: bool,
}

impl NeteaseLikeRequest {
    pub const fn new(song_id: i64, like: bool) -> Self {
        Self { song_id, like }
    }
}

/// Resolution requested for a Netease-only MV playback URL.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseMvRequest {
    pub mv_id: i64,
    pub resolution: i64,
}

impl NeteaseMvRequest {
    pub const fn new(mv_id: i64, resolution: i64) -> Self {
        Self { mv_id, resolution }
    }
}

/// The tuple returned by the auth facade's create-playlist call, made
/// explicit for domain callers.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseCreatedPlaylist {
    pub id: i64,
    pub name: String,
}

impl From<(i64, String)> for NeteaseCreatedPlaylist {
    fn from((id, name): (i64, String)) -> Self {
        Self { id, name }
    }
}

/// One page of tracks from a cloud playlist.
///
/// The legacy page payload uses `hasMore`; accepting `has_more` as an alias
/// keeps domain fixtures and persisted callers compatible with Rust's field
/// spelling without changing the JSON emitted for page consumers.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteasePlaylistPage {
    pub songs: Vec<Song>,
    pub total: i64,
    pub page: u32,
    pub limit: u32,
    #[serde(alias = "has_more")]
    pub has_more: bool,
}

impl From<AuthNeteasePlaylistPage> for NeteasePlaylistPage {
    fn from(value: AuthNeteasePlaylistPage) -> Self {
        Self {
            songs: value.songs,
            total: value.total,
            page: value.page,
            limit: value.limit,
            has_more: value.has_more,
        }
    }
}

/// Domain spelling for the Netease-only MV URL.  `resolution` is the actual
/// quality returned by the service; it may be lower than the requested one.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseMvPlayback {
    pub url: String,
    pub resolution: i64,
}

impl From<NeteaseMvUrl> for NeteaseMvPlayback {
    fn from(value: NeteaseMvUrl) -> Self {
        Self {
            url: value.url,
            resolution: value.r,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn playlist_edit_request_uses_camel_case_and_omits_missing_fields() {
        let request = NeteasePlaylistEditRequest::new(7, "Mix", None, Some("rock".to_owned()));
        assert_eq!(
            serde_json::to_value(request).unwrap(),
            json!({"id": 7, "name": "Mix", "tags": "rock"})
        );
    }

    #[test]
    fn track_operation_maps_delete_to_netease_del_literal() {
        let request = NeteasePlaylistTrackEditRequest::new(
            7,
            vec![11, 12],
            NeteasePlaylistTrackOperation::Delete,
        );
        assert_eq!(request.operation.as_api_value(), "del");
        assert_eq!(
            serde_json::to_value(request).unwrap(),
            json!({"playlistId": 7, "trackIds": [11, 12], "operation": "del"})
        );
    }

    #[test]
    fn auth_tuple_and_mv_url_map_to_named_domain_dtos() {
        let created = NeteaseCreatedPlaylist::from((9, "New".to_owned()));
        assert_eq!(
            created,
            NeteaseCreatedPlaylist {
                id: 9,
                name: "New".to_owned()
            }
        );

        let playback = NeteaseMvPlayback::from(NeteaseMvUrl {
            url: "https://video.test/mv.mp4".to_owned(),
            r: 720,
        });
        assert_eq!(playback.resolution, 720);
        assert_eq!(playback.url, "https://video.test/mv.mp4");
    }

    #[test]
    fn playlist_page_accepts_legacy_snake_case_has_more_alias() {
        let page: NeteasePlaylistPage = serde_json::from_value(json!({
            "songs": [],
            "total": 0,
            "page": 1,
            "limit": 50,
            "has_more": true,
        }))
        .unwrap();

        assert!(page.has_more);
        assert_eq!(serde_json::to_value(page).unwrap()["hasMore"], true);
    }
}
