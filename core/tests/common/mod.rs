// Test helpers ported from Trellis's test suite (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0.
#![allow(dead_code)]

use std::collections::HashMap;

use fractal_core::tree::{find_node, layout_rects, Entries, LayoutMetrics};
use fractal_core::{Axis, Node, PanelNode, StageNode};

pub fn panel(id: &str) -> Node {
    Node::panel(id, &[id])
}

pub fn panel_views(id: &str, views: &[&str]) -> PanelNode {
    PanelNode { id: id.into(), views: views.iter().map(|v| v.to_string()).collect(), selected: views[0].into() }
}

/// A split with weights normalized to sum to 1 (or equal weights when `weights` is empty).
pub fn split(axis: Axis, id: &str, children: Vec<Node>, weights: &[f64]) -> Node {
    let weights: Vec<f64> = if weights.is_empty() { vec![1.0; children.len()] } else { weights.to_vec() };
    let total: f64 = weights.iter().sum();
    Node::split(id, axis, &weights.iter().map(|w| w / total).collect::<Vec<_>>(), children)
}

/// A split with the given weights, unnormalized.
pub fn raw_split(axis: Axis, id: &str, children: Vec<Node>, weights: &[f64]) -> Node {
    let weights = if weights.is_empty() { vec![1.0; children.len()] } else { weights.to_vec() };
    Node::split(id, axis, &weights, children)
}

pub fn row(id: &str, children: Vec<Node>, weights: &[f64]) -> Node {
    split(Axis::X, id, children, weights)
}

pub fn column(id: &str, children: Vec<Node>, weights: &[f64]) -> Node {
    split(Axis::Y, id, children, weights)
}

pub fn stage(id: &str, child: Option<Node>) -> Node {
    Node::Stage(StageNode { id: id.into(), child: child.map(Box::new) })
}

/// Metrics with per-node minimums in a map, else a default per axis (an empty stage gets 120).
pub struct Metrics {
    pub width: f64,
    pub height: f64,
    pub min_x: f64,
    pub min_y: f64,
    pub mins: HashMap<String, f64>,
    pub empty_stage: Option<f64>,
    /// When set, y minimums are the x minimum (or map entry) times this.
    pub y_factor: Option<f64>,
}

impl Metrics {
    pub fn new(width: f64, height: f64, min_x: f64, min_y: f64) -> Self {
        Self { width, height, min_x, min_y, mins: HashMap::new(), empty_stage: None, y_factor: None }
    }
}

impl LayoutMetrics for Metrics {
    fn width(&self) -> f64 {
        self.width
    }
    fn height(&self) -> f64 {
        self.height
    }
    fn min(&self, node: &Node, axis: Axis) -> f64 {
        if let Some(f) = self.y_factor {
            let base = self.mins.get(node.id()).copied().unwrap_or(self.min_x);
            return if axis == Axis::X { base } else { base * f };
        }
        if let Some(m) = self.mins.get(node.id()) {
            return *m;
        }
        if let (Some(m), Node::Stage(StageNode { child: None, .. })) = (self.empty_stage, node) {
            return m;
        }
        if axis == Axis::X { self.min_x } else { self.min_y }
    }
}

pub fn close(a: f64, b: f64, digits: i32) {
    let tolerance = 10f64.powi(-digits) / 2.0;
    assert!((a - b).abs() < tolerance, "expected {a} to be close to {b}");
}

pub fn px_rect(e: &Entries, id: &str, m: &dyn LayoutMetrics) -> (f64, f64, f64, f64) {
    let r = e[id].rect;
    (r.x * m.width(), r.y * m.height(), r.w * m.width(), r.h * m.height())
}

pub fn px(m: &dyn LayoutMetrics, axis: Axis) -> f64 {
    if axis == Axis::X { m.width() } else { m.height() }
}

/// A split's divider positions in pixels, outer edges included.
pub fn bounds(root: &Node, m: &dyn LayoutMetrics, id: &str) -> Vec<f64> {
    let e = layout_rects(Some(root), Some(m));
    let Some(Node::Split(node)) = find_node(Some(root), id) else { panic!("no split {id}") };
    let r = e[id].rect;
    let (pos, size) = if node.axis == Axis::X { (r.x, r.w) } else { (r.y, r.h) };
    let mut out = vec![pos];
    for c in &node.children[1..] {
        let cr = e[c.id()].rect;
        out.push(if node.axis == Axis::X { cr.x } else { cr.y });
    }
    out.push(pos + size);
    out.iter().map(|v| ((v * px(m, node.axis)) * 1e6).round() / 1e6).collect()
}

/// Mulberry32, the same seeded generator the upstream tests use.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}
