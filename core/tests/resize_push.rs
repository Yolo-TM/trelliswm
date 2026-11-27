// Ported from Trellis test/resize-push.test.ts (@55bb3f2b), LicenseRef-Danfessler-NonCommercial-1.0.
//! Dragging a divider pushes: past a neighbour's minimum it moves the next divider, and so on,
//! through parent groups, until the screen's edge. Everything that doesn't have to move stays put.

mod common;
use std::collections::HashMap;

use common::*;
use fractal_core::resize::drag_boundary;
use fractal_core::tree::{find_node, layout_rects, LayoutMetrics};
use fractal_core::{Axis, Node, SplitNode};

fn metrics_with(mins: &[(&str, f64)]) -> Metrics {
    let mut m = Metrics::new(1000.0, 600.0, 100.0, 50.0);
    m.empty_stage = Some(120.0);
    m.mins = mins.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    m
}

fn metrics() -> Metrics {
    metrics_with(&[])
}

fn axis_of(root: &Node, id: &str) -> Axis {
    find_node(Some(root), id).unwrap().as_split().unwrap().axis
}

/// Drag divider `index` of split `id` to `to` pixels, returning the new layout.
fn drag(root: &Node, m: &Metrics, id: &str, index: usize, to: f64) -> Node {
    let d = drag_boundary(root, m, id, index).unwrap();
    d.to(to / px(m, axis_of(root, id)))
}

fn abc() -> Node {
    row("r", vec![panel("a"), panel("b"), panel("c")], &[300.0, 300.0, 400.0])
}

#[test]
fn moves_only_the_divider_while_the_neighbour_has_room() {
    let m = metrics();
    assert_eq!(bounds(&drag(&abc(), &m, "r", 0, 350.0), &m, "r"), vec![0.0, 350.0, 600.0, 1000.0]);
}

#[test]
fn past_the_neighbours_minimum_pushes_the_next_divider() {
    let m = metrics();
    assert_eq!(bounds(&drag(&abc(), &m, "r", 0, 700.0), &m, "r"), vec![0.0, 700.0, 800.0, 1000.0]);
}

#[test]
fn stops_where_every_panel_ahead_is_at_its_minimum() {
    let m = metrics();
    assert_eq!(bounds(&drag(&abc(), &m, "r", 0, 950.0), &m, "r"), vec![0.0, 800.0, 900.0, 1000.0]);
    assert_eq!(bounds(&drag(&abc(), &m, "r", 1, 20.0), &m, "r"), vec![0.0, 100.0, 200.0, 1000.0]);
}

#[test]
fn pushes_the_other_way_too() {
    let m = metrics();
    assert_eq!(bounds(&drag(&abc(), &m, "r", 1, 150.0), &m, "r"), vec![0.0, 100.0, 200.0, 1000.0]);
    assert_eq!(bounds(&drag(&abc(), &m, "r", 1, 250.0), &m, "r"), vec![0.0, 150.0, 250.0, 1000.0]);
}

#[test]
fn reports_how_far_the_divider_can_go() {
    let m = metrics();
    let root = abc();
    let d = drag_boundary(&root, &m, "r", 0).unwrap();
    assert_eq!(d.axis, Axis::X);
    close(d.start * 1000.0, 300.0, 9);
    close(d.min * 1000.0, 100.0, 9);
    close(d.max * 1000.0, 800.0, 9);
}

#[test]
fn pushes_nearest_first() {
    let m = metrics();
    let four = row("r", vec![panel("a"), panel("b"), panel("c"), panel("d")], &[]);
    assert_eq!(bounds(&drag(&four, &m, "r", 0, 400.0), &m, "r"), vec![0.0, 400.0, 500.0, 750.0, 1000.0]);
    assert_eq!(bounds(&drag(&four, &m, "r", 0, 500.0), &m, "r"), vec![0.0, 500.0, 600.0, 750.0, 1000.0]);
    assert_eq!(bounds(&drag(&four, &m, "r", 0, 700.0), &m, "r"), vec![0.0, 700.0, 800.0, 900.0, 1000.0]);
}

