// Partly derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

//! Device-independent gesture recognition. The KWin shim feeds raw touchpad pinch updates,
//! touchscreen points and wheel deltas; these turn them into camera zoom/pan steps and taps.

use std::collections::BTreeMap;

use crate::geom::Point;

/// One camera step: multiply the camera size by `factor` around `pivot`, then pan by `pan`
/// (all in screen px; the engine converts to viewport fractions).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomStep {
    pub factor: f64,
    pub pivot: Point,
    pub pan: Point,
}

/// Whether a wheel event came from a notched mouse wheel rather than a smooth touchpad scroll.
/// A wheel sends whole notches (120ths, or ~15° steps); touchpads send small fractional deltas.
pub fn is_notched_wheel(dx: f64, dy: f64, discrete: bool) -> bool {
    if discrete {
        return true;
    }
    let d = if dy.abs() >= dx.abs() { dy } else { dx };
    d.abs() >= 40.0 && d.fract() == 0.0
}

/// Touchpad pinch: libinput reports the scale relative to the start of the gesture and the
/// centroid's motion per update. Spreading the fingers (scale > 1) zooms in.
#[derive(Clone, Debug, Default)]
pub struct TouchpadPinch {
    last_scale: f64,
    active: bool,
}

impl TouchpadPinch {
    pub fn begin(&mut self) {
        self.last_scale = 1.0;
        self.active = true;
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn update(&mut self, scale: f64, delta: Point, pointer: Point) -> Option<ZoomStep> {
        if !self.active || scale <= 0.0 {
            return None;
        }
        let factor = self.last_scale / scale;
        self.last_scale = scale;
        Some(ZoomStep { factor, pivot: pointer, pan: delta })
    }

    pub fn end(&mut self) -> bool {
        std::mem::take(&mut self.active)
    }
}

/// Touchscreen gestures with `fingers` or more fingers: pinch to zoom around the centroid,
/// drag to pan. Fewer fingers stay with the apps.
#[derive(Clone, Debug)]
pub struct TouchGesture {
    pub fingers: usize,
    points: BTreeMap<i32, Point>,
    last: Option<(f64, Point)>,
    active: bool,
}

impl TouchGesture {
    pub fn new(fingers: usize) -> Self {
        Self { fingers: fingers.max(2), points: BTreeMap::new(), last: None, active: false }
    }

    /// Whether a camera gesture owns the touch points (the shim then swallows them).
    pub fn active(&self) -> bool {
        self.active
    }

    fn spread(&self) -> (f64, Point) {
        let n = self.points.len() as f64;
        let c = self.points.values().fold(Point::default(), |a, p| Point::new(a.x + p.x / n, a.y + p.y / n));
        let d = self.points.values().map(|p| f64::hypot(p.x - c.x, p.y - c.y)).sum::<f64>() / n;
        (d, c)
    }

    /// Returns true when this touch starts a camera gesture (enough fingers are down).
    pub fn down(&mut self, id: i32, at: Point) -> bool {
        self.points.insert(id, at);
        if self.points.len() >= self.fingers && !self.active {
            self.active = true;
            self.last = Some(self.spread());
            return true;
        }
        if self.active {
            self.last = Some(self.spread());
        }
        false
    }

    pub fn motion(&mut self, id: i32, at: Point) -> Option<ZoomStep> {
        if !self.points.contains_key(&id) {
            return None;
        }
        self.points.insert(id, at);
        if !self.active {
            return None;
        }
        let (distance, centre) = self.spread();
        let (last_distance, last_centre) = self.last.replace((distance, centre))?;
        Some(ZoomStep {
            factor: last_distance.max(1.0) / distance.max(1.0),
            pivot: centre,
            pan: Point::new(centre.x - last_centre.x, centre.y - last_centre.y),
        })
    }

    /// Returns true when lifting this finger ends a camera gesture (time to snap).
    pub fn up(&mut self, id: i32) -> bool {
        self.points.remove(&id);
        if self.active && self.points.len() < self.fingers {
            // The gesture ends on the first lift; the remaining fingers stay swallowed until up.
            self.active = false;
            self.last = None;
            return true;
        }
        if self.active {
            self.last = Some(self.spread());
        }
        false
    }

    pub fn cancel(&mut self) -> bool {
        self.points.clear();
        self.last = None;
        std::mem::take(&mut self.active)
    }

