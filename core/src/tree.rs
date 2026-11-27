// Derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

//! Tree geometry and edits: layout (with pixel minimums), normalize, insert, remove, resize.

use indexmap::IndexMap;

use crate::geom::{Rect, UNIT};
use crate::types::{Axis, Edge, Node, PanelNode, SplitNode, StageNode};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub node: Node,
    pub rect: Rect,
    pub parent: Option<String>,
    /// How much this node is scaled down on screen by cramped groups around it (1 = not scaled).
    /// Only set when laid out with metrics.
    pub scale: Option<f64>,
    /// A camera-only group of contiguous siblings; not a node in the tree.
    pub is_virtual: bool,
}

pub type Entries = IndexMap<String, Entry>;

/// Pixel sizes for laying out with minimums. `min` is the smallest a node may be along an axis,
/// in pixels of its parent group's own layout space. A group whose children's minimums don't fit
/// lays out at its natural size and is scaled down into its slot.
pub trait LayoutMetrics {
    fn width(&self) -> f64;
    fn height(&self) -> f64;
    fn min(&self, node: &Node, axis: Axis) -> f64;
}

/// World geometry of every node, as fractions of the whole layout. With metrics, each group keeps
/// its children at their minimums (in its own layout space) and scales down when they can't fit.
pub fn layout_rects(node: Option<&Node>, metrics: Option<&dyn LayoutMetrics>) -> Entries {
    let mut out = Entries::new();
    if let Some(node) = node {
        match metrics {
            None => layout_by_weights(node, UNIT, None, &mut out),
            Some(m) => layout_with_minimums(node, UNIT, (m.width(), m.height()), 1.0, None, m, &mut out),
        }
    }
    out
}

fn entry(node: &Node, rect: Rect, parent: Option<&str>, scale: Option<f64>) -> Entry {
    Entry { node: node.clone(), rect, parent: parent.map(str::to_owned), scale, is_virtual: false }
}

fn layout_by_weights(node: &Node, rect: Rect, parent: Option<&str>, out: &mut Entries) {
    out.insert(node.id().to_owned(), entry(node, rect, parent, None));
    match node {
        Node::Stage(StageNode { child: Some(child), id }) => layout_by_weights(child, rect, Some(id), out),
        Node::Split(split) => {
            let total = sum(&split.weights);
            let mut offset = 0.0;
            for (child, w) in split.children.iter().zip(&split.weights) {
                let share = w / total;
                layout_by_weights(child, slice(rect, split.axis, offset, share), Some(&split.id), out);
                offset += share;
            }
        }
        _ => {}
    }
}

/// `size` is the node's slot in its own layout pixels, and `scale` how much those pixels are
/// scaled on screen. A split whose children's minimums don't fit its size lays out at size ÷ s,
/// where s is the tighter of the two ratios, so the natural layout fills the slot exactly.
fn layout_with_minimums(
    node: &Node,
    rect: Rect,
    size: (f64, f64),
    scale: f64,
    parent: Option<&str>,
    metrics: &dyn LayoutMetrics,
    out: &mut Entries,
) {
    let split = match node {
        Node::Stage(stage) => {
            out.insert(stage.id.clone(), entry(node, rect, parent, Some(scale)));
            if let Some(child) = &stage.child {
                layout_with_minimums(child, rect, size, scale, Some(&stage.id), metrics, out);
            }
            return;
        }
        Node::Panel(_) => {
            out.insert(node.id().to_owned(), entry(node, rect, parent, Some(scale)));
            return;
        }
        Node::Split(split) => split,
    };
    let (along, across) = match split.axis {
        Axis::X => (size.0, size.1),
        Axis::Y => (size.1, size.0),
    };
    let mins: Vec<f64> = split.children.iter().map(|c| metrics.min(c, split.axis)).collect();
    let need_along = sum(&mins);
    let need_across = split
        .children
        .iter()
        .map(|c| metrics.min(c, split.axis.cross()))
        .fold(0.0, f64::max);
    let s = 1f64
        .min(if need_along > 0.0 { along / need_along } else { 1.0 })
        .min(if need_across > 0.0 { across / need_across } else { 1.0 });
    let natural = (size.0 / s, size.1 / s);
    let natural_along = if split.axis == Axis::X { natural.0 } else { natural.1 };
    let extents = distribute(natural_along, &split.weights, &mins);
    let fractions: Vec<f64> = extents.iter().map(|e| e / natural_along).collect();
    let mut laid_out = split.clone();
    laid_out.weights = fractions.clone();
    out.insert(split.id.clone(), entry(&Node::Split(laid_out), rect, parent, Some(scale)));
    let mut offset = 0.0;
    for (i, child) in split.children.iter().enumerate() {
        let child_size = match split.axis {
            Axis::X => (extents[i], natural.1),
            Axis::Y => (natural.0, extents[i]),
        };
        layout_with_minimums(
            child,
            slice(rect, split.axis, offset, fractions[i]),
            child_size,
            scale * s,
            Some(&split.id),
            metrics,
            out,
        );
        offset += fractions[i];
    }
}

