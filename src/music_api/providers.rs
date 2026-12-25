//! Concrete [`SearchProvider`] adapters for the five official platforms.
//!
//! The low-level platform clients live in [`super::kugou`], [`super::kuwo`],
//! [`super::migu`], [`super::qq`] and [`super::netease`]; this module only
//! bridges their response types into the shared [`SearchProvider`] contract so
//! `OnlineSearchService` (cache, pagination, error mapping) can drive every
//! platform uniformly.
//!
//! Song search is available on all five platforms.  Album search is available
//! for the four vendor platforms with the endpoints below; Netease album search
//! still needs the authenticated EAPI client and is intentionally not faked
//! here - its provider method returns the trait's "not supported" error.

use crate::error::{AppError, AppResult};
use crate::model::catalog::{Album, AlbumDetail, PlaylistDetail, PlaylistSummary};
use crate::model::lyrics_comments::SongCommentPage;
use crate::model::song::{AudioQuality, Platform, Song, SongPlatform};
use crate::music_api::search::{
    DetailRequest, ProviderFuture, ProviderPage, SearchProvider, SearchRequest,
};
use crate::music_api::{kuwo, migu, qq};

/// The stable request passed from playback/source resolution to a platform
/// provider.  It intentionally contains only the public song identity and the
/// requested quality; provider-specific signing fields stay inside each
/// platform module.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderUrlRequest {
    pub platform: Platform,
    pub song: Song,
    pub quality: AudioQuality,
}

impl ProviderUrlRequest {
    pub fn new(song: &Song, quality: AudioQuality) -> AppResult<Self> {
        if song.platform == SongPlatform::Local {
            return Err(AppError::Platform(
                "Local songs do not use an online platform provider".to_owned(),
            ));
        }
        if song.id.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "Provider URL requests require a song ID".to_owned(),
            ));
        }
        let platform = match &song.platform {
            SongPlatform::Netease => Platform::Netease,
            SongPlatform::Qq => Platform::Qq,
            SongPlatform::Kuwo => Platform::Kuwo,
            SongPlatform::Kugou => Platform::Kugou,
            SongPlatform::Migu => Platform::Migu,
            SongPlatform::Local => unreachable!(),
        };
        Ok(Self {
            platform,
            song: song.clone(),
            quality,
        })
    }
}

/// Normalised URL response consumed by playback. `actual_quality` is present
/// only when the provider reports the delivered quality; `None` means the
/// response did not identify it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderUrlResult {
    pub url: String,
    pub requested_quality: AudioQuality,
    pub actual_quality: Option<AudioQuality>,
    pub platform: Platform,
}

impl ProviderUrlResult {
    pub fn new(
        request: &ProviderUrlRequest,
        url: impl Into<String>,
        actual_quality: Option<AudioQuality>,
    ) -> AppResult<Self> {
        let url = url.into();
        if url.trim().is_empty() {
            return Err(AppError::Parse("Provider returned an empty URL".to_owned()));
        }
        Ok(Self {
            url,
            requested_quality: request.quality.clone(),
            actual_quality,
            platform: request.platform.clone(),
        })
    }
}

/// The common, cancellation-safe provider URL boundary.  Dropping the boxed
/// future cancels an in-flight request on both native and browser transports;
/// no provider is allowed to turn cancellation into a successful empty URL.
pub trait ProviderUrlProvider: Send + Sync {
    fn resolve_url<'a>(
        &'a self,
        request: &'a ProviderUrlRequest,
    ) -> ProviderFuture<'a, ProviderUrlResult>;
}