#[test]
fn dragging_back_undoes_every_push() {
    let m = metrics();
    let root = abc();
    let d = drag_boundary(&root, &m, "r", 0).unwrap();
    d.to(0.9);
    d.to(0.7);
    assert_eq!(bounds(&d.to(d.start), &m, "r"), vec![0.0, 300.0, 600.0, 1000.0]);
}

#[test]
fn a_drag_from_a_pushed_layout_keeps_the_pushes() {
    let m = metrics();
    let pushed = drag(&abc(), &m, "r", 0, 700.0);
    assert_eq!(bounds(&drag(&pushed, &m, "r", 0, 300.0), &m, "r"), vec![0.0, 300.0, 800.0, 1000.0]);
}

#[test]
fn works_down_a_column() {
    let m = metrics();
    let col = column("col", vec![panel("a"), panel("b"), panel("c")], &[]);
    assert_eq!(bounds(&drag(&col, &m, "col", 0, 500.0), &m, "col"), vec![0.0, 500.0, 550.0, 600.0]);
}

/// A | [B C over D] | E
fn tree() -> Node {
    row(
        "r",
        vec![
            panel("A"),
            column("col", vec![row("inner", vec![panel("B"), panel("C")], &[]), panel("D")], &[]),
            panel("E"),
        ],
        &[1.0, 2.0, 1.0],
    )
}

#[test]
fn bubbles_up_through_the_parent() {
    let m = metrics();
    let t = drag(&tree(), &m, "inner", 0, 700.0);
    assert_eq!(bounds(&t, &m, "inner"), vec![250.0, 700.0, 800.0]);
    assert_eq!(bounds(&t, &m, "r"), vec![0.0, 250.0, 800.0, 1000.0]);
}

#[test]
fn stops_at_the_screen_edge() {
    let m = metrics();
    let root = tree();
    let d = drag_boundary(&root, &m, "inner", 0).unwrap();
    close(d.max * 1000.0, 800.0, 9);
    assert_eq!(bounds(&d.to(0.95), &m, "r"), vec![0.0, 250.0, 900.0, 1000.0]);
}

#[test]
fn bubbles_up_the_other_way() {
    let m = metrics();
    let t = drag(&tree(), &m, "inner", 0, 200.0);
    assert_eq!(bounds(&t, &m, "inner"), vec![100.0, 200.0, 750.0]);
    assert_eq!(bounds(&t, &m, "r"), vec![0.0, 100.0, 750.0, 1000.0]);
}

fn a_col(inner: &str, a: &str, b: &str, below: &str) -> Node {
    row(
        "r",
        vec![panel("A"), column("col", vec![row(inner, vec![panel(a), panel(b)], &[]), panel(below)], &[])],
        &[],
    )
}

#[test]
fn stops_at_the_edge_when_the_group_is_last() {
    let m = metrics();
    let t = a_col("inner", "B", "C", "D");
    let d = drag_boundary(&t, &m, "inner", 0).unwrap();
    close(d.max * 1000.0, 900.0, 9);
    assert_eq!(bounds(&d.to(0.99), &m, "inner"), vec![500.0, 900.0, 1000.0]);
}

#[test]
fn pushes_into_a_nested_row_nearest_first() {
    let m = metrics();
    let t = a_col("inner", "C1", "C2", "F");
    assert_eq!(bounds(&drag(&t, &m, "r", 0, 700.0), &m, "inner"), vec![700.0, 800.0, 1000.0]);
    close(drag_boundary(&t, &m, "r", 0).unwrap().max * 1000.0, 800.0, 9);
}

#[test]
fn a_group_cant_shrink_below_its_largest_minimum() {
    let t = a_col("inner", "C1", "C2", "F");
    close(drag_boundary(&t, &metrics_with(&[("F", 400.0)]), "r", 0).unwrap().max * 1000.0, 600.0, 9);
}

