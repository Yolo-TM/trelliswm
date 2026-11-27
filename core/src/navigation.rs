// Derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

//! Camera navigation, without the DOM: frames any node or contiguous sibling range. Rubber-banded
//! zoom (up to 1.35× the layout, 30% edge overshoot) that springs to the best fit after a gesture;
//! maximize that restores the exact prior framing; overview that toggles back; a history of
//! visits by their windows; saved framings (views 1–9) that follow surviving windows.
//! Floating windows are never camera targets.

use crate::geom::{Point, Rect, UNIT};
use crate::motion::RectSpring;
use crate::spatial::{
    best_fit, focus_layout, frame_leaves, hierarchy_step, leaf_ids, maximize_transition, nav_node,
    nav_parent, record_visit, rectangle_camera, saved_frame_destination, MaximizeSession, Step, Visit,
};
use crate::tree::{find_stage, Entries, LayoutMetrics};
use crate::types::{Document, Framing, Navigation, Node};

const MAX_HISTORY: usize = 100;
/// Wheel stepping: deltas add up until they're worth a step.
const WHEEL_STEP_PX: f64 = 12.0;
const WHEEL_STEP_INTERVAL_MS: f64 = 140.0;
const WHEEL_RESET_MS: f64 = 260.0;

#[derive(Clone, Debug)]
pub struct Navigator {
    entries: Entries,
    root: Option<Node>,
    stage: Option<String>,
    floating: Vec<String>,
    framed: Option<String>,
    framed_leaves: Vec<String>,
    visits: Vec<Visit>,
    visit_index: usize,
    session: Option<MaximizeSession>,
    overview_return: Option<Vec<String>>,
    framings: Vec<Framing>,
    gesture: bool,
    /// The target a gesture would settle on, while one is running.
    pub snap_candidate: Option<String>,
    pub camera: RectSpring,
    pub reduced_motion: bool,
    wheel: WheelStep,
    marquee: Option<Marquee>,
}

#[derive(Clone, Copy, Debug)]
struct WheelStep {
    last: f64,
    total: f64,
    stepped_at: f64,
    direction: f64,
}

impl Default for WheelStep {
    fn default() -> Self {
        Self { last: f64::NEG_INFINITY, total: 0.0, stepped_at: f64::NEG_INFINITY, direction: 0.0 }
    }
}

/// A rectangle being drawn (in viewport px), with the camera when it started.
#[derive(Clone, Debug)]
pub struct Marquee {
    pub from: Point,
    pub to: Point,
    view: Rect,
    viewport: Rect,
    pub candidate: Option<String>,
}

impl Default for Navigator {
    fn default() -> Self {
        Self {
            entries: Entries::new(),
            root: None,
            stage: None,
            floating: Vec::new(),
            framed: None,
            framed_leaves: Vec::new(),
            visits: vec![Visit { id: String::new(), leaves: Vec::new() }],
            visit_index: 0,
            session: None,
            overview_return: None,
            framings: Vec::new(),
            gesture: false,
            snap_candidate: None,
            camera: RectSpring::new(UNIT),
            reduced_motion: false,
            wheel: WheelStep::default(),
            marquee: None,
        }
    }
}

impl Navigator {
    fn root_id(&self) -> String {
        self.root.as_ref().map(|r| r.id().to_owned()).unwrap_or_default()
    }

    pub fn entries(&self) -> &Entries {
        &self.entries
    }

    pub fn framed(&self) -> Option<&str> {
        self.framed.as_deref()
    }

    pub fn framed_node(&self) -> Option<&Node> {
        self.framed.as_ref().and_then(|id| self.entries.get(id)).map(|e| &e.node)
    }

    /// The world rect the camera settles on.
    pub fn target_rect(&self) -> Rect {
        self.rect_of(self.framed.as_deref())
    }

    pub fn gesture(&self) -> bool {
        self.gesture
    }

    pub fn marquee(&self) -> Option<&Marquee> {
        self.marquee.as_ref()
    }

    pub fn can_go_back(&self) -> bool {
        self.visit_index > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.visit_index + 1 < self.visits.len()
    }

    // ---------------------------------------------------------------- framing