impl ProviderUrlProvider for PlatformProvider {
    fn resolve_url<'a>(
        &'a self,
        request: &'a ProviderUrlRequest,
    ) -> ProviderFuture<'a, ProviderUrlResult> {
        Box::pin(async move {
            match &request.platform {
                Platform::Netease => Err(AppError::Platform(
                    "Playback URL resolution requires the authenticated NetEase provider, which is not available at this URL boundary".to_owned(),
                )),
                Platform::Qq => {
                    let resolved = qq::fetch_url(&request.song, &request.quality).await?;
                    ProviderUrlResult::new(request, resolved.url, resolved.quality)
                }
                Platform::Kuwo => {
                    let song_id = request
                        .song
                        .lx
                        .as_ref()
                        .and_then(|meta| meta.songmid.as_deref())
                        .unwrap_or(request.song.id.as_str());
                    let url = kuwo::url(song_id, &request.quality).await?;
                    let actual_quality = match &request.quality {
                        AudioQuality::Flac24Bit | AudioQuality::Hires => {
                            Some(AudioQuality::Flac)
                        }
                        _ => None,
                    };
                    ProviderUrlResult::new(request, url, actual_quality)
                }
                Platform::Kugou => {
                    let quality = match &request.quality {
                        AudioQuality::K128 => "128k",
                        AudioQuality::K320 => "320k",
                        AudioQuality::Flac => "flac",
                        AudioQuality::Flac24Bit | AudioQuality::Hires => "flac24bit",
                        AudioQuality::Atmos | AudioQuality::Master => {
                            return Err(AppError::Platform(
                                "KuGou does not support the requested audio quality".to_owned(),
                            ));
                        }
                    };
                    let quality_hash = request
                        .song
                        .lx
                        .as_ref()
                        .and_then(|meta| {
                            meta.quality_details
                                .as_ref()
                                .and_then(|details| details.get(quality))
                                .and_then(|details| details.hash.as_deref())
                                .or_else(|| {
                                    meta.types.as_ref().and_then(|types| {
                                        types
                                            .iter()
                                            .find(|item| match &request.quality {
                                                AudioQuality::Hires => {
                                                    item.quality == AudioQuality::Flac24Bit
                                                }
                                                _ => item.quality == request.quality,
                                            })
                                            .and_then(|item| item.hash.as_deref())
                                    })
                                })
                                .or(meta.hash.as_deref())
                        })
                        .unwrap_or(request.song.id.as_str());
                    let url = crate::music_api::kugou::fetch_url(quality_hash, Some(quality))
                        .await?
                        .ok_or_else(|| {
                            AppError::Platform("KuGou did not return a playable song URL".to_owned())
                        })?;
                    ProviderUrlResult::new(request, url, None)
                }
                Platform::Migu => Err(AppError::Platform(
                    "Migu resource-info responses do not identify a playable URL and delivered quality".to_owned(),
                )),
            }
        })
    }
}

/// Comment request shared by the UI and playback-adjacent consumers.  Cursor is
/// optional because Migu's regular comments use cursor pagination while the
/// other four platforms use page/offset pagination.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderCommentsRequest {
    pub platform: Platform,
    pub song: Song,
    pub page: u64,
    pub limit: u64,
    pub hot: bool,
    pub cursor: Option<String>,
}

impl ProviderCommentsRequest {
    pub fn new(
        song: &Song,
        page: u64,
        limit: u64,
        hot: bool,
        cursor: Option<&str>,
    ) -> AppResult<Self> {
        let platform = match &song.platform {
            SongPlatform::Netease => Platform::Netease,
            SongPlatform::Qq => Platform::Qq,
            SongPlatform::Kuwo => Platform::Kuwo,
            SongPlatform::Kugou => Platform::Kugou,
            SongPlatform::Migu => Platform::Migu,
            SongPlatform::Local => {
                return Err(AppError::Platform(
                    "Local songs do not have online comments".to_owned(),
                ));
            }
        };
        if song.id.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "Comment requests require a song ID".to_owned(),
            ));
        }
        if page == 0 || limit == 0 {
            return Err(AppError::InvalidInput(
                "Comment page and limit must be positive".to_owned(),
            ));
        }
        Ok(Self {
            platform,
            song: song.clone(),
            page,
            limit,
            hot,
            cursor: cursor.map(str::to_owned),
        })
    }
}

/// Stable provider facade for comments/details.  Search and catalogue methods
/// remain on [`SearchProvider`] below; this facade gives S5 consumers one
/// explicit error boundary instead of the old empty-page-on-every-error helper.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlatformProvider;

