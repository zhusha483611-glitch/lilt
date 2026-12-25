//! Playback orchestration independent from a WebView/audio element.
//!
//! The runtime owns the decisions that are easy to race in a player: queue
//! filtering, source ordering, URL-cache identity, sticky fallback choices and
//! request/recovery state. A UI/audio host supplies the URL resolver, cache,
//! source registry and effects implementation through the small contracts in
//! this module.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::dislike_rules::DislikeRuleSet;
use crate::model::player::PlayMode;
use crate::model::song::{AudioQuality, Platform, Song, SongPlatform};
use crate::playback::engine::{PlaybackEngineEvent, PlaybackEngineState};
use crate::settings::source_switch::{SourceSwitchSettings, SourceSwitchStageId};

/// The source-switch stages understood by the playback resolver.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum SourceStage {
    Origin,
    FindMusic,
    Scripts,
}

impl From<SourceSwitchStageId> for SourceStage {
    fn from(stage: SourceSwitchStageId) -> Self {
        match stage {
            SourceSwitchStageId::Origin => Self::Origin,
            SourceSwitchStageId::FindMusic => Self::FindMusic,
            SourceSwitchStageId::Scripts => Self::Scripts,
        }
    }
}

/// A concrete candidate the resolver can ask the LX bridge to resolve.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceCandidate {
    Origin { song: Song },
    FindMusic { song: Song },
    Script { source_id: String, song: Song },
}

impl SourceCandidate {
    pub fn stage(&self) -> SourceStage {
        match self {
            Self::Origin { .. } => SourceStage::Origin,
            Self::FindMusic { .. } => SourceStage::FindMusic,
            Self::Script { .. } => SourceStage::Scripts,
        }
    }

    pub fn song(&self) -> &Song {
        match self {
            Self::Origin { song } | Self::FindMusic { song } | Self::Script { song, .. } => song,
        }
    }

    /// Stable identity used for rejection and diagnostics. Script id is part of
    /// the identity because the same song may be resolved by multiple scripts.
    pub fn key(&self) -> String {
        match self {
            Self::Script { source_id, song } => {
                format!("script:{source_id}:{}", song_identity_key(song))
            }
            Self::Origin { song } => format!("origin:{}", song_identity_key(song)),
            Self::FindMusic { song } => format!("findMusic:{}", song_identity_key(song)),
        }
    }
}

/// A source script available to the scripts fallback stage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptSource {
    pub id: String,
    pub active: bool,
}

impl ScriptSource {
    pub fn new(id: impl Into<String>, active: bool) -> Self {
        Self {
            id: id.into(),
            active,
        }
    }
}

/// Build candidates in the configured stage/platform/script order.
///
/// The sticky candidate is inserted before fresh findMusic alternatives. It
/// is ignored when it is rejected or points at the origin itself. Empty or
/// disabled settings still leave the origin candidate available.
pub fn order_source_candidates(
    origin: &Song,
    settings: &SourceSwitchSettings,
    find_music: &[Song],
    scripts: &[ScriptSource],
    sticky: Option<&SourceCandidate>,
    rejected: &BTreeSet<String>,
) -> Vec<SourceCandidate> {
    let origin_candidate = SourceCandidate::Origin {
        song: origin.clone(),
    };
    let origin_key = song_identity_key(origin);
    let stage_order = settings.enabled_stages_in_order();
    let stage_order = if stage_order.is_empty() {
        vec![SourceSwitchStageId::Origin]
    } else {
        stage_order
    };
    let mut candidates = Vec::new();

    for configured_stage in stage_order {
        let stage = SourceStage::from(configured_stage);
        match stage {
            SourceStage::Origin => {
                if !rejected.contains(&format_rejection_key(&origin_key, &origin_candidate)) {
                    push_unique_candidate(&mut candidates, origin_candidate.clone());
                }
            }
            SourceStage::FindMusic => {
                if let Some(sticky) = sticky
                    && sticky.stage() == SourceStage::FindMusic
                    && song_identity_key(sticky.song()) != origin_key
                    && !rejected.contains(&format_rejection_key(&origin_key, sticky))
                {
                    push_unique_candidate(&mut candidates, sticky.clone());
                }

                for alternative in ordered_alternatives(origin, settings, find_music) {
                    let candidate = SourceCandidate::FindMusic { song: alternative };
                    if !rejected.contains(&format_rejection_key(&origin_key, &candidate)) {
                        push_unique_candidate(&mut candidates, candidate);
                    }
                }
            }
            SourceStage::Scripts => {
                for script in ordered_scripts(settings, scripts) {
                    if script.active || script.id.is_empty() {
                        continue;
                    }
                    let candidate = SourceCandidate::Script {
                        source_id: script.id,
                        song: origin.clone(),
                    };
                    if !rejected.contains(&format_rejection_key(&origin_key, &candidate)) {
                        push_unique_candidate(&mut candidates, candidate);
                    }
                }
            }
        }
    }

    candidates
}

fn ordered_alternatives(
    origin: &Song,
    settings: &SourceSwitchSettings,
    alternatives: &[Song],
) -> Vec<Song> {
    let enabled_platforms = settings.enabled_platform_order();
    let origin_platform = platform_name(&origin.platform);
    let mut ordered = Vec::new();
    for platform in enabled_platforms {
        let platform = platform_name_from_official(&platform);
        if platform == origin_platform {
            continue;
        }
        for alternative in alternatives {
            if platform_name(&alternative.platform) == platform
                && !alternative.id.is_empty()
                && !ordered
                    .iter()
                    .any(|item: &Song| song_identity_key(item) == song_identity_key(alternative))
            {
                ordered.push(alternative.clone());
            }
        }
    }
    ordered
}