    /// Recompute targets after a layout change; the framing follows its windows.
    pub fn sync(&mut self, doc: &Document, metrics: Option<&dyn LayoutMetrics>) {
        self.root = doc.root.clone();
        self.stage = find_stage(doc.root.as_ref()).map(|s| s.id.clone());
        self.floating = doc.floating.iter().map(|f| f.panel.id.clone()).collect();
        self.entries = focus_layout(doc.root.as_ref(), metrics);
        match self.framed.clone() {
            Some(framed) if !self.entries.contains_key(&framed) => {
                let surviving: Vec<String> =
                    self.framed_leaves.iter().filter(|id| self.entries.contains_key(*id)).cloned().collect();
                let next = if surviving.is_empty() { None } else { frame_leaves(self.root.as_ref(), &surviving) };
                self.framed = next.filter(|n| *n != self.root_id());
                self.framed_leaves = self.leaves_of(self.framed.as_deref());
            }
            Some(framed) => self.framed_leaves = self.leaves_of(Some(&framed)),
            None => {}
        }
        if self.session.as_ref().is_some_and(|s| !self.entries.contains_key(&s.id)) {
            self.session = None;
        }
        self.retarget();
    }

    fn leaves_of(&self, id: Option<&str>) -> Vec<String> {
        match id {
            Some(id) => self.entries.get(id).map(|e| leaf_ids(Some(&e.node))).unwrap_or_default(),
            None => Vec::new(),
        }
    }

    fn rect_of(&self, id: Option<&str>) -> Rect {
        id.and_then(|id| self.entries.get(id)).map(|e| e.rect).unwrap_or(UNIT)
    }

    fn retarget(&mut self) {
        let target = self.rect_of(self.framed.as_deref());
        if !self.camera.target.same(&target, 1e-9) {
            self.camera.target = target;
            if self.reduced_motion {
                self.camera.finish();
            }
        }
    }

    /// Frame a node or sibling range (None: everything). Floats frame the desktop they belong to.
    /// Returns whether the framing changed.
    pub fn focus(&mut self, id: Option<&str>, record: bool) -> bool {
        let mut id = id.map(str::to_owned);
        if id.as_ref().is_some_and(|i| self.floating.contains(i)) {
            id = self.stage.clone();
        }
        id = id.filter(|i| self.entries.contains_key(i)).map(|i| nav_node(&self.entries, &i));
        if id.as_deref() == Some(self.root_id().as_str()) {
            id = None;
        }
        if self.session.as_ref().is_some_and(|s| Some(&s.id) != id.as_ref()) {
            self.session = None;
        }
        if record {
            let visit = Visit {
                id: id.clone().unwrap_or_else(|| self.root_id()),
                leaves: match &id {
                    Some(i) => self.leaves_of(Some(i)),
                    None => leaf_ids(self.root.as_ref()),
                },
            };
            record_visit(&mut self.visits, &mut self.visit_index, visit);
            if self.visits.len() > MAX_HISTORY {
                let excess = self.visits.len() - MAX_HISTORY;
                self.visits.drain(..excess);
                self.visit_index = self.visits.len() - 1;
            }
        }
        self.end_gesture();
        let changed = self.framed != id;
        self.framed_leaves = self.leaves_of(id.as_deref());
        self.framed = id;
        self.retarget();
        changed
    }

    fn end_gesture(&mut self) {
        self.gesture = false;
        self.snap_candidate = None;
        self.wheel = WheelStep::default();
    }

    /// Maximize a panel (focus it alone), or restore the exact prior framing.
    pub fn toggle(&mut self, id: &str) -> bool {
        if self.floating.iter().any(|f| f == id) || !self.entries.contains_key(id) {
            return false;
        }
        let node = nav_node(&self.entries, id);
        let focused = self.framed.clone().unwrap_or_else(|| self.root_id());
        let (destination, session) =
            maximize_transition(&self.entries, &self.root_id(), &focused, &node, self.session.as_ref());
        self.focus(Some(&destination), true);
        self.session = session;
        true
    }

    pub fn step_out(&mut self) {
        if let Some(framed) = self.framed.clone() {
            let parent = nav_parent(&self.entries, &framed);
            self.focus(parent.as_deref(), true);
        }
    }

    /// Step in toward `point` (world coordinates), by default the camera's centre.
    pub fn step_in(&mut self, point: Option<Point>) {
        let p = point.unwrap_or_else(|| self.camera.value.centre());
        let from = self.framed.clone().unwrap_or_else(|| self.root_id());
        let next = hierarchy_step(&self.entries, &from, Step::In, p);
        self.focus(Some(&next), true);
    }

    pub fn back(&mut self) {
        self.history_go(-1);
    }

    pub fn forward(&mut self) {
        self.history_go(1);
    }

    fn history_go(&mut self, direction: isize) {
        let next = self.visit_index as isize + direction;
        if next < 0 || next as usize >= self.visits.len() {
            return;
        }
        self.visit_index = next as usize;
        self.session = None;
        let destination = saved_frame_destination(self.root.as_ref(), &self.visits[next as usize].leaves);
        // With none of its windows left, a visit falls back to the desktop.
        let fallback = self.stage.clone();
        self.focus(destination.or(fallback).as_deref(), false);
    }

