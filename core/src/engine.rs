//! The window manager: windows become panels in a per-output, per-desktop arrangement (a layout
//! document plus a camera). The KWin shim feeds events in and applies what comes out:
//!
//! - `real`: the geometry a window actually gets, from where the camera settles. Windows outside
//!   the camera, inactive tabs and windows too small to use are parked off-screen.
//! - `visual`: where the window is drawn this frame, from the moving camera and the layout tween.
//!   The effect transforms the window's texture from its real geometry onto this rect.
//!
//! Uses the Trellis-derived model (LicenseRef-Danfessler-NonCommercial-1.0); private use only.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use crate::document::{
    add_tab, float_panel, hide_panel, locate_panel, panel_of_view, restore_panel, select_view, PanelLocation,
};
use crate::geom::{Point, Rect};
use crate::gestures::{is_notched_wheel, Tap, TapDetector, TouchGesture, TouchpadPinch, ZoomStep};
use crate::ids::uid;
use crate::motion::{LayoutTween, LAYOUT_MS};
use crate::navigation::Navigator;
use crate::resize::drag_boundary;
use crate::spatial::{apply_dock_target, drop_edge_band, frame_drop_target, leaf_ids, tile_drop_target, DockTarget};
use crate::tree::{find_node, find_stage, layout_rects, panels_of, Entries, LayoutMetrics};
use crate::types::{Axis, Document, Edge, FloatingLayer, Node, PanelNode, SplitNode, StageNode, ViewRecord};

pub type WindowId = u64;

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Space between docked windows, in px.
    pub gap: f64,
    /// Smallest a panel may be in the layout (px at "show everything").
    pub panel_min: (f64, f64),
    /// Content lays out at no less than this and is drawn scaled below it.
    pub content_min: (f64, f64),
    /// Below this on screen, a window shows its icon instead of its content.
    pub icon_below: (f64, f64),
    /// A group whose every part is smaller than this (px) shows as one tile.
    pub group_below: f64,
    /// Smallest the Desktop may be in the layout.
    pub stage_min: f64,
    /// Edge band of a window that docks beside it, as a fraction of its size.
    pub edge_band: f64,
    /// How long to pause over a window's centre to make a tab group.
    pub tab_hold_ms: f64,
    /// Distance from the screen edge that docks beside everything in view, in px.
    pub frame_band: f64,
    /// New windows dock beside the active one (else they float on the Desktop).
    pub dock_new_windows: bool,
    /// Touchscreen fingers for camera gestures.
    pub touch_fingers: usize,
    /// Larger hit areas for touch (tablet mode).
    pub tablet_mode: bool,
    /// Where parked windows go: this far right of every output.
    pub park_offset: f64,
    pub layout_ms: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            gap: 8.0,
            panel_min: (80.0, 64.0),
            // Real apps have their own minimum sizes (and KWin enforces them), so by default a
            // window only draws scaled when its slot is smaller than what the app accepts.
            content_min: (0.0, 0.0),
            icon_below: (160.0, 64.0),
            group_below: 48.0,
            stage_min: 120.0,
            edge_band: 0.28,
            tab_hold_ms: 450.0,
            frame_band: 24.0,
            dock_new_windows: true,
            touch_fingers: 3,
            tablet_mode: false,
            park_offset: 100_000.0,
            layout_ms: LAYOUT_MS,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    pub app: String,
    pub title: String,
    /// The client's own minimum size (px).
    pub min_size: (f64, f64),
    pub output: String,
    pub desktop: String,
    /// Current frame geometry (px).
    pub frame: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Drawn 1:1 at its real geometry.
    Live,
    /// Laid out larger than its slot and drawn scaled down into it; parked, so it takes no input.
    Scaled,
    /// Too small to use: drawn as its app icon and colour.
    Icon,
    /// Not on screen (outside the camera, or an inactive tab).
    Hidden,
    /// On the Desktop: the user places it; the engine only parks it when the Desktop is out of view.
    Floating,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowOut {
    pub id: WindowId,
    pub real: Rect,
    pub visual: Rect,
    pub mode: Mode,
    /// Whether `real` differs from what was last applied.
    pub moved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    /// Where a dragged window would go.
    DropSlot,
    /// The tab group a dragged window would join.
    TabTarget,
    /// What a camera gesture would settle on.
    SnapTarget,
    /// A rectangle being drawn to frame.
    Marquee,
    /// A window too small to use: its icon and app colour.
    IconCard,
    /// The tabs of a tab group.
    TabStrip,
    /// A group too small to see: one tile, lined with its splits. Clicking it zooms in.
    GroupTile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Overlay {
    pub kind: OverlayKind,
    pub output: String,
    pub rect: Rect,
    /// The window it's about (icon cards, tab strips: the selected tab).
    pub window: Option<WindowId>,
    /// Tab strips: every tab's window, in order.
    pub windows: Vec<WindowId>,
    /// Group tiles: the outlines of the parts inside.
    pub rects: Vec<Rect>,
    /// Group tiles: the group's node id.
    pub node: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    Pointer,
    Touch,
}

/// What a press at a point hits, for the shim's input filter.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Nothing,
    /// The gap between two docked windows: drag to resize both.
    Seam { split: String, index: usize },
    /// A window drawn scaled or as an icon: a click frames it.
    Inert { window: WindowId },
    /// A tab in a tab strip.
    Tab { window: WindowId },
    /// A group shown as one tile: a click frames it.
    Group { node: String },
}

#[derive(Clone, Debug, PartialEq)]
enum DropTarget {
    Dock(DockTarget),
    Tab { panel: String },
    Float { rect: Rect },
    /// Back where it was.
    None,
}

#[derive(Clone, Debug)]
struct Drag {
    window: WindowId,
    key: String,
    target: DropTarget,
    preview: Option<(String, Rect, OverlayKind)>,
    hover: Option<(String, f64)>,
    /// What the other windows show while dragging, per arrangement: the layout without the
    /// dragged window (its gap closes), plus an open slot where it would dock.
    layouts: HashMap<String, Option<Node>>,
}

#[derive(Clone, Debug)]
struct SeamDrag {
    key: String,
    root: Node,
    split: String,
    index: usize,
}

#[derive(Clone, Debug)]
struct Output {
    /// The area windows may use (px), panels excluded.
    area: Rect,
}

#[derive(Clone, Debug)]
struct Arrangement {
    output: String,
    doc: Document,
    nav: Navigator,
    tween: LayoutTween,
    /// Last drawn screen rect of every window, for tweening from.
    drawn: HashMap<String, Rect>,
    desktop_hidden: bool,
    /// Windows of a restored layout that haven't come back yet: kept in the document (so they
    /// return to their place) but left out of the layout on screen.
    pending: HashSet<String>,
    /// The restored camera, applied once the pending windows are back.
    pending_navigation: Option<crate::types::Navigation>,
}

#[derive(Clone, Debug)]
struct Win {
    info: WindowInfo,
    view: String,
    key: String,
    applied: Option<Rect>,
    /// Floating windows: where on the Desktop, as fractions of the Desktop's rect.
    float_rect: Option<Rect>,
}

pub struct Engine {
    pub config: Config,
    windows: IndexMap<WindowId, Win>,
    views: HashMap<String, WindowId>,
    arrangements: IndexMap<String, Arrangement>,
    outputs: IndexMap<String, Output>,
    desktop: String,
    active: Option<WindowId>,
    excluded_apps: HashSet<String>,
    drag: Option<Drag>,
    seam: Option<SeamDrag>,
    pinch: TouchpadPinch,
    pinch_output: Option<String>,
    touch: TouchGesture,
    touch_output: Option<String>,
    touch_claimed: bool,
    taps: TapDetector,
    pending_activate: Option<WindowId>,
    /// The next new window docks beside this one (split with a new file manager).
    split_next_beside: Option<WindowId>,
    /// Bumped whenever anything worth saving changes.
    revision: u64,
}

/// Layout metrics in px of the output's area: panels and the empty Desktop have small minimums,
/// groups need what their children need.
struct Metrics<'a> {
    size: (f64, f64),
    config: &'a Config,
}

impl LayoutMetrics for Metrics<'_> {
    fn width(&self) -> f64 {
        self.size.0
    }
    fn height(&self) -> f64 {
        self.size.1
    }
    fn min(&self, node: &Node, axis: Axis) -> f64 {
        match node {
            Node::Panel(_) => if axis == Axis::X { self.config.panel_min.0 } else { self.config.panel_min.1 },
            Node::Stage(StageNode { child: None, .. }) => self.config.stage_min,
            Node::Stage(StageNode { child: Some(c), .. }) => self.min(c, axis),
            Node::Split(s) if s.axis == axis => s.children.iter().map(|c| self.min(c, axis)).sum(),
            Node::Split(s) => s.children.iter().map(|c| self.min(c, axis)).fold(0.0, f64::max),
        }
    }
}

fn key_of(output: &str, desktop: &str) -> String {
    format!("{output}|{desktop}")
}

/// The tree without the Desktop, for when it's hidden.
fn strip_stage(node: &Node) -> Option<Node> {
    match node {
        Node::Stage(s) => s.child.as_deref().cloned(),
        Node::Panel(_) => Some(node.clone()),
        Node::Split(s) => {
            let mut children = Vec::new();
            let mut weights = Vec::new();
            for (c, w) in s.children.iter().zip(&s.weights) {
                if let Some(c) = strip_stage(c) {
                    children.push(c);
                    weights.push(*w);
                }
            }
            crate::tree::normalize(&Node::Split(SplitNode { children, weights, ..s.clone() }))
        }
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new(Config::default())
    }
}

impl Engine {
    pub fn new(config: Config) -> Self {
        let fingers = config.touch_fingers;
        Self {
            config,
            windows: IndexMap::new(),
            views: HashMap::new(),
            arrangements: IndexMap::new(),
            outputs: IndexMap::new(),
            desktop: String::new(),
            active: None,
            excluded_apps: HashSet::new(),
            drag: None,
            seam: None,
            pinch: TouchpadPinch::default(),
            pinch_output: None,
            touch: TouchGesture::new(fingers),
            touch_output: None,
            touch_claimed: false,
            taps: TapDetector::default(),
            pending_activate: None,
            split_next_beside: None,
            revision: 0,
        }
    }

    // ================================================================ outputs and desktops

    pub fn set_output(&mut self, name: &str, area: Rect) {
        // Panels sliding in and out re-sync every frame; only a real change matters.
        if self.outputs.get(name).is_some_and(|o| o.area.same(&area, 0.5)) {
            return;
        }
        self.outputs.insert(name.to_owned(), Output { area });
        for key in self.arrangement_keys_for(name) {
            self.relayout(&key, false);
        }
    }

    pub fn remove_output(&mut self, name: &str) {
        self.outputs.shift_remove(name);
    }

    pub fn set_desktop(&mut self, desktop: &str) {
        self.desktop = desktop.to_owned();
    }

    fn arrangement_keys_for(&self, output: &str) -> Vec<String> {
        self.arrangements.iter().filter(|(_, a)| a.output == output).map(|(k, _)| k.clone()).collect()
    }

    fn area(&self, output: &str) -> Rect {
        self.outputs.get(output).map(|o| o.area).unwrap_or(Rect::new(0.0, 0.0, 1920.0, 1080.0))
    }

    fn output_at(&self, p: Point) -> Option<String> {
        self.outputs.iter().find(|(_, o)| o.area.contains(p)).map(|(n, _)| n.clone())
    }

    fn arrangement(&mut self, key: &str, output: &str) -> &mut Arrangement {
        self.arrangements.entry(key.to_owned()).or_insert_with(|| {
            let doc = Document { root: Some(Node::stage(uid("desktop"), None)), ..Default::default() };
            Arrangement {
                output: output.to_owned(),
                doc,
                nav: Navigator::default(),
                tween: LayoutTween::default(),
                drawn: HashMap::new(),
                desktop_hidden: false,
                pending: HashSet::new(),
                pending_navigation: None,
            }
        })
    }

