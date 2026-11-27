//! Layout and navigation core for kwin-fractal. Pure logic, no KWin or Qt.
//!
//! Ported from Trellis (github.com/DanFessler/trellis), LicenseRef-Danfessler-NonCommercial-1.0.
//! Private, non-commercial use only.

mod ffi;
pub mod document;
pub mod engine;
pub mod geom;
pub mod gestures;
pub mod ids;
pub mod motion;
pub mod navigation;
pub mod resize;
pub mod spatial;
pub mod tree;
pub mod types;

pub use geom::{Point, Rect};
pub use types::*;
