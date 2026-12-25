//! Playback URL resolution rules and contract fixtures.
//!
//! This module deliberately stops at two narrow backend seams.  The S3-01
//! provider owner will implement [`ProviderUrlBackend`], and the S2-04 LX owner
//! will implement [`LxBridgeUrlBackend`].  Until those producers publish their
//! final facades, the resolver only owns source ordering, quality fallback,
//! local-file conversion, cooldown/timeout policy and URL-cache identity.

use std::collections::BTreeSet;
use std::fmt::{Display, Formatter};
use std::time::Duration;

use crate::model::song::{AudioQuality, Song, SongPlatform};
use crate::playback::resource::{has_song_runtime_url, to_file_url_from_local_path};
use crate::playback::runtime::{
    CachedPlaybackUrl, PlaybackUrlCache, ScriptSource, SourceCandidate, SourceStage,
    order_source_candidates,
};
use crate::settings::source_switch::SourceSwitchSettings;

/// The resolution deadline required by the playback contract.
pub const PLAYBACK_RESOLVE_TIMEOUT_MS: u64 = 25_000;
/// Minimum and maximum backoff accepted after a provider/LX 429 response.
pub const RATE_LIMIT_COOLDOWN_MIN_MS: u64 = 2_000;
pub const RATE_LIMIT_COOLDOWN_MAX_MS: u64 = 6_000;

/// A provisional request shape for producer adapters.  The eventual S3-01 and
/// S2-04 facades can map their own request DTOs here without leaking wire
/// details into source ordering or cache policy.
#[derive(Clone, Copy, Debug)]
pub struct BackendRequest<'a> {
    pub candidate: &'a SourceCandidate,
    pub quality: &'a AudioQuality,
    /// The absolute deadline supplied to the backend.  Backends are expected
    /// to enforce cancellation; the resolver also checks the reported elapsed
    /// time in [`BackendResult::Resolved`].
    pub deadline_ms: u64,
}

/// Result returned by a provider/LX fixture adapter.
#[derive(Clone, Debug, PartialEq)]
pub enum BackendResult {
    /// A URL was produced.  `actual_quality` is absent when the backend served
    /// the requested quality; a backend may report a lower quality explicitly.
    Resolved {
        url: String,
        actual_quality: Option<AudioQuality>,
        elapsed_ms: u64,
    },
    /// This backend has no URL for the candidate/quality; the resolver tries
    /// the next quality or source.
    Unavailable,
    /// The backend was rate limited.  A missing retry hint uses the contract's
    /// deterministic minimum cooldown for fixture tests.
    RateLimited { cooldown_ms: Option<u64> },
    /// The backend itself timed out before returning a URL.
    TimedOut,
    /// A non-rate-limit backend failure.  The resolver records the message and
    /// continues through the configured quality/source chain.
    Failed { message: String },
}

