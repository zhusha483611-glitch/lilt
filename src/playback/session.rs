//! Stateful playback session controller.
//!
//! Wraps the pure [`PlaybackRuntime`] / [`PlaybackOrchestrator`] with the
//! player-level state the shell and media controls need: queue mutations,
//! play-mode cycling, shuffle order and history, volume/mute, quality,
//! sleep timer expiry and "song ended" transitions.  The audio element /
//! WebView host feeds [`PlaybackEngineEvent`]s in and receives
//! [`SessionEffect`]s telling it what to apply to the audio graph.

use crate::domain::dislike_rules::DislikeRuleSet;
use crate::model::player::{AudioEffectsState, MAX_PRELOAD_SONG_COUNT, PlayMode, PlayerState};
use crate::model::song::{AudioQuality, Song, SongPlatform};
use crate::playback::engine::PlaybackEngineEvent;
use crate::playback::orchestrator::{PlaybackOptions, PlaybackOrchestrator, PlaybackOutcome};
use crate::playback::progress::PlaybackProgress;
use crate::playback::queue::{NextSelection, next_song, previous_song, song_ended};
use crate::playback::runtime::song_identity_key;
use crate::playback::sleep_timer::{SleepTimerMode, SleepTimerState};
use crate::playback::source_switch::{SourceSwitchAlternative, SourceSwitchInfo};
use crate::settings::source_switch::SourceSwitchSettings;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

/// Effect requested from the host after a session transition.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEffect {
    /// Load and play a URL (or pause if none).
    SetResource { url: String, autoplay: bool },
    /// Pause the audio element.
    Pause,
    /// Stop playback and release the current resource.
    Stop,
    /// Seek the audio element to an absolute time in seconds.
    Seek(f64),
    /// Apply volume/mute to the audio element.
    SetVolume { volume: f64, muted: bool },
    /// Update the Web Audio effects chain.
    ApplyEffects(Box<AudioEffectsState>),
    /// Set the playback rate.
    SetPlaybackRate(f64),
    /// Show a toast/notice to the user.
    Notice(String),
}

/// Idle/playing lifecycle independent of the low-level runtime phase.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SessionStatus {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackSession {
    pub current_song: Option<Song>,
    pub playlist: Vec<Song>,
    pub playlist_id: Option<String>,
    pub playlist_name: Option<String>,
    pub status: SessionStatus,
    pub volume: f64,
    pub is_muted: bool,
    pub quality: AudioQuality,
    pub quality_label: String,
    /// Quality actually served for the current song (may be lower than the
    /// persisted quality preference).
    pub current_quality: Option<AudioQuality>,
    pub play_mode: PlayMode,
    pub sleep_timer: SleepTimerState,
    pub effects: AudioEffectsState,
    pub source_switch: SourceSwitchSettings,
    pub source_switch_info: Option<SourceSwitchInfo>,
    pub source_switch_alternatives: Vec<SourceSwitchAlternative>,
    pub progress: PlaybackProgress,
    pub current_time: f64,
    pub duration: f64,
    pub is_loading: bool,
    /// Shuffle order: song identity keys in visit order.
    shuffle_order: Vec<String>,
    /// Index into `shuffle_order` for the current song.
    shuffle_cursor: Option<usize>,
    pending_shuffle_cursor: Option<(usize, String)>,
    /// History stack of song identity keys for shuffle previous.
    shuffle_history: Vec<String>,
    /// Current position in successful-play history; selection alone does not
    /// move it until playback succeeds.
    shuffle_history_cursor: Option<usize>,
    pending_history_cursor: Option<(usize, String)>,
    /// PRNG state for shuffle ordering (kept inside the session so tests are deterministic).
    shuffle_seed: u64,
    /// Number of preloaded next songs (0..=3).
    pub preload_song_count: u32,
    /// Auto mixed source switching toggle.
    pub auto_temporary_source_switch: bool,
    /// Active output device id.
    pub audio_output_device_id: String,
}

impl Default for PlaybackSession {
    fn default() -> Self {
        Self {
            current_song: None,
            playlist: Vec::new(),
            playlist_id: None,
            playlist_name: None,
            status: SessionStatus::Idle,
            volume: crate::model::player::DEFAULT_VOLUME,
            is_muted: false,
            quality: AudioQuality::K320,
            quality_label: crate::model::player::DEFAULT_QUALITY.to_owned(),
            current_quality: None,
            play_mode: PlayMode::Sequence,
            sleep_timer: SleepTimerState::default(),
            effects: AudioEffectsState::default(),
            source_switch: SourceSwitchSettings::default(),
            source_switch_info: None,
            source_switch_alternatives: Vec::new(),
            progress: PlaybackProgress::default(),
            current_time: 0.0,
            duration: 0.0,
            is_loading: false,
            shuffle_order: Vec::new(),
            shuffle_cursor: None,
            pending_shuffle_cursor: None,
            shuffle_history: Vec::new(),
            shuffle_history_cursor: None,
            pending_history_cursor: None,
            shuffle_seed: 0x9E37_79B9_7F4A_7C15,
            preload_song_count: 0,
            auto_temporary_source_switch: true,
            audio_output_device_id: crate::model::player::DEFAULT_AUDIO_OUTPUT_DEVICE.to_owned(),
        }
    }
}

impl PlaybackSession {
    pub fn new() -> Self {
        Self::default()
    }

    /// Hydrate from a persisted player document.
    pub fn from_persisted(state: &crate::model::player::PersistedPlayerState) -> Self {
        Self {
            current_song: state.current_song.clone(),
            playlist: state.playlist.clone(),
            playlist_id: state.playlist_id.clone(),
            playlist_name: state.playlist_name.clone(),
            volume: state.volume.clamp(0.0, 1.0),
            is_muted: state.is_muted || state.volume == 0.0,
            quality: quality_from_label(&state.quality).unwrap_or(AudioQuality::K320),
            quality_label: state.quality.clone(),
            play_mode: state.play_mode.clone(),
            effects: state.audio_effects.clone(),
            preload_song_count: state.preload_song_count.min(MAX_PRELOAD_SONG_COUNT),
            auto_temporary_source_switch: state.auto_temporary_source_switch,
            audio_output_device_id: state.audio_output_device_id.clone(),
            ..Self::default()
        }
    }

