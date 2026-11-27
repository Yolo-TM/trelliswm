// Derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

//! Document operations: panels (tab groups of windows) docked, floating or hidden.

use std::collections::HashSet;

use indexmap::IndexMap;
use serde_json::Value;

use crate::geom::Rect;
use crate::ids::uid;
use crate::tree::{find_node, find_stage, insert_beside, normalize, panels_of, remove_node, replace_node};
use crate::types::{
    Axis, Document, Edge, FloatingLayer, FloatingPanel, Framing, HiddenPanel, Navigation, Node, PanelNode,
    RestoreTarget, SplitNode, StageNode, ViewRecord,
};

pub enum PanelLocation<'a> {
    Docked(&'a PanelNode),
    Floating(&'a FloatingPanel),
    Hidden(&'a HiddenPanel),
}

impl PanelLocation<'_> {
    pub fn panel(&self) -> &PanelNode {
        match self {
            PanelLocation::Docked(p) => p,
            PanelLocation::Floating(f) => &f.panel,
            PanelLocation::Hidden(h) => &h.panel,
        }
    }
}

pub fn all_panels(doc: &Document) -> Vec<&PanelNode> {
    let mut out = panels_of(doc.root.as_ref());
    out.extend(doc.floating.iter().map(|f| &f.panel));
    out.extend(doc.hidden.iter().map(|h| &h.panel));
    out
}

pub fn locate_panel<'a>(doc: &'a Document, panel_id: &str) -> Option<PanelLocation<'a>> {
    if let Some(Node::Panel(p)) = find_node(doc.root.as_ref(), panel_id) {
        return Some(PanelLocation::Docked(p));
    }
    if let Some(f) = doc.floating.iter().find(|f| f.panel.id == panel_id) {
        return Some(PanelLocation::Floating(f));
    }
    doc.hidden.iter().find(|h| h.panel.id == panel_id).map(PanelLocation::Hidden)
}

pub fn panel_of_view<'a>(doc: &'a Document, view_id: &str) -> Option<&'a PanelNode> {
    all_panels(doc).into_iter().find(|p| p.views.iter().any(|v| v == view_id))
}

/// Replace a panel wherever it lives. An empty panel is removed.
pub fn update_panel(doc: &Document, mut panel: PanelNode) -> Document {
    if panel.views.is_empty() {
        return remove_panel(doc, &panel.id);
    }
    if !panel.views.contains(&panel.selected) {
        panel.selected = panel.views[0].clone();
    }
    let mut next = doc.clone();
    match locate_panel(doc, &panel.id) {
        None => return next,
        Some(PanelLocation::Docked(_)) => {
            next.root = replace_node(doc.root.as_ref(), &panel.id.clone(), &Node::Panel(panel));
        }
        Some(PanelLocation::Floating(_)) => {
            for f in &mut next.floating {
                if f.panel.id == panel.id {
                    f.panel = panel.clone();
                }
            }
        }
        Some(PanelLocation::Hidden(_)) => {
            for h in &mut next.hidden {
                if h.panel.id == panel.id {
                    h.panel = panel.clone();
                }
            }
        }
    }
    next
}

pub fn remove_panel(doc: &Document, panel_id: &str) -> Document {
    let mut next = doc.clone();
    match locate_panel(doc, panel_id) {
        None => {}
        Some(PanelLocation::Docked(_)) => next.root = remove_node(doc.root.as_ref(), panel_id),
        Some(PanelLocation::Floating(_)) => next.floating.retain(|f| f.panel.id != panel_id),
        Some(PanelLocation::Hidden(_)) => next.hidden.retain(|h| h.panel.id != panel_id),
    }
    next
}

/// Detach a window from its panel, keeping its record.
pub fn detach_view(doc: &Document, view_id: &str) -> Document {
    let Some(panel) = panel_of_view(doc, view_id) else { return doc.clone() };
    let index = panel.views.iter().position(|v| v == view_id).unwrap_or(0);
    let views: Vec<String> = panel.views.iter().filter(|v| *v != view_id).cloned().collect();
    let mut selected = panel.selected.clone();
    if selected == view_id {
        selected = views.get(index.min(views.len().saturating_sub(1))).cloned().unwrap_or_default();
    }
    update_panel(doc, PanelNode { id: panel.id.clone(), views, selected })
}

pub fn close_view(doc: &Document, view_id: &str) -> Document {
    let mut next = detach_view(doc, view_id);
    next.views.shift_remove(view_id);
    next
}