    fn current_key(&self, output: &str) -> String {
        key_of(output, &self.desktop)
    }

    /// The arrangement the active window or the first output shows.
    fn focus_key(&self) -> Option<String> {
        if let Some(w) = self.active.and_then(|id| self.windows.get(&id)) {
            return Some(w.key.clone());
        }
        let output = self.outputs.keys().next()?;
        Some(self.current_key(output))
    }

    // ================================================================ windows

    pub fn window_added(&mut self, id: WindowId, info: WindowInfo) {
        if self.windows.contains_key(&id) {
            return;
        }
        let view = format!("w{id}");
        let key = key_of(&info.output, &info.desktop);
        if self.reclaim(id, &view, &key, &info) {
            return;
        }
        let excluded = self.excluded_apps.contains(&info.app);
        let dock = self.config.dock_new_windows && !excluded;
        let beside = self.split_next_beside.take().or(self.active).filter(|a| {
            self.windows.get(a).is_some_and(|w| w.key == key) && self.is_docked(*a)
        });
        let output = info.output.clone();
        let frame = info.frame;
        self.windows.insert(
            id,
            Win { info: info.clone(), view: view.clone(), key: key.clone(), applied: None, float_rect: None },
        );
        self.views.insert(view.clone(), id);
        let area = self.area(&output);
        let config = self.config.clone();
        let arrangement = self.arrangement(&key, &output);
        arrangement.doc.views.insert(view.clone(), ViewRecord { kind: info.app.clone(), title: Some(info.title) });
        let panel = PanelNode { id: uid("panel"), views: vec![view.clone()], selected: view.clone() };
        if dock {
            let target = Self::new_window_target(arrangement, beside.map(|b| format!("w{b}")).as_deref(), area);
            let root = apply_dock_target(arrangement.doc.root.as_ref(), &target, Node::Panel(panel.clone()), &uid("split"));
            arrangement.doc.root = Some(root);
        } else {
            let stage = Self::stage_screen_rect_of(arrangement, area, &config).unwrap_or(area);
            let rect = stage.unmap_rect(&frame);
            arrangement.doc = float_panel(&arrangement.doc, panel.clone(), rect, FloatingLayer::Stage);
            self.windows.get_mut(&id).unwrap().float_rect = Some(rect);
        }
        self.relayout(&key, true);
        if dock {
            if let Some(a) = self.arrangements.get_mut(&key) {
                a.nav.ensure_visible(&panel.id);
            }
        }
    }

    /// A window of a restored layout came back: it takes its old place. Matches by app, preferring
    /// the same title and the same output and desktop.
    fn reclaim(&mut self, id: WindowId, view: &str, key: &str, info: &WindowInfo) -> bool {
        let mut best: Option<(String, String, u8)> = None;
        for (k, a) in &self.arrangements {
            for pending in &a.pending {
                let Some(record) = a.doc.views.get(pending) else { continue };
                if record.kind != info.app {
                    continue;
                }
                let score = u8::from(k != key) * 2 + u8::from(record.title.as_deref() != Some(info.title.as_str()));
                if best.as_ref().is_none_or(|(_, _, s)| score < *s) {
                    best = Some((k.clone(), pending.clone(), score));
                }
            }
        }
        let Some((k, old, _)) = best else { return false };
        let a = self.arrangements.get_mut(&k).unwrap();
        a.pending.remove(&old);
        crate::document::rename_view(&mut a.doc, &old, view);
        if let Some(record) = a.doc.views.get_mut(view) {
            record.title = Some(info.title.clone());
        }
        let float_rect = a.doc.floating.iter().find(|f| f.panel.views.iter().any(|v| v == view)).map(|f| f.rect);
        let output = a.output.clone();
        let restore_camera = a.pending.is_empty();
        self.windows.insert(
            id,
            Win { info: WindowInfo { output, ..info.clone() }, view: view.to_owned(), key: k.clone(), applied: None, float_rect },
        );
        self.views.insert(view.to_owned(), id);
        self.relayout(&k, true);
        if restore_camera {
            self.restore_camera(&k);
        }
        true
    }

    fn restore_camera(&mut self, key: &str) {
        let Some(a) = self.arrangements.get_mut(key) else { return };
        if let Some(navigation) = a.pending_navigation.take() {
            a.nav.restore(Some(&navigation));
        }
    }

    /// Beside the given window's panel, splitting along its longer side; else beside the Desktop.
    fn new_window_target(a: &Arrangement, beside_view: Option<&str>, area: Rect) -> DockTarget {
        let root = Self::view_root(a);
        let entries = layout_rects(root.as_ref(), None);
        let target_panel = beside_view
            .and_then(|v| panel_of_view(&a.doc, v))
            .map(|p| p.id.clone())
            .filter(|p| entries.contains_key(p))
            .or_else(|| a.nav.framed_node().and_then(|n| leaf_ids(Some(n)).into_iter().last()))
            .or_else(|| panels_of(root.as_ref()).last().map(|p| p.id.clone()));
        match target_panel {
            Some(p) => {
                let r = entries[p.as_str()].rect;
                let edge = if r.w * area.w >= r.h * area.h { Edge::Right } else { Edge::Bottom };
                tile_drop_target(&entries, &p, edge)
            }
            None => {
                // The first docked window takes most of the screen, beside the Desktop.
                let stage = find_stage(a.doc.root.as_ref()).map(|s| s.id.clone()).unwrap_or_default();
                DockTarget { id: stage, edge: Edge::Left, seam: None, boundary: None }
            }
        }
    }

    pub fn window_removed(&mut self, id: WindowId) {
        let Some(win) = self.windows.shift_remove(&id) else { return };
        self.views.remove(&win.view);
        if self.active == Some(id) {
            self.active = None;
        }
        if self.drag.as_ref().is_some_and(|d| d.window == id) {
            self.drag = None;
        }
        if let Some(a) = self.arrangements.get_mut(&win.key) {
            a.doc = crate::document::close_view(&a.doc, &win.view);
        }
        self.relayout(&win.key, true);
    }

