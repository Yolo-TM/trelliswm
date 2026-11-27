//! The boundary the KWin shim talks to. Only ids, rects, enums and strings cross it.

use crate::engine::{self, Direction, Hit, InputKind, Mode, OverlayKind};
use crate::geom;
use crate::gestures::Tap;

#[cxx::bridge(namespace = "fractal")]
mod bridge {
    #[derive(Clone, Copy, Debug)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[derive(Clone, Copy, Debug)]
    struct Point {
        x: f64,
        y: f64,
    }

    struct WindowInfo {
        app: String,
        title: String,
        min_w: f64,
        min_h: f64,
        output: String,
        desktop: String,
        frame: Rect,
    }

    /// Mode: 0 live, 1 scaled, 2 icon, 3 hidden, 4 floating.
    struct WindowOut {
        id: u64,
        real: Rect,
        visual: Rect,
        mode: u8,
        moved: bool,
    }

    /// Kind: 0 drop slot, 1 tab target, 2 snap target, 3 marquee, 4 icon card, 5 tab strip, 6 group tile.
    struct Overlay {
        kind: u8,
        output: String,
        rect: Rect,
        window: u64,
        windows: Vec<u64>,
        /// Group tiles (kind 6): outlines of the parts inside, and the group's node.
        rects: Vec<Rect>,
        node: String,
    }

    /// Kind: 0 nothing, 1 seam, 2 inert window, 3 tab, 4 group tile.
    struct HitResult {
        kind: u8,
        window: u64,
        /// Group tiles: the group to frame.
        node: String,
    }

    /// Tap: 0 none, 1 single, 2 double.
    struct TouchUp {
        swallow: bool,
        tap: u8,
        at: Point,
    }

    struct Settings {
        gap: f64,
        dock_new_windows: bool,
        touch_fingers: u32,
        tablet_mode: bool,
        tab_hold_ms: f64,
        layout_ms: f64,
    }

    extern "Rust" {
        type Engine;
        fn new_engine() -> Box<Engine>;
        fn core_version() -> String;

        fn configure(self: &mut Engine, settings: &Settings);
        fn set_output(self: &mut Engine, name: &str, area: Rect);
        fn remove_output(self: &mut Engine, name: &str);
        fn set_desktop(self: &mut Engine, desktop: &str);

        fn window_added(self: &mut Engine, id: u64, info: &WindowInfo);
        fn window_removed(self: &mut Engine, id: u64);
        fn window_changed(self: &mut Engine, id: u64, info: &WindowInfo);
        fn window_activated(self: &mut Engine, id: u64);
        fn window_minimized(self: &mut Engine, id: u64, minimized: bool);
        fn window_resized(self: &mut Engine, id: u64, frame: Rect);
        fn is_managed(self: &Engine, id: u64) -> bool;

        fn drag_start(self: &mut Engine, id: u64);
        fn drag_move(self: &mut Engine, id: u64, cursor: Point, now_ms: f64);
        fn drag_end(self: &mut Engine, id: u64, cursor: Point, now_ms: f64) -> bool;
        fn drag_cancel(self: &mut Engine);

        fn hit_test(self: &Engine, p: Point, touch: bool) -> HitResult;
        fn seam_begin(self: &mut Engine, p: Point, touch: bool) -> bool;
        fn seam_move(self: &mut Engine, p: Point);
        fn seam_end(self: &mut Engine) -> bool;
        fn seam_active(self: &Engine) -> bool;

        fn command(self: &mut Engine, verb: &str, arg: &str, pointer: Point) -> bool;
        fn select_tab(self: &mut Engine, id: u64);
        fn frame_inert(self: &mut Engine, id: u64);
        fn frame_group(self: &mut Engine, node: &str);
        /// Float a tab out of its group under the cursor; the new frame (w = 0 when not a tab).
        fn tear_off(self: &mut Engine, id: u64, cursor: Point) -> Rect;
        fn toggle_float(self: &mut Engine, id: u64);
        fn toggle_excluded(self: &mut Engine, app: &str) -> bool;
        fn is_excluded(self: &Engine, app: &str) -> bool;
        fn excluded_apps(self: &Engine) -> Vec<String>;
        fn set_excluded_apps(self: &mut Engine, apps: Vec<String>);

        fn pinch_begin(self: &mut Engine, pointer: Point) -> bool;
        fn pinch_update(self: &mut Engine, scale: f64, delta: Point, pointer: Point);
        fn pinch_end(self: &mut Engine);
        fn scroll(self: &mut Engine, delta: Point, discrete: bool, pointer: Point, now_ms: f64) -> bool;
        fn scroll_end(self: &mut Engine);
        fn touch_down(self: &mut Engine, id: i32, at: Point, now_ms: f64) -> bool;
        fn touch_motion(self: &mut Engine, id: i32, at: Point) -> bool;
        fn touch_up(self: &mut Engine, id: i32, now_ms: f64) -> TouchUp;
        fn touch_cancel(self: &mut Engine);
        fn touch_claimed(self: &Engine) -> bool;
        fn marquee_begin(self: &mut Engine, p: Point) -> bool;
        fn marquee_move(self: &mut Engine, p: Point);
        fn marquee_end(self: &mut Engine, commit: bool);

        fn tick(self: &mut Engine, dt_ms: f64) -> bool;
        fn animating(self: &Engine) -> bool;
        fn windows_out(self: &mut Engine) -> Vec<WindowOut>;
        fn overlays(self: &Engine) -> Vec<Overlay>;
        /// The window to activate after a camera move, or 0.
        fn take_activation(self: &mut Engine) -> u64;
        fn saved_views(self: &Engine) -> Vec<u8>;
        fn debug_state(self: &Engine) -> String;
        fn revision(self: &Engine) -> u64;
        fn save_state(self: &Engine) -> String;
        fn load_state(self: &mut Engine, json: &str) -> bool;
        fn forget_pending(self: &mut Engine);
    }
}