impl PlatformProvider {
    pub async fn comments(&self, request: &ProviderCommentsRequest) -> AppResult<SongCommentPage> {
        match &request.platform {
            Platform::Qq => {
                if request.hot {
                    crate::lyrics::providers::qq::fetch_hot_comments(
                        &request.song,
                        request.page,
                        request.limit,
                    )
                    .await
                } else {
                    crate::lyrics::providers::qq::fetch_comments(
                        &request.song,
                        request.page,
                        request.limit,
                    )
                    .await
                }
            }
            Platform::Kuwo => {
                if request.hot {
                    crate::lyrics::providers::kuwo::fetch_hot_comments(
                        &request.song,
                        request.page,
                        request.limit,
                    )
                    .await
                } else {
                    crate::lyrics::providers::kuwo::fetch_comments(
                        &request.song,
                        request.page,
                        request.limit,
                    )
                    .await
                }
            }
            Platform::Kugou => {
                let hash = request
                    .song
                    .lx
                    .as_ref()
                    .and_then(|meta| meta.hash.clone())
                    .filter(|hash| !hash.trim().is_empty())
                    .unwrap_or_else(|| request.song.id.clone());
                if request.hot {
                    crate::music_api::kugou::fetch_hot_comments(&hash, request.page, request.limit)
                        .await
                } else {
                    crate::music_api::kugou::fetch_comments(&hash, request.page, request.limit)
                        .await
                }
            }
            Platform::Migu => {
                if request.hot {
                    crate::lyrics::providers::migu::fetch_hot_comments(
                        &request.song,
                        request.page,
                        request.limit,
                    )
                    .await
                } else {
                    crate::lyrics::providers::migu::fetch_comments(
                        &request.song,
                        request.page,
                        request.limit,
                        request.cursor.as_deref(),
                    )
                    .await
                }
            }
            Platform::Netease => {
                let id = request
                    .song
                    .lx
                    .as_ref()
                    .and_then(|meta| meta.song_id.as_deref().or(meta.songmid.as_deref()))
                    .unwrap_or(request.song.id.as_str());
                crate::lyrics::providers::netease::fetch_comments(
                    id,
                    request.page,
                    request.limit,
                    request.hot,
                )
                .await
            }
        }
    }

    /// Fetch the canonical metadata record used to enrich a song before URL or
    /// lyric lookup.  Netease's login-bound detail endpoint is deliberately
    /// owned by the auth/domain provider; it is not faked here.
    pub async fn song_details(&self, song: &Song) -> AppResult<Option<Song>> {
        let id = song.id.trim();
        if id.is_empty() {
            return Err(AppError::InvalidInput(
                "Song detail requests require a song ID".to_owned(),
            ));
        }
        match &song.platform {
            SongPlatform::Qq => {
                let mid = song
                    .lx
                    .as_ref()
                    .and_then(|meta| meta.songmid.as_deref())
                    .unwrap_or(id);
                let detail = qq::song_detail(mid).await?;
                Ok(detail.map(qq_detail_to_song))
            }
            SongPlatform::Kuwo => Ok(Some(kuwo::details(id).await?.song)),
            SongPlatform::Migu => Ok(migu::details(id).await?.songs.into_iter().next()),
            SongPlatform::Kugou | SongPlatform::Netease => {
                Err(unsupported(platform_for_song(song)?, "song details"))
            }
            SongPlatform::Local => Err(AppError::Platform(
                "Local songs do not use an online detail provider".to_owned(),
            )),
        }
    }
}

fn platform_for_song(song: &Song) -> AppResult<Platform> {
    match &song.platform {
        SongPlatform::Netease => Ok(Platform::Netease),
        SongPlatform::Qq => Ok(Platform::Qq),
        SongPlatform::Kuwo => Ok(Platform::Kuwo),
        SongPlatform::Kugou => Ok(Platform::Kugou),
        SongPlatform::Migu => Ok(Platform::Migu),
        SongPlatform::Local => Err(AppError::Platform(
            "Local songs have no online platform".to_owned(),
        )),
    }
}

pub fn unsupported(platform: Platform, capability: &str) -> AppError {
    AppError::Platform(format!(
        "{} {} is not supported by the Rust provider",
        platform_label(&platform),
        capability
    ))
}