pub fn select_view(doc: &Document, view_id: &str) -> Document {
    match panel_of_view(doc, view_id) {
        Some(p) if p.selected != view_id => {
            update_panel(doc, PanelNode { selected: view_id.to_owned(), ..p.clone() })
        }
        _ => doc.clone(),
    }
}

pub fn add_tab(doc: &Document, panel_id: &str, view_id: &str, index: Option<usize>, select: bool) -> Document {
    let Some(location) = locate_panel(doc, panel_id) else { return doc.clone() };
    let panel = location.panel();
    let mut views: Vec<String> = panel.views.iter().filter(|v| *v != view_id).cloned().collect();
    let at = index.map_or(views.len(), |i| i.min(views.len()));
    views.insert(at, view_id.to_owned());
    let selected = if select || panel.selected.is_empty() { view_id.to_owned() } else { panel.selected.clone() };
    update_panel(doc, PanelNode { id: panel.id.clone(), views, selected })
}

pub fn reorder_tabs(doc: &Document, panel_id: &str, order: &[String]) -> Document {
    let Some(location) = locate_panel(doc, panel_id) else { return doc.clone() };
    let views = &location.panel().views;
    if order.len() != views.len() || order.iter().any(|id| !views.contains(id)) {
        return doc.clone();
    }
    update_panel(doc, PanelNode { views: order.to_vec(), ..location.panel().clone() })
}

#[derive(Clone, Debug, PartialEq)]
pub enum InsertTarget {
    Beside { beside: String, edge: Edge, share: Option<f64> },
    Into { into: String, index: Option<usize> },
}

/// Insert a panel that is not currently in the document.
pub fn insert_panel(doc: &Document, panel: PanelNode, target: &InsertTarget) -> Document {
    match target {
        InsertTarget::Into { into, index } => {
            if let Some(Node::Stage(stage)) = find_node(doc.root.as_ref(), into) {
                return match &stage.child {
                    None => {
                        let filled = Node::stage(stage.id.clone(), Some(Node::Panel(panel)));
                        Document { root: replace_node(doc.root.as_ref(), &stage.id, &filled), ..doc.clone() }
                    }
                    Some(child) => {
                        let first = panels_of(Some(child))[0].id.clone();
                        merge_into(doc, panel, &first, *index)
                    }
                };
            }
            merge_into(doc, panel, into, *index)
        }
        InsertTarget::Beside { beside, edge, share } => {
            let Some(root) = &doc.root else {
                return Document { root: Some(Node::Panel(panel)), ..doc.clone() };
            };
            if find_node(Some(root), beside).is_none() {
                let fallback = InsertTarget::Beside { beside: root.id().to_owned(), edge: *edge, share: None };
                return insert_panel(doc, panel, &fallback);
            }
            let root = insert_beside(Some(root), beside, Node::Panel(panel), *edge, &uid("split"), share.unwrap_or(0.5));
            Document { root: Some(root), ..doc.clone() }
        }
    }
}

fn merge_into(doc: &Document, panel: PanelNode, into_id: &str, index: Option<usize>) -> Document {
    let Some(location) = locate_panel(doc, into_id) else { return doc.clone() };
    let target = location.panel();
    let mut views = target.views.clone();
    let at = index.unwrap_or(views.len()).min(views.len());
    views.splice(at..at, panel.views.iter().cloned());
    update_panel(doc, PanelNode { id: target.id.clone(), views, selected: panel.selected })
}

pub fn float_panel(doc: &Document, panel: PanelNode, rect: Rect, layer: FloatingLayer) -> Document {
    let z = doc.floating.iter().map(|f| f.z).fold(0.0, f64::max) + 1.0;
    let mut next = remove_panel(doc, &panel.id);
    next.floating.push(FloatingPanel { panel, rect: clamp_float(rect), z, layer });
    next
}

pub fn clamp_float(rect: Rect) -> Rect {
    let w = rect.w.clamp(0.02, 1.0);
    let h = rect.h.clamp(0.02, 1.0);
    Rect {
        w,
        h,
        x: rect.x.max(-w + 0.05).min(1.0 - w.min(0.05)),
        y: rect.y.max(0.0).min(1.0 - h.min(0.05)),
    }
}

pub fn raise_float(doc: &Document, panel_id: &str) -> Document {
    let top = doc.floating.iter().map(|f| f.z).fold(0.0, f64::max);
    let mut next = doc.clone();
    match next.floating.iter_mut().find(|f| f.panel.id == panel_id) {
        Some(f) if f.z != top => f.z = top + 1.0,
        _ => {}
    }
    next
}