    /// Show everything.
    pub fn overview(&mut self) {
        if self.framed.is_some() {
            self.overview_return = Some(self.framed_leaves.clone());
        }
        self.focus(None, true);
    }

    /// Show everything, and back to the previous framing.
    pub fn toggle_overview(&mut self) {
        if self.framed.is_none() {
            if let Some(leaves) = self.overview_return.take() {
                let destination = saved_frame_destination(self.root.as_ref(), &leaves);
                self.focus(destination.as_deref(), true);
            }
        } else {
            self.overview();
        }
    }

    /// Frame the smallest target holding all of these nodes.
    pub fn frame(&mut self, ids: &[String]) {
        let leaves: Vec<String> = ids
            .iter()
            .flat_map(|id| match self.entries.get(id) {
                Some(e) => leaf_ids(Some(&e.node)),
                None => Vec::new(),
            })
            .collect();
        if leaves.is_empty() {
            return;
        }
        let target = frame_leaves(self.root.as_ref(), &leaves);
        self.focus(target.as_deref(), true);
    }

    pub fn frame_desktop(&mut self) {
        let stage = self.stage.clone();
        self.focus(stage.as_deref(), true);
    }

    /// Keep a newly opened or activated docked panel in frame; floats need the desktop in frame.
    pub fn ensure_visible(&mut self, panel_id: &str) {
        let Some(framed) = self.framed.clone() else { return };
        let Some(node) = self.entries.get(&framed).map(|e| e.node.clone()) else { return };
        if self.floating.iter().any(|f| f == panel_id) {
            match &self.stage {
                Some(stage) if crate::spatial::contains_node(&node, stage) => {}
                stage => {
                    let stage = stage.clone();
                    self.focus(stage.as_deref(), true);
                }
            }
            return;
        }
        if crate::spatial::contains_node(&node, panel_id) {
            return;
        }
        let mut leaves = self.framed_leaves.clone();
        leaves.push(panel_id.to_owned());
        let target = frame_leaves(self.root.as_ref(), &leaves);
        self.focus(target.as_deref(), true);
    }

    /// Widen the framing to include these nodes (after a move).
    pub fn include(&mut self, ids: &[String]) {
        if self.framed.is_none() {
            return;
        }
        let mut leaves: Vec<String> =
            self.framed_leaves.iter().filter(|id| self.entries.contains_key(*id)).cloned().collect();
        leaves.extend(ids.iter().cloned());
        let target = frame_leaves(self.root.as_ref(), &leaves);
        self.focus(target.as_deref(), true);
    }

    // ---------------------------------------------------------------- gestures

    /// Zoom the camera by `factor` around `pivot` and pan by `pan`, both as fractions of the
    /// viewport (pivot 0–1 from the top left; pan positive = content follows the fingers).
    pub fn zoom(&mut self, factor: f64, pivot: Point, pan: Point) {
        if self.entries.is_empty() {
            return;
        }
        self.gesture = true;
        self.camera.velocity = Rect::default();
        let c = self.camera.value;
        let min = self.entries.values().map(|e| e.rect.w.min(e.rect.h)).fold(f64::INFINITY, f64::min) * 0.65;
        let factor = factor.min(1.35 / c.w.max(c.h)).max(min / c.w.min(c.h));
        let w = c.w * factor;
        let h = c.h * factor;
        let x = c.x + c.w * pivot.x * (1.0 - factor) - pan.x * c.w;
        let y = c.y + c.h * pivot.y * (1.0 - factor) - pan.y * c.h;
        let next = Rect::new(x.min(1.0 - w * 0.7).max(-w * 0.3), y.min(1.0 - h * 0.7).max(-h * 0.3), w, h);
        self.camera.jump(next);
        self.snap_candidate = Some(best_fit(&self.camera.value, &self.entries)).filter(|s| !s.is_empty());
    }

    /// After a gesture, frame whatever fits the camera best.
    pub fn finish_gesture(&mut self) {
        if !self.gesture {
            return;
        }
        let best = best_fit(&self.camera.value, &self.entries);
        self.focus(Some(&best), true);
    }

