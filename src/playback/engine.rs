#[derive(Clone, Debug, PartialEq)]
pub enum PlaybackEngineEvent {
    LoadStart {
        current_src: String,
    },
    LoadedData {
        current_src: String,
    },
    CanPlay {
        current_src: String,
    },
    Playing {
        current_src: String,
    },
    Pause {
        current_src: String,
    },
    Waiting {
        current_src: String,
    },
    Emptied {
        current_src: String,
    },
    Ended {
        current_src: String,
    },
    TimeUpdate {
        current_src: String,
        current_time: f64,
    },
    DurationChange {
        current_src: String,
        duration: f64,
    },
    Error {
        current_src: String,
        message: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackEngineState {
    pub request_id: u64,
    pub session_src: Option<String>,
    pub is_loading: bool,
    pub is_playing: bool,
    pub current_time: f64,
    pub duration: f64,
    pub error: Option<String>,
}

impl PlaybackEngineState {
    pub fn begin_request(&mut self, request_id: u64, start_time: f64) {
        self.request_id = request_id;
        self.session_src = None;
        self.is_loading = true;
        self.is_playing = false;
        self.current_time = start_time.max(0.0);
        self.duration = 0.0;
        self.error = None;
    }

    pub fn set_session_source(&mut self, request_id: u64, source: impl Into<String>) -> bool {
        if request_id != self.request_id {
            return false;
        }
        self.session_src = Some(source.into());
        true
    }

    pub fn seek(&mut self, time: f64) {
        self.current_time = time;
    }

    pub fn accepts_event(&self, event: &PlaybackEngineEvent) -> bool {
        let event_src = event.source();
        match self.session_src.as_deref() {
            Some(session_src) => !event_src.is_empty() && same_source(session_src, event_src),
            None => event_src.is_empty(),
        }
    }

    pub fn apply_event(&mut self, event: PlaybackEngineEvent) -> bool {
        if !self.accepts_event(&event) {
            return false;
        }
        match event {
            PlaybackEngineEvent::LoadStart { .. } => self.is_loading = true,
            PlaybackEngineEvent::LoadedData { .. } | PlaybackEngineEvent::CanPlay { .. } => {}
            PlaybackEngineEvent::Playing { .. } => {
                self.is_loading = false;
                self.is_playing = true;
                self.error = None;
            }
            PlaybackEngineEvent::Pause { .. } => self.is_playing = false,
            PlaybackEngineEvent::Waiting { .. } => self.is_loading = true,
            PlaybackEngineEvent::Emptied { .. } => {}
            PlaybackEngineEvent::Ended { .. } => {
                self.is_loading = false;
                self.is_playing = false;
            }
            PlaybackEngineEvent::TimeUpdate { current_time, .. } => {
                self.current_time = current_time.max(0.0);
            }
            PlaybackEngineEvent::DurationChange { duration, .. } => {
                self.duration = duration.max(0.0);
            }
            PlaybackEngineEvent::Error { message, .. } => {
                self.is_loading = false;
                self.is_playing = false;
                self.error = Some(message);
            }
        }
        true
    }
}

impl PlaybackEngineEvent {
    fn source(&self) -> &str {
        match self {
            Self::LoadStart { current_src }
            | Self::LoadedData { current_src }
            | Self::CanPlay { current_src }
            | Self::Playing { current_src }
            | Self::Pause { current_src }
            | Self::Waiting { current_src }
            | Self::Emptied { current_src }
            | Self::Ended { current_src }
            | Self::TimeUpdate { current_src, .. }
            | Self::DurationChange { current_src, .. }
            | Self::Error { current_src, .. } => current_src,
        }
    }
}

fn same_source(left: &str, right: &str) -> bool {
    left.trim() == right.trim()
}
