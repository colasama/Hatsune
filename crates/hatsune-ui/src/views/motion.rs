//! Frame-rate independent motion. Everything eases towards a target that may change at any
//! time, so animations are interruptible by construction.

use std::time::Instant;

/// How quickly a value follows its target.
#[derive(Debug, Clone, Copy)]
pub struct Follow(f32);

/// Caret glide: settles in about 80 ms, below the interval between keystrokes.
pub const CARET: Follow = Follow(38.0);
/// Programmatic scrolling.
pub const SCROLL: Follow = Follow(17.0);
/// Panels, overlays, and fades.
pub const PANEL: Follow = Follow(20.0);

impl Follow {
    /// Advance `value` towards `target`; snaps once closer than `eps`.
    /// Returns `true` while still moving.
    pub fn step(self, value: &mut f32, target: f32, dt: f32, eps: f32) -> bool {
        let gap = target - *value;
        if gap.abs() <= eps {
            *value = target;
            return false;
        }
        *value += gap * (1.0 - (-self.0 * dt).exp());
        true
    }
}

/// Measures time between frames.
#[derive(Debug, Default)]
pub struct Clock {
    last: Option<Instant>,
}

impl Clock {
    /// Seconds since the previous frame, assuming 60 Hz after an idle period.
    pub fn tick(&mut self, now: Instant) -> f32 {
        let dt = self
            .last
            .map_or(1.0, |last| now.duration_since(last).as_secs_f32());
        self.last = Some(now);
        if dt > 0.05 { 1.0 / 60.0 } else { dt }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_and_settles_at_any_frame_rate() {
        for hz in [30.0, 60.0, 120.0] {
            let mut v = 0.0;
            let mut t = 0.0;
            while CARET.step(&mut v, 100.0, 1.0 / hz, 0.3) {
                t += 1.0 / hz;
            }
            assert_eq!(v, 100.0);
            assert!(t < 0.2, "{hz} Hz took {t}s");
        }
    }
}