/// Share `total` by weight, then raise any extent below its minimum, taking the difference from
/// the others in proportion to their weights. Assumes the minimums fit.
pub fn distribute(total: f64, weights: &[f64], mins: &[f64]) -> Vec<f64> {
    let mut fixed = vec![false; weights.len()];
    loop {
        let free: Vec<usize> = (0..weights.len()).filter(|&i| !fixed[i]).collect();
        let left = total - (0..weights.len()).filter(|&i| fixed[i]).map(|i| mins[i]).sum::<f64>();
        let weight: f64 = free.iter().map(|&i| weights[i]).sum();
        let extents: Vec<f64> = weights
            .iter()
            .enumerate()
            .map(|(i, w)| {
                if fixed[i] {
                    mins[i]
                } else if weight > 0.0 {
                    left * w / weight
                } else {
                    left / free.len() as f64
                }
            })
            .collect();
        let under: Vec<usize> = free.into_iter().filter(|&i| extents[i] < mins[i] - 1e-9).collect();
        if under.is_empty() {
            return extents;
        }
        for i in under {
            fixed[i] = true;
        }
    }
}

pub fn slice(rect: Rect, axis: Axis, offset: f64, share: f64) -> Rect {
    match axis {
        Axis::X => Rect { x: rect.x + offset * rect.w, w: rect.w * share, ..rect },
        Axis::Y => Rect { y: rect.y + offset * rect.h, h: rect.h * share, ..rect },
    }
}

pub fn sum(values: &[f64]) -> f64 {
    values.iter().sum()
}

pub fn find_node<'a>(node: Option<&'a Node>, id: &str) -> Option<&'a Node> {
    let node = node?;
    if node.id() == id {
        return Some(node);
    }
    match node {
        Node::Stage(s) => find_node(s.child.as_deref(), id),
        Node::Split(s) => s.children.iter().find_map(|c| find_node(Some(c), id)),
        Node::Panel(_) => None,
    }
}

pub fn panels_of(node: Option<&Node>) -> Vec<&PanelNode> {
    match node {
        None => Vec::new(),
        Some(Node::Panel(p)) => vec![p],
        Some(Node::Stage(s)) => panels_of(s.child.as_deref()),
        Some(Node::Split(s)) => s.children.iter().flat_map(|c| panels_of(Some(c))).collect(),
    }
}

pub fn find_stage(node: Option<&Node>) -> Option<&StageNode> {
    match node? {
        Node::Stage(s) => Some(s),
        Node::Split(s) => s.children.iter().find_map(|c| find_stage(Some(c))),
        Node::Panel(_) => None,
    }
}

/// Whether `id` is `ancestor` or lies inside it.
pub fn contains(root: Option<&Node>, ancestor: &str, id: &str) -> bool {
    find_node(root, ancestor).is_some_and(|n| find_node(Some(n), id).is_some())
}

/// Collapse single-child splits, flatten aligned splits and drop empty ones.
/// Geometry is preserved. Stages are never removed.
pub fn normalize(node: &Node) -> Option<Node> {
    match node {
        Node::Panel(p) => (!p.views.is_empty()).then(|| node.clone()),
        Node::Stage(s) => Some(Node::Stage(StageNode {
            id: s.id.clone(),
            child: s.child.as_deref().and_then(normalize).map(Box::new),
        })),
        Node::Split(split) => {
            let mut children = Vec::new();
            let mut weights = Vec::new();
            for (child, &raw) in split.children.iter().zip(&split.weights) {
                let weight = if raw.is_finite() && raw > 0.0 { raw } else { 1e-3 };
                let Some(next) = normalize(child) else { continue };
                match next {
                    Node::Split(inner) if inner.axis == split.axis => {
                        let total = sum(&inner.weights);
                        for (grandchild, w) in inner.children.into_iter().zip(inner.weights) {
                            children.push(grandchild);
                            weights.push(weight * w / total);
                        }
                    }
                    other => {
                        children.push(other);
                        weights.push(weight);
                    }
                }
            }
            if children.is_empty() {
                return None;
            }
            if children.len() == 1 {
                return children.pop();
            }
            let total = sum(&weights);
            Some(Node::Split(SplitNode {
                id: split.id.clone(),
                axis: split.axis,
                weights: weights.iter().map(|w| w / total).collect(),
                children,
            }))
        }
    }
}

/// Remove a node. Its share goes to the next sibling (previous at the end).
pub fn remove_node(root: Option<&Node>, id: &str) -> Option<Node> {
    let root = root?;
    remove_inner(root, id).0
}

