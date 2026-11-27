// Derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

use serde::{Deserialize, Serialize};

/// A rectangle. In the document, rects are fractions of their container (0–1).
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub const UNIT: Rect = Rect::new(0.0, 0.0, 1.0, 1.0);

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn centre(&self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }

    pub fn lerp(&self, to: &Rect, t: f64) -> Rect {
        Rect::new(
            self.x + (to.x - self.x) * t,
            self.y + (to.y - self.y) * t,
            self.w + (to.w - self.w) * t,
            self.h + (to.h - self.h) * t,
        )
    }

    pub fn same(&self, other: &Rect, epsilon: f64) -> bool {
        (self.x - other.x).abs() < epsilon
            && (self.y - other.y).abs() < epsilon
            && (self.w - other.w).abs() < epsilon
            && (self.h - other.h).abs() < epsilon
    }

    /// Maps a rect given in fractions of `self` to absolute coordinates.
    pub fn map(&self, fraction: &Rect) -> Rect {
        Rect::new(
            self.x + fraction.x * self.w,
            self.y + fraction.y * self.h,
            fraction.w * self.w,
            fraction.h * self.h,
        )
    }

    /// Inverse of [`Rect::map`] for a point.
    pub fn unmap_point(&self, p: Point) -> Point {
        Point::new((p.x - self.x) / self.w, (p.y - self.y) / self.h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_and_unmap_round_trip() {
        let area = Rect::new(10.0, 20.0, 200.0, 100.0);
        let r = area.map(&Rect::new(0.5, 0.5, 0.25, 0.5));
        assert_eq!(r, Rect::new(110.0, 70.0, 50.0, 50.0));
        assert_eq!(area.unmap_point(Point::new(110.0, 70.0)), Point::new(0.5, 0.5));
    }
}