    pub fn window_changed(&mut self, id: WindowId, info: WindowInfo) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let moved_arrangement = win.info.output != info.output || win.info.desktop != info.desktop;
        win.info = info;
        if moved_arrangement && self.drag.as_ref().map(|d| d.window) != Some(id) {
            // Sent to another output or desktop (by a shortcut or the window menu): it joins the
            // arrangement there, docked if it was docked, else floating where it landed.
            let old_key = win.key.clone();
            let frame = win.info.frame;
            let new_key = key_of(&win.info.output, &win.info.desktop);
            let output = win.info.output.clone();
            let docked = self.is_docked(id);
            let area = self.area(&output);
            self.arrangement(&new_key, &output);
            let target = if docked {
                DropTarget::Dock(Self::new_window_target(&self.arrangements[&new_key], None, area))
            } else {
                let stage = Self::stage_screen_rect_of(&self.arrangements[&new_key], area, &self.config).unwrap_or(area);
                DropTarget::Float { rect: stage.unmap_rect(&frame) }
            };
            self.move_window_to(id, &old_key, &new_key, &output, target);
            let view = self.windows[&id].view.clone();
            if let Some(a) = self.arrangements.get_mut(&new_key) {
                if let Some(panel) = panel_of_view(&a.doc, &view).map(|p| p.id.clone()) {
                    a.nav.ensure_visible(&panel);
                }
            }
        }
    }

    pub fn window_activated(&mut self, id: Option<WindowId>) {
        self.active = id;
        let Some(id) = id else { return };
        let Some(win) = self.windows.get(&id) else { return };
        let (key, view) = (win.key.clone(), win.view.clone());
        let Some(a) = self.arrangements.get_mut(&key) else { return };
        // Activating a background tab selects it; activating anything off camera brings it in.
        a.doc = select_view(&a.doc, &view);
        if let Some(panel) = panel_of_view(&a.doc, &view).map(|p| p.id.clone()) {
            a.nav.ensure_visible(&panel);
        }
        self.relayout(&key, false);
    }

    pub fn window_minimized(&mut self, id: WindowId, minimized: bool) {
        let Some(win) = self.windows.get(&id) else { return };
        let (key, view) = (win.key.clone(), win.view.clone());
        let Some(a) = self.arrangements.get_mut(&key) else { return };
        let Some(panel) = panel_of_view(&a.doc, &view).map(|p| p.id.clone()) else { return };
        a.doc = if minimized { hide_panel(&a.doc, &panel) } else { restore_panel(&a.doc, &panel, FloatingLayer::Stage) };
        self.relayout(&key, true);
    }

    fn is_docked(&self, id: WindowId) -> bool {
        let Some(win) = self.windows.get(&id) else { return false };
        let Some(a) = self.arrangements.get(&win.key) else { return false };
        matches!(
            panel_of_view(&a.doc, &win.view).and_then(|p| locate_panel(&a.doc, &p.id)),
            Some(PanelLocation::Docked(_))
        )
    }

    pub fn is_managed(&self, id: WindowId) -> bool {
        self.windows.contains_key(&id)
    }

    // ================================================================ layout

    /// The tree as shown: without windows that haven't come back yet, and without the Desktop
    /// while it's hidden.
    fn view_root(a: &Arrangement) -> Option<Node> {
        let root = if a.pending.is_empty() {
            a.doc.root.clone()
        } else {
            let mut doc = Document { root: a.doc.root.clone(), ..Default::default() };
            for view in &a.pending {
                doc = crate::document::detach_view(&doc, view);
            }
            doc.root
        };
        if a.desktop_hidden { root.as_ref().and_then(strip_stage) } else { root }
    }

    fn view_doc(a: &Arrangement) -> Document {
        Document { root: Self::view_root(a), ..a.doc.clone() }
    }

    fn entries_of(a: &Arrangement, area: Rect, config: &Config) -> Entries {
        let metrics = Metrics { size: (area.w, area.h), config };
        layout_rects(Self::view_root(a).as_ref(), Some(&metrics))
    }

    /// World → screen through a camera, with the gap.
    fn to_screen(area: Rect, camera: &Rect, world: &Rect, gap: f64) -> Rect {
        let r = Rect::new(
            area.x + (world.x - camera.x) / camera.w * area.w,
            area.y + (world.y - camera.y) / camera.h * area.h,
            world.w / camera.w * area.w,
            world.h / camera.h * area.h,
        );
        let g = (gap / 2.0).min(r.w / 4.0).min(r.h / 4.0);
        Rect::new(r.x + g, r.y + g, r.w - 2.0 * g, r.h - 2.0 * g)
    }

    fn to_world(area: Rect, camera: &Rect, p: Point) -> Point {
        Point::new(camera.x + (p.x - area.x) / area.w * camera.w, camera.y + (p.y - area.y) / area.h * camera.h)
    }

    fn stage_screen_rect_of(a: &Arrangement, area: Rect, config: &Config) -> Option<Rect> {
        if a.desktop_hidden {
            return None;
        }
        let stage = find_stage(a.doc.root.as_ref())?.id.clone();
        let entries = Self::entries_of(a, area, config);
        let world = entries.get(&stage)?.rect;
        Some(Self::to_screen(area, &a.nav.target_rect(), &world, 0.0))
    }

    /// Re-sync the camera after a document change and start the layout tween.
    fn relayout(&mut self, key: &str, animate: bool) {
        self.revision += 1;
        let Some(a) = self.arrangements.get(key) else { return };
        let area = self.area(&a.output);
        let config = self.config.clone();
        let a = self.arrangements.get_mut(key).unwrap();
        let metrics = Metrics { size: (area.w, area.h), config: &config };
        let doc = Self::view_doc(a);
        a.nav.sync(&doc, Some(&metrics));
        if animate {
            a.tween.begin(a.drawn.clone(), config.layout_ms);
        }
    }

    /// Advance animations by `dt_ms`. Returns true while anything is still moving.
    pub fn tick(&mut self, dt_ms: f64) -> bool {
        let mut moving = false;
        for a in self.arrangements.values_mut() {
            moving |= a.tween.step(dt_ms);
            if !a.nav.gesture() && a.nav.marquee().is_none() {
                moving |= a.nav.camera.step(dt_ms / 1000.0);
            }
        }
        moving
    }

    pub fn animating(&self) -> bool {
        self.arrangements.values().any(|a| a.tween.active() || a.nav.camera.moving())
    }

    /// Every managed window's geometry and how to draw it. Marks real geometry as applied.
    pub fn windows_out(&mut self) -> Vec<WindowOut> {
        let mut out = Vec::new();
        let config = self.config.clone();
        let keys: Vec<String> = self.arrangements.keys().cloned().collect();
        for key in keys {
            let a = &self.arrangements[&key];
            let area = self.area(&a.output);
            let on_current_desktop = key == self.current_key(&a.output);
            let entries = Self::entries_of(a, area, &config);
            // While dragging, the other windows make room for real: they follow the preview layout
            // (the dragged window's gap closed, a slot open where it would dock).
            let entries = match self.drag.as_ref().and_then(|d| d.layouts.get(&key)) {
                Some(root) => layout_rects(root.as_ref(), Some(&Metrics { size: (area.w, area.h), config: &config })),
                None => entries,
            };
            let settled = a.nav.target_rect();
            let camera = a.nav.camera.value;
            let park_x = self.outputs.values().map(|o| o.area.right()).fold(area.right(), f64::max) + config.park_offset;
            let mut drawn = HashMap::new();
            let mut results = Vec::new();
            for panel in panels_of(a.doc.root.as_ref()) {
                let Some(entry) = entries.get(&panel.id) else {
                    // Docked but not in the view root (can't happen) or hidden Desktop's child.
                    continue;
                };
                let real_slot = Self::to_screen(area, &settled, &entry.rect, config.gap);
                let visual_slot = a.tween.apply(&panel.id, Self::to_screen(area, &camera, &entry.rect, config.gap));
                drawn.insert(panel.id.clone(), visual_slot);
                // A tab group keeps a strip at the top of its slot for its tabs.
                let (real_slot, visual_slot) = if panel.views.len() > 1 {
                    (below_tab_strip(real_slot), below_tab_strip(visual_slot))
                } else {
                    (real_slot, visual_slot)
                };
                for view in &panel.views {
                    let Some(&id) = self.views.get(view) else { continue };
                    let win = &self.windows[&id];
                    let selected = *view == panel.selected;
                    let in_view = on_current_desktop && intersects(&real_slot, &area);
                    let min = (win.info.min_size.0.max(config.content_min.0), win.info.min_size.1.max(config.content_min.1));
                    let k = 1f64.min(real_slot.w / min.0).min(real_slot.h / min.1).max(1e-3);
                    // The size a window too small for its slot really gets: its slot scaled up to
                    // what the app accepts, but never beyond the screen (thin slots would otherwise
                    // ask for enormous windows, which GPUs can't hold as textures).
                    let natural = Rect::new(
                        real_slot.x,
                        real_slot.y,
                        (real_slot.w / k).min(area.w.max(min.0)),
                        (real_slot.h / k).min(area.h.max(min.1)),
                    );
                    let icon = real_slot.w < config.icon_below.0 || real_slot.h < config.icon_below.1;
                    // Parked windows keep the size they have: nobody sees them, so don't make the
                    // app re-layout.
                    let kept = win.applied.filter(|r| r.w > 0.0 && r.h > 0.0).map_or(natural, |r| Rect { w: r.w, h: r.h, ..natural });
                    let (mode, real) = if !selected || !in_view {
                        (Mode::Hidden, Rect { x: park_x, ..kept })
                    } else if icon {
                        (Mode::Icon, Rect { x: park_x, ..natural })
                    } else if k < 1.0 - 1e-9 {
                        (Mode::Scaled, Rect { x: park_x, ..natural })
                    } else {
                        (Mode::Live, real_slot)
                    };
                    // While moving, parked windows that pass through the screen are drawn there, at
                    // their slot's shape (so they aren't stretched).
                    let (mode, real) = if mode == Mode::Hidden && selected && on_current_desktop && intersects(&visual_slot, &area) {
                        (if icon { Mode::Icon } else { Mode::Scaled }, Rect { x: park_x, ..natural })
                    } else {
                        (mode, real)
                    };
                    results.push((id, real, visual_slot, mode));
                }
            }
            // Floating windows follow the Desktop, and park when it's out of view.
            let stage_rect = if a.desktop_hidden {
                None
            } else {
                find_stage(a.doc.root.as_ref()).and_then(|s| entries.get(&s.id)).map(|e| {
                    (Self::to_screen(area, &settled, &e.rect, 0.0), Self::to_screen(area, &camera, &e.rect, 0.0))
                })
            };
            for f in &a.doc.floating {
                for view in &f.panel.views {
                    let Some(&id) = self.views.get(view) else { continue };
                    let win = &self.windows[&id];
                    let selected = *view == f.panel.selected;
                    let (real, visual, mode) = match stage_rect {
                        Some((settled_stage, moving_stage)) if on_current_desktop && selected && intersects(&settled_stage, &area) => {
                            let fraction = win.float_rect.unwrap_or(f.rect);
                            let real = settled_stage.map(&fraction);
                            let real = Rect { w: win.info.frame.w, h: win.info.frame.h, ..real };
                            let visual = moving_stage.map(&fraction);
                            let visual = Rect { w: real.w * moving_stage.w / settled_stage.w, h: real.h * moving_stage.h / settled_stage.h, ..visual };
                            (real, visual, Mode::Floating)
                        }
                        _ => (Rect { x: park_x, ..win.info.frame }, win.info.frame, Mode::Hidden),
                    };
                    results.push((id, real, visual, mode));
                }
            }
            for (id, real, visual, mode) in results {
                let win = self.windows.get_mut(&id).unwrap();
                let dragging = self.drag.as_ref().is_some_and(|d| d.window == id);
                let real = if dragging { win.info.frame } else { real };
                let moved = !dragging && win.applied.is_none_or(|r| !r.same(&real, 0.5));
                if moved {
                    win.applied = Some(real);
                }
                out.push(WindowOut { id, real, visual: if dragging { win.info.frame } else { visual }, mode, moved });
            }
            self.arrangements.get_mut(&key).unwrap().drawn = drawn;
        }
        out
    }

    /// Previews, snap targets, icon cards and tab strips to draw over the windows.
    pub fn overlays(&self) -> Vec<Overlay> {
        let mut out = Vec::new();
        if let Some(Drag { preview: Some((output, rect, kind)), .. }) = &self.drag {
            out.push(Overlay { kind: *kind, output: output.clone(), rect: *rect, window: None, windows: vec![], rects: vec![], node: None });
        }
        for (key, a) in &self.arrangements {
            if *key != self.current_key(&a.output) {
                continue;
            }
            let area = self.area(&a.output);
            let entries = Self::entries_of(a, area, &self.config);
            let camera = a.nav.camera.value;
            if let Some(snap) = a.nav.snap_candidate.as_ref().and_then(|s| entries.get(s).or_else(|| a.nav.entries().get(s))) {
                let rect = Self::to_screen(area, &camera, &snap.rect, 0.0);
                out.push(Overlay { kind: OverlayKind::SnapTarget, output: a.output.clone(), rect, window: None, windows: vec![], rects: vec![], node: None });
            }
            if let Some(world) = a.nav.marquee_world() {
                let rect = Self::to_screen(area, &camera, &world, 0.0);
                out.push(Overlay { kind: OverlayKind::Marquee, output: a.output.clone(), rect, window: None, windows: vec![], rects: vec![], node: None });
                if let Some(c) = a.nav.marquee().and_then(|m| m.candidate.as_ref()).and_then(|c| a.nav.entries().get(c)) {
                    let rect = Self::to_screen(area, &camera, &c.rect, 0.0);
                    out.push(Overlay { kind: OverlayKind::SnapTarget, output: a.output.clone(), rect, window: None, windows: vec![], rects: vec![], node: None });
                }
            }
            let groups = self.collapsed_groups(a);
            for (node, rect, rects, _) in &groups {
                if intersects(rect, &area) {
                    out.push(Overlay {
                        kind: OverlayKind::GroupTile,
                        output: a.output.clone(),
                        rect: *rect,
                        window: None,
                        windows: vec![],
                        rects: rects.clone(),
                        node: Some(node.clone()),
                    });
                }
            }
            let in_group = |p: &str| groups.iter().any(|(_, _, _, panels)| panels.iter().any(|q| q == p));
            for panel in panels_of(a.doc.root.as_ref()) {
                let Some(rect) = a.drawn.get(&panel.id).copied() else { continue };
                if !intersects(&rect, &area) || in_group(&panel.id) {
                    continue;
                }
                let selected = self.views.get(&panel.selected).copied();
                if rect.w < self.config.icon_below.0 || rect.h < self.config.icon_below.1 {
                    out.push(Overlay { kind: OverlayKind::IconCard, output: a.output.clone(), rect, window: selected, windows: vec![], rects: vec![], node: None });
                }
                if panel.views.len() > 1 {
                    let windows = panel.views.iter().filter_map(|v| self.views.get(v).copied()).collect();
                    let strip = Rect { h: TAB_STRIP_HEIGHT.min(rect.h), ..rect };
                    out.push(Overlay { kind: OverlayKind::TabStrip, output: a.output.clone(), rect: strip, window: selected, windows, rects: vec![], node: None });
                }
            }
        }
        out
    }

    /// Groups too small to see (every part under `group_below` on screen), outermost first:
    /// (node id, the group's screen rect, its parts' rects, its panel ids).
    fn collapsed_groups(&self, a: &Arrangement) -> Vec<(String, Rect, Vec<Rect>, Vec<String>)> {
        fn walk(e: &Engine, a: &Arrangement, root_id: &str, node: &Node, out: &mut Vec<(String, Rect, Vec<Rect>, Vec<String>)>) {
            let children: &[Node] = match node {
                Node::Split(s) => &s.children,
                Node::Stage(StageNode { child: Some(c), .. }) => std::slice::from_ref(c.as_ref()),
                _ => return,
            };
            // What's framed (and what holds it) is what you're looking at: never a single tile.
            let in_view = match a.nav.framed() {
                Some(f) => crate::spatial::contains_node(node, f),
                None => node.id() == root_id,
            };
            if let (Node::Split(s), false) = (node, in_view) {
                let panels: Vec<String> = panels_of(Some(node)).iter().map(|p| p.id.clone()).collect();
                let rects: Option<Vec<Rect>> = panels.iter().map(|p| a.drawn.get(p).copied()).collect();
                if let Some(rects) = rects.filter(|r| !r.is_empty()) {
                    let small = |r: &Rect| r.w.min(r.h) < e.config.group_below;
                    if rects.iter().all(small) {
                        let x = rects.iter().map(|r| r.x).fold(f64::INFINITY, f64::min);
                        let y = rects.iter().map(|r| r.y).fold(f64::INFINITY, f64::min);
                        let right = rects.iter().map(|r| r.right()).fold(f64::NEG_INFINITY, f64::max);
                        let bottom = rects.iter().map(|r| r.bottom()).fold(f64::NEG_INFINITY, f64::max);
                        out.push((s.id.clone(), Rect::new(x, y, right - x, bottom - y), rects, panels));
                        return;
                    }
                }
            }
            for c in children {
                walk(e, a, root_id, c, out);
            }
        }
        let mut out = Vec::new();
        if let Some(root) = Self::view_root(a) {
            walk(self, a, root.id(), &root, &mut out);
        }
        out
    }

    /// Frame a group (clicked as a collapsed tile).
    pub fn frame_group(&mut self, node: &str) {
        let Some(key) = self.arrangements.iter().find(|(_, a)| a.nav.entries().contains_key(node)).map(|(k, _)| k.clone())
        else {
            return;
        };
        self.with_nav(&key, |n| {
            n.focus(Some(node), true);
        });
    }

    /// The window to give focus to after a camera move, once.
    pub fn take_activation(&mut self) -> Option<WindowId> {
        self.pending_activate.take()
    }

    /// After the camera moves, focus moves to a window inside it (if the active one left).
    fn activate_in_frame(&mut self, key: &str) {
        let Some(a) = self.arrangements.get(key) else { return };
        let node = a.nav.framed_node().cloned().or_else(|| a.doc.root.clone());
        let leaves = leaf_ids(node.as_ref());
        let active_view = self.active.and_then(|id| self.windows.get(&id)).map(|w| w.view.clone());
        let active_panel = active_view.as_deref().and_then(|v| panel_of_view(&a.doc, v)).map(|p| p.id.clone());
        if active_panel.as_ref().is_some_and(|p| leaves.contains(p)) {
            return;
        }
        let first = leaves.iter().find_map(|l| match find_node(a.doc.root.as_ref(), l) {
            Some(Node::Panel(p)) => self.views.get(&p.selected).copied(),
            _ => None,
        });
        self.pending_activate = first;
    }

    // ================================================================ dragging windows

    pub fn drag_start(&mut self, id: WindowId) {
        let Some(win) = self.windows.get(&id) else { return };
        let key = win.key.clone();
        self.drag = Some(Drag {
            window: id,
            key: key.clone(),
            target: DropTarget::None,
            preview: None,
            hover: None,
            layouts: HashMap::new(),
        });
        // Picking a window up closes its gap.
        let layouts = HashMap::from([(key.clone(), self.root_without(&key, id))]);
        self.set_drag_layouts(layouts);
    }

    pub fn drag_move(&mut self, id: WindowId, cursor: Point, now_ms: f64) {
        if self.drag.as_ref().is_none_or(|d| d.window != id) {
            return;
        }
        let (target, preview, hover, layouts) = self.drop_target_at(id, cursor, now_ms);
        let d = self.drag.as_mut().unwrap();
        d.target = target;
        d.preview = preview;
        d.hover = hover;
        self.set_drag_layouts(layouts);
    }

    /// The arrangement's view root without a window (when it's docked there).
    fn root_without(&self, key: &str, id: WindowId) -> Option<Node> {
        let a = self.arrangements.get(key)?;
        let view = &self.windows.get(&id)?.view;
        let doc = crate::document::detach_view(&a.doc, view);
        Self::view_root(&Arrangement { doc, ..a.clone() })
    }

    /// Swap the drag preview layouts, easing every arrangement whose layout changed.
    fn set_drag_layouts(&mut self, layouts: HashMap<String, Option<Node>>) {
        let Some(drag) = &mut self.drag else { return };
        let changed: Vec<String> = layouts
            .keys()
            .chain(drag.layouts.keys())
            .filter(|k| layouts.get(*k) != drag.layouts.get(*k))
            .cloned()
            .collect();
        drag.layouts = layouts;
        for key in changed {
            if let Some(a) = self.arrangements.get_mut(&key) {
                a.tween.begin(a.drawn.clone(), self.config.layout_ms);
            }
        }
    }

    /// Ends a drag. Returns false when the window wasn't being dragged.
    pub fn drag_end(&mut self, id: WindowId, cursor: Point, now_ms: f64) -> bool {
        if self.drag.as_ref().is_none_or(|d| d.window != id) {
            return false;
        }
        self.drag_move(id, cursor, now_ms);
        let drag = self.drag.take().unwrap();
        let output = self.output_at(cursor).unwrap_or_else(|| self.windows[&id].info.output.clone());
        let new_key = self.current_key(&output);
        let old_key = drag.key.clone();
        if let Some(w) = self.windows.get_mut(&id) {
            w.applied = None;
        }
        self.move_window_to(id, &old_key, &new_key, &output, drag.target);
        true
    }

    pub fn drag_cancel(&mut self) {
        if let Some(d) = self.drag.take() {
            if let Some(w) = self.windows.get_mut(&d.window) {
                w.applied = None;
            }
            self.relayout(&d.key, true);
        }
    }

    #[allow(clippy::type_complexity)]
    fn drop_target_at(
        &mut self,
        id: WindowId,
        cursor: Point,
        now_ms: f64,
    ) -> (DropTarget, Option<(String, Rect, OverlayKind)>, Option<(String, f64)>, HashMap<String, Option<Node>>) {
        let source = self.windows[&id].key.clone();
        let mut layouts = HashMap::from([(source.clone(), self.root_without(&source, id))]);
        let Some(output) = self.output_at(cursor) else { return (DropTarget::None, None, None, layouts) };
        let key = self.current_key(&output);
        let area = self.area(&output);
        self.arrangement(&key, &output);
        let config = self.config.clone();
        let win = &self.windows[&id];
        let view = win.view.clone();
        let frame = win.info.frame;
        let a = &self.arrangements[&key];
        let own_panel = panel_of_view(&a.doc, &view).map(|p| p.id.clone());
        let own_docked_here = own_panel.is_some() && win.key == key;

        // The document without the dragged window, so targets come from what stays.
        let base = if own_docked_here { crate::document::detach_view(&a.doc, &view) } else { a.doc.clone() };
        let base_arr = Arrangement { doc: base.clone(), ..a.clone() };
        let entries = Self::entries_of(&base_arr, area, &config);
        let camera = a.nav.target_rect();
        let band = if config.tablet_mode { config.edge_band.max(0.33) } else { config.edge_band };
        let frame_band = if config.tablet_mode { config.frame_band * 2.0 } else { config.frame_band };
        let incoming = PanelNode { id: "incoming".into(), views: vec![view.clone()], selected: view.clone() };

        // 1. The screen's edge docks beside everything in view.
        let local = Point::new(cursor.x - area.x, cursor.y - area.y);
        let framed = a.nav.framed().and_then(|f| find_node(Self::view_root(&base_arr).as_ref(), f).cloned());
        let group = framed.or_else(|| Self::view_root(&base_arr));
        let mut target = None;
        if let Some(group) = &group {
            if let Some(t) = frame_drop_target(group, local, area.w, area.h, frame_band) {
                target = Some(DropTarget::Dock(t));
            }
        }

        // 2. Over a docked window: its edge band docks beside it, a pause over its centre tabs.
        let mut hover = None;
        if target.is_none() {
            for (pid, e) in &entries {
                let Node::Panel(p) = &e.node else { continue };
                let screen = Self::to_screen(area, &camera, &e.rect, config.gap);
                let padded = Rect::new(screen.x - config.gap, screen.y - config.gap, screen.w + 2.0 * config.gap, screen.h + 2.0 * config.gap);
                if !padded.contains(cursor) {
                    continue;
                }
                if let Some(edge) = drop_edge_band(cursor, &padded, band) {
                    target = Some(DropTarget::Dock(tile_drop_target(&entries, pid, edge)));
                } else {
                    let since = self.drag.as_ref().and_then(|d| d.hover.clone()).filter(|(h, _)| h == pid).map(|(_, t)| t).unwrap_or(now_ms);
                    hover = Some((pid.clone(), since));
                    if now_ms - since >= config.tab_hold_ms && !p.views.contains(&view) {
                        target = Some(DropTarget::Tab { panel: pid.clone() });
                    }
                }
                break;
            }
        }

        // 3. Over the Desktop (or nothing docked): float there.
        if target.is_none() && hover.is_none() {
            let stage_rect = find_stage(Self::view_root(&base_arr).as_ref())
                .and_then(|s| entries.get(&s.id))
                .map(|e| Self::to_screen(area, &camera, &e.rect, 0.0));
            if let Some(stage) = stage_rect.filter(|s| s.contains(cursor)) {
                target = Some(DropTarget::Float { rect: stage.unmap_rect(&frame) });
            }
        }
        let target = target.unwrap_or(DropTarget::None);

        // The preview: lay the result out, open a slot there, and show where the window would land.
        let base_root = Self::view_root(&base_arr);
        let preview = match &target {
            DropTarget::Dock(t) => {
                let root = apply_dock_target(base_root.as_ref(), t, Node::Panel(incoming), "preview-split");
                let metrics = Metrics { size: (area.w, area.h), config: &config };
                let laid = layout_rects(Some(&root), Some(&metrics));
                let slot = laid.get("incoming").map(|e| Self::to_screen(area, &camera, &e.rect, config.gap));
                layouts.insert(key.clone(), Some(root));
                slot.map(|s| (output.clone(), s, OverlayKind::DropSlot))
            }
            DropTarget::Tab { panel } => {
                layouts.insert(key.clone(), base_root);
                entries
                    .get(panel)
                    .map(|e| (output.clone(), Self::to_screen(area, &camera, &e.rect, config.gap), OverlayKind::TabTarget))
            }
            _ => {
                layouts.insert(key.clone(), base_root);
                None
            }
        };
        (target, preview, hover, layouts)
    }

    /// Take a window out of where it is and put it where `target` says.
    fn move_window_to(&mut self, id: WindowId, old_key: &str, new_key: &str, output: &str, target: DropTarget) {
        let view = self.windows[&id].view.clone();
        let frame = self.windows[&id].info.frame;
        if matches!(target, DropTarget::None) {
            // Back where it was (a floating window stays where it was dropped).
            let floating = self.arrangements.get(old_key).is_some_and(|a| {
                a.doc.floating.iter().any(|f| f.panel.views.contains(&view))
            });
            if floating && old_key == new_key {
                self.update_float_rect(id, old_key, frame);
            }
            self.relayout(old_key, true);
            return;
        }
        let record = self.arrangements.get(old_key).and_then(|a| a.doc.views.get(&view).cloned()).unwrap_or_default();
        if let Some(a) = self.arrangements.get_mut(old_key) {
            a.doc = crate::document::detach_view(&a.doc, &view);
            a.doc.views.shift_remove(&view);
        }
        if old_key != new_key {
            self.relayout(old_key, true);
        }
        self.arrangement(new_key, output);
        {
            let win = self.windows.get_mut(&id).unwrap();
            win.key = new_key.to_owned();
            win.info.output = output.to_owned();
        }
        let a = self.arrangements.get_mut(new_key).unwrap();
        a.doc.views.insert(view.clone(), record);
        let panel = PanelNode { id: uid("panel"), views: vec![view.clone()], selected: view.clone() };
        let mut float_rect = None;
        match target {
            DropTarget::Dock(t) => {
                let root = apply_dock_target(a.doc.root.as_ref(), &t, Node::Panel(panel.clone()), &uid("split"));
                a.doc.root = Some(root);
                a.nav.include(std::slice::from_ref(&panel.id));
            }
            DropTarget::Tab { panel: into } => {
                a.doc = add_tab(&a.doc, &into, &view, None, true);
            }
            DropTarget::Float { rect } => {
                a.doc = float_panel(&a.doc, panel, rect, FloatingLayer::Stage);
                float_rect = Some(rect);
            }
            DropTarget::None => unreachable!(),
        }
        self.windows.get_mut(&id).unwrap().float_rect = float_rect;
        self.relayout(new_key, true);
    }

    fn update_float_rect(&mut self, id: WindowId, key: &str, frame: Rect) {
        let Some(a) = self.arrangements.get(key) else { return };
        let area = self.area(&a.output);
        if let Some(stage) = Self::stage_screen_rect_of(a, area, &self.config) {
            self.windows.get_mut(&id).unwrap().float_rect = Some(stage.unmap_rect(&frame));
        }
    }

    // ================================================================ resizing

    /// A docked window's border was dragged: move the boundary it sits on (pushing as needed).
    pub fn window_resized(&mut self, id: WindowId, frame: Rect) {
        let Some(win) = self.windows.get(&id) else { return };
        let Some(before) = win.applied else { return };
        let (key, view) = (win.key.clone(), win.view.clone());
        let Some(a) = self.arrangements.get(&key) else { return };
        let Some(panel) = panel_of_view(&a.doc, &view).map(|p| p.id.clone()) else { return };
        if !matches!(locate_panel(&a.doc, &panel), Some(PanelLocation::Docked(_))) {
            self.update_float_rect(id, &key, frame);
            return;
        }
        let area = self.area(&a.output);
        let camera = a.nav.target_rect();
        let half_gap = self.config.gap / 2.0;
        // Which edges moved, and where to (world units).
        let mut moves = Vec::new();
        if (frame.x - before.x).abs() > 0.5 {
            moves.push((Edge::Left, Self::to_world(area, &camera, Point::new(frame.x - half_gap, 0.0)).x));
        }
        if (frame.right() - before.right()).abs() > 0.5 {
            moves.push((Edge::Right, Self::to_world(area, &camera, Point::new(frame.right() + half_gap, 0.0)).x));
        }
        if (frame.y - before.y).abs() > 0.5 {
            moves.push((Edge::Top, Self::to_world(area, &camera, Point::new(0.0, frame.y - half_gap)).y));
        }
        if (frame.bottom() - before.bottom()).abs() > 0.5 {
            moves.push((Edge::Bottom, Self::to_world(area, &camera, Point::new(0.0, frame.bottom() + half_gap)).y));
        }
        let config = self.config.clone();
        let a = self.arrangements.get_mut(&key).unwrap();
        for (edge, position) in moves {
            let Some(root) = a.doc.root.clone() else { continue };
            let Some((split, index)) = boundary_beside(&root, &panel, edge) else { continue };
            let metrics = Metrics { size: (area.w, area.h), config: &config };
            if let Some(drag) = drag_boundary(&root, &metrics, &split, index) {
                a.doc.root = Some(drag.to(position));
            }
        }
        if let Some(w) = self.windows.get_mut(&id) {
            w.applied = None;
        }
        self.relayout(&key, false);
    }

    /// What's under a point: seams, inert (scaled/icon) windows and tabs, for the input filter.
    pub fn hit_test(&self, p: Point, kind: InputKind) -> Hit {
        let Some(output) = self.output_at(p) else { return Hit::Nothing };
        let key = self.current_key(&output);
        let Some(a) = self.arrangements.get(&key) else { return Hit::Nothing };
        let area = self.area(&output);
        let entries = Self::entries_of(a, area, &self.config);
        let camera = a.nav.camera.value;
        let slop = if kind == InputKind::Touch || self.config.tablet_mode { 14.0 } else { 4.0 };
        // Tabs: the strip sits over the top of the panel's slot.
        for panel in panels_of(a.doc.root.as_ref()).into_iter().filter(|p| p.views.len() > 1) {
            let Some(rect) = a.drawn.get(&panel.id) else { continue };
            let strip = Rect { h: TAB_STRIP_HEIGHT.min(rect.h), ..*rect };
            if strip.contains(p) {
                let i = (((p.x - strip.x) / strip.w) * panel.views.len() as f64).floor() as usize;
                if let Some(&w) = panel.views.get(i.min(panel.views.len() - 1)).and_then(|v| self.views.get(v)) {
                    return Hit::Tab { window: w };
                }
            }
        }
        // Groups shown as one tile.
        for (node, rect, _, _) in self.collapsed_groups(a) {
            if rect.contains(p) {
                return Hit::Group { node };
            }
        }
        // Inert windows.
        for panel in panels_of(a.doc.root.as_ref()) {
            let Some(rect) = a.drawn.get(&panel.id) else { continue };
            if rect.contains(p) {
                let Some(&w) = self.views.get(&panel.selected) else { continue };
                let k = self.windows[&w].applied.map(|r| r.w).unwrap_or(rect.w);
                if (k - rect.w).abs() > 1.0 || rect.w < self.config.icon_below.0 || rect.h < self.config.icon_below.1 {
                    return Hit::Inert { window: w };
                }
                return Hit::Nothing;
            }
        }
        // Seams: the gap between two neighbours of a split.
        for (id, e) in &entries {
            let Node::Split(s) = &e.node else { continue };
            for i in 0..s.children.len() - 1 {
                let (Some(a1), Some(b1)) = (entries.get(s.children[i].id()), entries.get(s.children[i + 1].id())) else { continue };
                let left = Self::to_screen(area, &camera, &a1.rect, self.config.gap);
                let right = Self::to_screen(area, &camera, &b1.rect, self.config.gap);
                let seam = if s.axis == Axis::X {
                    Rect::new(left.right() - slop, left.y.max(right.y), right.x - left.right() + 2.0 * slop, left.h.min(right.h))
                } else {
                    Rect::new(left.x.max(right.x), left.bottom() - slop, left.w.min(right.w), right.y - left.bottom() + 2.0 * slop)
                };
                if seam.contains(p) {
                    return Hit::Seam { split: id.clone(), index: i };
                }
            }
        }
        Hit::Nothing
    }

    pub fn seam_begin(&mut self, p: Point, kind: InputKind) -> bool {
        let Hit::Seam { split, index } = self.hit_test(p, kind) else { return false };
        let Some(output) = self.output_at(p) else { return false };
        let key = self.current_key(&output);
        let Some(root) = self.arrangements.get(&key).and_then(|a| a.doc.root.clone()) else { return false };
        self.seam = Some(SeamDrag { key, root, split, index });
        true
    }

    pub fn seam_move(&mut self, p: Point) {
        let Some(seam) = self.seam.clone() else { return };
        let Some(a) = self.arrangements.get(&seam.key) else { return };
        let area = self.area(&a.output);
        let world = Self::to_world(area, &a.nav.target_rect(), p);
        let config = self.config.clone();
        let metrics = Metrics { size: (area.w, area.h), config: &config };
        let Some(drag) = drag_boundary(&seam.root, &metrics, &seam.split, seam.index) else { return };
        let position = if drag.axis == Axis::X { world.x } else { world.y };
        let root = drag.to(position);
        self.arrangements.get_mut(&seam.key).unwrap().doc.root = Some(root);
        self.relayout(&seam.key, false);
    }

    pub fn seam_end(&mut self) -> bool {
        self.seam.take().is_some()
    }

    pub fn seam_active(&self) -> bool {
        self.seam.is_some()
    }

    // ================================================================ commands

    fn with_nav(&mut self, key: &str, f: impl FnOnce(&mut Navigator)) {
        self.revision += 1;
        if let Some(a) = self.arrangements.get_mut(key) {
            f(&mut a.nav);
        }
        self.activate_in_frame(key);
    }

    fn active_panel(&self) -> Option<(String, String)> {
        let win = self.windows.get(&self.active?)?;
        let a = self.arrangements.get(&win.key)?;
        Some((win.key.clone(), panel_of_view(&a.doc, &win.view)?.id.clone()))
    }

    /// Show everything, and back.
    pub fn everything(&mut self) {
        let Some(key) = self.focus_key() else { return };
        self.with_nav(&key, |n| n.toggle_overview());
    }

    pub fn zoom_out(&mut self) {
        let Some(key) = self.focus_key() else { return };
        self.with_nav(&key, |n| n.step_out());
    }

    /// Step in toward the pointer.
    pub fn zoom_in(&mut self, pointer: Point) {
        let Some(key) = self.focus_key() else { return };
        let Some(a) = self.arrangements.get(&key) else { return };
        let area = self.area(&a.output);
        let world = if area.contains(pointer) { Some(Self::to_world(area, &a.nav.camera.value, pointer)) } else { None };
        self.with_nav(&key, |n| n.step_in(world));
    }

    pub fn back(&mut self) {
        let Some(key) = self.focus_key() else { return };
        self.with_nav(&key, |n| n.back());
    }

    pub fn forward(&mut self) {
        let Some(key) = self.focus_key() else { return };
        self.with_nav(&key, |n| n.forward());
    }

    /// The focused window on its own, and back.
    pub fn frame_window(&mut self) {
        let Some((key, panel)) = self.active_panel() else { return };
        self.with_nav(&key, |n| {
            n.toggle(&panel);
        });
    }

    pub fn frame_desktop(&mut self) {
        let Some(key) = self.focus_key() else { return };
        if let Some(a) = self.arrangements.get_mut(&key) {
            if a.desktop_hidden {
                a.desktop_hidden = false;
                self.relayout(&key, true);
            }
        }
        self.with_nav(&key, |n| n.frame_desktop());
    }

    /// Hide or show the Desktop: docked windows take its space while it's hidden.
    pub fn toggle_desktop(&mut self) {
        let Some(key) = self.focus_key() else { return };
        if let Some(a) = self.arrangements.get_mut(&key) {
            a.desktop_hidden = !a.desktop_hidden;
        }
        self.relayout(&key, true);
    }

    /// Move the camera to the neighbouring space in a direction.
    pub fn neighbour(&mut self, direction: Direction) {
        let Some(key) = self.focus_key() else { return };
        let Some(a) = self.arrangements.get(&key) else { return };
        let from = a.nav.framed().map(|f| a.nav.entries()[f].rect).unwrap_or(crate::geom::UNIT);
        let mut best: Option<(String, f64)> = None;
        for (id, e) in a.nav.entries() {
            if e.is_virtual || e.node.is_filled_stage() {
                continue;
            }
            let r = e.rect;
            let (ahead, overlap) = match direction {
                Direction::Left => (r.right() <= from.x + 1e-9, overlap_len(r.y, r.bottom(), from.y, from.bottom())),
                Direction::Right => (r.x >= from.right() - 1e-9, overlap_len(r.y, r.bottom(), from.y, from.bottom())),
                Direction::Up => (r.bottom() <= from.y + 1e-9, overlap_len(r.x, r.right(), from.x, from.right())),
                Direction::Down => (r.y >= from.bottom() - 1e-9, overlap_len(r.x, r.right(), from.x, from.right())),
            };
            if !ahead || overlap <= 1e-9 {
                continue;
            }
            // Nearest first, then closest in size to what's framed now.
            let distance = match direction {
                Direction::Left => from.x - r.right(),
                Direction::Right => r.x - from.right(),
                Direction::Up => from.y - r.bottom(),
                Direction::Down => r.y - from.bottom(),
            };
            let size = (r.w / from.w).ln().abs() + (r.h / from.h).ln().abs();
            let score = distance * 10.0 + size;
            if best.as_ref().is_none_or(|(_, s)| score < *s) {
                best = Some((id.clone(), score));
            }
        }
        if let Some((id, _)) = best {
            self.with_nav(&key, |n| {
                n.focus(Some(&id), true);
            });
        }
    }

    pub fn save_view(&mut self, slot: u8) {
        let Some(key) = self.focus_key() else { return };
        if let Some(a) = self.arrangements.get_mut(&key) {
            a.nav.save_view(slot);
        }
        self.revision += 1;
    }

    pub fn go_view(&mut self, slot: u8) {
        let Some(key) = self.focus_key() else { return };
        self.with_nav(&key, |n| {
            n.go_view(slot);
        });
    }

    /// Dock every floating window.
    pub fn arrange(&mut self) {
        let Some(key) = self.focus_key() else { return };
        let Some(a) = self.arrangements.get(&key) else { return };
        let floating: Vec<WindowId> =
            a.doc.floating.iter().flat_map(|f| f.panel.views.iter()).filter_map(|v| self.views.get(v).copied()).collect();
        let area = self.area(&a.output);
        for id in floating {
            let a = &self.arrangements[&key];
            let target = Self::new_window_target(a, None, area);
            let output = a.output.clone();
            self.move_window_to(id, &key, &key, &output, DropTarget::Dock(target));
        }
        self.with_nav(&key, |n| {
            n.focus(None, true);
        });
    }

    /// Float every window on the Desktop: back to a normal desktop.
    pub fn float_all(&mut self) {
        let keys: Vec<String> = self.arrangements.keys().cloned().collect();
        for key in keys {
            let docked: Vec<WindowId> = {
                let a = &self.arrangements[&key];
                panels_of(a.doc.root.as_ref()).iter().flat_map(|p| p.views.iter()).filter_map(|v| self.views.get(v).copied()).collect()
            };
            let output = self.arrangements[&key].output.clone();
            let area = self.area(&output);
            for (i, id) in docked.into_iter().enumerate() {
                // Cascade them over the screen, at their content size where it fits.
                let min = self.windows[&id].info.min_size;
                let w = (area.w * 0.6).max(min.0).min(area.w);
                let h = (area.h * 0.6).max(min.1).min(area.h);
                let step = (i % 8) as f64 * 32.0;
                let frame = Rect::new(area.x + area.w * 0.1 + step, area.y + area.h * 0.1 + step, w, h);
                let rect = Rect::new((frame.x - area.x) / area.w, (frame.y - area.y) / area.h, w / area.w, h / area.h);
                self.windows.get_mut(&id).unwrap().info.frame = frame;
                self.move_window_to(id, &key, &key, &output, DropTarget::Float { rect });
            }
            if let Some(a) = self.arrangements.get_mut(&key) {
                a.desktop_hidden = false;
            }
            self.with_nav(&key, |n| {
                n.focus(None, true);
            });
            self.relayout(&key, true);
        }
    }

    /// Dock a floating window, or float a docked one.
    pub fn toggle_float(&mut self, id: WindowId) {
        let Some(win) = self.windows.get(&id) else { return };
        let (key, output, frame) = (win.key.clone(), win.info.output.clone(), win.info.frame);
        if self.is_docked(id) {
            let area = self.area(&output);
            let stage = self
                .arrangements
                .get(&key)
                .and_then(|a| Self::stage_screen_rect_of(a, area, &self.config))
                .unwrap_or(area);
            let rect = stage.unmap_rect(&frame);
            self.move_window_to(id, &key, &key, &output, DropTarget::Float { rect });
        } else {
            let a = &self.arrangements[&key];
            let area = self.area(&output);
            let target = Self::new_window_target(a, None, area);
            self.move_window_to(id, &key, &key, &output, DropTarget::Dock(target));
        }
    }

    /// The next window that opens docks beside the active one.
    pub fn split_next(&mut self) {
        self.split_next_beside = self.active;
    }

    /// Stop (or resume) arranging an app's windows. Returns whether it's now excluded.
    pub fn toggle_excluded(&mut self, app: &str) -> bool {
        let excluded = if self.excluded_apps.remove(app) {
            false
        } else {
            self.excluded_apps.insert(app.to_owned());
            true
        };
        let ids: Vec<WindowId> = self.windows.iter().filter(|(_, w)| w.info.app == app).map(|(id, _)| *id).collect();
        for id in ids {
            if excluded == self.is_docked(id) {
                self.toggle_float(id);
            }
        }
        excluded
    }

    pub fn excluded_apps(&self) -> Vec<String> {
        let mut v: Vec<String> = self.excluded_apps.iter().cloned().collect();
        v.sort();
        v
    }

    pub fn set_excluded_apps(&mut self, apps: &[String]) {
        self.excluded_apps = apps.iter().cloned().collect();
    }

    pub fn is_excluded(&self, app: &str) -> bool {
        self.excluded_apps.contains(app)
    }

    /// Select a tab (clicked in a tab strip).
    pub fn select_tab(&mut self, id: WindowId) {
        self.window_activated(Some(id));
        self.pending_activate = Some(id);
    }

    /// Drag a tab out of its group: the window floats under `cursor` (by its title bar), ready to
    /// be moved on. Returns its new frame, or None when it isn't in a tab group.
    pub fn tear_off(&mut self, id: WindowId, cursor: Point) -> Option<Rect> {
        let win = self.windows.get(&id)?;
        let (key, view, output) = (win.key.clone(), win.view.clone(), win.info.output.clone());
        let size = win.applied.filter(|r| r.x < self.config.park_offset).unwrap_or(win.info.frame);
        let a = self.arrangements.get(&key)?;
        if panel_of_view(&a.doc, &view).is_none_or(|p| p.views.len() < 2) {
            return None;
        }
        let area = self.area(&output);
        let frame = Rect::new(cursor.x - size.w / 2.0, cursor.y - 14.0, size.w, size.h);
        let stage = Self::stage_screen_rect_of(a, area, &self.config).unwrap_or(area);
        self.windows.get_mut(&id).unwrap().info.frame = frame;
        self.move_window_to(id, &key, &key, &output, DropTarget::Float { rect: stage.unmap_rect(&frame) });
        Some(frame)
    }

    /// A click on an inert (scaled or icon) window frames it.
    pub fn frame_inert(&mut self, id: WindowId) {
        let Some(win) = self.windows.get(&id) else { return };
        let key = win.key.clone();
        let view = win.view.clone();
        let Some(panel) = self.arrangements.get(&key).and_then(|a| panel_of_view(&a.doc, &view)).map(|p| p.id.clone()) else { return };
        self.with_nav(&key, |n| {
            n.frame(&[panel]);
        });
        self.pending_activate = Some(id);
    }

    // ================================================================ gestures

    fn gesture_key_at(&mut self, p: Point) -> Option<String> {
        let output = self.output_at(p)?;
        let key = self.current_key(&output);
        self.arrangement(&key, &output);
        Some(key)
    }

    fn apply_zoom(&mut self, key: &str, step: ZoomStep) {
        let Some(a) = self.arrangements.get_mut(key) else { return };
        let area = self.outputs.get(&a.output).map(|o| o.area).unwrap_or(Rect::new(0.0, 0.0, 1920.0, 1080.0));
        let pivot = Point::new((step.pivot.x - area.x) / area.w, (step.pivot.y - area.y) / area.h);
        let pan = Point::new(step.pan.x / area.w, step.pan.y / area.h);
        a.nav.zoom(step.factor, pivot, pan);
    }

    fn finish_gesture(&mut self, key: Option<String>) {
        if let Some(key) = key {
            self.with_nav(&key, |n| n.finish_gesture());
        }
    }

    /// Touchpad pinch with the gesture modifier (or over the Desktop). Returns whether it's ours.
    pub fn pinch_begin(&mut self, pointer: Point) -> bool {
        self.pinch_output = self.gesture_key_at(pointer);
        if self.pinch_output.is_none() {
            return false;
        }
        self.pinch.begin();
        true
    }

    pub fn pinch_update(&mut self, scale: f64, delta: Point, pointer: Point) {
        let Some(key) = self.pinch_output.clone() else { return };
        if let Some(step) = self.pinch.update(scale, delta, pointer) {
            self.apply_zoom(&key, step);
        }
    }

    pub fn pinch_end(&mut self) {
        if self.pinch.end() {
            let key = self.pinch_output.take();
            self.finish_gesture(key);
        }
    }

    /// Two-finger scroll with the gesture modifier pans; a notched wheel steps a level.
    /// Returns whether it was consumed.
    pub fn scroll(&mut self, delta: Point, discrete: bool, pointer: Point, now_ms: f64) -> bool {
        let Some(key) = self.gesture_key_at(pointer) else { return false };
        if is_notched_wheel(delta.x, delta.y, discrete) {
            let Some(a) = self.arrangements.get_mut(&key) else { return false };
            let area = self.outputs.get(&a.output).map(|o| o.area).unwrap_or_default();
            let world = Self::to_world(area, &a.nav.camera.value, pointer);
            a.nav.wheel_step(delta.y, now_ms, world);
            self.activate_in_frame(&key);
        } else {
            // Content follows the fingers: scrolling down moves the camera down.
            self.apply_zoom(&key, ZoomStep { factor: 1.0, pivot: pointer, pan: Point::new(-delta.x, -delta.y) });
        }
        true
    }

    /// Scrolling stopped (touchpad fingers lifted): settle on the best fit.
    pub fn scroll_end(&mut self) {
        let keys: Vec<String> = self.arrangements.iter().filter(|(_, a)| a.nav.gesture()).map(|(k, _)| k.clone()).collect();
        for key in keys {
            self.finish_gesture(Some(key));
        }
    }

    /// Touchscreen. Returns whether the touch belongs to a camera gesture (swallow it).
    /// Returns whether to swallow this touch. When a camera gesture starts (enough fingers),
    /// `touch_claimed` turns true: the shim cancels the touch sequence for the app, and every
    /// event until the last finger lifts belongs to the camera.
    pub fn touch_down(&mut self, id: i32, at: Point, now_ms: f64) -> bool {
        self.taps.down(id, at, now_ms);
        if self.touch.down(id, at) {
            self.taps.cancel();
            self.touch_claimed = true;
            self.touch_output = self.gesture_key_at(at);
        }
        self.touch_claimed
    }

    /// Whether touches currently belong to a camera gesture.
    pub fn touch_claimed(&self) -> bool {
        self.touch_claimed
    }

    pub fn touch_motion(&mut self, id: i32, at: Point) -> bool {
        self.taps.motion(id, at);
        let step = self.touch.motion(id, at);
        if let (Some(step), Some(key)) = (step, self.touch_output.clone()) {
            self.apply_zoom(&key, step);
        }
        self.touch_claimed
    }

    /// Returns (swallow, tap): whether to swallow the touch, and a tap to act on (when unclaimed).
    pub fn touch_up(&mut self, id: i32, now_ms: f64) -> (bool, Option<(Tap, Point)>) {
        let claimed = self.touch_claimed;
        if self.touch.up(id) {
            let key = self.touch_output.take();
            self.finish_gesture(key);
        }
        let tap = if claimed { None } else { self.taps.up(id, now_ms) };
        if self.touch.touching() == 0 {
            self.touch_claimed = false;
        }
        (claimed, tap)
    }

    pub fn touch_cancel(&mut self) {
        self.taps.cancel();
        self.touch_claimed = false;
        if self.touch.cancel() {
            let key = self.touch_output.take();
            self.finish_gesture(key);
        }
    }

    pub fn marquee_begin(&mut self, p: Point) -> bool {
        let Some(key) = self.gesture_key_at(p) else { return false };
        let a = self.arrangements.get_mut(&key).unwrap();
        let area = self.outputs.get(&a.output).map(|o| o.area).unwrap_or_default();
        a.nav.marquee_begin(p, area);
        true
    }

    pub fn marquee_move(&mut self, p: Point) {
        for a in self.arrangements.values_mut() {
            if a.nav.marquee().is_some() {
                a.nav.marquee_move(p);
            }
        }
    }

    pub fn marquee_end(&mut self, commit: bool) {
        let keys: Vec<String> = self.arrangements.iter().filter(|(_, a)| a.nav.marquee().is_some()).map(|(k, _)| k.clone()).collect();
        for key in keys {
            self.with_nav(&key, |n| n.marquee_end(commit));
        }
    }

    // ================================================================ state

    /// Saved view numbers of the focused arrangement (for a panel indicator).
    pub fn saved_views(&self) -> Vec<u8> {
        self.focus_key().and_then(|k| self.arrangements.get(&k)).map(|a| a.nav.saved_views()).unwrap_or_default()
    }

    // ================================================================ persistence

    /// Changes whenever something worth saving changed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Every arrangement with its camera, as JSON. Windows are recorded by app and title.
    pub fn save_state(&self) -> String {
        let arrangements: serde_json::Map<String, serde_json::Value> = self
            .arrangements
            .iter()
            .filter(|(_, a)| a.doc.root.as_ref().is_some_and(|r| !panels_of(Some(r)).is_empty()) || !a.doc.floating.is_empty())
            .map(|(key, a)| {
                let mut doc = a.doc.clone();
                doc.navigation = a.pending_navigation.clone().or_else(|| a.nav.serialize());
                (key.clone(), serde_json::json!({ "output": a.output, "desktopHidden": a.desktop_hidden, "doc": doc }))
            })
            .collect();
        serde_json::json!({ "version": 1, "arrangements": arrangements }).to_string()
    }

    /// Restore saved arrangements. Their windows stay pending until a window of the same app
    /// appears (call before adding existing windows). Returns false for unreadable input.
    pub fn load_state(&mut self, json: &str) -> bool {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else { return false };
        let Some(saved) = value.get("arrangements").and_then(|a| a.as_object()) else { return false };
        for (key, entry) in saved {
            let output = entry.get("output").and_then(|o| o.as_str()).unwrap_or_default().to_owned();
            let mut doc = crate::document::sanitize(entry.get("doc").unwrap_or(&serde_json::Value::Null), &|_| true);
            if find_stage(doc.root.as_ref()).is_none() {
                // Every arrangement keeps a Desktop.
                let stage = Node::stage(uid("desktop"), None);
                doc.root = Some(match doc.root.take() {
                    None => stage,
                    Some(root) => apply_dock_target(
                        Some(&stage),
                        &DockTarget { id: stage.id().to_owned(), edge: Edge::Left, seam: None, boundary: None },
                        root,
                        &uid("split"),
                    ),
                });
            }
            // Saved window ids are from another session: rename them so they can't collide.
            let mut pending = HashSet::new();
            for old in crate::document::view_ids(&doc) {
                let new = format!("saved-{}", uid("w"));
                crate::document::rename_view(&mut doc, &old, &new);
                pending.insert(new);
            }
            let navigation = doc.navigation.take();
            let a = self.arrangement(key, &output);
            a.doc = doc;
            a.pending = pending;
            a.pending_navigation = navigation;
            a.desktop_hidden = entry.get("desktopHidden").and_then(|h| h.as_bool()).unwrap_or(false);
            self.relayout(key, false);
        }
        true
    }

    /// Give up on restored windows that never came back; their space goes to their neighbours.
    pub fn forget_pending(&mut self) {
        let keys: Vec<String> = self.arrangements.keys().cloned().collect();
        for key in keys {
            let a = self.arrangements.get_mut(&key).unwrap();
            if a.pending.is_empty() && a.pending_navigation.is_none() {
                continue;
            }
            for view in std::mem::take(&mut a.pending) {
                a.doc = crate::document::close_view(&a.doc, &view);
            }
            self.relayout(&key, true);
            self.restore_camera(&key);
        }
    }

    /// A JSON snapshot for tests and debugging.
    pub fn debug_state(&self) -> serde_json::Value {
        let arrangements: serde_json::Map<String, serde_json::Value> = self
            .arrangements
            .iter()
            .map(|(k, a)| {
                (k.clone(), serde_json::json!({
                    "doc": a.doc,
                    "framed": a.nav.framed(),
                    "camera": a.nav.camera.value,
                    "desktopHidden": a.desktop_hidden,
                }))
            })
            .collect();
        serde_json::json!({
            "arrangements": arrangements,
            "windows": self.windows.iter().map(|(id, w)| serde_json::json!({
                "id": id, "view": w.view, "app": w.info.app, "key": w.key, "frame": w.info.frame, "applied": w.applied,
            })).collect::<Vec<_>>(),
            "active": self.active,
        })
    }
}