pub use bridge::{HitResult, Overlay, Settings, TouchUp, WindowInfo, WindowOut};

impl From<bridge::Rect> for geom::Rect {
    fn from(r: bridge::Rect) -> Self {
        geom::Rect::new(r.x, r.y, r.w, r.h)
    }
}

impl From<geom::Rect> for bridge::Rect {
    fn from(r: geom::Rect) -> Self {
        bridge::Rect { x: r.x, y: r.y, w: r.w, h: r.h }
    }
}

impl From<bridge::Point> for geom::Point {
    fn from(p: bridge::Point) -> Self {
        geom::Point::new(p.x, p.y)
    }
}

impl From<geom::Point> for bridge::Point {
    fn from(p: geom::Point) -> Self {
        bridge::Point { x: p.x, y: p.y }
    }
}

fn info(i: &WindowInfo) -> engine::WindowInfo {
    engine::WindowInfo {
        app: i.app.clone(),
        title: i.title.clone(),
        min_size: (i.min_w, i.min_h),
        output: i.output.clone(),
        desktop: i.desktop.clone(),
        frame: i.frame.into(),
    }
}

fn kind(touch: bool) -> InputKind {
    if touch { InputKind::Touch } else { InputKind::Pointer }
}

pub struct Engine(engine::Engine);

fn new_engine() -> Box<Engine> {
    Box::new(Engine(engine::Engine::default()))
}

fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

impl Engine {
    fn configure(&mut self, s: &Settings) {
        let c = &mut self.0.config;
        c.gap = s.gap.max(0.0);
        c.dock_new_windows = s.dock_new_windows;
        c.touch_fingers = (s.touch_fingers as usize).max(2);
        c.tablet_mode = s.tablet_mode;
        c.tab_hold_ms = s.tab_hold_ms.max(0.0);
        c.layout_ms = s.layout_ms.max(0.0);
    }

    fn set_output(&mut self, name: &str, area: bridge::Rect) {
        self.0.set_output(name, area.into());
    }

    fn remove_output(&mut self, name: &str) {
        self.0.remove_output(name);
    }

    fn set_desktop(&mut self, desktop: &str) {
        self.0.set_desktop(desktop);
    }

    fn window_added(&mut self, id: u64, i: &WindowInfo) {
        self.0.window_added(id, info(i));
    }

    fn window_removed(&mut self, id: u64) {
        self.0.window_removed(id);
    }

    fn window_changed(&mut self, id: u64, i: &WindowInfo) {
        self.0.window_changed(id, info(i));
    }

    fn window_activated(&mut self, id: u64) {
        self.0.window_activated((id != 0).then_some(id));
    }

    fn window_minimized(&mut self, id: u64, minimized: bool) {
        self.0.window_minimized(id, minimized);
    }

