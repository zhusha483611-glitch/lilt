//! Playback orchestration: connect the pure [`PlaybackRuntime`] to URL
//! resolution, source fallback and queue advancement.
//!
//! Mirrors `playerStore.playSong` / `startPlayback` in the legacy app:
//! 1. filter the queue through the dislike rules;
//! 2. create a request and order candidates (origin → findMusic → LX scripts);
//! 3. resolve each candidate through an injected asynchronous resolver;
//! 4. on success remember the sticky fallback and URL, update recent/history;
//! 5. on failure retry up to the configured limit, then exclude the song and
//!    continue with the next unattempted song until the queue is exhausted.
//!
//! The orchestrator is host-agnostic: the UI/audio element supplies the
//! resolver (LX bridge / local path) and consumes the returned outcome.

use std::collections::BTreeSet;

use crate::domain::dislike_rules::DislikeRuleSet;
use crate::error::AppResult;
use crate::library::UserLibraryState;
use crate::model::player::PlayMode;
use crate::model::song::{AudioQuality, Song};
use crate::playback::engine::PlaybackEngineEvent;
use crate::playback::resource::{has_song_runtime_url, to_file_url_from_local_path};
use crate::playback::runtime::{
    CachedPlaybackUrl, PlaybackRuntime, PlaybackRuntimeConfig, PlaybackUrlCache, RecoveryAction,
    ScriptSource, SourceCandidate, StickySourceRegistry, next_unattempted_song, song_identity_key,
};
use crate::playback::source_switch::{SourceSwitchAlternative, SourceSwitchInfo};
use crate::settings::source_switch::SourceSwitchSettings;

/// Resolved resource returned by a candidate resolver.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedPlaybackUrl {
    pub url: String,
    pub quality: AudioQuality,
}

/// Asynchronous source resolver supplied by the host (LX bridge, local file,
/// or static URL).
pub trait PlaybackSourceResolver {
    fn resolve<'a>(
        &'a mut self,
        candidate: &'a SourceCandidate,
        quality: &'a AudioQuality,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = AppResult<ResolvedPlaybackUrl>> + 'a>>;

    /// Cross-platform alternatives for a `findMusic` stage.  The default is
    /// none, which disables that stage.
    fn find_music_alternatives(&mut self, _origin: &Song) -> Vec<Song> {
        Vec::new()
    }

    /// Script sources available to the `scripts` stage.
    fn script_sources(&mut self) -> Vec<ScriptSource> {
        Vec::new()
    }
}

/// Result of one playback attempt.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackAttemptOutcome {
    pub song: Song,
    pub resolved_url: String,
    pub quality: AudioQuality,
    pub request_id: u64,
    pub cache_hit: bool,
    pub sticky_source: Option<SourceCandidate>,
    pub source_switch_info: Option<SourceSwitchInfo>,
    pub toggle_alternatives: Vec<SourceSwitchAlternative>,
}

/// Final outcome after trying the requested song and any next songs.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaybackOutcome {
    Played(Box<PlaybackAttemptOutcome>),
    /// Every song in the queue failed or was filtered out.
    QueueExhausted {
        last_error: Option<String>,
    },
    /// No song in the queue survived the dislike filter.
    EmptyQueue,
}

/// Configuration for one `play_next` call.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackOptions {
    pub quality: AudioQuality,
    pub play_mode: PlayMode,
    pub source_switch: SourceSwitchSettings,
    pub start_time: f64,
}

impl Default for PlaybackOptions {
    fn default() -> Self {
        Self {
            quality: AudioQuality::K320,
            play_mode: PlayMode::Sequence,
            source_switch: SourceSwitchSettings::default(),
            start_time: 0.0,
        }
    }
}

pub struct PlaybackOrchestrator {
    pub runtime: PlaybackRuntime,
}

impl Default for PlaybackOrchestrator {
    fn default() -> Self {
        Self::new(PlaybackRuntimeConfig::default())
    }
}

impl PlaybackOrchestrator {
    pub fn new(config: PlaybackRuntimeConfig) -> Self {
        Self {
            runtime: PlaybackRuntime::new(config),
        }
    }

