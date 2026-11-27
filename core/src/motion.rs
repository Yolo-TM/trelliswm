// Derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

//! Spring and tween motion for the camera and layout changes. Deterministic: driven by `step`.

use std::collections::HashMap;

use crate::geom::Rect;

pub const SPRING_STIFFNESS: f64 = 210.0;
pub const SPRING_DAMPING: f64 = 29.0;
pub const SPRING_MAX_STEP: f64 = 0.032;
pub const SPRING_EPSILON: f64 = 0.0001;
/// One layout motion for every split, dock and close.
pub const LAYOUT_MS: f64 = 460.0;
pub const PICKUP_MS: f64 = 280.0;
pub const APPEAR_MS: f64 = 220.0;
pub const DOCK_HIDE_MS: f64 = 300.0;
pub const DOCK_RESTORE_MS: f64 = 380.0;

pub fn ease_out_quint(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(5)
}

/// A critically-damped-ish spring over a rect.
#[derive(Clone, Debug, PartialEq)]
pub struct RectSpring {
    pub value: Rect,
    pub target: Rect,
    pub velocity: Rect,
}

impl RectSpring {
    pub fn new(initial: Rect) -> Self {
        Self { value: initial, target: initial, velocity: Rect::default() }
    }

    pub fn moving(&self) -> bool {
        !self.value.same(&self.target, 1e-9) || !self.velocity.same(&Rect::default(), 1e-9)
    }

    /// Advance by `dt` seconds. Returns true while still moving.
    pub fn step(&mut self, dt: f64) -> bool {
        let dt = if dt > 0.0 { dt } else { 0.016 }.min(SPRING_MAX_STEP);
        let mut error = 0.0;
        let (mut v, mut x, t) = (to_array(&self.velocity), to_array(&self.value), to_array(&self.target));
        for i in 0..4 {
            v[i] += ((t[i] - x[i]) * SPRING_STIFFNESS - v[i] * SPRING_DAMPING) * dt;
            x[i] += v[i] * dt;
            error += (t[i] - x[i]).abs() + v[i].abs() * 0.1;
        }
        self.velocity = from_array(v);
        self.value = from_array(x);
        if error <= SPRING_EPSILON {
            self.finish();
            return false;
        }
        true
    }

    pub fn finish(&mut self) {
        self.value = self.target;
        self.velocity = Rect::default();
    }

    pub fn jump(&mut self, rect: Rect) {
        self.target = rect;
        self.finish();
    }
}

fn to_array(r: &Rect) -> [f64; 4] {
    [r.x, r.y, r.w, r.h]
}

fn from_array(a: [f64; 4]) -> Rect {
    Rect::new(a[0], a[1], a[2], a[3])
}

/// Per-element transitions from a captured rect to a live target.
#[derive(Clone, Debug, Default)]
pub struct LayoutTween {
    from: HashMap<String, Rect>,
    elapsed: f64,
    duration: f64,
    pub progress: f64,
}

impl LayoutTween {
    pub fn begin(&mut self, from: HashMap<String, Rect>, duration_ms: f64) {
        self.progress = if from.is_empty() { 1.0 } else { 0.0 };
        self.from = from;
        self.elapsed = 0.0;
        self.duration = duration_ms;
    }

    /// Advance by `dt_ms`. Returns true while still animating.
    pub fn step(&mut self, dt_ms: f64) -> bool {
        if !self.active() {
            return false;
        }
        self.elapsed += dt_ms;
        let t = if self.duration > 0.0 { self.elapsed / self.duration } else { 1.0 };
        self.progress = ease_out_quint(t);
        if t >= 1.0 {
            self.stop();
        }
        self.active()
    }

    pub fn stop(&mut self) {
        self.progress = 1.0;
        self.from.clear();
    }

    pub fn active(&self) -> bool {
        self.progress < 1.0
    }

    pub fn apply(&self, id: &str, target: Rect) -> Rect {
        match self.from.get(id) {
            Some(from) if self.active() => from.lerp(&target, self.progress),
            _ => target,
        }
    }
}

/// A CSS cubic-bezier timing function, for animations driven per frame.
pub fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64) -> impl Fn(f64) -> f64 {
    let sample = |a: f64, b: f64, t: f64| ((1.0 - 3.0 * b + 3.0 * a) * t + (3.0 * b - 6.0 * a)) * t * t + 3.0 * a * t;
    move |x: f64| {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let (mut lo, mut hi, mut t) = (0.0, 1.0, x);
        for _ in 0..24 {
            let v = sample(x1, x2, t);
            if (v - x).abs() < 1e-5 {
                break;
            }
            if v < x {
                lo = t;
            } else {
                hi = t;
            }
            t = (lo + hi) / 2.0;
        }
        sample(y1, y2, t)
    }
}

/// The minimize/restore curve.
pub fn dock_ease(t: f64) -> f64 {
    cubic_bezier(0.2, 0.75, 0.2, 1.0)(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles_on_its_target() {
        let mut s = RectSpring::new(Rect::new(0.0, 0.0, 1.0, 1.0));
        s.target = Rect::new(0.5, 0.0, 0.5, 0.5);
        let mut frames = 0;
        while s.step(1.0 / 60.0) {
            frames += 1;
            assert!(frames < 600, "spring never settled");
        }
        assert_eq!(s.value, s.target);
        assert!(!s.moving());
    }

    #[test]
    fn tween_eases_out_over_the_layout_duration() {
        let mut t = LayoutTween::default();
        t.begin(HashMap::from([("a".to_string(), Rect::new(0.0, 0.0, 10.0, 10.0))]), LAYOUT_MS);
        let target = Rect::new(100.0, 0.0, 10.0, 10.0);
        assert_eq!(t.apply("a", target).x, 0.0);
        t.step(LAYOUT_MS / 2.0);
        assert!(t.apply("a", target).x > 90.0, "ease-out is mostly done at half time");
        assert!(!t.step(LAYOUT_MS));
        assert_eq!(t.apply("a", target), target);
    }

    #[test]
    fn bezier_hits_its_ends_and_is_monotonic() {
        let mut last = 0.0;
        for i in 0..=20 {
            let v = dock_ease(i as f64 / 20.0);
            assert!(v >= last - 1e-9);
            last = v;
        }
        assert_eq!(dock_ease(0.0), 0.0);
        assert_eq!(dock_ease(1.0), 1.0);
    }
}