/// Remember how to restore a docked panel: beside a surviving neighbour.
pub fn restore_target_for(doc: &Document, panel_id: &str) -> Option<RestoreTarget> {
    match locate_panel(doc, panel_id)? {
        PanelLocation::Floating(f) => Some(RestoreTarget::Floating { rect: f.rect, layer: f.layer }),
        PanelLocation::Hidden(h) => Some(h.restore.clone()),
        PanelLocation::Docked(_) => {
            let Some(parent) = parent_split(doc.root.as_ref(), panel_id) else {
                if let Some(stage) = find_stage(doc.root.as_ref()) {
                    if stage.child.as_ref().is_some_and(|c| c.id() == panel_id) {
                        return Some(RestoreTarget::Tab { panel: stage.id.clone() });
                    }
                }
                let beside = doc.root.as_ref().map(|r| r.id().to_owned()).unwrap_or_default();
                return Some(RestoreTarget::Docked { beside, edge: Edge::Left, share: 0.5 });
            };
            let index = parent.children.iter().position(|c| c.id() == panel_id)?;
            let after = index + 1 < parent.children.len();
            let neighbour_index = if after { index + 1 } else { index - 1 };
            // The neighbour absorbs this panel's space, so restore the same fraction of their sum.
            let own = parent.weights[index];
            let share = own / (own + parent.weights[neighbour_index]);
            let edge = match (parent.axis, after) {
                (Axis::X, true) => Edge::Left,
                (Axis::X, false) => Edge::Right,
                (Axis::Y, true) => Edge::Top,
                (Axis::Y, false) => Edge::Bottom,
            };
            Some(RestoreTarget::Docked { beside: parent.children[neighbour_index].id().to_owned(), edge, share })
        }
    }
}

pub fn parent_split<'a>(root: Option<&'a Node>, id: &str) -> Option<&'a SplitNode> {
    match root? {
        Node::Panel(_) => None,
        Node::Stage(s) => parent_split(s.child.as_deref(), id),
        Node::Split(s) => {
            if s.children.iter().any(|c| c.id() == id) {
                Some(s)
            } else {
                s.children.iter().find_map(|c| parent_split(Some(c), id))
            }
        }
    }
}

pub fn hide_panel(doc: &Document, panel_id: &str) -> Document {
    let panel = match locate_panel(doc, panel_id) {
        None | Some(PanelLocation::Hidden(_)) => return doc.clone(),
        Some(location) => location.panel().clone(),
    };
    let restore = restore_target_for(doc, panel_id).expect("located panel has a restore target");
    let mut next = remove_panel(doc, panel_id);
    next.hidden.push(HiddenPanel { panel, restore });
    next
}

pub fn restore_panel(doc: &Document, panel_id: &str, fallback_layer: FloatingLayer) -> Document {
    let Some(hidden) = doc.hidden.iter().find(|h| h.panel.id == panel_id).cloned() else {
        return doc.clone();
    };
    let mut without = doc.clone();
    without.hidden.retain(|h| h.panel.id != panel_id);
    let HiddenPanel { restore, panel } = hidden;
    match &restore {
        RestoreTarget::Floating { rect, layer } => return float_panel(&without, panel, *rect, *layer),
        RestoreTarget::Tab { panel: target } => {
            let shown = matches!(
                locate_panel(&without, target),
                Some(PanelLocation::Docked(_) | PanelLocation::Floating(_))
            );
            let is_stage = find_node(without.root.as_ref(), target).is_some_and(Node::is_stage);
            if shown || is_stage {
                return insert_panel(&without, panel, &InsertTarget::Into { into: target.clone(), index: None });
            }
        }
        RestoreTarget::Docked { beside, edge, share } => {
            if find_node(without.root.as_ref(), beside).is_some() {
                let target = InsertTarget::Beside { beside: beside.clone(), edge: *edge, share: Some(*share) };
                return insert_panel(&without, panel, &target);
            }
        }
    }
    if without.root.is_some() {
        return float_panel(&without, panel, Rect::new(0.25, 0.2, 0.5, 0.6), fallback_layer);
    }
    Document { root: Some(Node::Panel(panel)), ..without }
}

/// Rename a window everywhere it appears: its panel, its record, and the panel's selection.
pub fn rename_view(doc: &mut Document, from: &str, to: &str) {
    fn rename_in(panel: &mut PanelNode, from: &str, to: &str) {
        for v in &mut panel.views {
            if v == from {
                *v = to.to_owned();
            }
        }
        if panel.selected == from {
            panel.selected = to.to_owned();
        }
    }
    fn walk(node: &mut Node, from: &str, to: &str) {
        match node {
            Node::Panel(p) => rename_in(p, from, to),
            Node::Stage(s) => {
                if let Some(c) = &mut s.child {
                    walk(c, from, to);
                }
            }
            Node::Split(s) => {
                for c in &mut s.children {
                    walk(c, from, to);
                }
            }
        }
    }
    if let Some(root) = &mut doc.root {
        walk(root, from, to);
    }
    for f in &mut doc.floating {
        rename_in(&mut f.panel, from, to);
    }
    for h in &mut doc.hidden {
        rename_in(&mut h.panel, from, to);
    }
    if let Some(record) = doc.views.shift_remove(from) {
        doc.views.insert(to.to_owned(), record);
    }
}