    /// A scroll that steps the hierarchy (with the step modifier held, or a notched wheel while
    /// zooming). `delta` in px (positive = away from the user = out), `point` in world units.
    pub fn wheel_step(&mut self, delta: f64, now_ms: f64, point: Point) {
        let direction = delta.signum();
        if delta == 0.0 {
            return;
        }
        if now_ms - self.wheel.last > WHEEL_RESET_MS || direction != self.wheel.direction {
            self.wheel = WheelStep::default();
        }
        self.wheel.last = now_ms;
        self.wheel.direction = direction;
        self.wheel.total += delta;
        if now_ms - self.wheel.stepped_at >= WHEEL_STEP_INTERVAL_MS && self.wheel.total.abs() >= WHEEL_STEP_PX {
            let stepped_at = now_ms;
            let from = self.framed.clone().unwrap_or_else(|| self.root_id());
            let step = if self.wheel.total > 0.0 { Step::Out } else { Step::In };
            let next = hierarchy_step(&self.entries, &from, step, point);
            self.focus(Some(&next), true);
            // focus() clears the accumulator; keep the timing so a fast wheel doesn't skip levels.
            self.wheel = WheelStep { last: now_ms, total: 0.0, stepped_at, direction };
        }
    }

    pub fn marquee_begin(&mut self, at: Point, viewport: Rect) {
        self.end_gesture();
        self.marquee = Some(Marquee { from: at, to: at, view: self.camera.value, viewport, candidate: None });
    }

    pub fn marquee_move(&mut self, to: Point) {
        let Some(m) = &mut self.marquee else { return };
        m.to = to;
        let world = rectangle_camera(m.from, m.to, &m.viewport, &m.view);
        let big_enough = (m.to.x - m.from.x).abs() >= 8.0 && (m.to.y - m.from.y).abs() >= 8.0;
        m.candidate = big_enough.then(|| best_fit(&world, &self.entries)).filter(|s| !s.is_empty());
    }

    /// The world rect the marquee covers, for drawing it.
    pub fn marquee_world(&self) -> Option<Rect> {
        self.marquee.as_ref().map(|m| rectangle_camera(m.from, m.to, &m.viewport, &m.view))
    }

    pub fn marquee_end(&mut self, commit: bool) {
        let Some(m) = self.marquee.take() else { return };
        let target = if commit { m.candidate.or(self.framed.clone()) } else { self.framed.clone() };
        self.focus(target.as_deref(), true);
    }

    // ---------------------------------------------------------------- saved views

    /// Save the current framing as view `slot` (1–9).
    pub fn save_view(&mut self, slot: u8) {
        let id = format!("view-{slot}");
        let frame = if self.framed.is_some() { self.framed_leaves.clone() } else { leaf_ids(self.root.as_ref()) };
        self.framings.retain(|f| f.id != id);
        self.framings.push(Framing { id, name: slot.to_string(), frame });
    }

    /// Go to saved view `slot`. Returns false when it doesn't exist or none of its windows remain.
    pub fn go_view(&mut self, slot: u8) -> bool {
        let id = format!("view-{slot}");
        let Some(framing) = self.framings.iter().find(|f| f.id == id) else { return false };
        let Some(destination) = saved_frame_destination(self.root.as_ref(), &framing.frame) else { return false };
        self.focus(Some(&destination), true);
        true
    }

    pub fn saved_views(&self) -> Vec<u8> {
        self.framings.iter().filter_map(|f| f.id.strip_prefix("view-")?.parse().ok()).collect()
    }

    // ---------------------------------------------------------------- persistence

    pub fn serialize(&self) -> Option<Navigation> {
        let frame = self.framed.as_ref().map(|_| self.framed_leaves.clone());
        let framings = (!self.framings.is_empty()).then(|| self.framings.clone());
        (frame.is_some() || framings.is_some()).then_some(Navigation { frame, framings })
    }

