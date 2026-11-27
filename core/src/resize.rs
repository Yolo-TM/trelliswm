// Derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

//! Divider drags that push.
//!
//! Every divider along the drag's axis, across the whole tree, is a position on one line. A
//! split's outer edges are the same positions as the dividers around it in its ancestors, so
//! nested groups share them. Each panel is a constraint between the two positions on either side
//! of it: they must be at least its minimum apart.
//!
//! Dragging puts one divider at the pointer and keeps every other divider where it was when the
//! drag started, unless a constraint forces it along: nearest-first pushing, through parent groups
//! and up to the screen's edges, with nothing moving that doesn't have to. Each call works from the
//! starting layout, so dragging back undoes every push.

use std::collections::{HashMap, VecDeque};

use crate::geom::Rect;
use crate::tree::{layout_rects, sum, Entries, LayoutMetrics};
use crate::types::{Axis, Node, SplitNode, StageNode};

struct Group {
    node: SplitNode,
    /// Its boundary positions, outer edges included.
    ids: Vec<usize>,
    /// Laid out scaled down because its own children don't fit along the axis: it redistributes
    /// evenly whenever it gets more room, so its weights are left alone.
    cramped: bool,
}

#[derive(Clone, Copy)]
struct Constraint {
    other: usize,
    gap: f64,
}

pub struct BoundaryDrag<'m> {
    pub axis: Axis,
    /// Where the divider started, and how far it can go, in world units (fractions of the layout).
    pub start: f64,
    pub min: f64,
    pub max: f64,
    root: Node,
    metrics: &'m dyn LayoutMetrics,
    pos: Vec<f64>,
    ahead: Vec<f64>,
    behind: Vec<f64>,
    groups: Vec<Group>,
    handle: usize,
    reach_min: f64,
    reach_max: f64,
    beside: String,
}

fn lo(axis: Axis, r: &Rect) -> f64 {
    if axis == Axis::X { r.x } else { r.y }
}

fn len(axis: Axis, r: &Rect) -> f64 {
    if axis == Axis::X { r.w } else { r.h }
}

