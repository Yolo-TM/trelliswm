// Derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

//! Docking and navigation geometry: focus layout, snap targets, hierarchy steps, framing, drop
//! targets and insertion.
//!
//! A stage is a transparent container. It occupies exactly its child's rect, so it never adds a
//! navigation level, and an empty stage acts as a leaf (the desktop).

use crate::geom::{Point, Rect};
use crate::tree::{insert_beside, layout_rects, normalize, sum, Entries, Entry, LayoutMetrics};
use crate::types::{Axis, Edge, Node, SplitNode, StageNode};

/// Panels and empty stages: the "leaves" a window can sit beside.
pub fn leaf_ids(node: Option<&Node>) -> Vec<String> {
    match node {
        None => Vec::new(),
        Some(Node::Panel(p)) => vec![p.id.clone()],
        Some(Node::Stage(s)) => match &s.child {
            Some(child) => leaf_ids(Some(child)),
            None => vec![s.id.clone()],
        },
        Some(Node::Split(s)) => s.children.iter().flat_map(|c| leaf_ids(Some(c))).collect(),
    }
}

/// Camera targets: every node, plus contiguous sibling ranges of splits with 3+ children.
pub fn focus_layout(root: Option<&Node>, metrics: Option<&dyn LayoutMetrics>) -> Entries {
    let mut entries = layout_rects(root, metrics);
    let splits: Vec<SplitNode> = entries.values().filter_map(|e| e.node.as_split().cloned()).collect();
    for split in splits {
        let n = split.children.len();
        if n < 3 {
            continue;
        }
        for start in 0..n - 1 {
            for end in start + 2..=n {
                if start == 0 && end == n {
                    continue;
                }
                let children = &split.children[start..end];
                let first = entries[children[0].id()].rect;
                let last = entries[children[children.len() - 1].id()].rect;
                let id = range_id(&split.id, children.iter().map(Node::id));
                let weights = &split.weights[start..end];
                let total = sum(weights);
                let node = Node::Split(SplitNode {
                    id: id.clone(),
                    axis: split.axis,
                    children: children.to_vec(),
                    weights: weights.iter().map(|w| w / total).collect(),
                });
                entries.insert(
                    id,
                    Entry {
                        node,
                        rect: Rect::new(first.x, first.y, last.right() - first.x, last.bottom() - first.y),
                        parent: Some(split.id.clone()),
                        scale: None,
                        is_virtual: true,
                    },
                );
            }
        }
    }
    entries
}

pub fn range_id<'a>(split_id: &'a str, children: impl Iterator<Item = &'a str>) -> String {
    let ids: Vec<&str> = std::iter::once(split_id).chain(children).collect();
    format!("range:{}", serde_json::to_string(&ids).unwrap())
}

/// A node's parent for navigation, skipping containers that add no visible level (a stage).
pub fn nav_parent(entries: &Entries, id: &str) -> Option<String> {
    let entry = entries.get(id)?;
    let mut at = entry.parent.clone();
    while let Some(current) = at {
        let parent = entries.get(&current)?;
        if !parent.rect.same(&entry.rect, 1e-9) {
            return Some(current);
        }
        at = parent.parent.clone();
    }
    None
}

/// Collapse a stage to its child so it is never its own navigation level.
pub fn nav_node(entries: &Entries, id: &str) -> String {
    let mut node = entries.get(id).map(|e| &e.node);
    while let Some(Node::Stage(StageNode { child: Some(child), .. })) = node {
        node = Some(child);
    }
    node.map(|n| n.id().to_owned()).unwrap_or_else(|| id.to_owned())
}

pub fn contains_node(node: &Node, id: &str) -> bool {
    if node.id() == id {
        return true;
    }
    match node {
        Node::Stage(s) => s.child.as_deref().is_some_and(|c| contains_node(c, id)),
        Node::Split(s) => s.children.iter().any(|c| contains_node(c, id)),
        Node::Panel(_) => false,
    }
}