#[test]
fn only_the_panel_beside_the_divider_grows() {
    let m = metrics();
    let t = row(
        "r",
        vec![column("col", vec![row("inner", vec![panel("A1"), panel("A2")], &[]), panel("G")], &[]), panel("B")],
        &[],
    );
    let moved = drag(&t, &m, "r", 0, 700.0);
    assert_eq!(bounds(&moved, &m, "inner"), vec![0.0, 250.0, 700.0]);
    assert_eq!(bounds(&moved, &m, "r"), vec![0.0, 700.0, 1000.0]);
}

#[test]
fn an_empty_stage_keeps_its_own_minimum() {
    let m = metrics();
    let t = row("r", vec![panel("A"), stage("s", None), panel("C")], &[]);
    close(drag_boundary(&t, &m, "r", 0).unwrap().max * 1000.0, 1000.0 - 100.0 - 120.0, 9);
}

#[test]
fn a_stage_passes_pushes_through() {
    let m = metrics();
    let inner = column("sc", vec![row("sr", vec![panel("P"), panel("Q")], &[]), panel("R")], &[]);
    let t = row("r", vec![panel("A"), stage("s", Some(inner))], &[]);
    assert_eq!(bounds(&drag(&t, &m, "r", 0, 700.0), &m, "sr"), vec![700.0, 800.0, 1000.0]);
}

#[test]
fn returns_the_same_document_when_nothing_moves() {
    let m = metrics();
    let t = row("r", vec![panel("a"), panel("b")], &[]);
    let d = drag_boundary(&t, &m, "r", 0).unwrap();
    assert_eq!(d.to(d.start), t);
}

#[test]
fn keeps_weights_on_groups_the_drag_doesnt_change() {
    let m = metrics();
    let bottom = row("bottom", vec![panel("c"), panel("d"), panel("e")], &[0.02, 0.49, 0.49]);
    let t = column("col", vec![row("top", vec![panel("a"), panel("b")], &[]), bottom.clone()], &[]);
    let moved = drag(&t, &m, "top", 0, 700.0);
    assert_eq!(find_node(Some(&moved), "bottom"), Some(&bottom));
    assert_eq!(
        find_node(Some(&moved), "col").unwrap().as_split().unwrap().weights,
        t.as_split().unwrap().weights
    );
}

#[test]
fn never_changes_the_other_axis() {
    let m = metrics();
    let t = row(
        "r",
        vec![
            panel("A"),
            column("col", vec![row("inner", vec![panel("B"), panel("C")], &[]), panel("D")], &[3.0, 1.0]),
            panel("E"),
        ],
        &[],
    );
    let moved = drag(&t, &m, "inner", 0, 700.0);
    assert_eq!(
        find_node(Some(&moved), "col").unwrap().as_split().unwrap().weights,
        find_node(Some(&t), "col").unwrap().as_split().unwrap().weights
    );
}

fn scaled() -> Node {
    row("r", vec![panel("a"), row("inner", (0..10).map(|i| panel(&format!("q{i}"))).collect(), &[])], &[])
}

#[test]
fn a_scaled_group_cant_be_pushed_smaller() {
    let m = metrics();
    let t = scaled();
    let d = drag_boundary(&t, &m, "r", 0).unwrap();
    close(d.max, d.start, 9);
}

#[test]
fn given_room_a_scaled_group_scales_up_evenly() {
    let m = metrics();
    let moved = drag(&scaled(), &m, "r", 0, 300.0);
    let b = bounds(&moved, &m, "inner");
    close(b[0], 300.0, 6);
    for w in b.windows(2) {
        close(w[1] - w[0], 70.0, 6);
    }
}