fn platform_label(platform: &Platform) -> &'static str {
    match platform {
        Platform::Netease => "Netease",
        Platform::Qq => "QQ",
        Platform::Kuwo => "Kuwo",
        Platform::Kugou => "KuGou",
        Platform::Migu => "Migu",
    }
}

fn qq_detail_to_song(detail: qq::QqSongDetail) -> Song {
    Song {
        id: detail.id.clone(),
        name: detail.title,
        artist: detail.artist,
        artists: None,
        album: detail.album,
        album_id: None,
        duration: detail.duration as f64 / 1000.0,
        cover: None,
        url: None,
        lrc: None,
        platform: SongPlatform::Qq,
        quality: None,
        lx: Some(crate::model::song::LxSongMeta {
            source: crate::model::song::LxSourcePlatform::Tx,
            songmid: Some(detail.mid),
            song_id: Some(detail.id),
            album_id: None,
            album_mid: None,
            str_media_mid: None,
            hash: None,
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval: None,
            album_name: None,
            img: None,
            types: None,
            quality_details: None,
        }),
        local_path: None,
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

fn qq_match_to_song(matched: qq::QqSearchMatch) -> Song {
    Song {
        id: if matched.id.is_empty() {
            matched.mid.clone()
        } else {
            matched.id.clone()
        },
        name: matched.title,
        artist: matched.artist,
        artists: None,
        album: matched.album,
        album_id: None,
        duration: (matched.duration as f64) / 1000.0,
        cover: None,
        url: None,
        lrc: None,
        platform: SongPlatform::Qq,
        quality: None,
        lx: Some(crate::model::song::LxSongMeta {
            source: crate::model::song::LxSourcePlatform::Tx,
            songmid: Some(matched.mid),
            song_id: (!matched.id.is_empty()).then_some(matched.id),
            album_id: None,
            album_mid: None,
            str_media_mid: None,
            hash: None,
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval: None,
            album_name: None,
            img: None,
            types: None,
            quality_details: None,
        }),
        local_path: None,
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

fn albums_from_songs(songs: impl IntoIterator<Item = Song>) -> Vec<Album> {
    let mut albums = Vec::new();
    for song in songs {
        if song.album.trim().is_empty() {
            continue;
        }
        let platform = match &song.platform {
            SongPlatform::Netease => Platform::Netease,
            SongPlatform::Qq => Platform::Qq,
            SongPlatform::Kuwo => Platform::Kuwo,
            SongPlatform::Kugou => Platform::Kugou,
            SongPlatform::Migu => Platform::Migu,
            SongPlatform::Local => continue,
        };
        let id = song
            .album_id
            .clone()
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| format!("{}::{}", song.artist, song.album));
        if albums.iter().any(|album: &Album| album.id == id) {
            continue;
        }
        albums.push(Album {
            id,
            name: song.album,
            artist: song.artist,
            artist_id: None,
            cover: song.cover,
            release_date: None,
            songs: None,
            platform,
        });
    }
    albums
}

async fn search_qq_albums(request: &SearchRequest) -> AppResult<ProviderPage<Album>> {
    let matches = qq::search(&request.keyword, request.page, request.limit).await?;
    let albums = albums_from_songs(matches.into_iter().map(qq_match_to_song));
    let total = albums.len() as u64;
    Ok(ProviderPage::new(
        albums,
        total,
        request.page,
        request.limit,
    ))
}

async fn search_kuwo_albums(request: &SearchRequest) -> AppResult<ProviderPage<Album>> {
    let result = kuwo::search_albums(&request.keyword, request.page, request.limit).await?;
    Ok(ProviderPage::new(
        result.list,
        result.total,
        result.page,
        result.limit,
    ))
}

async fn search_kugou_albums(request: &SearchRequest) -> AppResult<ProviderPage<Album>> {
    let result =
        crate::music_api::kugou::search_albums(&request.keyword, request.page, request.limit)
            .await?;
    Ok(ProviderPage::new(
        result.albums,
        result.total,
        result.page,
        result.limit,
    ))
}

async fn search_migu_albums(request: &SearchRequest) -> AppResult<ProviderPage<Album>> {
    let result = migu::search(&request.keyword, request.page, request.limit).await?;
    let albums = albums_from_songs(result.list);
    Ok(ProviderPage::new(
        albums,
        result.total,
        result.page,
        result.limit,
    ))
}

/// Platform adapter for song search.  Each method routes to the matching
/// low-level module and reports the platform error unchanged so the service
/// can apply its legacy failure mapping.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlatformSearchProvider;

impl SearchProvider for PlatformSearchProvider {
    fn search_songs<'a>(
        &'a self,
        request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<Song>> {
        Box::pin(async move {
            match &request.platform {
                Platform::Qq => {
                    let matches = qq::search(&request.keyword, request.page, request.limit).await?;
                    let songs: Vec<Song> = matches.into_iter().map(qq_match_to_song).collect();
                    Ok(ProviderPage::new(
                        songs,
                        request.limit,
                        request.page,
                        request.limit,
                    ))
                }
                Platform::Kuwo => {
                    let result =
                        kuwo::search(&request.keyword, request.page, request.limit).await?;
                    Ok(ProviderPage::new(
                        result.list,
                        result.total,
                        result.page,
                        result.limit,
                    ))
                }
                Platform::Migu => {
                    let result =
                        migu::search(&request.keyword, request.page, request.limit).await?;
                    Ok(ProviderPage::new(
                        result.list,
                        result.total,
                        result.page,
                        result.limit,
                    ))
                }
                Platform::Kugou => {
                    let result = crate::lyrics::providers::kugou::search_songs(
                        &request.keyword,
                        request.page,
                        request.limit,
                    )
                    .await?;
                    Ok(ProviderPage::new(
                        result.songs,
                        result.total,
                        request.page,
                        request.limit,
                    ))
                }
                Platform::Netease => {
                    // Public Netease song search uses the same EAPI client as
                    // the lyric provider; it requires a session on the EAPI
                    // endpoint and is wired through `netease::search_songs`.
                    crate::music_api::netease::search_songs(
                        &request.keyword,
                        request.page,
                        request.limit,
                    )
                    .await
                }
            }
        })
    }

    fn search_albums<'a>(
        &'a self,
        request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<Album>> {
        Box::pin(async move {
            match &request.platform {
                Platform::Qq => search_qq_albums(request).await,
                Platform::Kuwo => search_kuwo_albums(request).await,
                Platform::Kugou => search_kugou_albums(request).await,
                Platform::Migu => search_migu_albums(request).await,
                Platform::Netease => Err(AppError::Platform(
                    "Netease album search requires the authenticated client".to_owned(),
                )),
            }
        })
    }

    fn album_detail<'a>(
        &'a self,
        request: &'a DetailRequest,
    ) -> ProviderFuture<'a, Option<AlbumDetail>> {
        Box::pin(async move {
            match &request.platform {
                Platform::Qq => qq::album_detail(&request.id).await,
                Platform::Kuwo => Ok(Some(kuwo::album_detail(&request.id, 1, 50).await?)),
                Platform::Kugou => crate::music_api::kugou::album_detail(&request.id, 1, 50).await,
                Platform::Migu => migu::album_detail(&request.id, 1).await,
                Platform::Netease => Err(unsupported(
                    Platform::Netease,
                    "album detail without the authenticated provider",
                )),
            }
        })
    }

    fn search_playlists<'a>(
        &'a self,
        request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<PlaylistSummary>> {
        Box::pin(async move {
            match &request.platform {
                Platform::Netease => {
                    let result = crate::music_api::netease::search_playlists(
                        &request.keyword,
                        request.page,
                        request.limit,
                    )
                    .await?;
                    Ok(ProviderPage::new(
                        result.playlists,
                        result.total,
                        result.page,
                        result.limit,
                    ))
                }
                Platform::Migu => {
                    let result =
                        migu::search_playlists(&request.keyword, request.page, request.limit)
                            .await?;
                    Ok(ProviderPage::new(
                        result.playlists,
                        result.total,
                        result.page,
                        result.limit,
                    ))
                }
                Platform::Qq => {
                    let result =
                        qq::search_playlists(&request.keyword, request.page, request.limit).await?;
                    Ok(ProviderPage::new(
                        result.playlists,
                        result.total,
                        result.page,
                        result.limit,
                    ))
                }
                Platform::Kuwo => {
                    let result =
                        kuwo::search_playlists(&request.keyword, request.page, request.limit)
                            .await?;
                    Ok(ProviderPage::new(
                        result.list,
                        result.total,
                        result.page,
                        result.limit,
                    ))
                }
                Platform::Kugou => {
                    let result = crate::music_api::kugou::search_playlist_summaries(
                        &request.keyword,
                        request.page,
                        request.limit,
                    )
                    .await?;
                    Ok(ProviderPage::new(
                        result.playlists,
                        result.total,
                        result.page,
                        result.limit,
                    ))
                }
            }
        })
    }

    fn playlist_detail<'a>(
        &'a self,
        request: &'a DetailRequest,
    ) -> ProviderFuture<'a, Option<PlaylistDetail>> {
        Box::pin(async move {
            if matches!(&request.platform, Platform::Qq) {
                return qq::playlist_detail(&request.id).await;
            }
            if matches!(&request.platform, Platform::Kugou) {
                return crate::music_api::kugou::playlist_detail(&request.id, 1).await;
            }
            let page = self.playlist_detail_page(request, 1).await?;
            Ok(page.info.map(|mut info| {
                info.songs = page.songs;
                info
            }))
        })
    }

    fn playlist_detail_page<'a>(
        &'a self,
        request: &'a DetailRequest,
        page: u64,
    ) -> ProviderFuture<'a, crate::model::catalog::PaginatedSongsResult> {
        Box::pin(async move {
            match &request.platform {
                Platform::Migu => migu::playlist_detail(&request.id, page, 50).await,
                Platform::Qq => qq::playlist_detail_page(&request.id, page, 50).await,
                Platform::Kuwo => kuwo::playlist_detail(&request.id, page, 50).await,
                Platform::Kugou => fetch_kugou_playlist_detail_page(&request.id, page).await,
                Platform::Netease => Err(unsupported(
                    Platform::Netease,
                    "playlist detail without the authenticated NetEase provider",
                )),
            }
        })
    }

    fn toplist_page<'a>(
        &'a self,
        request: &'a DetailRequest,
        page: u64,
    ) -> ProviderFuture<'a, crate::model::catalog::PaginatedSongsResult> {
        Box::pin(async move { fetch_vendor_toplist(request, page).await })
    }
}