/// S3-01 provider URL seam.  This is intentionally smaller than any platform
/// wire API; provider owners map their stable facade into this call.
pub trait ProviderUrlBackend {
    fn resolve(&mut self, request: &BackendRequest<'_>) -> BackendResult;
}

/// S2-04 LX sandbox URL seam.  The bridge owner maps its named `musicUrl`
/// facade into this call; the resolver does not construct LX payloads.
pub trait LxBridgeUrlBackend {
    fn resolve(&mut self, request: &BackendRequest<'_>) -> BackendResult;
}

/// A host adapter that dispatches the two named backend seams.
pub trait SourceUrlBackend {
    fn resolve_provider(&mut self, request: &BackendRequest<'_>) -> BackendResult;
    fn resolve_lx(&mut self, request: &BackendRequest<'_>) -> BackendResult;
}

impl<T> SourceUrlBackend for T
where
    T: ProviderUrlBackend + LxBridgeUrlBackend,
{
    fn resolve_provider(&mut self, request: &BackendRequest<'_>) -> BackendResult {
        ProviderUrlBackend::resolve(self, request)
    }

    fn resolve_lx(&mut self, request: &BackendRequest<'_>) -> BackendResult {
        LxBridgeUrlBackend::resolve(self, request)
    }
}

/// Resolver input owned by the caller for one origin-song request.
#[derive(Clone, Debug)]
pub struct ResolveRequest<'a> {
    pub origin: &'a Song,
    pub requested_quality: &'a AudioQuality,
    pub settings: &'a SourceSwitchSettings,
    pub find_music: &'a [Song],
    pub scripts: &'a [ScriptSource],
    pub sticky: Option<SourceCandidate>,
    pub rejected: BTreeSet<String>,
    pub now_ms: u64,
}

/// Successful source resolution, including the quality actually served.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackResolution {
    pub song: Song,
    pub candidate: SourceCandidate,
    pub url: String,
    pub actual_quality: AudioQuality,
    pub cache_hit: bool,
}

/// Errors that affect source selection or the caller's recovery path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolverError {
    /// Every configured source/quality was unavailable.  `last_error` keeps a
    /// useful backend message without inventing a URL or fallback success.
    NoPlayableSource { last_error: Option<String> },
    /// A backend exceeded the 25-second resolution budget.
    TimedOut { candidate: String },
    /// The resolver is cooling down after a 429 response.
    RateLimited { cooldown_ms: u64 },
    /// A local song did not contain a usable path or URL.
    LocalPathMissing,
    /// The cache contract failed; this is not silently treated as a miss.
    Cache(String),
}

impl Display for ResolverError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPlayableSource { .. } => formatter.write_str("NO_PLAYABLE_SOURCE"),
            Self::TimedOut { .. } => formatter.write_str("PLAYBACK_RESOLVE_TIMEOUT"),
            Self::RateLimited { cooldown_ms } => {
                write!(formatter, "PLAYBACK_RATE_LIMITED:{cooldown_ms}")
            }
            Self::LocalPathMissing => formatter.write_str("LOCAL_PLAYBACK_PATH_MISSING"),
            Self::Cache(message) => write!(formatter, "PLAYBACK_URL_CACHE:{message}"),
        }
    }
}

impl std::error::Error for ResolverError {}

/// Deterministic resolver policy.  The default is the product contract; the
/// fields remain configurable for pure fixture tests and host integration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResolverConfig {
    pub timeout_ms: u64,
    pub cooldown_min_ms: u64,
    pub cooldown_max_ms: u64,
}

impl Default for ResolverConfig {
    fn default() -> Self {
        Self {
            timeout_ms: PLAYBACK_RESOLVE_TIMEOUT_MS,
            cooldown_min_ms: RATE_LIMIT_COOLDOWN_MIN_MS,
            cooldown_max_ms: RATE_LIMIT_COOLDOWN_MAX_MS,
        }
    }
}

/// Source resolver state.  The URL cache is the runtime's URL cache contract,
/// intentionally separate from audio-byte caching.
pub struct PlaybackSourceResolver {
    config: ResolverConfig,
    url_cache: Option<Box<dyn PlaybackUrlCache>>,
    cooldown_until_ms: u64,
}

impl Default for PlaybackSourceResolver {
    fn default() -> Self {
        Self::new(ResolverConfig::default())
    }
}

impl PlaybackSourceResolver {
    pub fn new(config: ResolverConfig) -> Self {
        Self {
            config,
            url_cache: None,
            cooldown_until_ms: 0,
        }
    }

    pub fn with_url_cache(mut self, cache: impl PlaybackUrlCache + 'static) -> Self {
        self.url_cache = Some(Box::new(cache));
        self
    }

    pub fn config(&self) -> ResolverConfig {
        self.config
    }

    /// Resolve a song through the configured origin → findMusic → scripts
    /// stages.  A local song bypasses both producer seams and becomes a file
    /// URL directly.
    pub fn resolve(
        &mut self,
        request: ResolveRequest<'_>,
        backend: &mut dyn SourceUrlBackend,
    ) -> Result<PlaybackResolution, ResolverError> {
        if let Some(cooldown_ms) = self.cooldown_remaining(request.now_ms) {
            return Err(ResolverError::RateLimited { cooldown_ms });
        }
        if request.origin.platform == SongPlatform::Local {
            return self.resolve_local(request.origin, request.requested_quality);
        }

        let candidates = order_source_candidates(
            request.origin,
            request.settings,
            request.find_music,
            request.scripts,
            request.sticky.as_ref(),
            &request.rejected,
        );
        if candidates.is_empty() {
            return Err(ResolverError::NoPlayableSource { last_error: None });
        }

        let mut last_error = None;
        for candidate in candidates {
            match self.resolve_candidate(
                &candidate,
                request.requested_quality,
                request.now_ms,
                backend,
            ) {
                Ok(resolved) => return Ok(resolved),
                Err(ResolverError::RateLimited { cooldown_ms }) => {
                    return Err(ResolverError::RateLimited { cooldown_ms });
                }
                Err(error @ ResolverError::TimedOut { .. }) => return Err(error),
                Err(error) => last_error = Some(error.to_string()),
            }
        }

        Err(ResolverError::NoPlayableSource { last_error })
    }