    /// Snapshot the persisted subset (runtime URLs stripped by the serializer).
    pub fn to_persisted(&self) -> crate::model::player::PersistedPlayerState {
        crate::model::player::PersistedPlayerState {
            volume: self.volume,
            is_muted: self.is_muted,
            play_mode: self.play_mode.clone(),
            quality: self.quality_label.clone(),
            preload_song_count: self.preload_song_count,
            auto_temporary_source_switch: self.auto_temporary_source_switch,
            audio_effects: self.effects.clone(),
            audio_output_device_id: self.audio_output_device_id.clone(),
            playlist_id: self.playlist_id.clone(),
            playlist_name: self.playlist_name.clone(),
            playlist: self.playlist.clone(),
            current_song: self.current_song.clone(),
        }
    }

    /// Snapshot for rendering, matching the `PlayerState` DTO.
    pub fn to_player_state(&self) -> PlayerState {
        PlayerState {
            current_song: self.current_song.clone(),
            playlist: self.playlist.clone(),
            playlist_id: self.playlist_id.clone(),
            playlist_name: self.playlist_name.clone(),
            is_playing: self.status == SessionStatus::Playing,
            current_time: self.current_time,
            duration: self.duration,
            volume: self.volume,
            is_muted: self.is_muted,
            play_mode: self.play_mode.clone(),
            is_loading: self.is_loading,
        }
    }

    /// Replace the queue from a playlist source and select the current song.
    pub fn set_queue(
        &mut self,
        songs: Vec<Song>,
        current: Option<Song>,
        playlist_id: Option<String>,
        playlist_name: Option<String>,
    ) {
        self.playlist = songs;
        self.playlist_id = playlist_id;
        self.playlist_name = playlist_name;
        if let Some(current) = current {
            self.current_song = Some(current);
        }
        self.reset_shuffle();
    }

    /// Set the active quality; changing quality invalidates cached URLs and
    /// keeps the label in sync.
    pub fn set_quality(&mut self, quality: AudioQuality) -> bool {
        let changed = self.quality != quality;
        self.quality_label = quality_to_label(&quality).to_owned();
        self.quality = quality;
        changed
    }

    pub fn set_volume(&mut self, volume: f64) -> SessionEffect {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.volume = volume;
        self.is_muted = volume == 0.0;
        SessionEffect::SetVolume {
            volume: self.volume,
            muted: self.is_muted,
        }
    }

    pub fn toggle_mute(&mut self) -> SessionEffect {
        self.is_muted = !self.is_muted;
        SessionEffect::SetVolume {
            volume: if self.is_muted {
                0.0
            } else if self.volume > 0.0 {
                self.volume
            } else {
                crate::model::player::DEFAULT_VOLUME
            },
            muted: self.is_muted,
        }
    }

    pub fn cycle_play_mode(&mut self) -> PlayMode {
        let next = self.play_mode.clone().next();
        self.set_play_mode(next.clone())
    }

    pub fn set_play_mode(&mut self, mode: PlayMode) -> PlayMode {
        self.play_mode = mode.clone();
        self.reset_shuffle();
        mode
    }

    /// Insert a song after the current song, matching `addToQueue`.
    pub fn add_to_queue(&mut self, song: Song, rules: &DislikeRuleSet) -> bool {
        if rules.excludes(&song) {
            let _ = song;
            return false;
        }
        let index = match &self.current_song {
            Some(current) => self
                .playlist
                .iter()
                .position(|item| same_song(item, current))
                .map_or(0, |index| index + 1),
            None => 0,
        };
        self.playlist.insert(index.min(self.playlist.len()), song);
        self.reset_shuffle();
        true
    }

    pub fn remove_from_queue(&mut self, index: usize) -> bool {
        if index >= self.playlist.len() {
            return false;
        }
        self.playlist.remove(index);
        self.reset_shuffle();
        true
    }

    pub fn clear_queue(&mut self) {
        self.playlist.clear();
        self.playlist_id = None;
        self.playlist_name = None;
        self.reset_shuffle();
    }

    /// In-place Fisher-Yates shuffle with the current song moved to the front,
    /// matching `shufflePlaylist`.
    pub fn shuffle_playlist(&mut self, rng: &mut impl FnMut(usize) -> usize) -> bool {
        if self.playlist.len() <= 1 {
            return false;
        }
        let len = self.playlist.len();
        for index in (1..len).rev() {
            let bound = index + 1;
            let swap = rng(bound) % bound;
            self.playlist.swap(index, swap);
        }
        if let Some(current) = &self.current_song
            && let Some(index) = self
                .playlist
                .iter()
                .position(|song| same_song(song, current))
            && index > 0
        {
            let song = self.playlist.remove(index);
            self.playlist.insert(0, song);
        }
        self.reset_shuffle();
        true
    }

    /// Decide the next song when the current audio finishes.
    ///
    /// Returns `None` when playback should stop (queue exhausted in sequence
    /// mode, sleep timer `song-end`, or empty queue).
    pub fn on_song_ended(&mut self, rules: &DislikeRuleSet) -> Option<Song> {
        if self.sleep_timer.stops_after_song_end() {
            self.status = SessionStatus::Paused;
            self.sleep_timer = self.sleep_timer.stop();
            return None;
        }
        let allowed: Vec<Song> = self
            .playlist
            .iter()
            .filter(|song| !rules.excludes(song))
            .cloned()
            .collect();
        if allowed.is_empty() {
            self.status = SessionStatus::Idle;
            return None;
        }
        let current_index = self
            .current_song
            .as_ref()
            .and_then(|current| allowed.iter().position(|song| same_song(song, current)));
        let selection = if self.play_mode == PlayMode::Shuffle {
            self.next_shuffle_selection(&allowed)
        } else {
            song_ended(
                allowed.len(),
                current_index,
                &self.play_mode,
                self.sleep_timer.stops_after_song_end(),
                None,
            )
        };
        match selection {
            Some(NextSelection::QueueIndex(index)) => {
                let next = allowed.get(index)?.clone();
                Some(next)
            }
            Some(NextSelection::KeepCurrentSong) => self.current_song.clone(),
            None => {
                self.status = SessionStatus::Idle;
                None
            }
        }
    }