    pub fn touching(&self) -> usize {
        self.points.len()
    }
}

/// Taps and double taps, for tapping collapsed tiles and double-tapping title bars by touch.
#[derive(Clone, Debug, Default)]
pub struct TapDetector {
    down: Option<(i32, Point, f64)>,
    last_tap: Option<(Point, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    Single,
    Double,
}

const TAP_SLOP_PX: f64 = 12.0;
const TAP_MS: f64 = 300.0;
const DOUBLE_TAP_MS: f64 = 400.0;
const DOUBLE_TAP_SLOP_PX: f64 = 40.0;

impl TapDetector {
    pub fn down(&mut self, id: i32, at: Point, now_ms: f64) {
        self.down = Some((id, at, now_ms));
    }

    pub fn motion(&mut self, id: i32, at: Point) {
        if let Some((down_id, start, _)) = self.down {
            if down_id == id && f64::hypot(at.x - start.x, at.y - start.y) > TAP_SLOP_PX {
                self.down = None;
            }
        }
    }

    pub fn cancel(&mut self) {
        self.down = None;
    }

    pub fn up(&mut self, id: i32, now_ms: f64) -> Option<(Tap, Point)> {
        let (down_id, at, started) = self.down.take()?;
        if down_id != id || now_ms - started > TAP_MS {
            return None;
        }
        if let Some((last, when)) = self.last_tap.take() {
            if now_ms - when <= DOUBLE_TAP_MS && f64::hypot(at.x - last.x, at.y - last.y) <= DOUBLE_TAP_SLOP_PX {
                return Some((Tap::Double, at));
            }
        }
        self.last_tap = Some((at, now_ms));
        Some((Tap::Single, at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notched_wheels_are_told_apart_from_touchpads() {
        assert!(is_notched_wheel(0.0, 120.0, false));
        assert!(is_notched_wheel(0.0, 3.0, true));
        assert!(!is_notched_wheel(0.0, 4.5, false));
        assert!(!is_notched_wheel(0.0, 12.0, false));
    }

    #[test]
    fn touchpad_pinch_reports_relative_factors() {
        let mut p = TouchpadPinch::default();
        assert!(p.update(1.5, Point::default(), Point::default()).is_none());
        p.begin();
        let s = p.update(2.0, Point::new(3.0, 0.0), Point::new(10.0, 10.0)).unwrap();
        assert_eq!(s.factor, 0.5, "spreading zooms in: the camera shrinks");
        let s = p.update(1.0, Point::default(), Point::default()).unwrap();
        assert_eq!(s.factor, 2.0);
        assert!(p.end());
        assert!(!p.end());
    }

    #[test]
    fn three_finger_pinch_zooms_around_the_centroid() {
        let mut g = TouchGesture::new(3);
        assert!(!g.down(1, Point::new(100.0, 100.0)));
        assert!(!g.down(2, Point::new(200.0, 100.0)));
        assert!(g.motion(1, Point::new(100.0, 100.0)).is_none(), "two fingers stay with the app");
        assert!(g.down(3, Point::new(150.0, 200.0)));
        assert!(g.active());
        // Spread all three away from the centroid by 2x.
        g.motion(1, Point::new(50.0, 33.3333333));
        g.motion(2, Point::new(250.0, 33.3333333));
        let step = g.motion(3, Point::new(150.0, 333.3333333)).unwrap();
        assert!(step.factor < 1.0, "spreading zooms in");
        assert!(g.up(1), "the first lift ends the gesture");
        assert!(!g.active());
        assert!(!g.up(2));
    }

    #[test]
    fn three_finger_drag_pans() {
        let mut g = TouchGesture::new(3);
        for (i, x) in [0.0, 50.0, 100.0].into_iter().enumerate() {
            g.down(i as i32, Point::new(x, 0.0));
        }
        let mut last = None;
        for (i, x) in [0.0, 50.0, 100.0].into_iter().enumerate() {
            last = g.motion(i as i32, Point::new(x + 30.0, 0.0));
        }
        // After all three moved, the centroid moved 30 px in total.
        let total: f64 = last.map(|s| s.pan.x).unwrap();
        assert!(total > 0.0);
    }

    #[test]
    fn taps_and_double_taps() {
        let mut t = TapDetector::default();
        t.down(0, Point::new(10.0, 10.0), 0.0);
        assert_eq!(t.up(0, 100.0), Some((Tap::Single, Point::new(10.0, 10.0))));
        t.down(0, Point::new(12.0, 11.0), 200.0);
        assert_eq!(t.up(0, 260.0).map(|t| t.0), Some(Tap::Double));
        t.down(0, Point::new(10.0, 10.0), 1000.0);
        t.motion(0, Point::new(60.0, 10.0));
        assert_eq!(t.up(0, 1050.0), None, "a drag is not a tap");
    }
}