    /// Resolve one already ordered candidate.  This method is public so a host
    /// can attach its own queue/recovery state while retaining the exact same
    /// timeout, quality and cache policy.
    pub fn resolve_candidate(
        &mut self,
        candidate: &SourceCandidate,
        requested_quality: &AudioQuality,
        now_ms: u64,
        backend: &mut dyn SourceUrlBackend,
    ) -> Result<PlaybackResolution, ResolverError> {
        if let Some(cooldown_ms) = self.cooldown_remaining(now_ms) {
            return Err(ResolverError::RateLimited { cooldown_ms });
        }
        if candidate.song().platform == SongPlatform::Local {
            return self.resolve_local(candidate.song(), requested_quality);
        }

        if let Some(cached) = self.read_cached(candidate.song(), requested_quality)?
            && cached.candidate.key() == candidate.key()
            && !cached.url.trim().is_empty()
        {
            return Ok(PlaybackResolution {
                song: candidate.song().clone(),
                candidate: candidate.clone(),
                url: cached.url,
                actual_quality: cached.actual_quality,
                cache_hit: true,
            });
        }

        // Existing provider responses may already carry a usable origin URL;
        // use it before asking a producer seam, while still writing the same
        // cache contract as a backend response.
        if matches!(candidate.stage(), SourceStage::Origin)
            && candidate
                .song()
                .url
                .as_deref()
                .is_some_and(crate::playback::resource::is_remote_http_url)
        {
            let url = candidate.song().url.clone().unwrap_or_default();
            return self.save_resolution(
                candidate,
                requested_quality,
                url,
                requested_quality.clone(),
                false,
            );
        }

        let mut last_error = None;
        for quality in quality_fallback_chain(requested_quality) {
            let deadline_ms = now_ms.saturating_add(self.config.timeout_ms);
            let request = BackendRequest {
                candidate,
                quality: &quality,
                deadline_ms,
            };
            let result = match candidate.stage() {
                SourceStage::Origin => backend.resolve_provider(&request),
                SourceStage::FindMusic | SourceStage::Scripts => backend.resolve_lx(&request),
            };
            match result {
                BackendResult::Resolved {
                    url,
                    actual_quality,
                    elapsed_ms,
                } => {
                    if elapsed_ms >= self.config.timeout_ms {
                        return Err(ResolverError::TimedOut {
                            candidate: candidate.key(),
                        });
                    }
                    let url = url.trim();
                    if url.is_empty() {
                        last_error = Some("backend returned an empty URL".to_owned());
                        continue;
                    }
                    let actual_quality = actual_quality.unwrap_or_else(|| quality.clone());
                    return self.save_resolution(
                        candidate,
                        requested_quality,
                        url.to_owned(),
                        actual_quality,
                        false,
                    );
                }
                BackendResult::Unavailable => {
                    last_error = Some("backend has no URL".to_owned());
                }
                BackendResult::TimedOut => {
                    return Err(ResolverError::TimedOut {
                        candidate: candidate.key(),
                    });
                }
                BackendResult::RateLimited { cooldown_ms } => {
                    let cooldown_ms = self.apply_cooldown(now_ms, cooldown_ms);
                    return Err(ResolverError::RateLimited { cooldown_ms });
                }
                BackendResult::Failed { message } => last_error = Some(message),
            }
        }

        Err(ResolverError::NoPlayableSource { last_error })
    }

    pub fn resolve_local(
        &self,
        song: &Song,
        requested_quality: &AudioQuality,
    ) -> Result<PlaybackResolution, ResolverError> {
        if song.platform != SongPlatform::Local {
            return Err(ResolverError::LocalPathMissing);
        }
        let url = song
            .url
            .as_deref()
            .filter(|url| has_song_runtime_url(Some(*url)))
            .map(str::to_owned)
            .or_else(|| to_file_url_from_local_path(song.local_path.as_deref()))
            .ok_or(ResolverError::LocalPathMissing)?;
        Ok(PlaybackResolution {
            song: song.clone(),
            candidate: SourceCandidate::Origin { song: song.clone() },
            url,
            actual_quality: requested_quality.clone(),
            cache_hit: false,
        })
    }