pub fn drag_boundary<'m>(
    root: &Node,
    metrics: &'m dyn LayoutMetrics,
    split_id: &str,
    index: usize,
) -> Option<BoundaryDrag<'m>> {
    let entries = layout_rects(Some(root), Some(metrics));
    let Some(Node::Split(dragged)) = entries.get(split_id).map(|e| &e.node) else { return None };
    if index + 1 >= dragged.children.len() {
        return None;
    }
    let axis = dragged.axis;
    let pixels = if axis == Axis::X { metrics.width() } else { metrics.height() };

    // ------------------------------------------------ positions and constraints
    let mut pos: Vec<f64> = Vec::new();
    let mut next: Vec<Vec<Constraint>> = Vec::new();
    let mut prev: Vec<Vec<Constraint>> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();

    struct Builder<'a> {
        entries: &'a Entries,
        metrics: &'a dyn LayoutMetrics,
        axis: Axis,
        pixels: f64,
        pos: &'a mut Vec<f64>,
        next: &'a mut Vec<Vec<Constraint>>,
        prev: &'a mut Vec<Vec<Constraint>>,
        groups: &'a mut Vec<Group>,
    }
    impl Builder<'_> {
        fn scale_of(&self, id: &str) -> f64 {
            self.entries.get(id).and_then(|e| e.scale).unwrap_or(1.0)
        }
        fn position(&mut self, at: f64) -> usize {
            self.pos.push(at);
            self.next.push(Vec::new());
            self.prev.push(Vec::new());
            self.pos.len() - 1
        }
        fn at_least(&mut self, from: usize, to: usize, gap: f64) {
            self.next[from].push(Constraint { other: to, gap });
            self.prev[to].push(Constraint { other: from, gap });
        }
        /// A leaf's minimum in world units: pixels of its group's space, times its scale.
        fn min_of(&self, node: &Node) -> f64 {
            self.metrics.min(node, self.axis) * self.scale_of(node.id()) / self.pixels
        }
        fn cramped_along(&self, node: &SplitNode) -> bool {
            let own = self.scale_of(&node.id);
            let factor = self.scale_of(node.children[0].id()) / own;
            if factor >= 1.0 - 1e-9 {
                return false;
            }
            // Its own layout is scaled; is that because its children don't fit along this axis?
            let size = len(self.axis, &self.entries[&node.id].rect) * self.pixels / own;
            let need: f64 = node.children.iter().map(|c| self.metrics.min(c, self.axis)).sum();
            size / need <= factor + 1e-9
        }
        fn walk(&mut self, node: &Node, a: usize, b: usize) {
            match node {
                Node::Panel(_) => {
                    let gap = self.min_of(node);
                    self.at_least(a, b, gap);
                }
                Node::Stage(StageNode { child: Some(child), .. }) => self.walk(child, a, b),
                Node::Stage(_) => {
                    let gap = self.min_of(node);
                    self.at_least(a, b, gap);
                }
                // Across the axis, every child spans the same two positions.
                Node::Split(split) if split.axis != self.axis => {
                    for child in &split.children {
                        self.walk(child, a, b);
                    }
                }
                Node::Split(split) => {
                    let mut ids = vec![a];
                    for child in &split.children[1..] {
                        let at = lo(self.axis, &self.entries[child.id()].rect);
                        ids.push(self.position(at));
                    }
                    ids.push(b);
                    let cramped = self.cramped_along(split);
                    self.groups.push(Group { node: split.clone(), ids: ids.clone(), cramped });
                    for (i, child) in split.children.iter().enumerate() {
                        self.walk(child, ids[i], ids[i + 1]);
                    }
                }
            }
        }
    }

    let root_rect = entries[root.id()].rect;
    let (first, last);
    {
        let mut b = Builder {
            entries: &entries,
            metrics,
            axis,
            pixels,
            pos: &mut pos,
            next: &mut next,
            prev: &mut prev,
            groups: &mut groups,
        };
        first = b.position(lo(axis, &root_rect));
        last = b.position(lo(axis, &root_rect) + len(axis, &root_rect));
        b.walk(root, first, last);
    }
    let handle = groups.iter().find(|g| g.node.id == split_id)?.ids[index + 1];

    // ------------------------------------------------ longest chains of minimums from the handle
    // Constraints only ever point from a position to one further along, so they form a DAG.
    let order = topological(&next);
    let mut ahead = vec![f64::NEG_INFINITY; pos.len()];
    ahead[handle] = 0.0;
    for &u in &order {
        if ahead[u] > f64::NEG_INFINITY {
            for e in &next[u] {
                ahead[e.other] = ahead[e.other].max(ahead[u] + e.gap);
            }
        }
    }
    let mut behind = vec![f64::NEG_INFINITY; pos.len()];
    behind[handle] = 0.0;
    for &u in order.iter().rev() {
        if behind[u] > f64::NEG_INFINITY {
            for e in &prev[u] {
                behind[e.other] = behind[e.other].max(behind[u] + e.gap);
            }
        }
    }

    // The screen's edges are the only positions that never move.
    let start = pos[handle];
    let reach_max = start.max(pos[last] - ahead[last]);
    let reach_min = start.min(pos[first] + behind[first]);
    let beside = dragged.children[index + 1].id().to_owned();

    let mut drag = BoundaryDrag {
        axis,
        start,
        min: start,
        max: start,
        root: root.clone(),
        metrics,
        pos,
        ahead,
        behind,
        groups,
        handle,
        reach_min,
        reach_max,
        beside,
    };
    if reach_min != start {
        drag.min = start.min(drag.landed(drag.solve(reach_min).as_ref()));
    }
    if reach_max != start {
        drag.max = start.max(drag.landed(drag.solve(reach_max).as_ref()));
    }
    Some(drag)
}