pub fn view_ids(doc: &Document) -> Vec<String> {
    all_panels(doc).into_iter().flat_map(|p| p.views.iter().cloned()).collect()
}

// ------------------------------------------------------------------ sanitize

/// Repair anything inconsistent in a document from storage. Whatever arrives, this returns a
/// valid document and never panics.
///
/// - Windows without a record, with an unknown type, or shown twice are dropped, and so are
///   panels left without windows.
/// - Missing or duplicate node ids are replaced, so content is kept.
/// - Weights, floating rects, layers and restore targets fall back to sensible values.
/// - Only one stage is kept.
pub fn sanitize(input: &Value, is_known_type: &dyn Fn(&str) -> bool) -> Document {
    let empty = serde_json::Map::new();
    let src = input.as_object().unwrap_or(&empty);

    let mut records: IndexMap<String, ViewRecord> = IndexMap::new();
    if let Some(views) = src.get("views").and_then(Value::as_object) {
        for (id, record) in views {
            let Some(record) = record.as_object() else { continue };
            let Some(kind) = record.get("type").and_then(as_id) else { continue };
            if !is_known_type(kind) {
                continue;
            }
            let title = record.get("title").and_then(Value::as_str).map(str::to_owned);
            records.insert(id.clone(), ViewRecord { kind: kind.to_owned(), title });
        }
    }

    let mut s = Sanitizer { records: &records, shown: IndexMap::new(), ids: HashSet::new(), stages: 0 };
    let root = src.get("root").and_then(|r| s.fix_node(r, 0));
    let floating = src
        .get("floating")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|f| {
                    let f = f.as_object()?;
                    let panel = s.fix_panel(f.get("panel")?)?;
                    Some(FloatingPanel {
                        panel,
                        rect: clamp_float(fix_rect(f.get("rect"), Rect::new(0.2, 0.2, 0.4, 0.4))),
                        z: finite(f.get("z"), 1.0),
                        layer: if f.get("layer").and_then(Value::as_str) == Some("stage") {
                            FloatingLayer::Stage
                        } else {
                            FloatingLayer::Overlay
                        },
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let hidden = src
        .get("hidden")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|h| {
                    let h = h.as_object()?;
                    let panel = s.fix_panel(h.get("panel")?)?;
                    Some(HiddenPanel { panel, restore: fix_restore(h.get("restore")) })
                })
                .collect()
        })
        .unwrap_or_default();

    let views = s.shown.keys().map(|id| (id.clone(), records[id].clone())).collect();
    Document {
        schema: 1,
        version: src.get("version").filter(|v| v.is_string() || v.is_number()).cloned(),
        root: root.and_then(|r| normalize(&r)),
        floating,
        hidden,
        views,
        navigation: fix_navigation(src.get("navigation")),
    }
}

struct Sanitizer<'a> {
    records: &'a IndexMap<String, ViewRecord>,
    shown: IndexMap<String, ()>,
    ids: HashSet<String>,
    stages: usize,
}