    /// Manual "next" action; single mode repeats the current song like the
    /// legacy `getNextSongForPlayback`.
    pub fn next_song(&mut self, rules: &DislikeRuleSet) -> Option<Song> {
        let allowed: Vec<Song> = self
            .playlist
            .iter()
            .filter(|song| !rules.excludes(song))
            .cloned()
            .collect();
        if allowed.is_empty() || self.current_song.is_none() {
            return None;
        }
        let current_index = self
            .current_song
            .as_ref()
            .and_then(|current| allowed.iter().position(|song| same_song(song, current)));
        if self.play_mode == PlayMode::Shuffle {
            return match self.next_shuffle_selection(&allowed) {
                Some(NextSelection::QueueIndex(index)) => {
                    let next = allowed.get(index)?.clone();
                    Some(next)
                }
                _ => None,
            };
        }
        match next_song(allowed.len(), current_index, &self.play_mode, None)? {
            NextSelection::QueueIndex(index) => {
                let next = allowed.get(index)?.clone();
                Some(next)
            }
            NextSelection::KeepCurrentSong => self.current_song.clone(),
        }
    }

    /// Manual "previous" action.
    pub fn previous_song(&mut self, rules: &DislikeRuleSet) -> Option<Song> {
        let allowed: Vec<Song> = self
            .playlist
            .iter()
            .filter(|song| !rules.excludes(song))
            .cloned()
            .collect();
        if allowed.is_empty() || self.current_song.is_none() {
            return None;
        }
        if self.play_mode == PlayMode::Shuffle {
            return self.previous_shuffle_song(&allowed);
        }
        let current_index = self
            .current_song
            .as_ref()
            .and_then(|current| allowed.iter().position(|song| same_song(song, current)));
        let index = previous_song(allowed.len(), current_index, &self.play_mode, None)?;
        allowed.get(index).cloned()
    }

    /// Advance the shuffle order, generating a new permutation with the
    /// current song pinned to the front so it is not repeated until every other
    /// song has been visited.
    fn next_shuffle_selection(&mut self, allowed: &[Song]) -> Option<NextSelection> {
        let len = allowed.len();
        self.pending_history_cursor = None;
        self.pending_shuffle_cursor = None;
        if len == 0 {
            return None;
        }
        if len == 1 {
            return Some(NextSelection::QueueIndex(0));
        }
        if let Some(cursor) = self.shuffle_history_cursor
            && let Some((next_history_index, song)) = (cursor + 1..self.shuffle_history.len())
                .find_map(|history_index| {
                    self.shuffle_history
                        .get(history_index)
                        .and_then(|key| allowed.iter().find(|song| song_identity_key(song) == *key))
                        .map(|song| (history_index, song))
                })
        {
            let index = allowed
                .iter()
                .position(|candidate| same_song(candidate, song))?;
            self.pending_history_cursor = Some((next_history_index, song_identity_key(song)));
            return Some(NextSelection::QueueIndex(index));
        }
        let valid_order = self.shuffle_order.len() == len
            && self
                .shuffle_order
                .iter()
                .all(|key| allowed.iter().any(|song| song_identity_key(song) == *key));
        if !valid_order {
            self.rebuild_shuffle_order(allowed);
        }
        let cursor = self.shuffle_cursor.unwrap_or(0);
        if cursor + 1 < len {
            let key = &self.shuffle_order[cursor + 1];
            let index = allowed
                .iter()
                .position(|song| song_identity_key(song) == *key)?;
            self.pending_shuffle_cursor = Some((cursor + 1, key.clone()));
            return Some(NextSelection::QueueIndex(index));
        }
        // The current round is exhausted: shuffle again for the next round.
        self.rebuild_shuffle_order(allowed);
        let key = self.shuffle_order.get(1)?.clone();
        let index = allowed
            .iter()
            .position(|song| song_identity_key(song) == key)?;
        self.pending_shuffle_cursor = Some((1, key));
        Some(NextSelection::QueueIndex(index))
    }

    fn rebuild_shuffle_order(&mut self, allowed: &[Song]) {
        let len = allowed.len();
        let mut order = allowed.iter().map(song_identity_key).collect::<Vec<_>>();
        for index in (1..len).rev() {
            let bound = index + 1;
            let swap = (self.next_random() as usize) % bound;
            order.swap(index, swap);
        }
        if let Some(current) = &self.current_song
            && let Some(current_key) = allowed
                .iter()
                .find(|song| same_song(song, current))
                .map(song_identity_key)
            && let Some(position) = order.iter().position(|key| *key == current_key)
        {
            let key = order.remove(position);
            order.insert(0, key);
        }
        self.shuffle_order = order;
        self.shuffle_cursor = Some(0);
    }

    fn next_random(&mut self) -> u64 {
        self.shuffle_seed = self
            .shuffle_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.shuffle_seed >> 16
    }

    fn previous_shuffle_song(&mut self, allowed: &[Song]) -> Option<Song> {
        let current_cursor = self.shuffle_history_cursor?;
        let (previous_cursor, song) = (0..current_cursor).rev().find_map(|index| {
            let key = self.shuffle_history.get(index)?;
            allowed
                .iter()
                .find(|song| song_identity_key(song) == *key)
                .map(|song| (index, song))
        })?;
        self.pending_history_cursor = Some((previous_cursor, song_identity_key(song)));
        Some(song.clone())
    }

    fn push_shuffle_history(&mut self, key: String) {
        if let Some(cursor) = self.shuffle_history_cursor {
            self.shuffle_history.truncate(cursor + 1);
        }
        if self.shuffle_history.last().map(String::as_str) == Some(key.as_str()) {
            self.shuffle_history_cursor = self.shuffle_history.len().checked_sub(1);
            return;
        }
        self.shuffle_history.push(key);
        if self.shuffle_history.len() > 200 {
            self.shuffle_history.remove(0);
            self.shuffle_history_cursor = self
                .shuffle_history_cursor
                .map(|cursor| cursor.saturating_sub(1));
        }
        self.shuffle_history_cursor = self.shuffle_history.len().checked_sub(1);
    }

    fn sync_shuffle_cursor(&mut self, song: &Song) {
        if let Some(index) = self
            .shuffle_order
            .iter()
            .position(|key| *key == song_identity_key(song))
        {
            self.shuffle_cursor = Some(index);
        }
    }