    pub fn with_url_cache(mut self, cache: impl PlaybackUrlCache + 'static) -> Self {
        self.runtime = self.runtime.with_url_cache(cache);
        self
    }

    pub fn with_sticky_registry(mut self, registry: impl StickySourceRegistry + 'static) -> Self {
        self.runtime = self.runtime.with_sticky_registry(registry);
        self
    }

    /// Start playback for `song` within `queue`, falling back through the
    /// remaining queue when all candidates fail.
    ///
    /// `now_ms` is supplied by the caller so timeout/cooldown behaviour is
    /// deterministic in tests.
    #[allow(clippy::too_many_arguments)]
    pub async fn play_song<R: PlaybackSourceResolver>(
        &mut self,
        song: &Song,
        queue: &[Song],
        rules: &DislikeRuleSet,
        options: &PlaybackOptions,
        resolver: &mut R,
        library: &mut UserLibraryState,
        now_ms: u64,
    ) -> PlaybackOutcome {
        let allowed: Vec<Song> = queue
            .iter()
            .filter(|candidate| !rules.excludes(candidate))
            .cloned()
            .collect();
        if allowed.is_empty() {
            return PlaybackOutcome::EmptyQueue;
        }
        if rules.excludes(song) {
            // Play the first allowed song instead of a blocked one.
            return self
                .play_song_with_attempts(
                    &allowed[0],
                    &allowed,
                    options,
                    resolver,
                    library,
                    now_ms,
                    &mut BTreeSet::new(),
                )
                .await;
        }
        let mut attempted = BTreeSet::new();
        self.play_song_with_attempts(
            song,
            &allowed,
            options,
            resolver,
            library,
            now_ms,
            &mut attempted,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn play_song_with_attempts<R: PlaybackSourceResolver>(
        &mut self,
        first_song: &Song,
        allowed: &[Song],
        options: &PlaybackOptions,
        resolver: &mut R,
        library: &mut UserLibraryState,
        now_ms: u64,
        attempted: &mut BTreeSet<String>,
    ) -> PlaybackOutcome {
        let mut current = Some(first_song.clone());
        let mut last_error: Option<String> = None;
        while let Some(song) = current {
            attempted.insert(song_identity_key(&song));
            match self
                .attempt_song(&song, options, resolver, now_ms, &mut last_error)
                .await
            {
                Ok(outcome) => {
                    let mut playback_song = outcome.song.clone();
                    playback_song.url = Some(outcome.resolved_url.clone());
                    library.add_to_recently_played(playback_song.clone());
                    library.add_to_play_history(playback_song);
                    return PlaybackOutcome::Played(Box::new(outcome));
                }
                Err(error) => {
                    last_error = Some(error);
                }
            }
            current = next_unattempted_song(
                allowed,
                Some(&song),
                &options.play_mode,
                &DislikeRuleSet::default(),
                attempted,
                None,
            );
        }
        PlaybackOutcome::QueueExhausted { last_error }
    }

    async fn attempt_song<R: PlaybackSourceResolver>(
        &mut self,
        song: &Song,
        options: &PlaybackOptions,
        resolver: &mut R,
        now_ms: u64,
        last_error: &mut Option<String>,
    ) -> Result<PlaybackAttemptOutcome, String> {
        let request_id = self.runtime.begin_request(
            song.clone(),
            options.quality.clone(),
            options.start_time,
            now_ms,
        );

        // Local songs resolve directly from their path/url.
        if let Some(url) = local_playback_url(song) {
            self.runtime
                .start_candidate(request_id, SourceCandidate::Origin { song: song.clone() });
            if let Some(url) = url {
                self.runtime.mark_playing(request_id, url.clone());
                return Ok(PlaybackAttemptOutcome {
                    song: song.clone(),
                    resolved_url: url,
                    quality: options.quality.clone(),
                    request_id,
                    cache_hit: false,
                    sticky_source: None,
                    source_switch_info: None,
                    toggle_alternatives: Vec::new(),
                });
            }
        }

        let alternatives = resolver.find_music_alternatives(song);
        let scripts = resolver.script_sources();
        let candidates =
            self.runtime
                .order_candidates(song, &options.source_switch, &alternatives, &scripts);
        if candidates.is_empty() {
            *last_error = Some("没有可用的播放源候选".to_owned());
            return Err("没有可用的播放源候选".to_owned());
        }

        let mut current_request_id = request_id;
        for (index, candidate) in candidates.iter().enumerate() {
            let cached = self
                .runtime
                .read_cached_url(candidate.song(), &options.quality)
                .map_err(|error| format!("PLAYBACK_URL_CACHE:{error}"))?;
            if let Some(cached) = cached.filter(|cached| {
                cached.candidate.key() == candidate.key() && !cached.url.is_empty()
            }) && self
                .runtime
                .start_candidate(current_request_id, candidate.clone())
            {
                self.runtime
                    .mark_playing(current_request_id, cached.url.clone());
                return Ok(PlaybackAttemptOutcome {
                    song: song.clone(),
                    resolved_url: cached.url,
                    quality: cached.actual_quality,
                    request_id: current_request_id,
                    cache_hit: true,
                    sticky_source: sticky_for(candidate),
                    source_switch_info: source_switch_info(song, candidate),
                    toggle_alternatives: remaining_find_music_candidates(
                        &candidates,
                        index,
                        candidate,
                    ),
                });
            }
            if !self
                .runtime
                .start_candidate(current_request_id, candidate.clone())
            {
                continue;
            }
            match resolver.resolve(candidate, &options.quality).await {
                Ok(resolved) if !resolved.url.trim().is_empty() => {
                    let cached = CachedPlaybackUrl {
                        url: resolved.url.clone(),
                        actual_quality: resolved.quality.clone(),
                        candidate: candidate.clone(),
                    };
                    self.runtime
                        .write_cached_url(candidate.song(), &options.quality, cached)
                        .map_err(|error| format!("PLAYBACK_URL_CACHE:{error}"))?;
                    self.runtime
                        .mark_playing(current_request_id, resolved.url.clone());
                    return Ok(PlaybackAttemptOutcome {
                        song: song.clone(),
                        resolved_url: resolved.url,
                        quality: resolved.quality,
                        request_id: current_request_id,
                        cache_hit: false,
                        sticky_source: sticky_for(candidate),
                        source_switch_info: source_switch_info(song, candidate),
                        toggle_alternatives: remaining_find_music_candidates(
                            &candidates,
                            index,
                            candidate,
                        ),
                    });
                }
                Ok(_) => {
                    *last_error = Some("播放源未返回有效链接".to_owned());
                }
                Err(error) => {
                    *last_error = Some(error.to_string());
                }
            }
            match self.runtime.fail_candidate(
                current_request_id,
                candidate,
                last_error.clone().unwrap_or_default(),
            ) {
                Ok(RecoveryAction::Retry { .. }) => {
                    if let Some(retry_id) = self.runtime.retry_request(now_ms, options.start_time) {
                        current_request_id = retry_id;
                    }
                }
                Ok(RecoveryAction::AdvanceQueue) | Ok(RecoveryAction::IgnoreStale) => {}
                Err(error) => {
                    *last_error = Some(error);
                }
            }
        }
        Err(last_error
            .clone()
            .unwrap_or_else(|| "所有播放源均不可用".to_owned()))
    }

    /// Feed an audio element event into the runtime.
    pub fn handle_engine_event(&mut self, request_id: u64, event: PlaybackEngineEvent) -> bool {
        self.runtime.apply_engine_event(request_id, event)
    }
}

fn sticky_for(candidate: &SourceCandidate) -> Option<SourceCandidate> {
    match candidate {
        SourceCandidate::FindMusic { .. } => Some(candidate.clone()),
        _ => None,
    }
}

fn source_switch_info(origin: &Song, candidate: &SourceCandidate) -> Option<SourceSwitchInfo> {
    match candidate {
        SourceCandidate::FindMusic { song } => Some(SourceSwitchInfo::between(origin, song)),
        SourceCandidate::Origin { .. } | SourceCandidate::Script { .. } => None,
    }
}

fn remaining_find_music_candidates(
    candidates: &[SourceCandidate],
    successful_index: usize,
    successful_candidate: &SourceCandidate,
) -> Vec<SourceSwitchAlternative> {
    if !matches!(successful_candidate, SourceCandidate::FindMusic { .. }) {
        return Vec::new();
    }
    candidates
        .iter()
        .enumerate()
        .filter(|(index, candidate)| {
            *index != successful_index && matches!(candidate, SourceCandidate::FindMusic { .. })
        })
        .map(|(_, candidate)| candidate)
        .map(|candidate| SourceSwitchAlternative::from(candidate.song()))
        .collect()
}

/// For local songs, return `Some(Some(url))` when a playable URL exists,
/// `Some(None)` when the path/URL is invalid (the caller then falls through to
/// candidate resolution), and `None` for online songs.
fn local_playback_url(song: &Song) -> Option<Option<String>> {
    if song.platform != crate::model::song::SongPlatform::Local {
        return None;
    }
    if has_song_runtime_url(song.url.as_deref()) {
        return Some(song.url.clone());
    }
    let url = to_file_url_from_local_path(song.local_path.as_deref());
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;
    use crate::model::song::{Song, SongPlatform};
    use crate::playback::runtime::{MemoryPlaybackUrlCache, PlaybackRuntimeConfig};

    struct FixtureResolver {
        fail_origin: bool,
        alternatives: Vec<Song>,
        urls: Vec<(String, bool)>, // (id, ok)
        calls: Vec<String>,
        actual_quality: Option<AudioQuality>,
    }

    impl PlaybackSourceResolver for FixtureResolver {
        fn resolve<'a>(
            &'a mut self,
            candidate: &'a SourceCandidate,
            quality: &'a AudioQuality,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = AppResult<ResolvedPlaybackUrl>> + 'a>>
        {
            self.calls.push(candidate.key());
            let ok = match candidate {
                SourceCandidate::Origin { .. } if self.fail_origin => self
                    .urls
                    .iter()
                    .find(|(id, _)| id == "origin-fail")
                    .is_some_and(|(_, ok)| *ok),
                SourceCandidate::Origin { .. } => true,
                _ => true,
            };
            let quality = self
                .actual_quality
                .clone()
                .unwrap_or_else(|| quality.clone());
            let url = format!("https://example.test/{}.mp3", candidate.song().id);
            Box::pin(async move {
                if ok {
                    Ok(ResolvedPlaybackUrl { url, quality })
                } else {
                    Err(AppError::Platform("source failed".to_owned()))
                }
            })
        }

        fn find_music_alternatives(&mut self, _origin: &Song) -> Vec<Song> {
            self.alternatives.clone()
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
    async fn origin_success_records_recent_and_history() {
        let mut orchestrator = PlaybackOrchestrator::new(PlaybackRuntimeConfig::default());
        let mut resolver = FixtureResolver {
            fail_origin: false,
            alternatives: Vec::new(),
            urls: vec![("origin-fail".to_owned(), true)],
            calls: Vec::new(),
            actual_quality: None,
        };
        let mut library = UserLibraryState::default();
        let origin = song("one", SongPlatform::Netease);
        let queue = vec![origin.clone(), song("two", SongPlatform::Qq)];
        let outcome = orchestrator
            .play_song(
                &origin,
                &queue,
                &DislikeRuleSet::default(),
                &PlaybackOptions::default(),
                &mut resolver,
                &mut library,
                1_000,
            )
            .await;
        match outcome {
            PlaybackOutcome::Played(attempt) => {
                assert_eq!(attempt.song.id, "one");
                assert!(!attempt.cache_hit);
                assert_eq!(attempt.quality, AudioQuality::K320);
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(library.recently_played[0].id, "one");
        assert_eq!(library.play_history[0].id, "one");
        assert_eq!(
            library.recently_played[0].url.as_deref(),
            Some("https://example.test/one.mp3")
        );
        assert_eq!(resolver.calls.len(), 1);
    }

    #[tokio::test]
    async fn dislikes_are_filtered_and_blocked_song_skipped() {
        let mut orchestrator = PlaybackOrchestrator::new(PlaybackRuntimeConfig::default());
        let mut resolver = FixtureResolver {
            fail_origin: false,
            alternatives: Vec::new(),
            urls: Vec::new(),
            calls: Vec::new(),
            actual_quality: None,
        };
        let mut library = UserLibraryState::default();
        let blocked = song("blocked", SongPlatform::Netease);
        let blocked2 = song("blocked2", SongPlatform::Netease);
        let allowed = song("allowed", SongPlatform::Kugou);
        let rules = crate::domain::dislike_rules::parse_dislike_rules("blocked\nblocked2");
        let queue = vec![blocked.clone(), blocked2.clone(), allowed.clone()];

        let outcome = orchestrator
            .play_song(
                &blocked,
                &queue,
                &rules,
                &PlaybackOptions::default(),
                &mut resolver,
                &mut library,
                1_000,
            )
            .await;
        match outcome {
            PlaybackOutcome::Played(attempt) => assert_eq!(attempt.song.id, "allowed"),
            other => panic!("unexpected outcome: {other:?}"),
        }

        let all_blocked = orchestrator
            .play_song(
                &blocked,
                &queue[..2],
                &rules,
                &PlaybackOptions::default(),
                &mut resolver,
                &mut library,
                2_000,
            )
            .await;
        assert_eq!(all_blocked, PlaybackOutcome::EmptyQueue);
    }

    #[tokio::test]
    async fn failing_origin_falls_back_to_find_music_alternative() {
        let options = PlaybackOptions {
            quality: AudioQuality::K128,
            ..PlaybackOptions::default()
        };
        let mut orchestrator = PlaybackOrchestrator::new(PlaybackRuntimeConfig::default());
        let mut resolver = FixtureResolver {
            fail_origin: true,
            alternatives: vec![song("alt", SongPlatform::Kuwo)],
            urls: vec![("origin-fail".to_owned(), false)],
            calls: Vec::new(),
            actual_quality: None,
        };
        let mut library = UserLibraryState::default();
        let origin = song("origin-fail", SongPlatform::Netease);
        let outcome = orchestrator
            .play_song(
                &origin,
                std::slice::from_ref(&origin),
                &DislikeRuleSet::default(),
                &options,
                &mut resolver,
                &mut library,
                1_000,
            )
            .await;
        match outcome {
            PlaybackOutcome::Played(attempt) => {
                assert_eq!(attempt.song.id, "origin-fail");
                assert_eq!(attempt.song.platform, SongPlatform::Netease);
                assert_eq!(attempt.resolved_url, "https://example.test/alt.mp3");
                assert!(attempt.sticky_source.is_some());
                assert_eq!(
                    attempt.source_switch_info.as_ref().unwrap().to_platform,
                    SongPlatform::Kuwo
                );
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(resolver.calls.len(), 2);
        assert_eq!(library.recently_played[0].id, "origin-fail");
        assert_eq!(library.play_history[0].id, "origin-fail");
        assert_eq!(
            library.recently_played[0].url.as_deref(),
            Some("https://example.test/alt.mp3")
        );
        // The sticky source now short-circuits future requests.
        let cached = orchestrator
            .runtime
            .read_cached_url(&song("alt", SongPlatform::Kuwo), &AudioQuality::K128);
        assert!(cached.is_ok());
    }

    #[tokio::test]
    async fn sticky_url_cache_returns_origin_identity_url_quality_and_alternatives() {
        let mut orchestrator = PlaybackOrchestrator::new(PlaybackRuntimeConfig::default())
            .with_url_cache(MemoryPlaybackUrlCache::default());
        let mut resolver = FixtureResolver {
            fail_origin: true,
            alternatives: vec![
                song("alt", SongPlatform::Kuwo),
                song("another", SongPlatform::Qq),
            ],
            urls: vec![("origin-fail".to_owned(), false)],
            calls: Vec::new(),
            actual_quality: Some(AudioQuality::K128),
        };
        let mut library = UserLibraryState::default();
        let origin = song("origin-fail", SongPlatform::Netease);
        let options = PlaybackOptions {
            quality: AudioQuality::K320,
            ..PlaybackOptions::default()
        };
        let first = orchestrator
            .play_song(
                &origin,
                std::slice::from_ref(&origin),
                &DislikeRuleSet::default(),
                &options,
                &mut resolver,
                &mut library,
                1_000,
            )
            .await;
        match first {
            PlaybackOutcome::Played(attempt) => {
                assert_eq!(attempt.song, origin);
                assert_eq!(attempt.resolved_url, "https://example.test/alt.mp3");
                assert_eq!(attempt.quality, AudioQuality::K128);
                assert_eq!(attempt.toggle_alternatives.len(), 1);
                assert_eq!(attempt.toggle_alternatives[0].id, "another");
                assert!(attempt.source_switch_info.is_some());
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(
            orchestrator
                .runtime
                .read_cached_url(&song("alt", SongPlatform::Kuwo), &AudioQuality::K128)
                .unwrap()
                .unwrap()
                .actual_quality,
            AudioQuality::K128,
            "the downgraded quality gets the same URL cache entry"
        );
        assert_eq!(resolver.calls.len(), 2);

        let second = orchestrator
            .play_song(
                &origin,
                std::slice::from_ref(&origin),
                &DislikeRuleSet::default(),
                &options,
                &mut resolver,
                &mut library,
                2_000,
            )
            .await;
        match second {
            PlaybackOutcome::Played(attempt) => {
                assert_eq!(attempt.song.id, "origin-fail");
                assert_eq!(attempt.resolved_url, "https://example.test/alt.mp3");
                assert_eq!(attempt.quality, AudioQuality::K128);
                assert!(attempt.cache_hit);
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(
            resolver.calls.len(),
            3,
            "cached sticky URL should not resolve again"
        );
    }

    #[tokio::test]
    async fn local_song_uses_file_url_without_resolver_calls() {
        let mut orchestrator = PlaybackOrchestrator::new(PlaybackRuntimeConfig::default());
        let mut resolver = FixtureResolver {
            fail_origin: true,
            alternatives: Vec::new(),
            urls: Vec::new(),
            calls: Vec::new(),
            actual_quality: None,
        };
        let mut library = UserLibraryState::default();
        let mut local = song("local", SongPlatform::Local);
        local.local_path = Some("/music/a b.mp3".to_owned());
        let outcome = orchestrator
            .play_song(
                &local,
                std::slice::from_ref(&local),
                &DislikeRuleSet::default(),
                &PlaybackOptions::default(),
                &mut resolver,
                &mut library,
                1,
            )
            .await;
        assert!(matches!(outcome, PlaybackOutcome::Played(_)));
        assert!(resolver.calls.is_empty());
    }

    #[tokio::test]
    async fn exhausted_queue_reports_last_error() {
        let mut orchestrator = PlaybackOrchestrator::new(PlaybackRuntimeConfig::default());
        let mut resolver = FixtureResolver {
            fail_origin: true,
            alternatives: Vec::new(),
            urls: vec![("origin-fail".to_owned(), false)],
            calls: Vec::new(),
            actual_quality: None,
        };
        let mut library = UserLibraryState::default();
        let origin = song("origin-fail", SongPlatform::Netease);
        let outcome = orchestrator
            .play_song(
                &origin,
                std::slice::from_ref(&origin),
                &DislikeRuleSet::default(),
                &PlaybackOptions::default(),
                &mut resolver,
                &mut library,
                1,
            )
            .await;
        match outcome {
            PlaybackOutcome::QueueExhausted { last_error } => {
                assert!(last_error.unwrap().contains("source failed"));
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
    }

    #[test]
    fn runtime_cache_builder_is_usable() {
        let orchestrator = PlaybackOrchestrator::new(PlaybackRuntimeConfig::default())
            .with_url_cache(MemoryPlaybackUrlCache::default());
        let _ = orchestrator.runtime.state.phase;
    }
}
