//! Playback adapter for the shared platform URL provider contract.

use std::future::Future;
use std::pin::Pin;

use crate::error::{AppError, AppResult};
use crate::model::song::AudioQuality;
use crate::music_api::providers::{ProviderUrlProvider, ProviderUrlRequest};
use crate::playback::orchestrator::{PlaybackSourceResolver, ResolvedPlaybackUrl};
use crate::playback::runtime::SourceCandidate;

/// Resolves platform-backed playback candidates through the shared provider.
///
/// FindMusic alternatives and LX scripts remain host-provided capabilities;
/// this adapter does not invent candidates when those integrations are absent.
pub struct ProviderPlaybackResolver<P> {
    provider: P,
}

impl<P> ProviderPlaybackResolver<P> {
    pub fn new(provider: P) -> Self {
        Self { provider }
    }
}

impl<P: ProviderUrlProvider> PlaybackSourceResolver for ProviderPlaybackResolver<P> {
    fn resolve<'a>(
        &'a mut self,
        candidate: &'a SourceCandidate,
        quality: &'a AudioQuality,
    ) -> Pin<Box<dyn Future<Output = AppResult<ResolvedPlaybackUrl>> + 'a>> {
        Box::pin(async move {
            let song = match candidate {
                SourceCandidate::Origin { song } | SourceCandidate::FindMusic { song } => song,
                SourceCandidate::Script { .. } => {
                    return Err(AppError::Platform(
                        "LX script playback requires an LX URL resolver".to_owned(),
                    ));
                }
            };
            let request = ProviderUrlRequest::new(song, quality.clone())?;
            let resolved = self.provider.resolve_url(&request).await?;

            Ok(ResolvedPlaybackUrl {
                url: resolved.url,
                quality: resolved.actual_quality.unwrap_or_else(|| quality.clone()),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::error::AppError;
    use crate::model::song::{Platform, Song, SongPlatform};
    use crate::music_api::providers::{ProviderUrlProvider, ProviderUrlResult};
    use crate::music_api::search::ProviderFuture;

    struct TestProvider {
        requests: Arc<Mutex<Vec<ProviderUrlRequest>>>,
    }

    impl ProviderUrlProvider for TestProvider {
        fn resolve_url<'a>(
            &'a self,
            request: &'a ProviderUrlRequest,
        ) -> ProviderFuture<'a, ProviderUrlResult> {
            self.requests.lock().unwrap().push(request.clone());
            Box::pin(async move {
                let actual_quality = match request.song.id.as_str() {
                    "origin" => Some(AudioQuality::K320),
                    "alternate" => Some(AudioQuality::Flac),
                    _ => None,
                };
                ProviderUrlResult::new(
                    request,
                    format!("https://provider.test/{}.mp3", request.song.id),
                    actual_quality,
                )
            })
        }
    }

    fn song(id: &str, platform: SongPlatform) -> Song {
        Song {
            id: id.to_owned(),
            name: id.to_owned(),
            artist: "artist".to_owned(),
            artists: None,
            album: "album".to_owned(),
            album_id: None,
            duration: 100.0,
            cover: None,
            url: None,
            lrc: None,
            platform,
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

    #[tokio::test]
    async fn origin_and_find_music_candidates_use_provider_platform_and_actual_quality() {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let provider = TestProvider {
            requests: Arc::clone(&requests),
        };
        let mut resolver = ProviderPlaybackResolver::new(provider);

        let origin = resolver
            .resolve(
                &SourceCandidate::Origin {
                    song: song("origin", SongPlatform::Qq),
                },
                &AudioQuality::Flac,
            )
            .await
            .unwrap();
        assert_eq!(origin.quality, AudioQuality::K320);

        let alternate = resolver
            .resolve(
                &SourceCandidate::FindMusic {
                    song: song("alternate", SongPlatform::Kuwo),
                },
                &AudioQuality::K128,
            )
            .await
            .unwrap();
        assert_eq!(alternate.quality, AudioQuality::Flac);

        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].platform, Platform::Qq);
        assert_eq!(requests[0].quality, AudioQuality::Flac);
        assert_eq!(requests[1].platform, Platform::Kuwo);
        assert_eq!(requests[1].quality, AudioQuality::K128);
    }

    #[tokio::test]
    async fn script_candidate_returns_typed_lx_error_without_calling_provider() {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let provider = TestProvider {
            requests: Arc::clone(&requests),
        };
        let mut resolver = ProviderPlaybackResolver::new(provider);
        let error = resolver
            .resolve(
                &SourceCandidate::Script {
                    source_id: "script-1".to_owned(),
                    song: song("song-1", SongPlatform::Qq),
                },
                &AudioQuality::K320,
            )
            .await
            .unwrap_err();

        assert!(
            matches!(error, AppError::Platform(message) if message.contains("LX URL resolver"))
        );
        assert!(requests.lock().unwrap().is_empty());
    }
}