    fn reset_shuffle(&mut self) {
        self.shuffle_order.clear();
        self.shuffle_cursor = None;
        self.pending_shuffle_cursor = None;
        self.shuffle_history.clear();
        self.shuffle_history_cursor = None;
        self.pending_history_cursor = None;
    }

    /// Start (or restart) the countdown sleep timer.  Values below 60 seconds
    /// are rounded up to one minute like `startSleepTimer`.
    pub fn start_sleep_timer(&mut self, now_ms: f64, seconds: f64) -> f64 {
        let state = self.sleep_timer.start_timer(now_ms, seconds);
        self.sleep_timer = state;
        state.remaining_seconds
    }

    pub fn stop_after_current_song(&mut self) {
        self.sleep_timer = self.sleep_timer.stop_after_current_song();
    }

    pub fn stop_sleep_timer(&mut self) {
        self.sleep_timer = self.sleep_timer.stop();
    }

    /// Check the countdown; when it expires pause playback and return an effect
    /// describing the pause and notice.  The timer is cleared once fired.
    pub fn tick_sleep_timer(&mut self, now_ms: f64) -> Option<Vec<SessionEffect>> {
        if self.sleep_timer.mode != Some(SleepTimerMode::Timer) {
            return None;
        }
        if self.sleep_timer.countdown_at(now_ms) > 0.0 {
            return None;
        }
        self.sleep_timer = self.sleep_timer.stop();
        self.status = SessionStatus::Paused;
        Some(vec![
            SessionEffect::Pause,
            SessionEffect::Notice("定时停止时间已到，已暂停播放".to_owned()),
        ])
    }

    /// Apply a play/pause toggle.  With no current song this is a no-op.
    pub fn toggle_play_pause(&mut self) -> Option<SessionEffect> {
        self.current_song.as_ref()?;
        match self.status {
            SessionStatus::Playing => {
                self.status = SessionStatus::Paused;
                Some(SessionEffect::Pause)
            }
            SessionStatus::Paused => {
                self.status = SessionStatus::Playing;
                Some(SessionEffect::SetResource {
                    url: self
                        .current_song
                        .as_ref()
                        .and_then(|song| song.url.clone())
                        .unwrap_or_default(),
                    autoplay: true,
                })
            }
            SessionStatus::Idle | SessionStatus::Loading => None,
        }
    }

    /// Seek to a position in seconds, clamped to the known duration.
    pub fn seek(&mut self, time: f64) -> Option<SessionEffect> {
        if !time.is_finite() || time < 0.0 {
            return None;
        }
        let target = if self.duration > 0.0 {
            time.min(self.duration)
        } else {
            time
        };
        self.current_time = target;
        self.progress
            .set_progress(target, self.duration, progress_now_ms());
        Some(SessionEffect::Seek(target))
    }

    /// Process an audio element event for the active request and update session
    /// state.  Returns effects the host must apply next (for example pause on
    /// timer expiry is reported separately by `tick_sleep_timer`).
    pub fn handle_engine_event(
        &mut self,
        orchestrator: &mut PlaybackOrchestrator,
        request_id: u64,
        event: PlaybackEngineEvent,
    ) -> bool {
        let accepted = orchestrator.handle_engine_event(request_id, event.clone());
        if !accepted {
            return false;
        }
        match event {
            PlaybackEngineEvent::LoadStart { .. } => {
                self.status = SessionStatus::Loading;
                self.is_loading = true;
            }
            PlaybackEngineEvent::DurationChange { duration, .. } => {
                self.duration = duration;
                self.progress.set_duration(duration);
            }
            PlaybackEngineEvent::LoadedData { .. } => {}
            PlaybackEngineEvent::Playing { .. } => {
                self.status = SessionStatus::Playing;
                self.is_loading = false;
            }
            PlaybackEngineEvent::Pause { .. } => {
                self.status = SessionStatus::Paused;
                self.is_loading = false;
            }
            PlaybackEngineEvent::Waiting { .. } => {
                self.is_loading = true;
            }
            PlaybackEngineEvent::TimeUpdate { current_time, .. } => {
                let current_time = current_time.max(0.0);
                if self
                    .progress
                    .set_current_time(current_time, progress_now_ms())
                {
                    self.current_time = current_time;
                }
            }
            PlaybackEngineEvent::Ended { .. } => {
                self.status = SessionStatus::Idle;
                self.is_loading = false;
            }
            PlaybackEngineEvent::Error { .. } => {
                self.is_loading = false;
            }
            PlaybackEngineEvent::CanPlay { .. } | PlaybackEngineEvent::Emptied { .. } => {}
        }
        true
    }

    /// Record the outcome of an orchestrated play attempt: set the current song
    /// and status, and return the effect to apply to the audio host.
    pub fn apply_play_outcome(
        &mut self,
        outcome: &PlaybackOutcome,
        quality: AudioQuality,
    ) -> Vec<SessionEffect> {
        match outcome {
            PlaybackOutcome::Played(attempt) => {
                let previous_song = self.current_song.clone();
                let mut playback_song = attempt.song.clone();
                playback_song.url = Some(attempt.resolved_url.clone());
                self.current_song = Some(playback_song);
                self.playlist = ensure_in_queue(&self.playlist, &attempt.song);
                self.quality_label = quality_to_label(&quality).to_owned();
                self.quality = quality;
                self.current_quality =
                    (attempt.song.platform != SongPlatform::Local).then(|| attempt.quality.clone());
                self.source_switch_info = attempt.source_switch_info.clone();
                self.source_switch_alternatives = attempt.toggle_alternatives.clone();
                self.status = SessionStatus::Loading;
                self.is_loading = true;
                self.current_time = 0.0;
                self.progress.reset(Some(0.0), None);
                if let Some((cursor, key)) = self.pending_history_cursor.take()
                    && key == song_identity_key(&attempt.song)
                {
                    self.shuffle_history_cursor = Some(cursor);
                } else {
                    self.pending_history_cursor = None;
                    if self.shuffle_history.is_empty()
                        && let Some(previous) = previous_song
                        && !same_song(&previous, &attempt.song)
                    {
                        self.push_shuffle_history(song_identity_key(&previous));
                    }
                    self.push_shuffle_history(song_identity_key(&attempt.song));
                }
                if let Some((cursor, key)) = self.pending_shuffle_cursor.take()
                    && key == song_identity_key(&attempt.song)
                {
                    self.shuffle_cursor = Some(cursor);
                } else {
                    self.pending_shuffle_cursor = None;
                }
                self.sync_shuffle_cursor(&attempt.song);
                let mut effects = vec![
                    SessionEffect::SetResource {
                        url: attempt.resolved_url.clone(),
                        autoplay: true,
                    },
                    SessionEffect::ApplyEffects(Box::new(self.effects.clone())),
                ];
                if attempt.song.platform != SongPlatform::Local && attempt.quality != self.quality {
                    effects.push(SessionEffect::Notice(format!(
                        "当前音质无法播放，已自动降级至 {}",
                        quality_name(&attempt.quality)
                    )));
                }
                if let Some(info) = &attempt.source_switch_info {
                    effects.push(SessionEffect::Notice(format!(
                        "已临时切换音源：{} -> {}",
                        platform_label(&info.from_platform),
                        platform_label(&info.to_platform)
                    )));
                }
                effects
            }
            PlaybackOutcome::QueueExhausted { last_error } => {
                self.status = SessionStatus::Idle;
                self.is_loading = false;
                vec![
                    SessionEffect::Stop,
                    SessionEffect::Notice(
                        last_error
                            .clone()
                            .unwrap_or_else(|| "播放队列中没有可播放的歌曲".to_owned()),
                    ),
                ]
            }
            PlaybackOutcome::EmptyQueue => {
                self.status = SessionStatus::Idle;
                self.is_loading = false;
                vec![
                    SessionEffect::Stop,
                    SessionEffect::Notice("没有可播放的歌曲".to_owned()),
                ]
            }
        }
    }