    fn read_cached(
        &mut self,
        song: &Song,
        requested_quality: &AudioQuality,
    ) -> Result<Option<CachedPlaybackUrl>, ResolverError> {
        let Some(cache) = self.url_cache.as_mut() else {
            return Ok(None);
        };
        cache
            .get(&crate::playback::runtime::PlaybackUrlCacheKey::new(
                song,
                requested_quality,
            ))
            .map_err(ResolverError::Cache)
    }

    fn save_resolution(
        &mut self,
        candidate: &SourceCandidate,
        requested_quality: &AudioQuality,
        url: String,
        actual_quality: AudioQuality,
        cache_hit: bool,
    ) -> Result<PlaybackResolution, ResolverError> {
        if let Some(cache) = self.url_cache.as_mut() {
            let cached = CachedPlaybackUrl {
                url: url.clone(),
                actual_quality: actual_quality.clone(),
                candidate: candidate.clone(),
            };
            cache
                .set(
                    crate::playback::runtime::PlaybackUrlCacheKey::new(
                        candidate.song(),
                        requested_quality,
                    ),
                    cached.clone(),
                )
                .map_err(ResolverError::Cache)?;
            if actual_quality != *requested_quality {
                cache
                    .set(
                        crate::playback::runtime::PlaybackUrlCacheKey::new(
                            candidate.song(),
                            &actual_quality,
                        ),
                        cached,
                    )
                    .map_err(ResolverError::Cache)?;
            }
        }
        Ok(PlaybackResolution {
            song: candidate.song().clone(),
            candidate: candidate.clone(),
            url,
            actual_quality,
            cache_hit,
        })
    }

    fn cooldown_remaining(&self, now_ms: u64) -> Option<u64> {
        (now_ms < self.cooldown_until_ms).then(|| self.cooldown_until_ms - now_ms)
    }

    fn apply_cooldown(&mut self, now_ms: u64, requested_ms: Option<u64>) -> u64 {
        let cooldown_ms = requested_ms
            .unwrap_or(self.config.cooldown_min_ms)
            .clamp(self.config.cooldown_min_ms, self.config.cooldown_max_ms);
        self.cooldown_until_ms = now_ms.saturating_add(cooldown_ms);
        cooldown_ms
    }
}

/// Quality order mirrors `getQualityFallbackChain` in the legacy player:
/// requested quality first, then progressively lower qualities.
pub fn quality_fallback_chain(requested: &AudioQuality) -> Vec<AudioQuality> {
    const DESCENDING: [AudioQuality; 7] = [
        AudioQuality::Master,
        AudioQuality::Atmos,
        AudioQuality::Hires,
        AudioQuality::Flac24Bit,
        AudioQuality::Flac,
        AudioQuality::K320,
        AudioQuality::K128,
    ];
    DESCENDING
        .iter()
        .position(|quality| quality == requested)
        .map(|index| DESCENDING[index..].to_vec())
        .unwrap_or_else(|| DESCENDING.to_vec())
}

pub fn quality_label(quality: &AudioQuality) -> &'static str {
    match quality {
        AudioQuality::K128 => "128k",
        AudioQuality::K320 => "320k",
        AudioQuality::Flac => "flac",
        AudioQuality::Flac24Bit => "flac24bit",
        AudioQuality::Hires => "hires",
        AudioQuality::Atmos => "atmos",
        AudioQuality::Master => "master",
    }
}