/// Height of a tab strip above a tab group, in px.
pub const TAB_STRIP_HEIGHT: f64 = 28.0;

fn below_tab_strip(slot: Rect) -> Rect {
    if slot.h <= TAB_STRIP_HEIGHT * 2.0 {
        return slot;
    }
    Rect { y: slot.y + TAB_STRIP_HEIGHT, h: slot.h - TAB_STRIP_HEIGHT, ..slot }
}

fn intersects(a: &Rect, b: &Rect) -> bool {
    a.x < b.right() - 1.0 && a.right() > b.x + 1.0 && a.y < b.bottom() - 1.0 && a.bottom() > b.y + 1.0
}

fn overlap_len(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    a1.min(b1) - a0.max(b0)
}

/// The split boundary a panel's edge sits on: the nearest ancestor split along that axis where
/// the panel's subtree isn't at that end.
fn boundary_beside(root: &Node, panel: &str, edge: Edge) -> Option<(String, usize)> {
    fn walk(node: &Node, panel: &str, edge: Edge, found: &mut Option<(String, usize)>) -> bool {
        match node {
            Node::Panel(p) => p.id == panel,
            Node::Stage(s) => s.child.as_deref().is_some_and(|c| walk(c, panel, edge, found)),
            Node::Split(s) => {
                for (i, c) in s.children.iter().enumerate() {
                    if walk(c, panel, edge, found) {
                        if found.is_none() && s.axis == edge.axis() {
                            if edge.before() && i > 0 {
                                *found = Some((s.id.clone(), i - 1));
                            } else if !edge.before() && i + 1 < s.children.len() {
                                *found = Some((s.id.clone(), i));
                            }
                        }
                        return true;
                    }
                }
                false
            }
        }
    }
    let mut found = None;
    walk(root, panel, edge, &mut found);
    found
}