/// Snap score: log-size difference plus 2.5 × normalized centre distance.
pub fn best_fit(camera: &Rect, entries: &Entries) -> String {
    let mut best = String::new();
    let mut score = f64::INFINITY;
    for (id, Entry { rect: r, node, .. }) in entries {
        if node.is_filled_stage() {
            continue;
        }
        let size = (r.w / camera.w).ln().abs() + (r.h / camera.h).ln().abs();
        let distance = f64::hypot(
            (r.x + r.w / 2.0 - camera.x - camera.w / 2.0) / camera.w,
            (r.y + r.h / 2.0 - camera.y - camera.h / 2.0) / camera.h,
        );
        let next = size + distance * 2.5;
        if next < score {
            best = id.clone();
            score = next;
        }
    }
    best
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    In,
    Out,
}

/// One hierarchy step: outward to the parent, inward to the immediate child under `point`.
pub fn hierarchy_step(entries: &Entries, focused: &str, direction: Step, point: Point) -> String {
    let id = nav_node(entries, focused);
    let Some(entry) = entries.get(&id) else { return focused.to_owned() };
    if direction == Step::Out {
        return nav_parent(entries, &id).unwrap_or(id);
    }
    let Node::Split(split) = &entry.node else { return id };
    let coordinate = if split.axis == Axis::X { point.x } else { point.y };
    for child in &split.children[..split.children.len() - 1] {
        let r = entries[child.id()].rect;
        if coordinate < if split.axis == Axis::X { r.right() } else { r.bottom() } {
            return nav_node(entries, child.id());
        }
    }
    nav_node(entries, split.children.last().unwrap().id())
}

/// The smallest camera target (node or sibling range) containing all of `ids`.
pub fn frame_leaves(root: Option<&Node>, ids: &[String]) -> Option<String> {
    let root = root?;
    let entries = focus_layout(Some(root), None);
    let wanted: Vec<&String> = ids.iter().filter(|id| entries.contains_key(*id)).collect();
    let mut best = &entries[root.id()];
    for entry in entries.values() {
        if entry.node.is_filled_stage() {
            continue;
        }
        if entry.rect.w * entry.rect.h < best.rect.w * best.rect.h
            && wanted.iter().all(|id| contains_node(&entry.node, id))
        {
            best = entry;
        }
    }
    Some(best.node.id().to_owned())
}

/// Convert a screen-space marquee into world coordinates through the camera, clipped to the layout.
pub fn rectangle_camera(a: Point, b: Point, viewport: &Rect, camera: &Rect) -> Rect {
    let clamp = |v: f64| v.clamp(0.0, 1.0);
    let ax = clamp((a.x - viewport.x) / viewport.w);
    let ay = clamp((a.y - viewport.y) / viewport.h);
    let bx = clamp((b.x - viewport.x) / viewport.w);
    let by = clamp((b.y - viewport.y) / viewport.h);
    Rect::new(
        camera.x + ax.min(bx) * camera.w,
        camera.y + ay.min(by) * camera.h,
        (bx - ax).abs() * camera.w,
        (by - ay).abs() * camera.h,
    )
}

// ------------------------------------------------------------------ history & maximize

#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub id: String,
    pub leaves: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MaximizeSession {
    pub id: String,
    pub return_path: Vec<String>,
}

/// A new visit after going back replaces forward history; repeats are not duplicated.
pub fn record_visit(visits: &mut Vec<Visit>, index: &mut usize, visit: Visit) {
    if visits.get(*index).is_some_and(|previous| *previous == visit) {
        return;
    }
    visits.truncate(*index + 1);
    visits.push(visit);
    *index = visits.len() - 1;
}

/// Saved framings follow surviving windows; with none left, the framing is unavailable.
pub fn saved_frame_destination(root: Option<&Node>, leaves: &[String]) -> Option<String> {
    let entries = layout_rects(root, None);
    let surviving: Vec<String> = leaves.iter().filter(|id| entries.contains_key(*id)).cloned().collect();
    if surviving.is_empty() {
        None
    } else {
        frame_leaves(root, &surviving)
    }
}