#[test]
fn a_divider_inside_a_scaled_group_follows_the_pointer() {
    let m = metrics();
    let t = row("r", vec![panel("A"), row("g", vec![panel("g1"), panel("g2"), panel("g3")], &[])], &[4.0, 1.0]);
    let d = drag_boundary(&t, &m, "g", 0).unwrap();
    assert!(d.min * 1000.0 < d.start * 1000.0 - 300.0);
    let moved = d.to(0.5);
    let b = bounds(&moved, &m, "g");
    close(b[1], 500.0, 6);
    assert!(b[0] < 800.0 - 300.0);
    let (g1, g2, g3) = (b[1] - b[0], b[2] - b[1], b[3] - b[2]);
    assert!(g2 > 2.0 * g3);
    close(g1, 100.0, 6);
    close(g3, 100.0, 6);
}

#[test]
fn keeps_a_scaled_groups_own_proportions() {
    let m = metrics();
    let t = scaled();
    let moved = drag(&t, &m, "r", 0, 300.0);
    assert_eq!(find_node(Some(&moved), "inner"), find_node(Some(&t), "inner"));
}

// ------------------------------------------------------------------------ properties

struct Random {
    root: Node,
    mins: HashMap<String, f64>,
}

fn random_tree(random: &mut Rng) -> Random {
    struct B<'a> {
        random: &'a mut Rng,
        n: usize,
        stages: usize,
        mins: HashMap<String, f64>,
    }
    impl B<'_> {
        fn build(&mut self, axis: Axis, depth: usize) -> Node {
            if depth > 0 && self.stages == 0 && self.random.next() < 0.15 {
                self.stages += 1;
                let id = format!("st{}", self.n);
                self.n += 1;
                let kind = self.random.next();
                if kind < 0.3 {
                    let min = 30.0 + (self.random.next() * 40.0).floor();
                    self.mins.insert(id.clone(), min);
                    return stage(&id, None);
                }
                let inner = if kind < 0.6 {
                    self.build(axis, 99)
                } else {
                    let a = if self.random.next() < 0.5 { Axis::X } else { Axis::Y };
                    self.build(a, depth + 1)
                };
                if let Node::Panel(p) = &inner {
                    let min = self.mins[&p.id];
                    self.mins.insert(id.clone(), min);
                }
                return stage(&id, Some(inner));
            }
            if depth > 3 || (depth > 0 && self.random.next() < 0.35) {
                let id = format!("p{}", self.n);
                self.n += 1;
                let min = 20.0 + (self.random.next() * 60.0).floor();
                self.mins.insert(id.clone(), min);
                return panel(&id);
            }
            let count = 2 + (self.random.next() * 3.0).floor() as usize;
            let cross = axis.cross();
            let children: Vec<Node> = (0..count).map(|_| self.build(cross, depth + 1)).collect();
            let weights: Vec<f64> = children.iter().map(|_| 0.2 + self.random.next()).collect();
            let id = format!("s{}", self.n);
            self.n += 1;
            split(axis, &id, children, &weights)
        }
    }
    let axis = if random.next() < 0.5 { Axis::X } else { Axis::Y };
    let mut b = B { random, n: 0, stages: 0, mins: HashMap::new() };
    let root = b.build(axis, 0);
    Random { root, mins: b.mins }
}

#[derive(Debug)]
struct Extent {
    id: String,
    lo: f64,
    hi: f64,
}