fn ordered_scripts(settings: &SourceSwitchSettings, scripts: &[ScriptSource]) -> Vec<ScriptSource> {
    let (configured_order, _) = settings.enabled_script_order();
    let mut ordered = Vec::new();
    for id in configured_order {
        if let Some(script) = scripts.iter().find(|item| item.id == id) {
            ordered.push(script.clone());
        }
    }
    for script in scripts {
        if !ordered
            .iter()
            .any(|item: &ScriptSource| item.id == script.id)
        {
            ordered.push(script.clone());
        }
    }
    ordered
}

fn push_unique_candidate(candidates: &mut Vec<SourceCandidate>, candidate: SourceCandidate) {
    if !candidates.iter().any(|item| item.key() == candidate.key()) {
        candidates.push(candidate);
    }
}

/// Return a queue with songs covered by the configured dislike rules removed.
pub fn filter_playback_queue(songs: &[Song], rules: &DislikeRuleSet) -> Vec<Song> {
    songs
        .iter()
        .filter(|song| !rules.excludes(song))
        .cloned()
        .collect()
}

/// Find the next allowed song using the existing queue mode semantics.
pub fn next_playable_song(
    songs: &[Song],
    current: Option<&Song>,
    mode: &PlayMode,
    rules: &DislikeRuleSet,
    shuffle_index: Option<usize>,
) -> Option<Song> {
    let allowed = filter_playback_queue(songs, rules);
    if allowed.is_empty() {
        return None;
    }

    let current_index = current.and_then(|song| {
        allowed
            .iter()
            .position(|candidate| song_identity_key(candidate) == song_identity_key(song))
    });
    match mode {
        PlayMode::Single => current_index
            .and_then(|index| allowed.get(index).cloned())
            .or_else(|| allowed.first().cloned()),
        PlayMode::Shuffle => shuffle_index
            .and_then(|index| allowed.get(index).cloned())
            .or_else(|| allowed.first().cloned()),
        PlayMode::Sequence | PlayMode::Loop => {
            let index = current_index.map_or(0, |index| (index + 1) % allowed.len());
            allowed.get(index).cloned()
        }
    }
}

/// Find a next song while excluding songs already attempted in this failure
/// recovery round. This prevents a sequence queue from wrapping forever.
pub fn next_unattempted_song(
    songs: &[Song],
    current: Option<&Song>,
    mode: &PlayMode,
    rules: &DislikeRuleSet,
    attempted_keys: &BTreeSet<String>,
    shuffle_index: Option<usize>,
) -> Option<Song> {
    let allowed = filter_playback_queue(songs, rules);
    if allowed.is_empty() {
        return None;
    }
    if matches!(mode, PlayMode::Shuffle) {
        return shuffle_index
            .and_then(|index| allowed.get(index))
            .filter(|song| !attempted_keys.contains(&song_identity_key(song)))
            .cloned()
            .or_else(|| {
                allowed
                    .iter()
                    .find(|song| !attempted_keys.contains(&song_identity_key(song)))
                    .cloned()
            });
    }

    let start = current
        .and_then(|song| {
            allowed
                .iter()
                .position(|candidate| song_identity_key(candidate) == song_identity_key(song))
        })
        .unwrap_or(allowed.len().saturating_sub(1));
    (1..=allowed.len())
        .filter_map(|offset| allowed.get((start + offset) % allowed.len()))
        .find(|song| !attempted_keys.contains(&song_identity_key(song)))
        .cloned()
}

/// Stable identity for queue and cache operations. Local songs use their path
/// when one is present; online songs use platform and id.
pub fn song_identity_key(song: &Song) -> String {
    if matches!(song.platform, SongPlatform::Local)
        && let Some(path) = song.local_path.as_deref().filter(|path| !path.is_empty())
    {
        return format!("local:{path}");
    }
    format!("{}:{}", platform_name(&song.platform), song.id)
}

/// Stable key for a user rejection. Persist this key with the origin song if
/// the host wants rejections to survive a new request.
pub fn source_rejection_key(origin: &Song, candidate: &SourceCandidate) -> String {
    format_rejection_key(&song_identity_key(origin), candidate)
}

fn format_rejection_key(origin_key: &str, candidate: &SourceCandidate) -> String {
    format!(
        "{origin_key}->{candidate_key}",
        candidate_key = candidate.key()
    )
}

/// Sticky source registry supplied by the persistence/source layer.
pub trait StickySourceRegistry {
    fn get(&mut self, origin_key: &str) -> Option<SourceCandidate>;
    fn set(&mut self, origin_key: &str, candidate: SourceCandidate);
    fn clear(&mut self, origin_key: &str);
    fn document(&self) -> Option<serde_json::Value> {
        None
    }
}

/// Sticky cross-platform fallbacks using the legacy `toggle-source` document
/// shape. The native/web storage owner loads and writes this typed snapshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersistentStickySourceRegistry {
    entries: Vec<(String, SourceCandidate)>,
}

impl PersistentStickySourceRegistry {
    pub const DOCUMENT_NAME: &'static str = "toggle-source";
    const MAX_ENTRIES: usize = 400;

    pub fn from_document(value: Option<&serde_json::Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        if value.get("version").and_then(serde_json::Value::as_u64) != Some(1) {
            return Self::default();
        }
        let Some(entries) = value.get("entries").and_then(serde_json::Value::as_array) else {
            return Self::default();
        };

        let entries = entries
            .iter()
            .filter_map(|entry| {
                let pair = entry.as_array()?;
                let origin_key = pair.first()?.as_str()?;
                let mut song: Song = serde_json::from_value(pair.get(1)?.clone()).ok()?;
                song.url = None;
                let candidate = SourceCandidate::FindMusic { song };
                (song_identity_key(candidate.song()) != origin_key)
                    .then(|| (origin_key.to_owned(), candidate))
            })
            .collect::<Vec<_>>();
        Self::from_entries(entries)
    }