/// Kept as a small, explicit policy helper for host code that needs to expose
/// the configured deadline as a `Duration`.
pub fn resolve_timeout(config: ResolverConfig) -> Duration {
    Duration::from_millis(config.timeout_ms)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::song::{AudioQuality, Song, SongPlatform};
    use crate::playback::runtime::{
        MemoryPlaybackUrlCache, ScriptSource, SourceCandidate, order_source_candidates,
    };
    use crate::settings::source_switch::{
        SourceSwitchSettings, SourceSwitchStage, SourceSwitchStageId,
    };
    use std::collections::{BTreeMap, BTreeSet};

    struct FixtureBackend {
        results: BTreeMap<(String, String, String), BackendResult>,
        calls: Vec<(String, String, String, u64)>,
    }

    impl FixtureBackend {
        fn result_for(&self, request: &BackendRequest<'_>) -> BackendResult {
            let stage = match request.candidate {
                SourceCandidate::Origin { .. } => "origin",
                SourceCandidate::FindMusic { .. } => "findMusic",
                SourceCandidate::Script { source_id, .. } => source_id.as_str(),
            };
            self.results
                .get(&(
                    stage.to_owned(),
                    request.candidate.song().id.clone(),
                    quality_label(request.quality).to_owned(),
                ))
                .cloned()
                .unwrap_or(BackendResult::Unavailable)
        }
    }

    impl ProviderUrlBackend for FixtureBackend {
        fn resolve(&mut self, request: &BackendRequest<'_>) -> BackendResult {
            self.calls.push((
                "provider".to_owned(),
                request.candidate.key(),
                quality_label(request.quality).to_owned(),
                request.deadline_ms,
            ));
            self.result_for(request)
        }
    }

    impl LxBridgeUrlBackend for FixtureBackend {
        fn resolve(&mut self, request: &BackendRequest<'_>) -> BackendResult {
            self.calls.push((
                "lx".to_owned(),
                request.candidate.key(),
                quality_label(request.quality).to_owned(),
                request.deadline_ms,
            ));
            self.result_for(request)
        }
    }

    fn song(id: &str, platform: SongPlatform) -> Song {
        Song {
            id: id.to_owned(),
            name: format!("song-{id}"),
            artist: "artist".to_owned(),
            artists: None,
            album: "album".to_owned(),
            album_id: None,
            duration: 180.0,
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

    fn source_settings() -> SourceSwitchSettings {
        SourceSwitchSettings {
            enabled: true,
            remember_toggle_choices: true,
            stages: vec![
                SourceSwitchStage {
                    id: SourceSwitchStageId::Origin,
                    enabled: true,
                },
                SourceSwitchStage {
                    id: SourceSwitchStageId::FindMusic,
                    enabled: true,
                },
                SourceSwitchStage {
                    id: SourceSwitchStageId::Scripts,
                    enabled: true,
                },
            ],
            platform_order: vec![
                crate::model::song::Platform::Kuwo,
                crate::model::song::Platform::Qq,
            ],
            platform_enabled: BTreeMap::new(),
            script_order: vec!["script-a".to_owned(), "script-b".to_owned()],
            script_enabled: BTreeMap::new(),
        }
    }

    fn request<'a>(
        origin: &'a Song,
        quality: &'a AudioQuality,
        settings: &'a SourceSwitchSettings,
        alternatives: &'a [Song],
        scripts: &'a [ScriptSource],
        now_ms: u64,
    ) -> ResolveRequest<'a> {
        ResolveRequest {
            origin,
            requested_quality: quality,
            settings,
            find_music: alternatives,
            scripts,
            sticky: None,
            rejected: BTreeSet::new(),
            now_ms,
        }
    }

    #[test]
    fn source_order_matches_contract_fixture() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/playback_resolver/source_order.json"
        ))
        .unwrap();
        assert_eq!(fixture["settings"]["stages"].as_array().unwrap().len(), 3);

        let origin = song("n-1", SongPlatform::Netease);
        let alternatives = vec![
            song("q-1", SongPlatform::Qq),
            song("w-1", SongPlatform::Kuwo),
        ];
        let scripts = vec![
            ScriptSource::new("script-b", false),
            ScriptSource::new("script-a", false),
        ];
        let candidates = order_source_candidates(
            &origin,
            &source_settings(),
            &alternatives,
            &scripts,
            None,
            &BTreeSet::new(),
        );
        assert_eq!(
            candidates
                .iter()
                .map(SourceCandidate::key)
                .collect::<Vec<_>>(),
            vec![
                "origin:netease:n-1",
                "findMusic:kuwo:w-1",
                "findMusic:qq:q-1",
                "script:script-a:netease:n-1",
                "script:script-b:netease:n-1",
            ]
        );
    }

    #[test]
    fn local_song_uses_file_url_without_external_backends() {
        let mut local = song("local-1", SongPlatform::Local);
        local.local_path = Some("/music/a b.flac".to_owned());
        let settings = source_settings();
        let quality = AudioQuality::K320;
        let mut resolver = PlaybackSourceResolver::default();
        let mut backend = FixtureBackend {
            results: BTreeMap::new(),
            calls: Vec::new(),
        };
        let resolved = resolver
            .resolve(
                request(&local, &quality, &settings, &[], &[], 0),
                &mut backend,
            )
            .unwrap();
        assert_eq!(resolved.url, "file:///music/a%20b.flac");
        assert_eq!(resolved.actual_quality, AudioQuality::K320);
        assert!(backend.calls.is_empty());
    }

    #[test]
    fn local_song_without_url_or_path_reports_missing_path() {
        let local = song("local-1", SongPlatform::Local);
        let settings = source_settings();
        let quality = AudioQuality::K320;
        let mut resolver = PlaybackSourceResolver::default();
        let mut backend = FixtureBackend {
            results: BTreeMap::new(),
            calls: Vec::new(),
        };
        let error = resolver
            .resolve(
                request(&local, &quality, &settings, &[], &[], 0),
                &mut backend,
            )
            .unwrap_err();
        assert_eq!(error, ResolverError::LocalPathMissing);
        assert!(backend.calls.is_empty());
    }

    #[test]
    fn quality_chain_downgrades_before_reporting_no_source() {
        let origin = song("n-1", SongPlatform::Netease);
        let alternatives = [];
        let scripts = [];
        let settings = source_settings();
        let quality = AudioQuality::Flac;
        let mut resolver = PlaybackSourceResolver::default();
        let mut backend = FixtureBackend {
            results: BTreeMap::from([
                (
                    ("origin".to_owned(), "n-1".to_owned(), "flac".to_owned()),
                    BackendResult::Unavailable,
                ),
                (
                    ("origin".to_owned(), "n-1".to_owned(), "320k".to_owned()),
                    BackendResult::Resolved {
                        url: "https://fixture.test/song-320.mp3".to_owned(),
                        actual_quality: Some(AudioQuality::K320),
                        elapsed_ms: 10,
                    },
                ),
            ]),
            calls: Vec::new(),
        };
        let resolved = resolver
            .resolve(
                request(&origin, &quality, &settings, &alternatives, &scripts, 0),
                &mut backend,
            )
            .unwrap();
        assert_eq!(resolved.url, "https://fixture.test/song-320.mp3");
        assert_eq!(resolved.actual_quality, AudioQuality::K320);
        assert_eq!(
            backend
                .calls
                .iter()
                .map(|call| call.2.as_str())
                .collect::<Vec<_>>(),
            vec!["flac", "320k"]
        );
    }

    #[test]
    fn quality_fallback_also_populates_the_actual_quality_cache_key() {
        let origin = song("n-1", SongPlatform::Netease);
        let settings = source_settings();
        let requested = AudioQuality::Flac;
        let mut resolver =
            PlaybackSourceResolver::default().with_url_cache(MemoryPlaybackUrlCache::default());
        let mut backend = FixtureBackend {
            results: BTreeMap::from([
                (
                    ("origin".to_owned(), "n-1".to_owned(), "flac".to_owned()),
                    BackendResult::Unavailable,
                ),
                (
                    ("origin".to_owned(), "n-1".to_owned(), "320k".to_owned()),
                    BackendResult::Resolved {
                        url: "https://fixture.test/song-320.mp3".to_owned(),
                        actual_quality: Some(AudioQuality::K320),
                        elapsed_ms: 10,
                    },
                ),
            ]),
            calls: Vec::new(),
        };
        let first = resolver
            .resolve(
                request(&origin, &requested, &settings, &[], &[], 0),
                &mut backend,
            )
            .unwrap();
        assert_eq!(first.actual_quality, AudioQuality::K320);
        let second = resolver
            .resolve(
                request(&origin, &AudioQuality::K320, &settings, &[], &[], 1),
                &mut backend,
            )
            .unwrap();
        assert!(second.cache_hit);
        assert_eq!(second.url, first.url);
        assert_eq!(backend.calls.len(), 2);
    }

    #[test]
    fn timeout_is_fixed_at_twenty_five_seconds_and_is_reported() {
        let origin = song("n-1", SongPlatform::Netease);
        let candidate = SourceCandidate::Origin {
            song: origin.clone(),
        };
        let quality = AudioQuality::K320;
        let mut resolver = PlaybackSourceResolver::default();
        let mut backend = FixtureBackend {
            results: BTreeMap::from([(
                ("origin".to_owned(), "n-1".to_owned(), "320k".to_owned()),
                BackendResult::Resolved {
                    url: "https://fixture.test/late.mp3".to_owned(),
                    actual_quality: Some(AudioQuality::K320),
                    elapsed_ms: 25_001,
                },
            )]),
            calls: Vec::new(),
        };
        let error = resolver
            .resolve_candidate(&candidate, &quality, 7_000, &mut backend)
            .unwrap_err();
        assert_eq!(
            error,
            ResolverError::TimedOut {
                candidate: candidate.key()
            }
        );
        assert_eq!(backend.calls[0].3, 32_000);
    }

    #[test]
    fn rate_limit_sets_a_two_to_six_second_cooldown() {
        let origin = song("n-1", SongPlatform::Netease);
        let settings = source_settings();
        let quality = AudioQuality::K320;
        let mut resolver = PlaybackSourceResolver::default();
        let mut backend = FixtureBackend {
            results: BTreeMap::from([(
                ("origin".to_owned(), "n-1".to_owned(), "320k".to_owned()),
                BackendResult::RateLimited {
                    cooldown_ms: Some(4_000),
                },
            )]),
            calls: Vec::new(),
        };
        let first = resolver
            .resolve(
                request(&origin, &quality, &settings, &[], &[], 10_000),
                &mut backend,
            )
            .unwrap_err();
        assert_eq!(first, ResolverError::RateLimited { cooldown_ms: 4_000 });
        let second = resolver
            .resolve(
                request(&origin, &quality, &settings, &[], &[], 12_000),
                &mut backend,
            )
            .unwrap_err();
        assert_eq!(second, ResolverError::RateLimited { cooldown_ms: 2_000 });
        assert_eq!(backend.calls.len(), 1);
    }

    #[test]
    fn successful_resolution_is_read_from_url_cache() {
        let origin = song("n-1", SongPlatform::Netease);
        let settings = source_settings();
        let quality = AudioQuality::K320;
        let mut resolver =
            PlaybackSourceResolver::default().with_url_cache(MemoryPlaybackUrlCache::default());
        let mut backend = FixtureBackend {
            results: BTreeMap::from([(
                ("origin".to_owned(), "n-1".to_owned(), "320k".to_owned()),
                BackendResult::Resolved {
                    url: "https://fixture.test/cached.mp3".to_owned(),
                    actual_quality: Some(AudioQuality::K320),
                    elapsed_ms: 5,
                },
            )]),
            calls: Vec::new(),
        };
        let first = resolver
            .resolve(
                request(&origin, &quality, &settings, &[], &[], 0),
                &mut backend,
            )
            .unwrap();
        assert!(!first.cache_hit);
        let second = resolver
            .resolve(
                request(&origin, &quality, &settings, &[], &[], 1),
                &mut backend,
            )
            .unwrap();
        assert!(second.cache_hit);
        assert_eq!(second.url, first.url);
        assert_eq!(backend.calls.len(), 1);
    }

    #[test]
    fn all_candidates_unavailable_return_no_playable_source() {
        let origin = song("n-1", SongPlatform::Netease);
        let settings = source_settings();
        let quality = AudioQuality::K320;
        let alternatives = [song("w-1", SongPlatform::Kuwo)];
        let scripts = [ScriptSource::new("script-a", false)];
        let mut resolver = PlaybackSourceResolver::default();
        let mut backend = FixtureBackend {
            results: BTreeMap::new(),
            calls: Vec::new(),
        };
        let error = resolver
            .resolve(
                request(&origin, &quality, &settings, &alternatives, &scripts, 0),
                &mut backend,
            )
            .unwrap_err();
        assert!(matches!(error, ResolverError::NoPlayableSource { .. }));
        assert_eq!(backend.calls.len(), 6);
    }

    #[test]
    fn contract_fixtures_pin_quality_and_error_shapes() {
        let quality: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/playback_resolver/quality_fallback.json"
        ))
        .unwrap();
        assert_eq!(quality["requested"], "flac");
        assert_eq!(quality["expected"]["quality"], "320k");

        let errors: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/playback_resolver/errors.json"
        ))
        .unwrap();
        assert_eq!(errors["timeoutMs"], 25_000);
        assert_eq!(errors["rateLimit"]["status"], 429);
        assert_eq!(errors["noSource"]["code"], "NO_PLAYABLE_SOURCE");
    }
}