fn extents(root: &Node, m: &dyn LayoutMetrics, axis: Axis) -> Vec<Extent> {
    let mut out: Vec<Extent> = layout_rects(Some(root), Some(m))
        .iter()
        .filter(|(_, e)| matches!(e.node, Node::Panel(_)) || matches!(&e.node, Node::Stage(s) if s.child.is_none()))
        .map(|(id, e)| {
            let (lo, size) = if axis == Axis::X { (e.rect.x, e.rect.w) } else { (e.rect.y, e.rect.h) };
            Extent { id: id.clone(), lo: lo * px(m, axis), hi: (lo + size) * px(m, axis) }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn splits_of(node: &Node) -> Vec<SplitNode> {
    match node {
        Node::Split(s) => std::iter::once(s.clone()).chain(s.children.iter().flat_map(splits_of)).collect(),
        Node::Stage(s) => s.child.as_deref().map(splits_of).unwrap_or_default(),
        Node::Panel(_) => Vec::new(),
    }
}

struct Case {
    root: Node,
    m: Metrics,
    split: SplitNode,
    index: usize,
    target: f64,
}

fn property_metrics(width: f64, height: f64, mins: HashMap<String, f64>) -> Metrics {
    let mut m = Metrics::new(width, height, 20.0, 12.0);
    m.mins = mins;
    m.y_factor = Some(0.6);
    m
}

fn fitting_cases() -> Vec<Case> {
    let mut random = Rng::new(20260927);
    let mut cases = Vec::new();
    while cases.len() < 400 {
        let Random { root, mins } = random_tree(&mut random);
        let m = property_metrics(1400.0, 1000.0, mins);
        if layout_rects(Some(&root), Some(&m)).values().any(|e| e.scale.unwrap_or(1.0) < 1.0 - 1e-9) {
            continue;
        }
        let splits = splits_of(&root);
        if splits.is_empty() {
            continue;
        }
        let s = splits[(random.next() * splits.len() as f64).floor() as usize].clone();
        let index = (random.next() * (s.children.len() - 1) as f64).floor() as usize;
        let target = random.next() * 1.2 - 0.1;
        cases.push(Case { root, m, split: s, index, target });
    }
    cases
}

const EPS: f64 = 1e-6;

#[test]
fn property_divider_lands_on_target_clamped() {
    for c in fitting_cases() {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        assert!(d.min <= d.start + 1e-12);
        assert!(d.max >= d.start - 1e-12);
        let b = bounds(&d.to(c.target), &c.m, &c.split.id);
        close(b[c.index + 1], c.target.clamp(d.min, d.max) * px(&c.m, c.split.axis), 5);
    }
}

#[test]
fn property_every_panel_keeps_its_minimum() {
    for c in fitting_cases() {
        let moved = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap().to(c.target);
        for axis in [Axis::X, Axis::Y] {
            for e in extents(&moved, &c.m, axis) {
                let min = c.m.min(find_node(Some(&moved), &e.id).unwrap(), axis);
                assert!(e.hi - e.lo >= min - EPS, "{} below minimum", e.id);
            }
        }
    }
}

#[test]
fn property_nothing_moves_against_the_drag() {
    for c in fitting_cases() {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        let moved = d.to(c.target);
        let start = d.start * px(&c.m, d.axis);
        let right = c.target > d.start;
        let before = extents(&c.root, &c.m, d.axis);
        let after = extents(&moved, &c.m, d.axis);
        for (b, a) in before.iter().zip(&after) {
            for (was, is) in [(b.lo, a.lo), (b.hi, a.hi)] {
                if right {
                    assert!(is >= was - EPS);
                    if was < start - EPS {
                        close(is, was, 6);
                    }
                } else {
                    assert!(is <= was + EPS);
                    if was > start + EPS {
                        close(is, was, 6);
                    }
                }
            }
        }
    }
}

#[test]
fn property_every_moved_edge_was_pushed() {
    for c in fitting_cases() {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        let moved = d.to(c.target);
        let right = c.target > d.start;
        let pos = c.target.clamp(d.min, d.max) * px(&c.m, d.axis);
        let before = extents(&c.root, &c.m, d.axis);
        let after = extents(&moved, &c.m, d.axis);
        let lead = |e: &Extent| if right { e.hi } else { e.lo };
        let trail = |e: &Extent| if right { e.lo } else { e.hi };
        for (i, a) in after.iter().enumerate() {
            let b = &before[i];
            if (lead(a) - lead(b)).abs() < EPS || (lead(a) - pos).abs() < EPS {
                continue;
            }
            let holder = after.iter().enumerate().any(|(j, q)| {
                let qb = &before[j];
                if (lead(q) - lead(a)).abs() > EPS || (lead(qb) - lead(b)).abs() > EPS {
                    return false;
                }
                let tight = (q.hi - q.lo - c.m.min(find_node(Some(&moved), &q.id).unwrap(), d.axis)).abs() < EPS;
                let pushed = (trail(q) - trail(qb)).abs() > EPS || (trail(q) - pos).abs() < EPS;
                tight && pushed
            });
            assert!(holder, "{} moved without being pushed", a.id);
        }
    }
}

#[test]
fn property_moves_continuously() {
    for c in fitting_cases().into_iter().take(150) {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        let step = 0.003;
        let a = extents(&d.to(c.target), &c.m, d.axis);
        let b = extents(&d.to(c.target + step), &c.m, d.axis);
        for (e, f) in a.iter().zip(&b) {
            assert!((f.lo - e.lo).abs() <= step * px(&c.m, d.axis) + EPS);
            assert!((f.hi - e.hi).abs() <= step * px(&c.m, d.axis) + EPS);
        }
    }
}

#[test]
fn property_returning_to_start_restores_exactly() {
    for c in fitting_cases() {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        d.to(c.target);
        assert_eq!(d.to(d.start), c.root);
    }
}

#[test]
fn property_never_touches_the_other_axis() {
    for c in fitting_cases() {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        let other = d.axis.cross();
        let before = extents(&c.root, &c.m, other);
        let after = extents(&d.to(c.target), &c.m, other);
        for (a, b) in after.iter().zip(&before) {
            close(a.lo, b.lo, 6);
            close(a.hi, b.hi, 6);
        }
    }
}

fn cramped_cases() -> (Vec<Case>, usize) {
    let mut random = Rng::new(7);
    let mut cases = Vec::new();
    let mut scaled = 0;
    while cases.len() < 300 {
        let Random { root, mins } = random_tree(&mut random);
        let width = 300.0 + random.next() * 500.0;
        let height = 200.0 + random.next() * 300.0;
        let m = property_metrics(width, height, mins);
        let splits = splits_of(&root);
        if splits.is_empty() {
            continue;
        }
        if layout_rects(Some(&root), Some(&m)).values().any(|e| e.scale.unwrap_or(1.0) < 1.0 - 1e-9) {
            scaled += 1;
        }
        let s = splits[(random.next() * splits.len() as f64).floor() as usize].clone();
        let index = (random.next() * (s.children.len() - 1) as f64).floor() as usize;
        let target = random.next();
        cases.push(Case { root, m, split: s, index, target });
    }
    (cases, scaled)
}

#[test]
fn cramped_covers_plenty_of_scaled_layouts() {
    assert!(cramped_cases().1 > 100);
}

#[test]
fn cramped_divider_lands_on_target_clamped() {
    for c in cramped_cases().0 {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        let b = bounds(&d.to(c.target), &c.m, &c.split.id);
        close(b[c.index + 1], c.target.clamp(d.min, d.max) * px(&c.m, c.split.axis), 5);
    }
}

#[test]
fn cramped_dragging_further_never_moves_back() {
    for c in cramped_cases().0.into_iter().take(120) {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        let mut last = f64::NEG_INFINITY;
        let mut t = -0.05;
        while t <= 1.05 {
            let at = bounds(&d.to(t), &c.m, &c.split.id)[c.index + 1];
            assert!(at >= last - 1e-6);
            last = at;
            t += 0.05;
        }
    }
}

#[test]
fn cramped_no_panel_below_its_scaled_minimum() {
    for c in cramped_cases().0 {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        let moved = d.to(c.target);
        let e = layout_rects(Some(&moved), Some(&c.m));
        for edge in extents(&moved, &c.m, d.axis) {
            let node = find_node(Some(&moved), &edge.id).unwrap();
            let min = c.m.min(node, d.axis) * e[edge.id.as_str()].scale.unwrap_or(1.0);
            assert!(edge.hi - edge.lo >= min - 1e-6);
        }
    }
}

#[test]
fn cramped_returning_to_start_restores_exactly() {
    for c in cramped_cases().0 {
        let d = drag_boundary(&c.root, &c.m, &c.split.id, c.index).unwrap();
        d.to(c.target);
        assert_eq!(d.to(d.start), c.root);
    }
}
