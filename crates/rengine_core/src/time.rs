//! Frame timing shared by the app scheduler and game code.

use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Time {
    started: Instant,
    last: Instant,
    frame: u64,
    delta: f32,
    elapsed: f32,
}

impl Default for Time {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last: now,
            frame: 0,
            delta: 0.0,
            elapsed: 0.0,
        }
    }
}

impl Time {
    /// Call once at the start of every frame.
    pub fn advance(&mut self) {
        let now = Instant::now();
        self.delta = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        self.elapsed = now.duration_since(self.started).as_secs_f32();
        self.frame += 1;
    }

    /// Override delta — useful for fixed-step tests and replays.
    pub fn set_delta(&mut self, delta: Duration) {
        self.delta = delta.as_secs_f32();
    }

    pub fn delta_seconds(&self) -> f32 {
        self.delta
    }

    pub fn elapsed_seconds(&self) -> f32 {
        self.elapsed
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Caps delta to avoid explosive physics steps after a stall or breakpoint.
    pub fn delta_capped(&self, max_seconds: f32) -> f32 {
        self.delta.min(max_seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::Time;
    use std::time::Duration;

    #[test]
    fn frame_counter_and_manual_delta() {
        let mut time = Time::default();
        time.advance();
        time.set_delta(Duration::from_millis(16));
        assert_eq!(time.frame(), 1);
        assert_eq!(time.delta_seconds(), 0.016);
        assert_eq!(time.delta_capped(0.01), 0.01);
    }
}