/// Returns the new node (None if it disappears) and whether anything changed.
fn remove_inner(root: &Node, id: &str) -> (Option<Node>, bool) {
    if root.id() == id {
        return if root.is_stage() { (Some(root.clone()), false) } else { (None, true) };
    }
    let split = match root {
        Node::Panel(_) => return (Some(root.clone()), false),
        Node::Stage(stage) => {
            let Some(child) = &stage.child else { return (Some(root.clone()), false) };
            if child.id() == id {
                return (Some(Node::stage(stage.id.clone(), None)), true);
            }
            let (next, changed) = remove_inner(child, id);
            return (
                Some(Node::Stage(StageNode { id: stage.id.clone(), child: next.map(Box::new) })),
                changed,
            );
        }
        Node::Split(split) => split,
    };
    if let Some(index) = split.children.iter().position(|c| c.id() == id) {
        if split.children[index].is_stage() {
            return (Some(root.clone()), false);
        }
        let mut children = split.children.clone();
        let mut weights = split.weights.clone();
        let removed = weights.remove(index);
        children.remove(index);
        if children.is_empty() {
            return (None, true);
        }
        let at = index.min(weights.len() - 1);
        weights[at] += removed;
        return (normalize(&Node::Split(SplitNode { children, weights, ..split.clone() })), true);
    }
    let mut changed = false;
    let mut children = Vec::new();
    let mut weights: Vec<f64> = Vec::new();
    for (child, &w) in split.children.iter().zip(&split.weights) {
        let (next, child_changed) = remove_inner(child, id);
        changed |= child_changed;
        match next {
            Some(next) => {
                children.push(next);
                weights.push(w);
            }
            None => {
                if let Some(last) = weights.last_mut() {
                    *last += w;
                }
            }
        }
    }
    if !changed {
        return (Some(root.clone()), false);
    }
    if children.is_empty() {
        return (None, true);
    }
    (normalize(&Node::Split(SplitNode { children, weights, ..split.clone() })), true)
}

/// Insert `incoming` beside `target_id`, taking `share` of the target's space.
pub fn insert_beside(
    root: Option<&Node>,
    target_id: &str,
    incoming: Node,
    edge: Edge,
    split_id: &str,
    share: f64,
) -> Node {
    match root {
        None => incoming,
        Some(root) => insert_inner(root, target_id, &incoming, edge, split_id, share.clamp(0.1, 0.9))
            .unwrap_or_else(|| root.clone()),
    }
}

/// None when the target wasn't found below `root`.
fn insert_inner(root: &Node, target_id: &str, incoming: &Node, edge: Edge, split_id: &str, share: f64) -> Option<Node> {
    if root.id() == target_id {
        let (children, weights) = if edge.before() {
            (vec![incoming.clone(), root.clone()], vec![share, 1.0 - share])
        } else {
            (vec![root.clone(), incoming.clone()], vec![1.0 - share, share])
        };
        return normalize(&Node::split(split_id, edge.axis(), &weights, children));
    }
    match root {
        Node::Panel(_) => None,
        Node::Stage(stage) => {
            let child = insert_inner(stage.child.as_deref()?, target_id, incoming, edge, split_id, share)?;
            Some(Node::stage(stage.id.clone(), Some(child)))
        }
        Node::Split(split) => {
            let mut changed = false;
            let children = split
                .children
                .iter()
                .map(|c| match insert_inner(c, target_id, incoming, edge, split_id, share) {
                    Some(next) => {
                        changed = true;
                        next
                    }
                    None => c.clone(),
                })
                .collect();
            changed.then(|| normalize(&Node::Split(SplitNode { children, ..split.clone() }))).flatten()
        }
    }
}

pub fn replace_node(root: Option<&Node>, id: &str, replacement: &Node) -> Option<Node> {
    let root = root?;
    if root.id() == id {
        return Some(replacement.clone());
    }
    Some(match root {
        Node::Panel(_) => root.clone(),
        Node::Stage(stage) => Node::Stage(StageNode {
            id: stage.id.clone(),
            child: stage.child.as_deref().and_then(|c| replace_node(Some(c), id, replacement)).map(Box::new),
        }),
        Node::Split(split) => Node::Split(SplitNode {
            children: split.children.iter().filter_map(|c| replace_node(Some(c), id, replacement)).collect(),
            ..split.clone()
        }),
    })
}

/// Move the boundary after child `index` to `position` (fraction of the split).
/// `min` gives each child's minimum size as a fraction of the split.
pub fn resize_boundary(split: &SplitNode, index: usize, position: f64, min: impl Fn(usize) -> f64) -> SplitNode {
    let total = sum(&split.weights);
    let mut normalized: Vec<f64> = split.weights.iter().map(|w| w / total).collect();
    let start: f64 = normalized[..index].iter().sum();
    let pair = normalized[index] + normalized[index + 1];
    let lo = min(index).min(pair / 2.0);
    let hi = pair - min(index + 1).min(pair / 2.0);
    let left = (position - start).min(hi).max(lo);
    normalized[index] = left;
    normalized[index + 1] = pair - left;
    SplitNode { weights: normalized, ..split.clone() }
}

/// The default minimum for [`resize_boundary`]: 4% of the split.
pub fn default_min(_: usize) -> f64 {
    0.04
}
