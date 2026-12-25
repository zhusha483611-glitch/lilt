#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SleepTimerMode {
    Timer,
    SongEnd,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SleepTimerState {
    pub mode: Option<SleepTimerMode>,
    pub end_at_ms: Option<f64>,
    pub remaining_seconds: f64,
}

impl SleepTimerState {
    pub fn start_timer(self, now_ms: f64, seconds: f64) -> Self {
        let remaining_seconds = seconds.round().max(60.0);
        Self {
            mode: Some(SleepTimerMode::Timer),
            end_at_ms: Some(now_ms + remaining_seconds * 1_000.0),
            remaining_seconds,
        }
    }

    pub fn countdown_at(self, now_ms: f64) -> f64 {
        let Some(end_at_ms) = self.end_at_ms else {
            return 0.0;
        };

        ((end_at_ms - now_ms) / 1_000.0).ceil().max(0.0)
    }

    pub fn stop_after_current_song(self) -> Self {
        Self {
            mode: Some(SleepTimerMode::SongEnd),
            end_at_ms: None,
            remaining_seconds: 0.0,
        }
    }

    pub fn stops_after_song_end(self) -> bool {
        self.mode == Some(SleepTimerMode::SongEnd)
    }

    pub fn stop(self) -> Self {
        Self::default()
    }
}