impl Sanitizer<'_> {
    /// A node's id, or a fresh one if it's missing or already taken.
    fn claim(&mut self, id: Option<&Value>, prefix: &str) -> String {
        let next = match id.and_then(as_id) {
            Some(id) if !self.ids.contains(id) => id.to_owned(),
            _ => uid(prefix),
        };
        self.ids.insert(next.clone());
        next
    }

    fn fix_panel(&mut self, panel: &Value) -> Option<PanelNode> {
        let panel = panel.as_object()?;
        if panel.get("kind").and_then(Value::as_str) != Some("panel") {
            return None;
        }
        let mut views = Vec::new();
        for id in panel.get("views")?.as_array()? {
            let Some(id) = id.as_str() else { continue };
            if self.records.contains_key(id) && !self.shown.contains_key(id) {
                self.shown.insert(id.to_owned(), ());
                views.push(id.to_owned());
            }
        }
        if views.is_empty() {
            return None;
        }
        let selected = match panel.get("selected").and_then(Value::as_str) {
            Some(sel) if views.iter().any(|v| v == sel) => sel.to_owned(),
            _ => views[0].clone(),
        };
        Some(PanelNode { id: self.claim(panel.get("id"), "panel"), views, selected })
    }

    fn fix_node(&mut self, node: &Value, depth: usize) -> Option<Node> {
        let obj = node.as_object()?;
        if depth > 64 {
            return None;
        }
        match obj.get("kind").and_then(Value::as_str) {
            Some("panel") => self.fix_panel(node).map(Node::Panel),
            Some("stage") => {
                // One stage only: a second one keeps its content as an ordinary node.
                self.stages += 1;
                if self.stages > 1 {
                    return obj.get("child").and_then(|c| self.fix_node(c, depth + 1));
                }
                let id = self.claim(obj.get("id"), "stage");
                let child = obj.get("child").and_then(|c| self.fix_node(c, depth + 1)).filter(|c| !c.is_stage());
                Some(Node::Stage(StageNode { id, child: child.map(Box::new) }))
            }
            Some("split") => {
                let given = obj.get("children")?.as_array()?;
                let id = self.claim(obj.get("id"), "split");
                let weights_in = obj.get("weights").and_then(Value::as_array);
                let mut children = Vec::new();
                let mut weights = Vec::new();
                for (i, child) in given.iter().enumerate() {
                    let Some(fixed) = self.fix_node(child, depth + 1) else { continue };
                    children.push(fixed);
                    let w = weights_in.and_then(|ws| ws.get(i)).and_then(Value::as_f64);
                    weights.push(w.filter(|w| w.is_finite() && *w > 0.0).unwrap_or(1.0));
                }
                if children.is_empty() {
                    return None;
                }
                let axis = if obj.get("axis").and_then(Value::as_str) == Some("y") { Axis::Y } else { Axis::X };
                normalize(&Node::Split(SplitNode { id, axis, weights, children }))
            }
            _ => None,
        }
    }
}

fn as_id(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty())
}

fn finite(value: Option<&Value>, fallback: f64) -> f64 {
    value.and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(fallback)
}

fn fix_rect(rect: Option<&Value>, fallback: Rect) -> Rect {
    match rect.and_then(Value::as_object) {
        None => fallback,
        Some(r) => Rect::new(
            finite(r.get("x"), fallback.x),
            finite(r.get("y"), fallback.y),
            finite(r.get("w"), fallback.w),
            finite(r.get("h"), fallback.h),
        ),
    }
}

fn fix_restore(restore: Option<&Value>) -> RestoreTarget {
    let fallback_rect = Rect::new(0.2, 0.2, 0.5, 0.5);
    let fallback = RestoreTarget::Floating { rect: fallback_rect, layer: FloatingLayer::Overlay };
    let Some(r) = restore.and_then(Value::as_object) else { return fallback };
    let layer = |r: &serde_json::Map<String, Value>| {
        if r.get("layer").and_then(Value::as_str) == Some("stage") { FloatingLayer::Stage } else { FloatingLayer::Overlay }
    };
    match r.get("kind").and_then(Value::as_str) {
        Some("floating") => {
            RestoreTarget::Floating { rect: clamp_float(fix_rect(r.get("rect"), fallback_rect)), layer: layer(r) }
        }
        Some("docked") => {
            let beside = r.get("beside").and_then(as_id);
            let edge = r.get("edge").and_then(|e| serde_json::from_value::<Edge>(e.clone()).ok());
            match (beside, edge) {
                (Some(beside), Some(edge)) => RestoreTarget::Docked {
                    beside: beside.to_owned(),
                    edge,
                    share: finite(r.get("share"), 0.3).clamp(0.05, 0.95),
                },
                _ => fallback,
            }
        }
        Some("tab") => match r.get("panel").and_then(as_id) {
            Some(panel) => RestoreTarget::Tab { panel: panel.to_owned() },
            None => fallback,
        },
        _ => fallback,
    }
}

fn fix_navigation(navigation: Option<&Value>) -> Option<Navigation> {
    let nav = navigation?.as_object()?;
    let strings = |v: Option<&Value>| {
        v.and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>())
    };
    let frame = strings(nav.get("frame"));
    let framings = nav.get("framings").and_then(Value::as_array).map(|list| {
        list.iter()
            .filter_map(|f| {
                let f = f.as_object()?;
                Some(Framing {
                    id: f.get("id").and_then(as_id)?.to_owned(),
                    name: f.get("name")?.as_str()?.to_owned(),
                    frame: strings(f.get("frame")).unwrap_or_default(),
                })
            })
            .collect()
    });
    (frame.is_some() || framings.is_some()).then_some(Navigation { frame, framings })
}