impl BoundaryDrag<'_> {
    /// The layout with the handle at `p`, within [reach_min, reach_max]. None when nothing changed.
    fn solve(&self, p: f64) -> Option<Node> {
        let mut moved: Vec<f64> = self
            .pos
            .iter()
            .enumerate()
            .map(|(v, &at)| {
                if p >= self.start {
                    if self.ahead[v] > f64::NEG_INFINITY { at.max(p + self.ahead[v]) } else { at }
                } else if self.behind[v] > f64::NEG_INFINITY {
                    at.min(p - self.behind[v])
                } else {
                    at
                }
            })
            .collect();
        moved[self.handle] = p;
        // New weights for each group whose proportions changed. A group drawn scaled down that only
        // changed size keeps its own: it grows evenly, so it shouldn't turn lopsided once it has room.
        let mut weights: HashMap<String, Vec<f64>> = HashMap::new();
        for Group { node, ids, cramped } in &self.groups {
            let before: Vec<f64> = ids.windows(2).map(|w| self.pos[w[1]] - self.pos[w[0]]).collect();
            let after: Vec<f64> = ids.windows(2).map(|w| moved[w[1]] - moved[w[0]]).collect();
            let total = sum(&after);
            let was = sum(&before);
            if after.iter().zip(&before).all(|(a, b)| (a / total - b / was).abs() < 1e-12) {
                continue;
            }
            if *cramped && ids[1..ids.len() - 1].iter().all(|&id| moved[id] == self.pos[id]) {
                continue;
            }
            weights.insert(node.id.clone(), after.iter().map(|a| a / total).collect());
        }
        (!weights.is_empty()).then(|| reweigh(&self.root, &weights))
    }

    /// Where the layout actually draws the handle. The same as asked, except inside a group drawn
    /// scaled down: every child there sits at its minimum, so they all grow as the group does.
    fn landed(&self, layout: Option<&Node>) -> f64 {
        match layout {
            None => self.start,
            Some(layout) => lo(self.axis, &layout_rects(Some(layout), Some(self.metrics))[&self.beside].rect),
        }
    }

    /// The layout with the divider at `target` (clamped), pushing what it has to.
    pub fn to(&self, target: f64) -> Node {
        let p = target.clamp(self.min, self.max);
        let guess = self.solve(p.clamp(self.reach_min, self.reach_max));
        if (self.landed(guess.as_ref()) - p).abs() < 1e-9 {
            return guess.unwrap_or_else(|| self.root.clone());
        }
        // Where it lands rises with how far it's pushed: search for the push that lands on target.
        let (mut below, mut above) =
            if p >= self.start { (self.start, self.reach_max) } else { (self.reach_min, self.start) };
        let mut i = 0;
        while i < 50 && above - below > 1e-12 {
            let mid = (below + above) / 2.0;
            if self.landed(self.solve(mid).as_ref()) < p {
                below = mid;
            } else {
                above = mid;
            }
            i += 1;
        }
        self.solve(if p >= self.start { above } else { below }).unwrap_or_else(|| self.root.clone())
    }
}

/// Positions in an order where every constraint points forward.
fn topological(next: &[Vec<Constraint>]) -> Vec<usize> {
    let mut incoming = vec![0usize; next.len()];
    for edges in next {
        for e in edges {
            incoming[e.other] += 1;
        }
    }
    let mut queue: VecDeque<usize> = (0..next.len()).filter(|&v| incoming[v] == 0).collect();
    let mut order = Vec::new();
    while let Some(u) = queue.pop_front() {
        order.push(u);
        for e in &next[u] {
            incoming[e.other] -= 1;
            if incoming[e.other] == 0 {
                queue.push_back(e.other);
            }
        }
    }
    order
}

/// Replace the weights of the given splits, keeping every untouched node as it was.
fn reweigh(node: &Node, weights: &HashMap<String, Vec<f64>>) -> Node {
    match node {
        Node::Panel(_) => node.clone(),
        Node::Stage(stage) => Node::Stage(StageNode {
            id: stage.id.clone(),
            child: stage.child.as_deref().map(|c| Box::new(reweigh(c, weights))),
        }),
        Node::Split(split) => Node::Split(SplitNode {
            id: split.id.clone(),
            axis: split.axis,
            weights: weights.get(&split.id).cloned().unwrap_or_else(|| split.weights.clone()),
            children: split.children.iter().map(|c| reweigh(c, weights)).collect(),
        }),
    }
}
