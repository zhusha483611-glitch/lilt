const CURRENT_TIME_THROTTLE_MS: f64 = 250.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaybackProgress {
    pub current_time: f64,
    pub duration: f64,
    last_update_time_ms: f64,
}

impl PlaybackProgress {
    pub fn set_current_time(&mut self, current_time: f64, now_ms: f64) -> bool {
        if now_ms - self.last_update_time_ms < CURRENT_TIME_THROTTLE_MS {
            return false;
        }
        self.last_update_time_ms = now_ms;
        self.current_time = current_time;
        true
    }

    pub fn set_duration(&mut self, duration: f64) {
        self.duration = duration;
    }

    pub fn set_progress(&mut self, current_time: f64, duration: f64, now_ms: f64) {
        self.last_update_time_ms = now_ms;
        self.current_time = current_time;
        self.duration = duration;
    }

    pub fn reset(&mut self, current_time: Option<f64>, duration: Option<f64>) {
        self.last_update_time_ms = 0.0;
        self.current_time = current_time.unwrap_or(0.0);
        self.duration = duration.unwrap_or(0.0);
    }
}