impl Rect {
    /// `inner` as fractions of `self`.
    pub fn unmap_rect(&self, inner: &Rect) -> Rect {
        Rect::new((inner.x - self.x) / self.w, (inner.y - self.y) / self.h, inner.w / self.w, inner.h / self.h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0.0, 0.0, 1600.0, 1000.0);

    fn info(app: &str) -> WindowInfo {
        WindowInfo {
            app: app.into(),
            title: app.into(),
            min_size: (100.0, 100.0),
            output: "out".into(),
            desktop: "d1".into(),
            frame: Rect::new(100.0, 100.0, 600.0, 400.0),
        }
    }

    fn engine() -> Engine {
        let mut e = Engine::new(Config { content_min: (200.0, 150.0), ..Config::default() });
        e.set_output("out", AREA);
        e.set_desktop("d1");
        e
    }

    fn settle(e: &mut Engine) -> HashMap<WindowId, WindowOut> {
        while e.tick(16.0) {}
        e.windows_out().into_iter().map(|w| (w.id, w)).collect()
    }

    #[test]
    fn first_window_docks_beside_the_desktop() {
        let mut e = engine();
        e.window_added(1, info("konsole"));
        let out = settle(&mut e);
        assert_eq!(out[&1].mode, Mode::Live);
        // Half of the screen, beside the Desktop, inset by half the gap.
        assert_eq!(out[&1].real, Rect::new(4.0, 4.0, 792.0, 992.0));
    }

    #[test]
    fn new_windows_split_the_active_one_along_its_longer_side() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        let out = settle(&mut e);
        // 'a' was 800×1000: taller than wide, so 'b' goes below it.
        assert!(out[&2].real.y > out[&1].real.bottom());
        assert!((out[&1].real.x - out[&2].real.x).abs() < 1e-6);
    }