    /// Run an orchestrator play for `song` in this session's queue and update
    /// the session state from the outcome.
    pub async fn play_song<R: crate::playback::orchestrator::PlaybackSourceResolver>(
        &mut self,
        orchestrator: &mut PlaybackOrchestrator,
        resolver: &mut R,
        library: &mut crate::library::UserLibraryState,
        rules: &DislikeRuleSet,
        song: &Song,
        now_ms: u64,
    ) -> Vec<SessionEffect> {
        let options = PlaybackOptions {
            quality: self.quality.clone(),
            play_mode: self.play_mode.clone(),
            source_switch: self.source_switch.clone(),
            start_time: 0.0,
        };
        let outcome = orchestrator
            .play_song(
                song,
                &self.playlist,
                rules,
                &options,
                resolver,
                library,
                now_ms,
            )
            .await;
        self.apply_play_outcome(&outcome, options.quality)
    }

    /// Update the effects chain and emit the apply effect.
    pub fn update_effects(
        &mut self,
        orchestrator: &mut PlaybackOrchestrator,
        request_id: u64,
        mut effects: AudioEffectsState,
    ) -> Vec<SessionEffect> {
        effects.playback_rate = if effects.playback_rate.is_finite() {
            ((effects.playback_rate * 100.0).round() / 100.0).clamp(0.5, 1.5)
        } else {
            1.0
        };
        self.effects = effects.clone();
        let _ = orchestrator.runtime.update_effects(request_id, &effects);
        vec![
            SessionEffect::ApplyEffects(Box::new(effects.clone())),
            SessionEffect::SetPlaybackRate(self.effects.playback_rate.clamp(0.5, 1.5)),
        ]
    }
}

#[cfg(target_arch = "wasm32")]
fn progress_now_ms() -> f64 {
    js_sys::Date::now()
}

#[cfg(not(target_arch = "wasm32"))]
fn progress_now_ms() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

fn ensure_in_queue(playlist: &[Song], song: &Song) -> Vec<Song> {
    if playlist.iter().any(|item| same_song(item, song)) {
        return playlist.to_vec();
    }
    let mut next = playlist.to_vec();
    next.push(song.clone());
    next
}

pub fn same_song(left: &Song, right: &Song) -> bool {
    song_identity_key(left) == song_identity_key(right)
}

pub fn quality_to_label(quality: &AudioQuality) -> &'static str {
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

pub fn quality_from_label(label: &str) -> Option<AudioQuality> {
    match label.trim() {
        "128k" => Some(AudioQuality::K128),
        "320k" => Some(AudioQuality::K320),
        "flac" => Some(AudioQuality::Flac),
        "flac24bit" => Some(AudioQuality::Flac24Bit),
        "hires" => Some(AudioQuality::Hires),
        "atmos" => Some(AudioQuality::Atmos),
        "master" => Some(AudioQuality::Master),
        _ => None,
    }
}

fn quality_name(quality: &AudioQuality) -> &'static str {
    match quality {
        AudioQuality::K128 => "128K",
        AudioQuality::K320 => "320K",
        AudioQuality::Flac => "FLAC",
        AudioQuality::Flac24Bit => "24Bit",
        AudioQuality::Hires => "Hi-Res",
        AudioQuality::Atmos => "Atmos",
        AudioQuality::Master => "Master",
    }
}

fn platform_label(platform: &SongPlatform) -> &'static str {
    match platform {
        SongPlatform::Netease => "netease",
        SongPlatform::Kuwo => "kuwo",
        SongPlatform::Qq => "qq",
        SongPlatform::Kugou => "kugou",
        SongPlatform::Migu => "migu",
        SongPlatform::Local => "local",
    }
}

/// Playback commands emitted by media session, tray or global shortcuts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaCommand {
    Play,
    Pause,
    TogglePlayPause,
    Next,
    Previous,
    SeekForward(f64),
    SeekBackward(f64),
    Stop,
}

impl MediaCommand {
    /// Resolve a tray menu id or global-shortcut action key into a command.
    pub fn from_action_key(key: &str) -> Option<Self> {
        match key {
            "playPause" | "play-pause" | "MediaPlayPause" => Some(Self::TogglePlayPause),
            "previous" | "MediaPreviousTrack" => Some(Self::Previous),
            "next" | "MediaNextTrack" => Some(Self::Next),
            _ => None,
        }
    }
}

