//! Two fingers on a touchpad. Slint moves a list just as far as they go. Here it goes further and
//! glides on when they lift. The numbers were fitted to Firefox.

use slint::LogicalPosition;
use std::time::Instant;

/// How far the list goes for each pixel of the fingers.
const REACH: f32 = 4.0;
/// How far it glides on for each pixel per second of its speed.
const GLIDE: f32 = 0.475;
/// If they lift this long after the last move, in seconds, the fingers had stopped.
const STOPPED: f32 = 0.08;

#[derive(Clone, Copy, Default)]
pub struct Swipe {
    pub at: LogicalPosition, // of the pointer
    speed: f32,              // of the list, in pixels per second
    last: Option<Instant>,
    glides: bool,
}

impl Swipe {
    fn since(&self, now: Instant) -> f32 { self.last.map_or(f32::MAX, |last| (now - last).as_secs_f32()) }

    /// The fingers moved. Tells how far the list goes.
    pub fn moved(&mut self, by: f32, now: Instant) -> f32 {
        let (by, since) = (by * REACH, self.since(now));
        self.speed = if since < STOPPED { self.speed * 0.7 + by / since.max(0.004) * 0.3 } else { 0.0 };
        (self.last, self.glides) = (Some(now), false);
        by
    }

    /// The fingers lifted. Tells whether the list glides on.
    pub fn lifted(&mut self, now: Instant) -> bool {
        self.glides = self.since(now) < STOPPED && self.speed.abs() > 100.0;
        self.last = Some(now);
        self.glides
    }

    /// How far the list has glided since the last time, if it does.
    pub fn glided(&mut self, now: Instant) -> Option<f32> {
        if !self.glides { return None; }
        let before = self.speed;
        self.speed *= (-self.since(now) / GLIDE).exp();
        (self.last, self.glides) = (Some(now), self.speed.abs() > 10.0);
        Some((before - self.speed) * GLIDE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Moves the fingers up by 5 pixels every 10 ms, so the list with 2000 pixels per second. They lift `wait` ms later.
    fn flick(wait: u64) -> (Swipe, Instant, bool) {
        let (mut swipe, mut now) = (Swipe::default(), Instant::now());
        for _ in 0..20 { now += Duration::from_millis(10); assert_eq!(swipe.moved(-5.0, now), -20.0); }
        now += Duration::from_millis(wait);
        let glides = swipe.lifted(now);
        (swipe, now, glides)
    }

    #[test]
    fn it_glides_as_far_on_every_screen() {
        for picture in [4, 7, 17, 60] { // ms
            let (mut swipe, mut now, glides) = flick(10);
            assert!(glides);
            let (mut way, mut steps) = (0.0, 0);
            loop { now += Duration::from_millis(picture); let Some(by) = swipe.glided(now) else { break }; assert!(by < 0.0); way += by; steps += 1; }
            assert!((-950.0..-930.0).contains(&way), "{way}");
            assert!((2000..3000).contains(&(steps * picture)), "{steps} steps of {picture} ms");
        }
    }

    #[test]
    fn it_stays_where_the_fingers_stop() {
        let (mut swipe, now, glides) = flick(100);
        assert!(!glides);
        assert_eq!(swipe.glided(now + Duration::from_millis(10)), None);
    }
}