    #[test]
    fn windows_outside_the_camera_are_parked() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        e.frame_window();
        let out = settle(&mut e);
        assert_eq!(out[&1].mode, Mode::Live);
        assert_eq!(out[&1].real, Rect::new(4.0, 4.0, 1592.0, 992.0), "framed alone, it fills the screen");
        assert_eq!(out[&2].mode, Mode::Hidden);
        assert!(out[&2].real.x > AREA.right());
        e.frame_window();
        let out = settle(&mut e);
        assert_eq!(out[&2].mode, Mode::Live, "and back");
    }

    #[test]
    fn dragging_onto_a_windows_edge_docks_beside_it() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        e.window_activated(Some(2));
        e.window_added(3, info("c"));
        let out = settle(&mut e);
        // Drag 'c' to the right edge of 'a'.
        let a = out[&1].real;
        e.drag_start(3);
        e.drag_move(3, Point::new(a.right() - 10.0, a.y + a.h / 2.0), 0.0);
        let preview = e.overlays().into_iter().find(|o| o.kind == OverlayKind::DropSlot).expect("a preview");
        assert!(preview.rect.x > a.x + a.w / 4.0);
        // The neighbours make room for the slot while dragging.
        let during = settle(&mut e);
        assert!(during[&1].real.right() < out[&1].real.right() - 10.0, "'a' slides aside for the slot");
        assert_eq!(during[&1].real, during[&1].visual);
        assert!(e.drag_end(3, Point::new(a.right() - 10.0, a.y + a.h / 2.0), 10.0));
        let out = settle(&mut e);
        assert!((out[&3].real.y - out[&1].real.y).abs() < 1.0, "side by side");
        assert!(out[&3].real.x > out[&1].real.x);
    }

    #[test]
    fn pausing_over_a_windows_centre_makes_a_tab_group() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        let out = settle(&mut e);
        // The centre of where 'a' is once 'b' is picked up (it spans the whole left half).
        let centre = Point::new(out[&1].real.centre().x, 500.0);
        e.drag_start(2);
        e.drag_move(2, centre, 0.0);
        e.drag_move(2, centre, 200.0);
        assert!(!e.overlays().iter().any(|o| o.kind == OverlayKind::TabTarget), "not yet");
        e.drag_move(2, centre, 600.0);
        assert!(e.overlays().iter().any(|o| o.kind == OverlayKind::TabTarget));
        e.drag_end(2, centre, 650.0);
        let out = settle(&mut e);
        assert_eq!(out[&2].mode, Mode::Live, "the dropped window is the selected tab");
        assert_eq!(out[&1].mode, Mode::Hidden);
        let strip = e.overlays().into_iter().find(|o| o.kind == OverlayKind::TabStrip).unwrap();
        assert_eq!(strip.windows.len(), 2);
        assert!(out[&2].real.y >= strip.rect.bottom(), "the window sits below its tabs");
        // The first tab is on the left half of the strip.
        let first = Point::new(strip.rect.x + strip.rect.w * 0.25, strip.rect.y + 5.0);
        assert_eq!(e.hit_test(first, InputKind::Pointer), Hit::Tab { window: strip.windows[0] });
        e.select_tab(1);
        let out = settle(&mut e);
        assert_eq!(out[&1].mode, Mode::Live);
        assert_eq!(out[&2].mode, Mode::Hidden);
        // Tearing a tab off floats it under the pointer and dissolves the group.
        let torn = e.tear_off(2, Point::new(1200.0, 300.0)).expect("2 is a tab");
        assert!(torn.contains(Point::new(1200.0, 300.0)));
        let out = settle(&mut e);
        assert_eq!(out[&2].mode, Mode::Floating);
        assert!(!e.overlays().iter().any(|o| o.kind == OverlayKind::TabStrip));
        assert_eq!(e.tear_off(1, Point::default()), None, "a lone window has no tab to tear");
    }

    #[test]
    fn dropping_on_the_desktop_floats() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        settle(&mut e);
        e.drag_start(2);
        e.drag_end(2, Point::new(1200.0, 500.0), 0.0);
        let out = settle(&mut e);
        assert_eq!(out[&2].mode, Mode::Floating);
        assert_eq!(out[&1].real, Rect::new(4.0, 4.0, 792.0, 992.0), "'a' gets its space back");
    }

    #[test]
    fn border_resizes_move_the_boundary() {
        let mut e = engine();
        e.window_added(1, info("a"));
        let out = settle(&mut e);
        let mut frame = out[&1].real;
        frame.w += 200.0;
        e.window_resized(1, frame);
        let out = settle(&mut e);
        assert!((out[&1].real.right() - (frame.right())).abs() < 1.0);
    }

    #[test]
    fn seams_resize_both_sides() {
        let mut e = engine();
        e.window_added(1, info("a"));
        let out = settle(&mut e);
        let seam = Point::new(out[&1].real.right() + 4.0, 500.0);
        assert!(matches!(e.hit_test(seam, InputKind::Pointer), Hit::Seam { .. }));
        assert!(e.seam_begin(seam, InputKind::Pointer));
        e.seam_move(Point::new(1000.0, 500.0));
        assert!(e.seam_end());
        let out = settle(&mut e);
        assert!((out[&1].real.right() - 996.0).abs() < 1.0);
    }

    #[test]
    fn pinching_out_and_releasing_snaps_to_everything() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        e.frame_window();
        settle(&mut e);
        assert!(e.pinch_begin(Point::new(800.0, 500.0)));
        for i in 1..=20 {
            e.pinch_update(1.0 - i as f64 * 0.04, Point::default(), Point::new(800.0, 500.0));
        }
        assert!(e.overlays().iter().any(|o| o.kind == OverlayKind::SnapTarget));
        e.pinch_end();
        let out = settle(&mut e);
        assert_eq!(out[&1].mode, Mode::Live);
        assert_eq!(out[&2].mode, Mode::Live);
    }

    #[test]
    fn three_finger_touch_pinch_zooms_and_two_fingers_pass_through() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        settle(&mut e);
        assert!(!e.touch_down(1, Point::new(300.0, 300.0), 0.0));
        assert!(!e.touch_down(2, Point::new(400.0, 300.0), 0.0));
        assert!(e.touch_down(3, Point::new(350.0, 400.0), 0.0), "the third finger starts a camera gesture");
        for i in 1..=10 {
            let s = 1.0 + i as f64 * 0.1;
            e.touch_motion(1, Point::new(350.0 - 50.0 * s, 333.0 - 33.0 * s));
            e.touch_motion(2, Point::new(350.0 + 50.0 * s, 333.0 - 33.0 * s));
            e.touch_motion(3, Point::new(350.0, 333.0 + 67.0 * s));
        }
        // Every finger of the gesture stays with the camera until the last one lifts.
        assert!(e.touch_up(1, 500.0).0);
        assert!(e.touch_up(2, 500.0).0);
        assert!(e.touch_up(3, 500.0).0);
        assert!(!e.touch_claimed());
        let out = settle(&mut e);
        // Spread over the left column: it ends up framed on one of its windows.
        let live = out.values().filter(|w| w.mode == Mode::Live).count();
        assert_eq!(live, 1);
    }

    #[test]
    fn neighbours_move_the_camera_sideways() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.frame_window();
        settle(&mut e);
        e.neighbour(Direction::Right);
        let out = settle(&mut e);
        assert_eq!(out[&1].mode, Mode::Hidden, "the Desktop is to the right of 'a'");
    }

    #[test]
    fn float_all_restores_a_normal_desktop() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        e.float_all();
        let out = settle(&mut e);
        assert!(out.values().all(|w| w.mode == Mode::Floating));
        assert!(out.values().all(|w| AREA.contains(w.real.centre())));
    }

    #[test]
    fn removed_windows_give_their_space_back() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        e.window_removed(2);
        let out = settle(&mut e);
        assert_eq!(out[&1].real, Rect::new(4.0, 4.0, 792.0, 992.0));
    }

    #[test]
    fn hiding_the_desktop_gives_its_space_to_windows() {
        let mut e = engine();
        e.window_added(1, info("a"));
        e.toggle_desktop();
        let out = settle(&mut e);
        assert_eq!(out[&1].real, Rect::new(4.0, 4.0, 1592.0, 992.0));
    }

    #[test]
    fn outputs_have_their_own_arrangements() {
        let mut e = engine();
        e.set_output("right", Rect::new(1600.0, 0.0, 1200.0, 800.0));
        e.window_added(1, info("a"));
        e.window_activated(Some(1));
        e.window_added(2, info("b"));
        let right = WindowInfo { output: "right".into(), ..info("c") };
        e.window_added(3, right.clone());
        let out = settle(&mut e);
        assert_eq!(out[&3].real, Rect::new(1604.0, 4.0, 592.0, 792.0), "docked beside the right screen's Desktop");
        assert!(out[&1].real.right() < 1600.0);

        // Framing on one screen leaves the other alone.
        e.window_activated(Some(1));
        e.frame_window();
        let framed = settle(&mut e);
        assert_eq!(framed[&3].real, out[&3].real);
        assert_eq!(framed[&2].mode, Mode::Hidden);

        // Sending 'b' to the right screen docks it there and gives its space back on the left.
        e.window_changed(2, WindowInfo { output: "right".into(), ..info("b") });
        let moved = settle(&mut e);
        assert!(moved[&2].real.x >= 1600.0 && moved[&2].mode == Mode::Live);
        assert!(moved[&3].real.w * moved[&3].real.h < out[&3].real.w * out[&3].real.h - 1.0, "'c' makes room for it");

        // Dragging a window across to the other screen's Desktop floats it there.
        e.drag_start(1);
        // As the shim does: the window's frame where it was dropped, then the drop.
        let dropped = Rect::new(2400.0, 650.0, 600.0, 400.0);
        e.window_changed(1, WindowInfo { output: "right".into(), frame: dropped, ..info("a") });
        e.drag_end(1, Point::new(2700.0, 700.0), 0.0);
        let dragged = settle(&mut e);
        assert_eq!(dragged[&1].mode, Mode::Floating);
        assert!(dragged[&1].real.x >= 1600.0);
    }

    #[test]
    fn layouts_survive_a_restart() {
        let mut e = engine();
        for (id, app) in [(1, "konsole"), (2, "kcalc"), (3, "dolphin")] {
            e.window_added(id, info(app));
            e.window_activated(Some(id));
        }
        e.toggle_float(2);
        e.window_activated(Some(1));
        e.frame_window();
        let before = settle(&mut e);
        let saved = e.save_state();

        // A new session: same apps, new ids, opening in a different order.
        let mut e = engine();
        assert!(e.load_state(&saved));
        for (id, app) in [(30, "dolphin"), (10, "konsole"), (20, "kcalc")] {
            e.window_added(id, info(app));
        }
        let after = settle(&mut e);
        for (old, new) in [(1, 10), (2, 20), (3, 30)] {
            assert_eq!(after[&new].mode, before[&old].mode, "window {new}");
            if before[&old].mode != Mode::Floating {
                assert_eq!(after[&new].real, before[&old].real, "window {new}");
            }
        }
        assert!(!e.load_state("not json"));
    }

    #[test]
    fn restarts_restore_each_screens_camera_with_duplicate_apps() {
        let right = |app: &str| WindowInfo { output: "right".into(), ..info(app) };
        let mut e = engine();
        e.set_output("right", Rect::new(1600.0, 0.0, 1200.0, 800.0));
        e.window_added(1, info("konsole"));
        e.window_added(2, right("kcalc"));
        e.window_activated(Some(2));
        e.window_added(3, right("konsole"));
        e.window_activated(Some(3));
        e.frame_window();
        let before = settle(&mut e);
        let saved = e.save_state();

        let mut e = engine();
        e.set_output("right", Rect::new(1600.0, 0.0, 1200.0, 800.0));
        assert!(e.load_state(&saved));
        // After the old session floated everything, windows come back in stacking order.
        e.window_added(11, info("konsole"));
        e.window_added(12, right("kcalc"));
        e.window_added(13, right("konsole"));
        let after = settle(&mut e);
        for (old, new) in [(1, 11), (2, 12), (3, 13)] {
            assert_eq!(after[&new].mode, before[&old].mode, "window {new}");
            assert_eq!(after[&new].real, before[&old].real, "window {new}");
        }
    }

    #[test]
    fn restored_windows_that_never_return_are_forgotten() {
        let mut e = engine();
        e.window_added(1, info("konsole"));
        e.window_activated(Some(1));
        e.window_added(2, info("kcalc"));
        let saved = e.save_state();

        let mut e = engine();
        e.load_state(&saved);
        e.window_added(5, info("konsole"));
        let out = settle(&mut e);
        // While kcalc is pending, konsole already gets the space on screen...
        assert_eq!(out[&5].real, Rect::new(4.0, 4.0, 792.0, 992.0));
        e.forget_pending();
        e.window_added(6, info("kcalc"));
        let out = settle(&mut e);
        // ...and once forgotten, a new kcalc docks like any new window.
        assert_eq!(out[&6].mode, Mode::Live);
        assert!(e.save_state().matches("saved-").count() == 0);
    }

    #[test]
    fn real_sizes_stay_within_the_screen() {
        let mut e = engine();
        for id in 1..=40 {
            e.window_added(id, WindowInfo { min_size: (300.0, 200.0), ..info("a") });
            e.window_activated(Some(id));
        }
        let out = settle(&mut e);
        for w in out.values() {
            assert!(w.real.w <= AREA.w + 1e-9 && w.real.h <= AREA.h + 1e-9, "{w:?}");
        }
        // Framing one window parks the rest without resizing them.
        e.window_activated(Some(1));
        e.frame_window();
        let framed = settle(&mut e);
        for id in 2..=40 {
            assert_eq!(framed[&id].mode, Mode::Hidden);
            assert_eq!((framed[&id].real.w, framed[&id].real.h), (out[&id].real.w, out[&id].real.h));
        }
    }

    #[test]
    fn groups_too_small_to_see_become_one_tile() {
        let mut e = engine();
        e.set_output("out", Rect::new(0.0, 0.0, 400.0, 300.0));
        for id in 1..=60 {
            e.window_added(id, info("a"));
            e.window_activated(Some(id));
        }
        settle(&mut e);
        let tiles: Vec<Overlay> = e.overlays().into_iter().filter(|o| o.kind == OverlayKind::GroupTile).collect();
        assert!(!tiles.is_empty(), "60 windows on 400×300 leave groups too small to see");
        let tile = &tiles[0];
        assert!(tile.rects.len() >= 2 && tile.rects.iter().all(|r| tile.rect.contains(r.centre())));
        // No icon cards inside a tile.
        let cards = e.overlays().into_iter().filter(|o| o.kind == OverlayKind::IconCard);
        assert!(cards.into_iter().all(|c| !tile.rect.contains(c.rect.centre())));
        // Clicking it zooms in on the group.
        let Hit::Group { node } = e.hit_test(tile.rect.centre(), InputKind::Pointer) else { panic!("a group tile") };
        assert_eq!(Some(&node), tile.node.as_ref());
        e.frame_group(&node);
        settle(&mut e);
        assert!(!e.overlays().iter().any(|o| o.kind == OverlayKind::GroupTile && o.node.as_ref() == Some(&node)));
        // Inside it, whatever is still too small collapses at the next level down, and is bigger.
        for t in e.overlays().into_iter().filter(|o| o.kind == OverlayKind::GroupTile) {
            assert!(t.rect.w * t.rect.h > tile.rect.w * tile.rect.h / tile.rects.len() as f64);
        }
    }

    #[test]
    fn crowded_windows_draw_scaled_or_as_icons() {
        let mut e = engine();
        for id in 1..=12 {
            e.window_added(id, info("a"));
            e.window_activated(Some(id));
        }
        let out = settle(&mut e);
        assert!(out.values().any(|w| matches!(w.mode, Mode::Scaled | Mode::Icon)));
        let inert = out.values().find(|w| matches!(w.mode, Mode::Scaled | Mode::Icon)).unwrap();
        assert!(matches!(e.hit_test(inert.visual.centre(), InputKind::Pointer), Hit::Inert { .. }));
        e.frame_inert(inert.id);
        let out = settle(&mut e);
        assert_eq!(out[&inert.id].mode, Mode::Live, "clicking it zooms in until it's usable");
    }
}