    pub fn to_document(&self) -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "entries": self.entries.iter().map(|(origin_key, candidate)| {
                serde_json::json!([origin_key, candidate.song()])
            }).collect::<Vec<_>>(),
        })
    }

    fn from_entries(mut entries: Vec<(String, SourceCandidate)>) -> Self {
        if entries.len() > Self::MAX_ENTRIES {
            entries.drain(..entries.len() - Self::MAX_ENTRIES);
        }
        Self { entries }
    }
}

impl StickySourceRegistry for PersistentStickySourceRegistry {
    fn get(&mut self, origin_key: &str) -> Option<SourceCandidate> {
        self.entries
            .iter()
            .find(|(key, _)| key == origin_key)
            .map(|(_, candidate)| candidate.clone())
    }

    fn set(&mut self, origin_key: &str, candidate: SourceCandidate) {
        if song_identity_key(candidate.song()) == origin_key {
            self.clear(origin_key);
            return;
        }
        let mut song = candidate.song().clone();
        song.url = None;
        let candidate = SourceCandidate::FindMusic { song };
        if let Some((_, stored)) = self.entries.iter_mut().find(|(key, _)| key == origin_key) {
            *stored = candidate;
            return;
        }
        self.entries.push((origin_key.to_owned(), candidate));
        if self.entries.len() > Self::MAX_ENTRIES {
            self.entries.remove(0);
        }
    }

    fn clear(&mut self, origin_key: &str) {
        self.entries.retain(|(key, _)| key != origin_key);
    }

    fn document(&self) -> Option<serde_json::Value> {
        Some(PersistentStickySourceRegistry::to_document(self))
    }
}

#[derive(Clone, Debug, Default)]
pub struct MemoryStickySourceRegistry {
    entries: BTreeMap<String, SourceCandidate>,
}

impl StickySourceRegistry for MemoryStickySourceRegistry {
    fn get(&mut self, origin_key: &str) -> Option<SourceCandidate> {
        self.entries.get(origin_key).cloned()
    }

    fn set(&mut self, origin_key: &str, candidate: SourceCandidate) {
        self.entries.insert(origin_key.to_owned(), candidate);
    }

    fn clear(&mut self, origin_key: &str) {
        self.entries.remove(origin_key);
    }
}

/// URL cache identity is deliberately separate from the audio-byte cache key.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PlaybackUrlCacheKey {
    pub song_key: String,
    pub quality: String,
}