    fn window_resized(&mut self, id: u64, frame: bridge::Rect) {
        self.0.window_resized(id, frame.into());
    }

    fn is_managed(&self, id: u64) -> bool {
        self.0.is_managed(id)
    }

    fn drag_start(&mut self, id: u64) {
        self.0.drag_start(id);
    }

    fn drag_move(&mut self, id: u64, cursor: bridge::Point, now_ms: f64) {
        self.0.drag_move(id, cursor.into(), now_ms);
    }

    fn drag_end(&mut self, id: u64, cursor: bridge::Point, now_ms: f64) -> bool {
        self.0.drag_end(id, cursor.into(), now_ms)
    }

    fn drag_cancel(&mut self) {
        self.0.drag_cancel();
    }

    fn hit_test(&self, p: bridge::Point, touch: bool) -> HitResult {
        match self.0.hit_test(p.into(), kind(touch)) {
            Hit::Nothing => HitResult { kind: 0, window: 0, node: String::new() },
            Hit::Seam { .. } => HitResult { kind: 1, window: 0, node: String::new() },
            Hit::Inert { window } => HitResult { kind: 2, window, node: String::new() },
            Hit::Tab { window } => HitResult { kind: 3, window, node: String::new() },
            Hit::Group { node } => HitResult { kind: 4, window: 0, node },
        }
    }

    fn seam_begin(&mut self, p: bridge::Point, touch: bool) -> bool {
        self.0.seam_begin(p.into(), kind(touch))
    }

    fn seam_move(&mut self, p: bridge::Point) {
        self.0.seam_move(p.into());
    }

    fn seam_end(&mut self) -> bool {
        self.0.seam_end()
    }

    fn seam_active(&self) -> bool {
        self.0.seam_active()
    }

    /// The TrellisWM commands, by name (the same verbs as its URL commands).
    fn command(&mut self, verb: &str, arg: &str, pointer: bridge::Point) -> bool {
        let e = &mut self.0;
        let slot = || arg.parse::<u8>().ok().filter(|n| (1..=9).contains(n));
        match verb {
            "everything" => e.everything(),
            "zoom-out" => e.zoom_out(),
            "zoom-in" => e.zoom_in(pointer.into()),
            "back" => e.back(),
            "forward" => e.forward(),
            "neighbour" => e.neighbour(match arg {
                "left" => Direction::Left,
                "right" => Direction::Right,
                "up" => Direction::Up,
                "down" => Direction::Down,
                _ => return false,
            }),
            "frame-window" => e.frame_window(),
            "frame-desktop" => e.frame_desktop(),
            "toggle-desktop" => e.toggle_desktop(),
            "view" => match slot() {
                Some(n) => e.go_view(n),
                None => return false,
            },
            "save-view" => match slot() {
                Some(n) => e.save_view(n),
                None => return false,
            },
            "arrange" => e.arrange(),
            "float-all" => e.float_all(),
            "split-new" => e.split_next(),
            _ => return false,
        }
        true
    }

    fn select_tab(&mut self, id: u64) {
        self.0.select_tab(id);
    }

    fn frame_inert(&mut self, id: u64) {
        self.0.frame_inert(id);
    }

    fn tear_off(&mut self, id: u64, cursor: bridge::Point) -> bridge::Rect {
        self.0.tear_off(id, cursor.into()).unwrap_or_default().into()
    }

    fn frame_group(&mut self, node: &str) {
        self.0.frame_group(node);
    }

    fn toggle_float(&mut self, id: u64) {
        self.0.toggle_float(id);
    }

    fn toggle_excluded(&mut self, app: &str) -> bool {
        self.0.toggle_excluded(app)
    }

    fn is_excluded(&self, app: &str) -> bool {
        self.0.is_excluded(app)
    }

    fn excluded_apps(&self) -> Vec<String> {
        self.0.excluded_apps()
    }

    fn set_excluded_apps(&mut self, apps: Vec<String>) {
        self.0.set_excluded_apps(&apps);
    }

    fn pinch_begin(&mut self, pointer: bridge::Point) -> bool {
        self.0.pinch_begin(pointer.into())
    }

    fn pinch_update(&mut self, scale: f64, delta: bridge::Point, pointer: bridge::Point) {
        self.0.pinch_update(scale, delta.into(), pointer.into());
    }

    fn pinch_end(&mut self) {
        self.0.pinch_end();
    }