    /// Restore from a saved document; call after `sync`.
    pub fn restore(&mut self, navigation: Option<&Navigation>) {
        self.framings = navigation.and_then(|n| n.framings.clone()).unwrap_or_default();
        let leaves = navigation.and_then(|n| n.frame.clone()).unwrap_or_default();
        let destination =
            if leaves.is_empty() { None } else { saved_frame_destination(self.root.as_ref(), &leaves) };
        self.visits = vec![Visit { id: self.root_id(), leaves: leaf_ids(self.root.as_ref()) }];
        self.visit_index = 0;
        self.session = None;
        self.overview_return = None;
        self.framed = None;
        self.framed_leaves.clear();
        match destination {
            Some(d) => {
                self.focus(Some(&d), true);
            }
            None => self.retarget(),
        }
        self.camera.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Axis;

    fn doc() -> Document {
        // workspace = [writing = notes / mail] | finder
        let writing = Node::split("writing", Axis::Y, &[0.5, 0.5], vec![Node::panel("notes", &["n"]), Node::panel("mail", &["m"])]);
        let root = Node::split("workspace", Axis::X, &[0.5, 0.5], vec![writing, Node::panel("finder", &["f"])]);
        Document { root: Some(root), ..Default::default() }
    }

    fn nav() -> Navigator {
        let mut n = Navigator { reduced_motion: true, ..Default::default() };
        n.sync(&doc(), None);
        n
    }

    #[test]
    fn focus_steps_and_history() {
        let mut n = nav();
        n.step_in(Some(Point::new(0.2, 0.8)));
        assert_eq!(n.framed(), Some("writing"));
        assert_eq!(n.camera.value, Rect::new(0.0, 0.0, 0.5, 1.0));
        n.step_in(Some(Point::new(0.2, 0.8)));
        assert_eq!(n.framed(), Some("mail"));
        n.step_out();
        assert_eq!(n.framed(), Some("writing"));
        n.back();
        assert_eq!(n.framed(), Some("mail"));
        n.forward();
        assert_eq!(n.framed(), Some("writing"));
        n.step_out();
        assert_eq!(n.framed(), None, "the root frames as 'everything'");
    }

    #[test]
    fn maximize_restores_the_prior_framing() {
        let mut n = nav();
        n.focus(Some("writing"), true);
        n.toggle("notes");
        assert_eq!(n.framed(), Some("notes"));
        n.toggle("notes");
        assert_eq!(n.framed(), Some("writing"));
    }

    #[test]
    fn overview_toggles_back() {
        let mut n = nav();
        n.focus(Some("finder"), true);
        n.toggle_overview();
        assert_eq!(n.framed(), None);
        n.toggle_overview();
        assert_eq!(n.framed(), Some("finder"));
    }

    #[test]
    fn zoom_gesture_snaps_to_the_best_fit() {
        let mut n = nav();
        // Pinch in around the right half's centre until roughly 'finder' fills the view.
        for _ in 0..10 {
            n.zoom(0.93, Point::new(0.75, 0.5), Point::default());
        }
        assert!(n.gesture());
        assert_eq!(n.snap_candidate.as_deref(), Some("finder"));
        n.finish_gesture();
        assert_eq!(n.framed(), Some("finder"));
        assert!(!n.gesture());
    }

    #[test]
    fn zoom_is_rubber_banded() {
        let mut n = nav();
        for _ in 0..50 {
            n.zoom(1.2, Point::new(0.5, 0.5), Point::default());
        }
        assert!(n.camera.value.w <= 1.35 + 1e-9);
        for _ in 0..50 {
            n.zoom(1.0, Point::new(0.5, 0.5), Point::new(1.0, 0.0));
        }
        assert!(n.camera.value.x >= -n.camera.value.w * 0.3 - 1e-9);
    }

    #[test]
    fn wheel_steps_need_enough_delta_and_spacing() {
        let mut n = nav();
        n.wheel_step(-5.0, 0.0, Point::new(0.2, 0.8));
        assert_eq!(n.framed(), None);
        n.wheel_step(-10.0, 10.0, Point::new(0.2, 0.8));
        assert_eq!(n.framed(), Some("writing"));
        n.wheel_step(-20.0, 50.0, Point::new(0.2, 0.8));
        assert_eq!(n.framed(), Some("writing"), "too soon after the last step");
        n.wheel_step(-20.0, 200.0, Point::new(0.2, 0.8));
        assert_eq!(n.framed(), Some("mail"));
    }

    #[test]
    fn saved_views_follow_their_windows() {
        let mut n = nav();
        n.focus(Some("writing"), true);
        n.save_view(1);
        n.focus(None, true);
        assert!(n.go_view(1));
        assert_eq!(n.framed(), Some("writing"));
        assert!(!n.go_view(2));
        assert_eq!(n.saved_views(), vec![1]);
    }

    #[test]
    fn marquee_frames_what_it_covers() {
        let mut n = nav();
        let viewport = Rect::new(0.0, 0.0, 1000.0, 500.0);
        n.marquee_begin(Point::new(510.0, 10.0), viewport);
        n.marquee_move(Point::new(990.0, 490.0));
        assert_eq!(n.marquee().unwrap().candidate.as_deref(), Some("finder"));
        n.marquee_end(true);
        assert_eq!(n.framed(), Some("finder"));
    }

    #[test]
    fn framing_follows_windows_when_the_layout_changes() {
        let mut n = nav();
        n.focus(Some("writing"), true);
        let mut d = doc();
        d.root = crate::tree::remove_node(d.root.as_ref(), "mail");
        n.sync(&d, None);
        assert_eq!(n.framed(), Some("notes"));
    }
}
