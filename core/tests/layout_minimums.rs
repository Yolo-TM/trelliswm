// Ported from Trellis test/layout-minimums.test.ts (@55bb3f2b), LicenseRef-Danfessler-NonCommercial-1.0.
//! Minimum sizes and local scaling: minimums hold in each group's own layout space; a group whose
//! children can't fit is laid out at its natural size and scaled down into its slot.

mod common;
use common::*;
use fractal_core::tree::layout_rects;
use fractal_core::Node;

fn raw_row(id: &str, children: Vec<Node>, weights: &[f64]) -> Node {
    raw_split(fractal_core::Axis::X, id, children, weights)
}
fn raw_column(id: &str, children: Vec<Node>, weights: &[f64]) -> Node {
    raw_split(fractal_core::Axis::Y, id, children, weights)
}
fn metrics() -> Metrics {
    Metrics::new(1000.0, 600.0, 100.0, 50.0)
}

#[test]
fn without_metrics_follows_the_weights_exactly() {
    let e = layout_rects(Some(&raw_row("r", vec![panel("a"), panel("b")], &[1.0, 3.0])), None);
    close(e["a"].rect.w, 0.25, 6);
    close(e["b"].rect.w, 0.75, 6);
}

#[test]
fn with_room_to_spare_follows_the_weights_exactly() {
    let m = metrics();
    let e = layout_rects(Some(&raw_row("r", vec![panel("a"), panel("b")], &[1.0, 3.0])), Some(&m));
    close(px_rect(&e, "a", &m).2, 250.0, 6);
    close(px_rect(&e, "b", &m).2, 750.0, 6);
}

#[test]
fn raises_a_child_below_its_minimum_taking_space_in_proportion() {
    let m = metrics();
    let root = raw_row("r", vec![panel("a"), panel("b"), panel("c")], &[0.02, 0.245, 0.735]);
    let e = layout_rects(Some(&root), Some(&m));
    close(px_rect(&e, "a", &m).2, 100.0, 6);
    close(px_rect(&e, "b", &m).2, 225.0, 6);
    close(px_rect(&e, "c", &m).2, 675.0, 6);
    close(px_rect(&e, "a", &m).0 + px_rect(&e, "a", &m).2, px_rect(&e, "b", &m).0, 6);
    close(px_rect(&e, "c", &m).0 + px_rect(&e, "c", &m).2, 1000.0, 6);
}

#[test]
fn applies_minimums_inside_nested_groups() {
    let m = metrics();
    let right = raw_column("col", vec![panel("t"), panel("u"), panel("v")], &[0.02, 0.49, 0.49]);
    let e = layout_rects(Some(&raw_row("r", vec![panel("a"), right], &[])), Some(&m));
    close(px_rect(&e, "t", &m).3, 50.0, 6);
    close(px_rect(&e, "u", &m).3, 275.0, 6);
    close(px_rect(&e, "v", &m).3, 275.0, 6);
}

#[test]
fn scales_a_group_whose_children_cant_fit() {
    let m = metrics();
    let ids: Vec<String> = (0..20).map(|i| format!("p{i}")).collect();
    let e = layout_rects(Some(&raw_row("r", ids.iter().map(|id| panel(id)).collect(), &[])), Some(&m));
    for id in &ids {
        close(px_rect(&e, id, &m).2, 50.0, 6);
        close(px_rect(&e, id, &m).3, 600.0, 6);
        close(e[id.as_str()].scale.unwrap(), 0.5, 6);
    }
    close(e["r"].scale.unwrap_or(1.0), 1.0, 6);
}

#[test]
fn chooses_the_tighter_direction_and_fills_the_slot() {
    let m = Metrics::new(200.0, 600.0, 100.0, 50.0);
    let e = layout_rects(Some(&raw_row("r", vec![panel("a"), panel("b"), panel("c")], &[])), Some(&m));
    let s = 200.0 / 300.0;
    for id in ["a", "b", "c"] {
        close(e[id].scale.unwrap(), s, 6);
        close(px_rect(&e, id, &m).2, 100.0 * s, 6);
        close(px_rect(&e, id, &m).3, 600.0, 6);
    }
}

#[test]
fn scales_only_the_cramped_group() {
    let m = metrics();
    let inner = raw_row("inner", (0..10).map(|i| panel(&format!("q{i}"))).collect(), &[]);
    let e = layout_rects(Some(&raw_row("r", vec![panel("a"), inner], &[])), Some(&m));
    close(px_rect(&e, "a", &m).2, 500.0, 6);
    close(e["a"].scale.unwrap_or(1.0), 1.0, 6);
    close(px_rect(&e, "inner", &m).2, 500.0, 6);
    for i in 0..10 {
        let id = format!("q{i}");
        close(px_rect(&e, &id, &m).2, 50.0, 6);
        close(e[id.as_str()].scale.unwrap(), 0.5, 6);
    }
}

#[test]
fn compounds_scales_for_nested_cramped_groups() {
    let m = metrics();
    let deepest = raw_row("deepest", (0..4).map(|i| panel(&format!("d{i}"))).collect(), &[]);
    let mut children: Vec<Node> = (0..9).map(|i| panel(&format!("q{i}"))).collect();
    children.push(deepest);
    let inner = raw_row("inner", children, &[]);
    let e = layout_rects(Some(&raw_row("r", vec![panel("a"), inner], &[])), Some(&m));
    close(e["q0"].scale.unwrap(), 0.5, 6);
    close(e["d0"].scale.unwrap(), 0.125, 6);
    close(px_rect(&e, "d0", &m).2, 12.5, 6);
}

#[test]
fn scales_the_whole_layout_when_the_screen_is_too_small() {
    let m = Metrics::new(150.0, 600.0, 100.0, 50.0);
    let e = layout_rects(Some(&raw_row("r", vec![panel("a"), panel("b")], &[])), Some(&m));
    close(e["a"].scale.unwrap(), 0.75, 6);
    close(px_rect(&e, "a", &m).2, 75.0, 6);
    close(px_rect(&e, "b", &m).2, 75.0, 6);
}

#[test]
fn exposes_each_splits_effective_proportions() {
    let m = metrics();
    let root = raw_row("r", vec![panel("a"), panel("b"), panel("c")], &[0.02, 0.245, 0.735]);
    let e = layout_rects(Some(&root), Some(&m));
    let split = e["r"].node.as_split().unwrap();
    close(split.weights[0], 0.1, 6);
    close(split.weights[1], 0.225, 6);
    close(split.weights[2], 0.675, 6);
}

#[test]
fn leaves_the_documents_own_weights_untouched() {
    let root = raw_row("r", vec![panel("a"), panel("b")], &[0.02, 0.98]);
    layout_rects(Some(&root), Some(&metrics()));
    assert_eq!(root.as_split().unwrap().weights, vec![0.02, 0.98]);
}