/// Apply a media command to the session, returning the effects to apply.
/// The caller is responsible for running orchestrated playback when a new
/// song is selected.
pub fn apply_media_command(
    session: &mut PlaybackSession,
    command: MediaCommand,
) -> Vec<SessionEffect> {
    match command {
        MediaCommand::Play => {
            if session.current_song.is_some() && session.status == SessionStatus::Paused {
                session.status = SessionStatus::Playing;
                vec![SessionEffect::SetResource {
                    url: session
                        .current_song
                        .as_ref()
                        .and_then(|song| song.url.clone())
                        .unwrap_or_default(),
                    autoplay: true,
                }]
            } else {
                Vec::new()
            }
        }
        MediaCommand::Pause => {
            if session.status == SessionStatus::Playing {
                session.status = SessionStatus::Paused;
                vec![SessionEffect::Pause]
            } else {
                Vec::new()
            }
        }
        MediaCommand::TogglePlayPause => session.toggle_play_pause().into_iter().collect(),
        MediaCommand::Next | MediaCommand::Previous => Vec::new(),
        MediaCommand::SeekForward(seconds) => session
            .seek(session.current_time + seconds)
            .into_iter()
            .collect(),
        MediaCommand::SeekBackward(seconds) => session
            .seek((session.current_time - seconds).max(0.0))
            .into_iter()
            .collect(),
        MediaCommand::Stop => {
            session.status = SessionStatus::Idle;
            vec![SessionEffect::Stop]
        }
    }
}

/// Platform media-session metadata computed from the current song, matching
/// the legacy `navigator.mediaSession.metadata` update.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork_url: Option<String>,
}

pub fn media_metadata_for_song(song: &Song) -> MediaMetadata {
    MediaMetadata {
        title: song.name.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        artwork_url: song.cover.clone(),
    }
}

/// Whether a song can be resolved locally without a network source.
pub fn is_local_song(song: &Song) -> bool {
    song.platform == SongPlatform::Local
}