    fn scroll(&mut self, delta: bridge::Point, discrete: bool, pointer: bridge::Point, now_ms: f64) -> bool {
        self.0.scroll(delta.into(), discrete, pointer.into(), now_ms)
    }

    fn scroll_end(&mut self) {
        self.0.scroll_end();
    }

    fn touch_down(&mut self, id: i32, at: bridge::Point, now_ms: f64) -> bool {
        self.0.touch_down(id, at.into(), now_ms)
    }

    fn touch_motion(&mut self, id: i32, at: bridge::Point) -> bool {
        self.0.touch_motion(id, at.into())
    }

    fn touch_up(&mut self, id: i32, now_ms: f64) -> TouchUp {
        let (swallow, tap) = self.0.touch_up(id, now_ms);
        let (tap, at) = match tap {
            None => (0, geom::Point::default()),
            Some((Tap::Single, at)) => (1, at),
            Some((Tap::Double, at)) => (2, at),
        };
        TouchUp { swallow, tap, at: at.into() }
    }

    fn touch_cancel(&mut self) {
        self.0.touch_cancel();
    }

    fn touch_claimed(&self) -> bool {
        self.0.touch_claimed()
    }

    fn marquee_begin(&mut self, p: bridge::Point) -> bool {
        self.0.marquee_begin(p.into())
    }

    fn marquee_move(&mut self, p: bridge::Point) {
        self.0.marquee_move(p.into());
    }

    fn marquee_end(&mut self, commit: bool) {
        self.0.marquee_end(commit);
    }

    fn tick(&mut self, dt_ms: f64) -> bool {
        self.0.tick(dt_ms)
    }

    fn animating(&self) -> bool {
        self.0.animating()
    }

    fn windows_out(&mut self) -> Vec<WindowOut> {
        self.0
            .windows_out()
            .into_iter()
            .map(|w| WindowOut {
                id: w.id,
                real: w.real.into(),
                visual: w.visual.into(),
                mode: match w.mode {
                    Mode::Live => 0,
                    Mode::Scaled => 1,
                    Mode::Icon => 2,
                    Mode::Hidden => 3,
                    Mode::Floating => 4,
                },
                moved: w.moved,
            })
            .collect()
    }

    fn overlays(&self) -> Vec<Overlay> {
        self.0
            .overlays()
            .into_iter()
            .map(|o| Overlay {
                kind: match o.kind {
                    OverlayKind::DropSlot => 0,
                    OverlayKind::TabTarget => 1,
                    OverlayKind::SnapTarget => 2,
                    OverlayKind::Marquee => 3,
                    OverlayKind::IconCard => 4,
                    OverlayKind::TabStrip => 5,
                    OverlayKind::GroupTile => 6,
                },
                output: o.output,
                rect: o.rect.into(),
                window: o.window.unwrap_or(0),
                windows: o.windows,
                rects: o.rects.into_iter().map(Into::into).collect(),
                node: o.node.unwrap_or_default(),
            })
            .collect()
    }

    fn take_activation(&mut self) -> u64 {
        self.0.take_activation().unwrap_or(0)
    }

    fn saved_views(&self) -> Vec<u8> {
        self.0.saved_views()
    }

    fn revision(&self) -> u64 {
        self.0.revision()
    }

    fn save_state(&self) -> String {
        self.0.save_state()
    }

    fn load_state(&mut self, json: &str) -> bool {
        self.0.load_state(json)
    }

    fn forget_pending(&mut self) {
        self.0.forget_pending();
    }

    fn debug_state(&self) -> String {
        self.0.debug_state().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_by_name() {
        let mut e = new_engine();
        e.set_output("o", bridge::Rect { x: 0.0, y: 0.0, w: 1000.0, h: 800.0 });
        e.set_desktop("d");
        let i = WindowInfo {
            app: "a".into(),
            title: "a".into(),
            min_w: 10.0,
            min_h: 10.0,
            output: "o".into(),
            desktop: "d".into(),
            frame: bridge::Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 },
        };
        e.window_added(1, &i);
        let p = bridge::Point { x: 0.0, y: 0.0 };
        assert!(e.command("everything", "", p));
        assert!(e.command("neighbour", "left", p));
        assert!(!e.command("neighbour", "sideways", p));
        assert!(e.command("save-view", "3", p));
        assert!(!e.command("save-view", "10", p));
        assert!(!e.command("nonsense", "", p));
        assert!(e.debug_state().contains("\"w1\""));
    }
}