/// Maximize remembers the exact prior level, then its surviving ancestors.
pub fn maximize_transition(
    entries: &Entries,
    root_id: &str,
    focused: &str,
    id: &str,
    session: Option<&MaximizeSession>,
) -> (String, Option<MaximizeSession>) {
    if focused == id {
        let destination = match session {
            Some(s) if s.id == id => s
                .return_path
                .iter()
                .find(|key| *key != id && entries.contains_key(*key))
                .cloned()
                .unwrap_or_else(|| root_id.to_owned()),
            _ => nav_parent(entries, id).unwrap_or_else(|| root_id.to_owned()),
        };
        return (destination, None);
    }
    let mut return_path = Vec::new();
    let mut at = Some(focused.to_owned());
    while let Some(current) = at {
        at = entries.get(&current).and_then(|e| e.parent.clone());
        return_path.push(current);
    }
    (id.to_owned(), Some(MaximizeSession { id: id.to_owned(), return_path }))
}

// ------------------------------------------------------------------ docking

#[derive(Clone, Debug, PartialEq)]
pub struct SplitSeam {
    pub axis: Axis,
    pub leaves: Vec<String>,
    pub before: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockTarget {
    pub id: String,
    pub edge: Edge,
    pub seam: Option<SplitSeam>,
    pub boundary: Option<usize>,
}

/// Nearest edge within a 28% band of the rect, else None.
pub fn drop_edge(point: Point, rect: &Rect) -> Option<Edge> {
    drop_edge_band(point, rect, 0.28)
}

pub fn drop_edge_band(point: Point, rect: &Rect, band: f64) -> Option<Edge> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    let x = (point.x - rect.x) / rect.w;
    let y = (point.y - rect.y) / rect.h;
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return None;
    }
    let mut edges = [(Edge::Left, x), (Edge::Right, 1.0 - x), (Edge::Top, y), (Edge::Bottom, 1.0 - y)];
    edges.sort_by(|a, b| a.1.total_cmp(&b.1));
    (edges[0].1 <= band).then_some(edges[0].0)
}

pub struct DropRects {
    pub slot: Rect,
    pub remaining: Rect,
    pub collapsed: Rect,
}

/// The incoming slot, the remaining space, and the collapsed slot a preview animates from.
pub fn drop_rects(rect: &Rect, edge: Edge) -> DropRects {
    let (mut slot, mut remaining, mut collapsed) = (*rect, *rect, *rect);
    match edge {
        Edge::Left | Edge::Right => {
            slot.w = rect.w / 2.0;
            remaining.w = rect.w / 2.0;
            collapsed.w = 0.0;
            if edge == Edge::Left {
                remaining.x += slot.w;
            } else {
                slot.x += slot.w;
                collapsed.x += rect.w;
            }
        }
        Edge::Top | Edge::Bottom => {
            slot.h = rect.h / 2.0;
            remaining.h = rect.h / 2.0;
            collapsed.h = 0.0;
            if edge == Edge::Top {
                remaining.y += slot.h;
            } else {
                slot.y += slot.h;
                collapsed.y += rect.h;
            }
        }
    }
    DropRects { slot, remaining, collapsed }
}

/// One canonical target for both sides of an aligned boundary and its seam.
pub fn seam_target(group: &SplitNode, boundary: usize) -> DockTarget {
    DockTarget {
        id: group.id.clone(),
        edge: if group.axis == Axis::X { Edge::Left } else { Edge::Top },
        boundary: Some(boundary),
        seam: Some(SplitSeam {
            axis: group.axis,
            leaves: leaf_ids(Some(&Node::Split(group.clone()))),
            before: group.children[..boundary].iter().flat_map(|c| leaf_ids(Some(c))).collect(),
        }),
    }
}

/// An edge of a window whose parent runs along the same axis inserts at that seam instead.
pub fn tile_drop_target(entries: &Entries, id: &str, edge: Edge) -> DockTarget {
    let parent = entries.get(id).and_then(|e| e.parent.as_ref()).and_then(|p| entries.get(p));
    if let Some(Node::Split(parent)) = parent.map(|p| &p.node) {
        if parent.axis == edge.axis() {
            let index = parent.children.iter().position(|c| c.id() == id).unwrap_or(0);
            let after = matches!(edge, Edge::Right | Edge::Bottom) as usize;
            return seam_target(parent, index + after);
        }
    }
    DockTarget { id: id.to_owned(), edge, seam: None, boundary: None }
}