/// Export the queue for persistence with runtime URLs stripped.
pub fn sanitized_queue(songs: &[Song]) -> Vec<Song> {
    songs
        .iter()
        .cloned()
        .map(|mut song| {
            song.url = None;
            song
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::player::PersistedPlayerState;
    use crate::model::song::SongPlatform;

    fn song(id: &str) -> Song {
        Song {
            id: id.to_owned(),
            name: id.to_owned(),
            artist: "artist".to_owned(),
            artists: None,
            album: "album".to_owned(),
            album_id: None,
            duration: 100.0,
            cover: Some(format!("https://example.test/{id}.jpg")),
            url: Some(format!("https://example.test/{id}.mp3")),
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
        }
    }

    fn played_outcome(song: Song, resolved_url: &str, quality: AudioQuality) -> PlaybackOutcome {
        PlaybackOutcome::Played(Box::new(
            crate::playback::orchestrator::PlaybackAttemptOutcome {
                song,
                resolved_url: resolved_url.to_owned(),
                quality,
                request_id: 1,
                cache_hit: false,
                sticky_source: None,
                source_switch_info: None,
                toggle_alternatives: Vec::new(),
            },
        ))
    }

    #[test]
    fn queue_mutations_insert_after_current_and_drop_duplicates_are_allowed() {
        let mut session = PlaybackSession::new();
        let rules = DislikeRuleSet::default();
        let current = song("b");
        session.set_queue(
            vec![song("a"), current.clone(), song("c")],
            Some(current),
            Some("p1".to_owned()),
            Some("Play".to_owned()),
        );
        assert!(session.add_to_queue(song("x"), &rules));
        assert_eq!(
            session
                .playlist
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "x", "c"]
        );
        assert!(session.remove_from_queue(2));
        assert_eq!(session.playlist.len(), 3);
        assert!(!session.remove_from_queue(99));
        session.clear_queue();
        assert!(session.playlist.is_empty());
        assert_eq!(session.playlist_id, None);
        assert_eq!(session.playlist_name, None);
    }

    #[test]
    fn add_to_queue_rejects_disliked_songs() {
        let mut session = PlaybackSession::new();
        let rules = crate::domain::dislike_rules::parse_dislike_rules("blocked@artist");
        assert!(!session.add_to_queue(song("blocked"), &rules));
        assert!(session.playlist.is_empty());
    }

    #[test]
    fn play_mode_cycles_in_legacy_order() {
        let mut session = PlaybackSession::new();
        assert_eq!(session.play_mode, PlayMode::Sequence);
        assert_eq!(session.cycle_play_mode(), PlayMode::Loop);
        assert_eq!(session.cycle_play_mode(), PlayMode::Single);
        assert_eq!(session.cycle_play_mode(), PlayMode::Shuffle);
        assert_eq!(session.cycle_play_mode(), PlayMode::Sequence);
    }

    #[test]
    fn on_song_ended_follows_play_mode_and_stops_at_sequence_end() {
        let rules = DislikeRuleSet::default();
        let mut session = PlaybackSession::new();
        session.set_queue(
            vec![song("a"), song("b"), song("c")],
            Some(song("b")),
            None,
            None,
        );
        session.play_mode = PlayMode::Sequence;
        assert_eq!(
            session.on_song_ended(&rules).map(|s| s.id),
            Some("c".to_owned())
        );
        session.current_song = Some(song("c"));
        // Legacy sequence mode wraps around to the first song like loop mode.
        assert_eq!(
            session.on_song_ended(&rules).map(|s| s.id),
            Some("a".to_owned())
        );
        session.current_song = Some(song("b"));

        session.play_mode = PlayMode::Single;
        session.current_song = Some(song("b"));
        assert_eq!(
            session.on_song_ended(&rules).map(|s| s.id),
            Some("b".to_owned())
        );

        session.play_mode = PlayMode::Loop;
        assert_eq!(
            session.on_song_ended(&rules).map(|s| s.id),
            Some("c".to_owned())
        );
    }

    #[test]
    fn sleep_timer_song_end_stops_advancing_and_clears() {
        let rules = DislikeRuleSet::default();
        let mut session = PlaybackSession::new();
        session.set_queue(vec![song("a"), song("b")], Some(song("a")), None, None);
        session.stop_after_current_song();
        assert_eq!(session.on_song_ended(&rules), None);
        assert_eq!(session.status, SessionStatus::Paused);
        assert_eq!(session.sleep_timer.mode, None);
    }

    #[test]
    fn sleep_timer_expiry_pauses_and_emits_notice_once() {
        let mut session = PlaybackSession::new();
        session.current_song = Some(song("a"));
        session.status = SessionStatus::Playing;
        session.start_sleep_timer(1_000.0, 10.0);
        assert_eq!(session.sleep_timer.remaining_seconds, 60.0);
        assert!(session.tick_sleep_timer(30_000.0).is_none());
        let effects = session.tick_sleep_timer(61_000.0).unwrap();
        assert!(effects.contains(&SessionEffect::Pause));
        assert_eq!(session.status, SessionStatus::Paused);
        assert!(session.tick_sleep_timer(70_000.0).is_none());
    }

    #[test]
    fn toggle_play_pause_and_volume_emit_host_effects() {
        let mut session = PlaybackSession::new();
        assert!(session.toggle_play_pause().is_none());
        session.current_song = Some(song("a"));
        session.status = SessionStatus::Paused;
        assert!(matches!(
            session.toggle_play_pause(),
            Some(SessionEffect::SetResource { autoplay: true, .. })
        ));
        assert_eq!(session.status, SessionStatus::Playing);
        assert!(matches!(
            session.toggle_play_pause(),
            Some(SessionEffect::Pause)
        ));
        let effect = session.set_volume(2.0);
        assert_eq!(
            effect,
            SessionEffect::SetVolume {
                volume: 1.0,
                muted: false
            }
        );
        let effect = session.set_volume(0.0);
        assert_eq!(
            effect,
            SessionEffect::SetVolume {
                volume: 0.0,
                muted: true
            }
        );
        let effect = session.toggle_mute();
        assert_eq!(
            effect,
            SessionEffect::SetVolume {
                volume: 0.8,
                muted: false
            }
        );
    }

    #[test]
    fn update_effects_clamps_playback_rate_to_legacy_range() {
        let mut session = PlaybackSession::new();
        let mut orchestrator = PlaybackOrchestrator::default();
        let effects = AudioEffectsState {
            playback_rate: 4.0,
            ..AudioEffectsState::default()
        };

        let result = session.update_effects(&mut orchestrator, 0, effects);
        assert_eq!(session.effects.playback_rate, 1.5);
        assert!(result.contains(&SessionEffect::SetPlaybackRate(1.5)));

        let effects = AudioEffectsState {
            playback_rate: 1.236,
            ..AudioEffectsState::default()
        };
        session.update_effects(&mut orchestrator, 0, effects);
        assert_eq!(session.effects.playback_rate, 1.24);
    }

    #[test]
    fn seek_clamps_to_duration_and_rejects_invalid_times() {
        let mut session = PlaybackSession::new();
        assert!(session.seek(f64::NAN).is_none());
        assert!(session.seek(-1.0).is_none());
        session.duration = 100.0;
        assert_eq!(session.seek(120.0), Some(SessionEffect::Seek(100.0)));
        assert_eq!(session.current_time, 100.0);
    }

    #[test]
    fn backward_seek_updates_progress_without_comparing_media_time_to_wall_time() {
        let mut session = PlaybackSession::new();
        session.duration = 180.0;
        session.progress.set_progress(90.0, 180.0, 90_000.0);

        assert_eq!(session.seek(10.0), Some(SessionEffect::Seek(10.0)));
        assert_eq!(session.current_time, 10.0);
        assert_eq!(session.progress.current_time, 10.0);
    }

    #[test]
    fn shuffle_next_visits_every_song_before_repeating() {
        let rules = DislikeRuleSet::default();
        let mut session = PlaybackSession::new();
        let songs = vec![song("a"), song("b"), song("c"), song("d")];
        session.set_queue(songs, Some(song("a")), None, None);
        session.set_play_mode(PlayMode::Shuffle);
        let mut seen = vec!["a".to_owned()];
        for _ in 0..3 {
            let next = session.next_song(&rules).unwrap();
            assert!(!seen.contains(&next.id), "duplicate {next:?} in {seen:?}");
            seen.push(next.id.clone());
            session.apply_play_outcome(
                &played_outcome(
                    next.clone(),
                    &format!("https://example.test/{}.mp3", next.id),
                    AudioQuality::K320,
                ),
                AudioQuality::K320,
            );
        }
        seen.sort();
        assert_eq!(seen, vec!["a", "b", "c", "d"]);
        // After consuming the order the next pick reshuffles.
        assert!(session.next_song(&rules).is_some());
    }

    #[test]
    fn shuffle_previous_uses_history() {
        let rules = DislikeRuleSet::default();
        let mut session = PlaybackSession::new();
        session.set_queue(
            vec![song("a"), song("b"), song("c")],
            Some(song("a")),
            None,
            None,
        );
        session.set_play_mode(PlayMode::Shuffle);
        let next = session.next_song(&rules).unwrap();
        session.apply_play_outcome(
            &played_outcome(
                next.clone(),
                "https://example.test/next.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        let previous = session.previous_song(&rules).unwrap();
        assert_eq!(previous.id, "a");
    }

    #[test]
    fn play_outcome_uses_resolved_url_quality_and_records_shuffle_history() {
        let mut session = PlaybackSession::new();
        let first = song("a");
        let second = song("b");
        let third = song("c");
        session.set_queue(
            vec![first.clone(), second.clone(), third.clone()],
            Some(first.clone()),
            None,
            None,
        );
        session.set_play_mode(PlayMode::Shuffle);

        let effects = session.apply_play_outcome(
            &played_outcome(
                second.clone(),
                "https://resolved.test/song-b-128.mp3",
                AudioQuality::K128,
            ),
            AudioQuality::K320,
        );
        assert_eq!(
            session.current_song.as_ref().unwrap().url.as_deref(),
            Some("https://resolved.test/song-b-128.mp3")
        );
        assert_eq!(session.quality, AudioQuality::K320);
        assert_eq!(session.current_quality, Some(AudioQuality::K128));
        assert!(effects.contains(&SessionEffect::SetResource {
            url: "https://resolved.test/song-b-128.mp3".to_owned(),
            autoplay: true,
        }));
        assert!(effects.contains(&SessionEffect::Notice(
            "当前音质无法播放，已自动降级至 128K".to_owned()
        )));

        session.apply_play_outcome(
            &played_outcome(
                third.clone(),
                "https://example.test/c.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        let rules = DislikeRuleSet::default();
        assert_eq!(session.previous_song(&rules).unwrap().id, second.id);
        session.apply_play_outcome(
            &played_outcome(
                second.clone(),
                "https://example.test/b.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        assert_eq!(session.previous_song(&rules).unwrap().id, first.id);
        session.apply_play_outcome(
            &played_outcome(
                first.clone(),
                "https://example.test/a.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        assert_eq!(session.next_song(&rules).unwrap().id, second.id);
    }

    #[test]
    fn shuffle_navigation_skips_disliked_history_entries_in_both_directions() {
        let mut session = PlaybackSession::new();
        let first = song("a");
        let mut blocked = song("blocked");
        blocked.name = "blocked".to_owned();
        let last = song("c");
        session.set_queue(
            vec![first.clone(), blocked.clone(), last.clone()],
            Some(first.clone()),
            None,
            None,
        );
        session.set_play_mode(PlayMode::Shuffle);
        session.apply_play_outcome(
            &played_outcome(
                blocked.clone(),
                "https://example.test/blocked.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        session.apply_play_outcome(
            &played_outcome(
                last.clone(),
                "https://example.test/c.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        let rules = crate::domain::dislike_rules::parse_dislike_rules("blocked");

        assert_eq!(session.previous_song(&rules).unwrap().id, first.id);
        session.apply_play_outcome(
            &played_outcome(
                first.clone(),
                "https://example.test/a.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        assert_eq!(session.next_song(&rules).unwrap().id, last.id);
    }

    #[test]
    fn play_outcome_uses_resolved_url_and_quality_and_records_shuffle_history() {
        let mut session = PlaybackSession::new();
        let first = song("a");
        let second = song("b");
        let third = song("c");
        session.set_queue(
            vec![first.clone(), second.clone(), third.clone()],
            Some(first.clone()),
            None,
            None,
        );
        session.set_play_mode(PlayMode::Shuffle);

        let effects = session.apply_play_outcome(
            &played_outcome(
                second.clone(),
                "https://resolved.test/song-b-128.mp3",
                AudioQuality::K128,
            ),
            AudioQuality::K320,
        );
        assert_eq!(
            session.current_song.as_ref().unwrap().url.as_deref(),
            Some("https://resolved.test/song-b-128.mp3")
        );
        assert_eq!(session.quality, AudioQuality::K320);
        assert_eq!(session.quality_label, "320k");
        assert!(effects.contains(&SessionEffect::SetResource {
            url: "https://resolved.test/song-b-128.mp3".to_owned(),
            autoplay: true,
        }));
        assert!(effects.contains(&SessionEffect::Notice(
            "当前音质无法播放，已自动降级至 128K".to_owned()
        )));

        session.apply_play_outcome(
            &played_outcome(
                third.clone(),
                "https://example.test/c.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        let rules = DislikeRuleSet::default();
        assert_eq!(session.previous_song(&rules).unwrap().id, second.id);
        session.apply_play_outcome(
            &played_outcome(
                second.clone(),
                "https://example.test/b.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        assert_eq!(session.previous_song(&rules).unwrap().id, first.id);
        session.apply_play_outcome(
            &played_outcome(
                first.clone(),
                "https://example.test/a.mp3",
                AudioQuality::K320,
            ),
            AudioQuality::K320,
        );
        assert_eq!(session.next_song(&rules).unwrap().id, second.id);
    }

    #[test]
    fn shuffle_playlist_moves_current_to_front_and_preserves_items() {
        let mut session = PlaybackSession::new();
        let current = song("c");
        session.set_queue(
            vec![song("a"), song("b"), current.clone(), song("d")],
            Some(current),
            None,
            None,
        );
        let mut step = 0_usize;
        assert!(session.shuffle_playlist(&mut |bound| {
            step = (step * 7 + 1) % bound;
            step
        }));
        assert_eq!(session.playlist[0].id, "c");
        let mut ids: Vec<_> = session.playlist.iter().map(|s| s.id.clone()).collect();
        ids.sort();
        assert_eq!(ids, vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn persisted_state_hydrates_and_strips_urls() {
        let mut session = PlaybackSession::new();
        session.set_queue(vec![song("a"), song("b")], Some(song("a")), None, None);
        session.set_volume(0.4);
        session.set_quality(AudioQuality::Flac);
        session.set_play_mode(PlayMode::Single);
        session.preload_song_count = 9;
        let persisted = session.to_persisted();
        let document = persisted.to_document();
        assert!(document["state"]["playlist"][0].get("url").is_none());
        let restored = PersistedPlayerState::from_document(Some(&document));
        assert_eq!(restored.quality, "flac");
        assert_eq!(restored.play_mode, PlayMode::Single);
        assert_eq!(restored.volume, 0.4);
        assert_eq!(restored.preload_song_count, MAX_PRELOAD_SONG_COUNT);
        let hydrated = PlaybackSession::from_persisted(&restored);
        assert_eq!(hydrated.quality, AudioQuality::Flac);
        assert_eq!(hydrated.playlist.len(), 2);
        assert_eq!(hydrated.preload_song_count, MAX_PRELOAD_SONG_COUNT);
    }

    #[test]
    fn media_commands_drive_playback_state() {
        let mut session = PlaybackSession::new();
        session.current_song = Some(song("a"));
        session.status = SessionStatus::Playing;
        assert_eq!(
            apply_media_command(&mut session, MediaCommand::Pause),
            vec![SessionEffect::Pause]
        );
        assert_eq!(session.status, SessionStatus::Paused);
        assert!(matches!(
            apply_media_command(&mut session, MediaCommand::TogglePlayPause)[0],
            SessionEffect::SetResource { .. }
        ));
        assert_eq!(
            MediaCommand::from_action_key("playPause"),
            Some(MediaCommand::TogglePlayPause)
        );
        assert_eq!(
            MediaCommand::from_action_key("previous"),
            Some(MediaCommand::Previous)
        );
        assert_eq!(MediaCommand::from_action_key("unknown"), None);
        let metadata = media_metadata_for_song(&song("a"));
        assert_eq!(metadata.title, "a");
        assert!(metadata.artwork_url.is_some());
    }

    #[test]
    fn sanitized_queue_strips_runtime_urls() {
        let clean = sanitized_queue(&[song("a")]);
        assert!(clean[0].url.is_none());
        assert!(is_local_song(&Song {
            platform: SongPlatform::Local,
            ..song("local")
        }));
    }
}