impl PlaybackUrlCacheKey {
    pub fn new(song: &Song, quality: &AudioQuality) -> Self {
        Self {
            song_key: song_identity_key(song),
            quality: quality_name(quality).to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CachedPlaybackUrl {
    pub url: String,
    pub actual_quality: AudioQuality,
    pub candidate: SourceCandidate,
}

/// Hook consumed by the #73 URL-cache implementation. A cache error is
/// returned to the caller rather than being treated as a cache miss silently.
pub trait PlaybackUrlCache {
    fn get(&mut self, key: &PlaybackUrlCacheKey) -> Result<Option<CachedPlaybackUrl>, String>;
    fn set(&mut self, key: PlaybackUrlCacheKey, value: CachedPlaybackUrl) -> Result<(), String>;
    fn remove(&mut self, key: &PlaybackUrlCacheKey) -> Result<bool, String>;
}

#[derive(Clone, Debug, Default)]
pub struct MemoryPlaybackUrlCache {
    entries: BTreeMap<PlaybackUrlCacheKey, CachedPlaybackUrl>,
}

impl PlaybackUrlCache for MemoryPlaybackUrlCache {
    fn get(&mut self, key: &PlaybackUrlCacheKey) -> Result<Option<CachedPlaybackUrl>, String> {
        Ok(self.entries.get(key).cloned())
    }

    fn set(&mut self, key: PlaybackUrlCacheKey, value: CachedPlaybackUrl) -> Result<(), String> {
        self.entries.insert(key, value);
        Ok(())
    }

    fn remove(&mut self, key: &PlaybackUrlCacheKey) -> Result<bool, String> {
        Ok(self.entries.remove(key).is_some())
    }
}

/// #15 implements this contract; runtime only forwards lifecycle/configuration
/// events and never implements an effect itself.
pub trait PlaybackEffectAttachment {
    fn attach(
        &mut self,
        request_id: u64,
        source: &str,
        effects: &crate::model::player::AudioEffectsState,
    ) -> Result<(), String>;
    fn update(
        &mut self,
        request_id: u64,
        effects: &crate::model::player::AudioEffectsState,
    ) -> Result<(), String>;
    fn detach(&mut self, request_id: u64);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlaybackRuntimeConfig {
    pub load_timeout_ms: u64,
    pub max_retries: u8,
}

impl Default for PlaybackRuntimeConfig {
    fn default() -> Self {
        Self {
            load_timeout_ms: 25_000,
            max_retries: 2,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PlaybackPhase {
    Idle,
    Resolving,
    Loading,
    Playing,
    Paused,
    Recovering,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackRequest {
    pub id: u64,
    pub origin_song: Song,
    pub requested_quality: AudioQuality,
    pub start_time: f64,
    pub started_at_ms: u64,
    pub deadline_ms: u64,
    pub candidate: Option<SourceCandidate>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecoveryAction {
    IgnoreStale,
    Retry { retry_count: u8 },
    AdvanceQueue,
}

pub struct PlaybackRuntime {
    pub state: PlaybackRuntimeState,
    config: PlaybackRuntimeConfig,
    url_cache: Option<Box<dyn PlaybackUrlCache>>,
    sticky_registry: Box<dyn StickySourceRegistry>,
    remember_toggle_choices: bool,
    effect_attachment: Option<Box<dyn PlaybackEffectAttachment>>,
}

#[derive(Clone, Debug)]
pub struct PlaybackRuntimeState {
    pub phase: PlaybackPhase,
    pub request_id: u64,
    pub active_request: Option<PlaybackRequest>,
    pub engine: PlaybackEngineState,
    pub retry_count: u8,
    pub attempted_song_keys: BTreeSet<String>,
    pub failed_candidate_keys: BTreeSet<String>,
    pub rejected_candidate_keys: BTreeSet<String>,
    pub last_error: Option<String>,
}

impl Default for PlaybackRuntimeState {
    fn default() -> Self {
        Self {
            phase: PlaybackPhase::Idle,
            request_id: 0,
            active_request: None,
            engine: PlaybackEngineState::default(),
            retry_count: 0,
            attempted_song_keys: BTreeSet::new(),
            failed_candidate_keys: BTreeSet::new(),
            rejected_candidate_keys: BTreeSet::new(),
            last_error: None,
        }
    }
}

impl PlaybackRuntime {
    pub fn new(config: PlaybackRuntimeConfig) -> Self {
        Self {
            state: PlaybackRuntimeState::default(),
            config,
            url_cache: None,
            sticky_registry: Box::<MemoryStickySourceRegistry>::default(),
            remember_toggle_choices: true,
            effect_attachment: None,
        }
    }

    pub fn with_url_cache(mut self, cache: impl PlaybackUrlCache + 'static) -> Self {
        self.url_cache = Some(Box::new(cache));
        self
    }

    pub fn with_sticky_registry(mut self, registry: impl StickySourceRegistry + 'static) -> Self {
        self.sticky_registry = Box::new(registry);
        self
    }

    pub fn with_persistent_sticky_sources(mut self, document: Option<&serde_json::Value>) -> Self {
        self.sticky_registry = Box::new(PersistentStickySourceRegistry::from_document(document));
        self
    }

    pub fn attach_effect_controller(
        &mut self,
        attachment: impl PlaybackEffectAttachment + 'static,
    ) {
        self.effect_attachment = Some(Box::new(attachment));
    }

    pub fn begin_request(
        &mut self,
        song: Song,
        quality: AudioQuality,
        start_time: f64,
        now_ms: u64,
    ) -> u64 {
        self.state.request_id = self.state.request_id.saturating_add(1);
        let id = self.state.request_id;
        let request = PlaybackRequest {
            id,
            origin_song: song.clone(),
            requested_quality: quality,
            start_time: start_time.max(0.0),
            started_at_ms: now_ms,
            deadline_ms: now_ms.saturating_add(self.config.load_timeout_ms),
            candidate: None,
        };
        self.state.active_request = Some(request);
        self.state.phase = PlaybackPhase::Resolving;
        self.state.retry_count = 0;
        self.state.attempted_song_keys.clear();
        self.state
            .attempted_song_keys
            .insert(song_identity_key(&song));
        self.state.failed_candidate_keys.clear();
        self.state.rejected_candidate_keys.clear();
        self.state.last_error = None;
        self.state.engine.begin_request(id, start_time);
        id
    }

    /// Begin a fresh attempt for the same song after a candidate or URL failed.
    /// Request IDs still advance so late events from the previous source are stale,
    /// while failed/rejected candidate sets and retry count remain intact.
    pub fn retry_request(&mut self, now_ms: u64, start_time: f64) -> Option<u64> {
        let previous = self.state.active_request.clone()?;
        self.state.request_id = self.state.request_id.saturating_add(1);
        let id = self.state.request_id;
        self.state.active_request = Some(PlaybackRequest {
            id,
            origin_song: previous.origin_song,
            requested_quality: previous.requested_quality,
            start_time: start_time.max(0.0),
            started_at_ms: now_ms,
            deadline_ms: now_ms.saturating_add(self.config.load_timeout_ms),
            candidate: None,
        });
        self.state.phase = PlaybackPhase::Resolving;
        self.state.last_error = None;
        self.state.engine.begin_request(id, start_time);
        Some(id)
    }

    pub fn is_current_request(&self, request_id: u64) -> bool {
        self.state.request_id == request_id && self.state.active_request.is_some()
    }

    /// Produce the current ordered source plan, including the remembered source
    /// and this request's rejected candidates.
    pub fn order_candidates(
        &mut self,
        origin: &Song,
        settings: &SourceSwitchSettings,
        find_music: &[Song],
        scripts: &[ScriptSource],
    ) -> Vec<SourceCandidate> {
        self.remember_toggle_choices = settings.remember_toggle_choices;
        let sticky = settings
            .remember_toggle_choices
            .then(|| self.sticky_source(origin))
            .flatten();
        order_source_candidates(
            origin,
            settings,
            find_music,
            scripts,
            sticky.as_ref(),
            &self.state.rejected_candidate_keys,
        )
        .into_iter()
        .filter(|candidate| !self.state.failed_candidate_keys.contains(&candidate.key()))
        .collect()
    }

    pub fn start_candidate(&mut self, request_id: u64, candidate: SourceCandidate) -> bool {
        if !self.is_current_request(request_id)
            || self.state.failed_candidate_keys.contains(&candidate.key())
        {
            return false;
        }
        let Some(request) = self.state.active_request.as_mut() else {
            return false;
        };
        request.candidate = Some(candidate);
        self.state.phase = PlaybackPhase::Loading;
        true
    }

    pub fn mark_playing(&mut self, request_id: u64, source: impl Into<String>) -> bool {
        if !self.is_current_request(request_id) {
            return false;
        }
        if !self.state.engine.set_session_source(request_id, source) {
            return false;
        }
        if self.remember_toggle_choices
            && let Some(SourceCandidate::FindMusic { .. }) = self
                .state
                .active_request
                .as_ref()
                .and_then(|request| request.candidate.as_ref())
            && let Some(request) = self.state.active_request.as_ref()
            && let Some(candidate) = request.candidate.clone()
        {
            self.sticky_registry
                .set(&song_identity_key(&request.origin_song), candidate);
        }
        self.state.phase = PlaybackPhase::Playing;
        true
    }

    pub fn apply_engine_event(&mut self, request_id: u64, event: PlaybackEngineEvent) -> bool {
        if !self.is_current_request(request_id) || !self.state.engine.apply_event(event.clone()) {
            return false;
        }
        match event {
            PlaybackEngineEvent::Playing { .. } => self.state.phase = PlaybackPhase::Playing,
            PlaybackEngineEvent::Pause { .. } => self.state.phase = PlaybackPhase::Paused,
            PlaybackEngineEvent::Waiting { .. } | PlaybackEngineEvent::LoadStart { .. } => {
                self.state.phase = PlaybackPhase::Loading
            }
            PlaybackEngineEvent::Ended { .. } => self.state.phase = PlaybackPhase::Idle,
            PlaybackEngineEvent::Error { message, .. } => {
                self.state.phase = PlaybackPhase::Recovering;
                self.state.last_error = Some(message);
            }
            _ => {}
        }
        true
    }

    pub fn timed_out(&mut self, now_ms: u64) -> bool {
        let timed_out = self.state.active_request.as_ref().is_some_and(|request| {
            now_ms >= request.deadline_ms
                && matches!(
                    self.state.phase,
                    PlaybackPhase::Resolving | PlaybackPhase::Loading
                )
        });
        if timed_out {
            self.state.phase = PlaybackPhase::Recovering;
            self.state.last_error = Some("Playback loading timeout".to_owned());
        }
        timed_out
    }

    pub fn fail_candidate(
        &mut self,
        request_id: u64,
        candidate: &SourceCandidate,
        error: impl Into<String>,
    ) -> Result<RecoveryAction, String> {
        if !self.is_current_request(request_id) {
            return Ok(RecoveryAction::IgnoreStale);
        }
        self.state.failed_candidate_keys.insert(candidate.key());
        self.state.last_error = Some(error.into());
        self.state.phase = PlaybackPhase::Recovering;
        if let Some(request) = self.state.active_request.as_ref()
            && self
                .sticky_registry
                .get(&song_identity_key(&request.origin_song))
                .is_some_and(|sticky| sticky.key() == candidate.key())
        {
            self.sticky_registry
                .clear(&song_identity_key(&request.origin_song));
        }
        self.invalidate_candidate_url(candidate)?;
        if self.state.retry_count < self.config.max_retries {
            self.state.retry_count += 1;
            return Ok(RecoveryAction::Retry {
                retry_count: self.state.retry_count,
            });
        }
        self.state.phase = PlaybackPhase::Failed;
        Ok(RecoveryAction::AdvanceQueue)
    }

    pub fn reject_candidate(&mut self, candidate: &SourceCandidate) -> Result<bool, String> {
        let Some(request) = self.state.active_request.as_ref() else {
            return Ok(false);
        };
        let origin_key = song_identity_key(&request.origin_song);
        self.state
            .rejected_candidate_keys
            .insert(format_rejection_key(&origin_key, candidate));
        self.sticky_registry.clear(&origin_key);
        self.invalidate_candidate_url(candidate)?;
        Ok(true)
    }

    pub fn remember_sticky_source(&mut self, origin: &Song, candidate: SourceCandidate) {
        self.sticky_registry
            .set(&song_identity_key(origin), candidate);
    }

    pub fn sticky_source(&mut self, origin: &Song) -> Option<SourceCandidate> {
        self.sticky_registry.get(&song_identity_key(origin))
    }

    pub fn clear_sticky_source(&mut self, origin: &Song) {
        self.sticky_registry.clear(&song_identity_key(origin));
    }

    /// Snapshot the sticky registry using the legacy `toggle-source` document
    /// contract so the storage owner can persist successful changes.
    pub fn sticky_source_document(&self) -> Option<serde_json::Value> {
        self.sticky_registry.document()
    }

    pub fn read_cached_url(
        &mut self,
        origin: &Song,
        quality: &AudioQuality,
    ) -> Result<Option<CachedPlaybackUrl>, String> {
        let Some(cache) = self.url_cache.as_mut() else {
            return Ok(None);
        };
        cache.get(&PlaybackUrlCacheKey::new(origin, quality))
    }

    pub fn write_cached_url(
        &mut self,
        origin: &Song,
        quality: &AudioQuality,
        value: CachedPlaybackUrl,
    ) -> Result<(), String> {
        let Some(cache) = self.url_cache.as_mut() else {
            return Ok(());
        };
        cache.set(PlaybackUrlCacheKey::new(origin, quality), value.clone())?;
        if &value.actual_quality != quality {
            cache.set(
                PlaybackUrlCacheKey::new(origin, &value.actual_quality),
                value,
            )?;
        }
        Ok(())
    }

    pub fn invalidate_url(&mut self, song: &Song, quality: &AudioQuality) -> Result<bool, String> {
        let Some(cache) = self.url_cache.as_mut() else {
            return Ok(false);
        };
        cache.remove(&PlaybackUrlCacheKey::new(song, quality))
    }

    fn invalidate_candidate_url(&mut self, candidate: &SourceCandidate) -> Result<(), String> {
        let Some(request) = self.state.active_request.as_ref() else {
            return Ok(());
        };
        let origin = request.origin_song.clone();
        let candidate_song = candidate.song().clone();
        let qualities = [
            AudioQuality::K128,
            AudioQuality::K320,
            AudioQuality::Flac,
            AudioQuality::Flac24Bit,
            AudioQuality::Hires,
            AudioQuality::Atmos,
            AudioQuality::Master,
        ];
        for quality in &qualities {
            self.invalidate_url(&origin, quality)?;
            if song_identity_key(&candidate_song) != song_identity_key(&origin) {
                self.invalidate_url(&candidate_song, quality)?;
            }
        }
        Ok(())
    }

    /// Forward an effects update to #15 while retaining request freshness.
    pub fn update_effects(
        &mut self,
        request_id: u64,
        effects: &crate::model::player::AudioEffectsState,
    ) -> Result<bool, String> {
        if !self.is_current_request(request_id) {
            return Ok(false);
        }
        let Some(attachment) = self.effect_attachment.as_mut() else {
            return Ok(false);
        };
        attachment.update(request_id, effects)?;
        Ok(true)
    }

    pub fn attach_effects(
        &mut self,
        request_id: u64,
        source: &str,
        effects: &crate::model::player::AudioEffectsState,
    ) -> Result<bool, String> {
        if !self.is_current_request(request_id) {
            return Ok(false);
        }
        let Some(attachment) = self.effect_attachment.as_mut() else {
            return Ok(false);
        };
        attachment.attach(request_id, source, effects)?;
        Ok(true)
    }

    pub fn detach_effects(&mut self, request_id: u64) -> bool {
        if !self.is_current_request(request_id) {
            return false;
        }
        if let Some(attachment) = self.effect_attachment.as_mut() {
            attachment.detach(request_id);
            return true;
        }
        false
    }
}

fn quality_name(quality: &AudioQuality) -> &'static str {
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

fn platform_name(platform: &SongPlatform) -> &'static str {
    match platform {
        SongPlatform::Netease => "netease",
        SongPlatform::Kuwo => "kuwo",
        SongPlatform::Qq => "qq",
        SongPlatform::Kugou => "kugou",
        SongPlatform::Migu => "migu",
        SongPlatform::Local => "local",
    }
}

fn platform_name_from_official(platform: &Platform) -> &'static str {
    match platform {
        Platform::Netease => "netease",
        Platform::Kuwo => "kuwo",
        Platform::Qq => "qq",
        Platform::Kugou => "kugou",
        Platform::Migu => "migu",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, platform: SongPlatform, name: &str, artist: &str) -> Song {
        Song {
            id: id.to_owned(),
            name: name.to_owned(),
            artist: artist.to_owned(),
            artists: None,
            album: String::new(),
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

    #[test]
    fn queue_filters_disliked_and_handles_empty_and_contiguous_blocked_songs() {
        let songs = vec![
            song("1", SongPlatform::Netease, "skip", "singer"),
            song("2", SongPlatform::Netease, "skip", "singer"),
            song("3", SongPlatform::Kuwo, "keep", "singer"),
        ];
        let rules = crate::domain::dislike_rules::parse_dislike_rules("skip");
        let filtered = filter_playback_queue(&songs, &rules);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "3");
        assert_eq!(
            next_playable_song(&songs, None, &PlayMode::Sequence, &rules, None)
                .unwrap()
                .id,
            "3"
        );
        assert!(filter_playback_queue(&songs[..2], &rules).is_empty());
        assert!(next_playable_song(&songs[..2], None, &PlayMode::Sequence, &rules, None).is_none());
    }

    #[test]
    fn unattempted_sequence_does_not_wrap_after_every_song_failed() {
        let songs = vec![
            song("1", SongPlatform::Netease, "one", "artist"),
            song("2", SongPlatform::Kuwo, "two", "artist"),
        ];
        let mut attempted = BTreeSet::new();
        attempted.insert(song_identity_key(&songs[0]));
        assert_eq!(
            next_unattempted_song(
                &songs,
                Some(&songs[0]),
                &PlayMode::Sequence,
                &DislikeRuleSet::default(),
                &attempted,
                None
            )
            .unwrap()
            .id,
            "2"
        );
        attempted.insert(song_identity_key(&songs[1]));
        assert!(
            next_unattempted_song(
                &songs,
                Some(&songs[1]),
                &PlayMode::Sequence,
                &DislikeRuleSet::default(),
                &attempted,
                None
            )
            .is_none()
        );
    }

    #[test]
    fn recovery_skips_adjacent_disliked_songs_and_stops_when_nothing_remains() {
        let songs = vec![
            song("1", SongPlatform::Netease, "keep", "artist"),
            song("2", SongPlatform::Netease, "blocked", "artist"),
            song("3", SongPlatform::Kuwo, "blocked", "artist"),
            song("4", SongPlatform::Qq, "keep", "artist"),
        ];
        let rules = crate::domain::dislike_rules::parse_dislike_rules("blocked");
        let mut attempted = BTreeSet::new();
        attempted.insert(song_identity_key(&songs[0]));

        assert_eq!(
            next_unattempted_song(
                &songs,
                Some(&songs[0]),
                &PlayMode::Sequence,
                &rules,
                &attempted,
                None,
            )
            .unwrap()
            .id,
            "4"
        );
        assert!(
            next_unattempted_song(
                &songs[1..3],
                Some(&songs[1]),
                &PlayMode::Sequence,
                &rules,
                &BTreeSet::new(),
                None,
            )
            .is_none()
        );
    }

    #[test]
    fn single_mode_failure_advances_to_next_unattempted_song() {
        let songs = vec![
            song("1", SongPlatform::Netease, "one", "artist"),
            song("2", SongPlatform::Netease, "two", "artist"),
            song("3", SongPlatform::Netease, "three", "artist"),
        ];
        let attempted = BTreeSet::from([song_identity_key(&songs[1])]);

        assert_eq!(
            next_unattempted_song(
                &songs,
                Some(&songs[1]),
                &PlayMode::Single,
                &DislikeRuleSet::default(),
                &attempted,
                None,
            )
            .unwrap()
            .id,
            "3"
        );
    }

    #[test]
    fn source_order_honors_sticky_platform_and_script_order_and_rejections() {
        let origin = song("o", SongPlatform::Netease, "origin", "artist");
        let alternatives = vec![
            song("qq", SongPlatform::Qq, "qq", "artist"),
            song("kw", SongPlatform::Kuwo, "kw", "artist"),
        ];
        let scripts = vec![
            ScriptSource::new("second", false),
            ScriptSource::new("first", false),
        ];
        let settings = SourceSwitchSettings {
            script_order: vec!["first".to_owned(), "second".to_owned()],
            ..SourceSwitchSettings::default()
        };
        let sticky = SourceCandidate::FindMusic {
            song: alternatives[0].clone(),
        };
        let mut rejected = BTreeSet::new();
        rejected.insert(source_rejection_key(&origin, &sticky));
        let candidates = order_source_candidates(
            &origin,
            &settings,
            &alternatives,
            &scripts,
            Some(&sticky),
            &rejected,
        );
        assert_eq!(candidates[0].stage(), SourceStage::Origin);
        assert_eq!(candidates[1].song().id, "kw");
        assert!(
            !candidates
                .iter()
                .any(|candidate| candidate.song().id == "qq")
        );
        assert_eq!(candidates[2].key(), "script:first:netease:o");
        assert_eq!(candidates[3].key(), "script:second:netease:o");
    }

    #[test]
    fn runtime_rejects_stale_events_invalidates_url_and_times_out() {
        let origin = song("o", SongPlatform::Netease, "origin", "artist");
        let candidate = SourceCandidate::Origin {
            song: origin.clone(),
        };
        let quality = AudioQuality::K320;
        let mut runtime = PlaybackRuntime::new(PlaybackRuntimeConfig {
            load_timeout_ms: 10,
            max_retries: 1,
        })
        .with_url_cache(MemoryPlaybackUrlCache::default());
        let request_id = runtime.begin_request(origin.clone(), quality.clone(), 0.0, 100);
        runtime.start_candidate(request_id, candidate.clone());
        runtime
            .write_cached_url(
                &origin,
                &quality,
                CachedPlaybackUrl {
                    url: "https://example.test/track".to_owned(),
                    actual_quality: quality.clone(),
                    candidate: candidate.clone(),
                },
            )
            .unwrap();
        assert!(!runtime.apply_engine_event(
            request_id + 1,
            PlaybackEngineEvent::LoadStart {
                current_src: String::new()
            }
        ));
        assert!(runtime.timed_out(110));
        assert_eq!(
            runtime
                .fail_candidate(request_id, &candidate, "timeout")
                .unwrap(),
            RecoveryAction::Retry { retry_count: 1 }
        );
        assert!(
            runtime
                .read_cached_url(&origin, &quality)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn failed_candidate_is_not_retried_and_retry_uses_a_fresh_request_id() {
        let origin = song("o", SongPlatform::Netease, "origin", "artist");
        let alternative = song("a", SongPlatform::Kuwo, "alternative", "artist");
        let candidate = SourceCandidate::FindMusic {
            song: alternative.clone(),
        };
        let mut runtime = PlaybackRuntime::new(PlaybackRuntimeConfig::default());
        let request_id = runtime.begin_request(origin.clone(), AudioQuality::K320, 12.0, 50);
        runtime.start_candidate(request_id, candidate.clone());
        assert_eq!(
            runtime
                .fail_candidate(request_id, &candidate, "unplayable")
                .unwrap(),
            RecoveryAction::Retry { retry_count: 1 }
        );
        let retry_id = runtime.retry_request(60, 12.0).unwrap();
        assert_ne!(request_id, retry_id);
        assert!(!runtime.start_candidate(retry_id, candidate.clone()));
        let candidates = runtime.order_candidates(
            &origin,
            &SourceSwitchSettings::default(),
            &[alternative],
            &[],
        );
        assert!(!candidates.iter().any(|item| item.key() == candidate.key()));
        assert!(!runtime.apply_engine_event(
            request_id,
            PlaybackEngineEvent::LoadStart {
                current_src: String::new()
            }
        ));
    }

    #[test]
    fn persisted_sticky_sources_round_trip_in_legacy_entry_order() {
        let fixture = serde_json::json!({
            "version": 1,
            "entries": [
                ["netease:o", song("first", SongPlatform::Kuwo, "First", "artist")],
                ["qq:q", song("second", SongPlatform::Migu, "Second", "artist")]
            ]
        });
        let mut registry = PersistentStickySourceRegistry::from_document(Some(&fixture));
        let first = registry.get("netease:o").unwrap();
        assert_eq!(first.key(), "findMusic:kuwo:first");

        registry.set(
            "netease:o",
            SourceCandidate::FindMusic {
                song: song("updated", SongPlatform::Qq, "Updated", "artist"),
            },
        );
        let document = registry.to_document();
        assert_eq!(document["version"], 1);
        assert_eq!(document["entries"][0][0], "netease:o");
        assert_eq!(document["entries"][0][1]["id"], "updated");
        assert_eq!(document["entries"][1][0], "qq:q");

        let restored = PersistentStickySourceRegistry::from_document(Some(&document));
        assert_eq!(restored.entries.len(), 2);
        assert_eq!(
            restored.entries[1].0, "qq:q",
            "restarting must preserve persisted insertion order"
        );
    }

    #[test]
    fn sticky_source_document_restores_preferred_candidate_after_runtime_restart() {
        let origin = song("o", SongPlatform::Netease, "origin", "artist");
        let sticky_song = song("sticky", SongPlatform::Kuwo, "sticky", "artist");
        let fresh_song = song("fresh", SongPlatform::Qq, "fresh", "artist");
        let candidate = SourceCandidate::FindMusic {
            song: sticky_song.clone(),
        };
        let mut before_restart = PlaybackRuntime::new(PlaybackRuntimeConfig::default())
            .with_persistent_sticky_sources(None);
        before_restart.remember_sticky_source(&origin, candidate.clone());
        let persisted = before_restart.sticky_source_document().unwrap();

        let mut after_restart = PlaybackRuntime::new(PlaybackRuntimeConfig::default())
            .with_persistent_sticky_sources(Some(&persisted));
        let candidates = after_restart.order_candidates(
            &origin,
            &SourceSwitchSettings::default(),
            &[fresh_song],
            &[],
        );

        assert_eq!(candidates[0].stage(), SourceStage::Origin);
        assert_eq!(candidates[1].key(), candidate.key());
        assert_eq!(candidates[2].song().id, "fresh");
    }

    #[test]
    fn persisted_sticky_sources_keep_only_the_latest_400_entries() {
        let mut registry = PersistentStickySourceRegistry::default();
        for index in 0..401 {
            registry.set(
                &format!("netease:{index}"),
                SourceCandidate::FindMusic {
                    song: song(&format!("alt-{index}"), SongPlatform::Kuwo, "Alt", "artist"),
                },
            );
        }

        assert_eq!(registry.entries.len(), 400);
        assert!(registry.get("netease:0").is_none());
        assert_eq!(registry.get("netease:400").unwrap().song().id, "alt-400");
    }

    #[test]
    fn disabling_remembered_choices_ignores_persisted_sticky_candidate() {
        let origin = song("o", SongPlatform::Netease, "origin", "artist");
        let sticky_song = song("old", SongPlatform::Kuwo, "old", "artist");
        let fresh_song = song("fresh", SongPlatform::Qq, "fresh", "artist");
        let mut runtime = PlaybackRuntime::new(PlaybackRuntimeConfig::default())
            .with_sticky_registry(PersistentStickySourceRegistry::default());
        runtime.remember_sticky_source(
            &origin,
            SourceCandidate::FindMusic {
                song: sticky_song.clone(),
            },
        );
        let settings = SourceSwitchSettings {
            remember_toggle_choices: false,
            ..SourceSwitchSettings::default()
        };

        let candidates = runtime.order_candidates(&origin, &settings, &[fresh_song], &[]);
        assert!(
            candidates
                .iter()
                .any(|candidate| candidate.song().id == "fresh")
        );
        assert!(
            !candidates
                .iter()
                .any(|candidate| candidate.song().id == "old")
        );
    }

    #[test]
    fn failed_sticky_candidate_clears_its_url_and_origin_url_cache_entries() {
        let origin = song("o", SongPlatform::Netease, "origin", "artist");
        let alternative = song("alt", SongPlatform::Kuwo, "alternative", "artist");
        let candidate = SourceCandidate::FindMusic {
            song: alternative.clone(),
        };
        let quality = AudioQuality::K320;
        let downgraded_quality = AudioQuality::K128;
        let mut runtime = PlaybackRuntime::new(PlaybackRuntimeConfig {
            max_retries: 0,
            ..PlaybackRuntimeConfig::default()
        })
        .with_url_cache(MemoryPlaybackUrlCache::default());
        runtime.remember_sticky_source(&origin, candidate.clone());
        runtime.begin_request(origin.clone(), quality.clone(), 0.0, 1);
        for song in [&origin, &alternative] {
            runtime
                .write_cached_url(
                    song,
                    &quality,
                    CachedPlaybackUrl {
                        url: format!("https://example.test/{}.mp3", song.id),
                        actual_quality: quality.clone(),
                        candidate: candidate.clone(),
                    },
                )
                .unwrap();
            runtime
                .write_cached_url(
                    song,
                    &downgraded_quality,
                    CachedPlaybackUrl {
                        url: format!("https://example.test/{}-128.mp3", song.id),
                        actual_quality: downgraded_quality.clone(),
                        candidate: candidate.clone(),
                    },
                )
                .unwrap();
        }
        let request_id = runtime.state.request_id;
        assert!(runtime.start_candidate(request_id, candidate.clone()));

        assert_eq!(
            runtime
                .fail_candidate(request_id, &candidate, "unplayable")
                .unwrap(),
            RecoveryAction::AdvanceQueue
        );
        assert!(runtime.sticky_source(&origin).is_none());
        for quality in [&quality, &downgraded_quality] {
            assert!(runtime.read_cached_url(&origin, quality).unwrap().is_none());
            assert!(
                runtime
                    .read_cached_url(&alternative, quality)
                    .unwrap()
                    .is_none()
            );
        }
    }
}