/// The frame perimeter (in screen px of the viewport) inserts before or after the whole group.
pub fn frame_drop_target(group: &Node, point: Point, width: f64, height: f64, radius: f64) -> Option<DockTarget> {
    if point.x < 0.0 || point.y < 0.0 || point.x > width || point.y > height {
        return None;
    }
    let mut distances = [
        (Edge::Left, point.x),
        (Edge::Right, width - point.x),
        (Edge::Top, point.y),
        (Edge::Bottom, height - point.y),
    ];
    distances.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (edge, distance) = distances[0];
    if distance > radius {
        return None;
    }
    let axis = edge.axis();
    let after = matches!(edge, Edge::Right | Edge::Bottom);
    let inner = match group {
        Node::Stage(StageNode { child: Some(child), .. }) => child.as_ref(),
        _ => group,
    };
    if let Node::Split(split) = inner {
        if split.axis == axis {
            return Some(seam_target(split, if after { split.children.len() } else { 0 }));
        }
    }
    let leaves = leaf_ids(Some(group));
    Some(DockTarget {
        id: group.id().to_owned(),
        edge,
        boundary: None,
        seam: Some(SplitSeam { axis, before: if after { leaves.clone() } else { Vec::new() }, leaves }),
    })
}

/// Insert at a seam, resolving the group by its surviving leaves (removing the source may
/// have promoted it). The newcomer takes an equal 1/(n+1) share of an aligned group.
pub fn insert_at_seam(root: &Node, seam: &SplitSeam, incoming: &Node, split_id: &str) -> Node {
    let surviving: Vec<String> =
        leaf_ids(Some(root)).into_iter().filter(|id| seam.leaves.contains(id)).collect();
    if surviving.is_empty() {
        return root.clone();
    }
    let holds_all = |node: &Node| {
        let ids = leaf_ids(Some(node));
        surviving.iter().all(|id| ids.contains(id))
    };
    fn insert(
        node: &Node,
        seam: &SplitSeam,
        incoming: &Node,
        split_id: &str,
        surviving: &[String],
        holds_all: &dyn Fn(&Node) -> bool,
    ) -> Node {
        if let Node::Stage(StageNode { id, child: Some(child) }) = node {
            if holds_all(child) && !surviving.contains(id) {
                return Node::stage(id.clone(), Some(insert(child, seam, incoming, split_id, surviving, holds_all)));
            }
        }
        if let Node::Split(split) = node {
            if let Some(container) = split.children.iter().position(holds_all) {
                let mut next = split.clone();
                next.children[container] =
                    insert(&split.children[container], seam, incoming, split_id, surviving, holds_all);
                return Node::Split(next);
            }
            if split.axis == seam.axis {
                let index = split
                    .children
                    .iter()
                    .position(|c| leaf_ids(Some(c)).iter().any(|id| !seam.before.contains(id)))
                    .unwrap_or(split.children.len());
                let total = sum(&split.weights);
                let share = 1.0 / (split.children.len() + 1) as f64;
                let mut next = split.clone();
                next.weights = split.weights.iter().map(|w| w / total * (1.0 - share)).collect();
                next.children.insert(index, incoming.clone());
                next.weights.insert(index, share);
                return Node::Split(next);
            }
        }
        let before = !surviving.iter().any(|id| seam.before.contains(id));
        let edge = match (seam.axis, before) {
            (Axis::X, true) => Edge::Left,
            (Axis::X, false) => Edge::Right,
            (Axis::Y, true) => Edge::Top,
            (Axis::Y, false) => Edge::Bottom,
        };
        insert_beside(Some(node), node.id(), incoming.clone(), edge, split_id, 0.5)
    }
    let inserted = insert(root, seam, incoming, split_id, &surviving, &holds_all);
    normalize(&inserted).unwrap_or_else(|| root.clone())
}

/// Apply a dock target (edge or seam) to a tree.
pub fn apply_dock_target(root: Option<&Node>, target: &DockTarget, incoming: Node, split_id: &str) -> Node {
    let Some(root) = root else { return incoming };
    match &target.seam {
        Some(seam) => insert_at_seam(root, seam, &incoming, split_id),
        None => insert_beside(Some(root), &target.id, incoming, target.edge, split_id, 0.5),
    }
}