async fn fetch_kugou_playlist_detail_page(
    id: &str,
    page: u64,
) -> AppResult<crate::model::catalog::PaginatedSongsResult> {
    let detail = crate::music_api::kugou::playlist_detail(id, page)
        .await?
        .ok_or_else(|| AppError::Platform("KuGou playlist was not found".to_owned()))?;
    let page = page.max(1);
    let limit: u64 = 50;
    let total = detail.songs.len() as u64;
    let songs = detail
        .songs
        .iter()
        .skip(limit.saturating_mul(page - 1) as usize)
        .take(limit as usize)
        .cloned()
        .collect();
    Ok(crate::model::catalog::PaginatedSongsResult {
        songs,
        total,
        page,
        limit,
        has_more: page.saturating_mul(limit) < total,
        info: Some(PlaylistDetail {
            songs: Vec::new(),
            ..detail
        }),
    })
}

async fn fetch_vendor_toplist(
    request: &DetailRequest,
    page: u64,
) -> AppResult<crate::model::catalog::PaginatedSongsResult> {
    match &request.platform {
        Platform::Netease => Err(unsupported(
            Platform::Netease,
            "toplist detail without the authenticated NetEase provider",
        )),
        Platform::Qq => qq::toplist_page(&request.id, page, 100).await,
        Platform::Kuwo => kuwo::toplist_songs(&request.id, page, 100).await,
        Platform::Kugou => Ok(crate::music_api::kugou::song_page_to_catalog(
            crate::music_api::kugou::toplist_songs(&request.id, page, 100).await?,
        )),
        Platform::Migu => {
            let result = migu::toplist(&request.id, page, 100).await?;
            Ok(crate::model::catalog::PaginatedSongsResult {
                songs: result.songs,
                total: result.total,
                page: result.page,
                limit: result.limit,
                has_more: false,
                info: Some(PlaylistDetail {
                    id: result.toplist.id,
                    name: result.toplist.name,
                    description: result.toplist.description.unwrap_or_default(),
                    cover: result.toplist.cover.unwrap_or_default(),
                    author: String::new(),
                    play_count: None,
                    songs: Vec::new(),
                    platform: Platform::Migu,
                }),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qq_search_match_maps_into_song_with_lx_identity() {
        let song = qq_match_to_song(qq::QqSearchMatch {
            id: "123".to_owned(),
            mid: "abc".to_owned(),
            title: "Title".to_owned(),
            album: "Album".to_owned(),
            artist: "Artist".to_owned(),
            duration: 215_000,
        });
        assert_eq!(song.id, "123");
        assert_eq!(song.platform, SongPlatform::Qq);
        assert_eq!(song.duration, 215.0);
        assert_eq!(song.lx.unwrap().songmid.as_deref(), Some("abc"));
    }

    #[test]
    fn qq_playlist_detail_fixture_maps_page_and_empty_song_list() {
        let body = serde_json::json!({
            "code": 0,
            "cdlist": [{
                "dissname": "QQ mix",
                "desc": "description",
                "logo": "https://example.test/qq.jpg",
                "nickname": "Alice",
                "songnum": 1,
                "songlist": [{
                    "id": 7,
                    "mid": "mid-7",
                    "title": "Song",
                    "interval": 215,
                    "singer": [{"name": "Artist"}],
                    "album": {"mid": "album-7", "name": "Album"}
                }]
            }]
        });
        let page = qq::parse_playlist_detail_page_response(&body, "42", 1, 50).unwrap();
        assert_eq!(page.songs.len(), 1);
        assert_eq!(page.songs[0].id, "7");
        assert_eq!(page.songs[0].duration, 215.0);
        assert_eq!(page.info.as_ref().unwrap().name, "QQ mix");
        assert!(!page.has_more);

        let empty = serde_json::json!({"code": 0, "cdlist": []});
        assert!(
            qq::parse_playlist_detail_response(&empty, "42")
                .unwrap()
                .is_none()
        );
        let failure = serde_json::json!({"code": 500});
        assert!(matches!(
            qq::parse_playlist_detail_response(&failure, "42"),
            Err(AppError::Platform(_))
        ));
    }

    #[test]
    fn kuwo_playlist_request_preserves_real_pagination_contract() {
        let request = kuwo::build_playlist_request("kw-1", 2, 50).unwrap();
        let query = |name: &str| {
            request
                .query
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(query("pn"), Some("1"));
        assert_eq!(query("rn"), Some("50"));
        assert_eq!(query("op"), Some("getlistinfo"));
        assert!(kuwo::build_playlist_request("", 1, 50).is_err());

        let body = br#"{"result":"ok","title":"Kuwo mix","pic":"https://example.test/kw.jpg","total":"120","pn":"1","rn":"50","musiclist":[{"id":"song-1","name":"Song","artist":"Artist","album":"Album","duration":"01:02"}]}"#;
        let page = kuwo::parse_playlist_detail_response(body, "kw-1", 2, 50).unwrap();
        assert_eq!(page.songs[0].id, "song-1");
        assert_eq!(page.songs[0].duration, 62.0);
        assert_eq!(page.info.as_ref().unwrap().name, "Kuwo mix");
        assert!(page.has_more);

        let empty =
            br#"{"result":"ok","title":"Empty","total":"0","pn":"0","rn":"50","musiclist":[]}"#;
        let empty_page = kuwo::parse_playlist_detail_response(empty, "kw-1", 1, 50).unwrap();
        assert!(empty_page.songs.is_empty());
        assert!(!empty_page.has_more);
        assert!(matches!(
            kuwo::parse_playlist_detail_response(br#"{"result":"failed"}"#, "kw-1", 1, 50),
            Err(AppError::Network(_))
        ));
    }

    #[test]
    fn kugou_playlist_search_and_detail_fixtures_map_success_empty_and_errors() {
        let search = r#"{"errcode":0,"data":{"total":2,"info":[{"specialid":9,"specialname":"精选","imgurl":"https://img/{size}.jpg","songcount":3,"playcount":88}]}}"#;
        let page = crate::music_api::kugou::parse_playlist_summary_search_response(
            search.as_bytes(),
            2,
            1,
        )
        .unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.page, 2);
        assert_eq!(page.playlists[0].id, "9");
        assert_eq!(page.playlists[0].track_count, Some(3));
        assert_eq!(page.playlists[0].play_count, Some(88));

        let empty = r#"{"errcode":0,"data":{"total":0,"info":[]}}"#;
        let empty_page = crate::music_api::kugou::parse_playlist_summary_search_response(
            empty.as_bytes(),
            1,
            20,
        )
        .unwrap();
        assert!(empty_page.playlists.is_empty());
        assert_eq!(empty_page.total, 0);
        assert!(matches!(
            crate::music_api::kugou::parse_playlist_summary_search_response(
                br#"{"errcode":1}"#,
                1,
                20
            ),
            Err(AppError::Platform(_))
        ));

        let html = r#"<script>global = {name: "Mix", pic: "https://img/{size}.jpg"}; global.data = [{"audio_id":"1","hash":"H","songname":"Song","singername":"A","duration":90}];</script>"#;
        let detail =
            crate::music_api::kugou::parse_playlist_detail_response(html.as_bytes(), "9").unwrap();
        assert_eq!(detail.songs.len(), 1);
        assert_eq!(detail.songs[0].id, "1");
        assert_eq!(detail.name, "Mix");
        assert!(matches!(
            crate::music_api::kugou::parse_playlist_detail_response(b"<html></html>", "9"),
            Err(AppError::Parse(_))
        ));
    }

    #[test]
    fn netease_playlist_detail_requires_authenticated_provider() {
        let request = DetailRequest::new(Platform::Netease, "42").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = runtime.block_on(PlatformSearchProvider.playlist_detail_page(&request, 1));
        assert!(matches!(
            result,
            Err(AppError::Platform(message)) if message.contains("authenticated NetEase")
        ));
    }

    #[test]
    fn netease_album_detail_requires_authenticated_provider() {
        let request = DetailRequest::new(Platform::Netease, "42").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = runtime.block_on(PlatformSearchProvider.album_detail(&request));
        assert!(matches!(
            result,
            Err(AppError::Platform(message)) if message.contains("authenticated")
        ));
    }

    #[test]
    fn netease_url_requires_the_authenticated_provider() {
        let song = Song {
            id: "123".to_owned(),
            name: "Song".to_owned(),
            artist: "Artist".to_owned(),
            artists: None,
            album: "Album".to_owned(),
            album_id: None,
            duration: 100.0,
            cover: None,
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
        };
        let request = ProviderUrlRequest::new(&song, AudioQuality::K320).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = runtime.block_on(PlatformProvider.resolve_url(&request));
        assert!(matches!(
            result,
            Err(AppError::Platform(message)) if message.contains("authenticated NetEase")
        ));
    }

    #[test]
    fn migu_url_requires_a_quality_specific_playback_endpoint() {
        let song = Song {
            id: "song-1".to_owned(),
            name: "Song".to_owned(),
            artist: "Artist".to_owned(),
            artists: None,
            album: "Album".to_owned(),
            album_id: None,
            duration: 100.0,
            cover: None,
            url: None,
            lrc: None,
            platform: SongPlatform::Migu,
            quality: None,
            lx: None,
            local_path: None,
            local_folder: None,
            local_file_size: None,
            local_modified_at: None,
            local_track_no: None,
            local_disc_no: None,
            replay_gain: None,
        };
        let request = ProviderUrlRequest::new(&song, AudioQuality::K320).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = runtime.block_on(PlatformProvider.resolve_url(&request));
        assert!(matches!(
            result,
            Err(AppError::Platform(message)) if message.contains("delivered quality")
        ));
    }
}
