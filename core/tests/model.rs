// Ported from Trellis test/model.test.ts (@55bb3f2b), LicenseRef-Danfessler-NonCommercial-1.0.
// The builder tests are left out: the KWin port builds documents from windows, not specs.

mod common;
use common::*;
use fractal_core::document::*;
use fractal_core::tree::*;
use fractal_core::{Axis, Document, Edge, FloatingLayer, Node, Rect, RestoreTarget, ViewRecord};
use serde_json::json;

fn rec() -> ViewRecord {
    ViewRecord { kind: "editor".into(), title: None }
}

fn ide() -> Document {
    let root = split(
        Axis::X,
        "root",
        vec![
            Node::Panel(panel_views("left", &["files", "search"])),
            stage("stage", Some(Node::Panel(panel_views("docs", &["a", "b"])))),
            Node::Panel(panel_views("outline", &["outline"])),
        ],
        &[1.0, 3.0, 1.0],
    );
    let mut doc = Document { root: Some(root), ..Default::default() };
    for v in ["files", "search", "a", "b", "outline"] {
        doc.views.insert(v.into(), rec());
    }
    doc
}

fn ids(node: &Node) -> Vec<&str> {
    node.as_split().unwrap().children.iter().map(Node::id).collect()
}

#[test]
fn lays_out_weighted_splits_in_unit_space() {
    let rects = layout_rects(ide().root.as_ref(), None);
    assert_eq!(rects["left"].rect.x, 0.0);
    close(rects["left"].rect.w, 0.2, 9);
    close(rects["docs"].rect.x, 0.2, 9);
    close(rects["docs"].rect.w, 0.6, 9);
    assert_eq!(rects["stage"].rect, rects["docs"].rect);
}

#[test]
fn flattens_aligned_splits_and_collapses_single_children() {
    let nested = raw_split(
        Axis::X,
        "outer",
        vec![panel("a"), raw_split(Axis::X, "inner", vec![panel("b"), panel("c")], &[0.5, 0.5])],
        &[0.5, 0.5],
    );
    let n = normalize(&nested).unwrap();
    assert_eq!(ids(&n), vec!["a", "b", "c"]);
    assert_eq!(n.as_split().unwrap().weights, vec![0.5, 0.25, 0.25]);
    let single = raw_split(Axis::Y, "s", vec![panel("a")], &[1.0]);
    assert_eq!(normalize(&single).unwrap().id(), "a");
}

#[test]
fn never_removes_the_stage_and_gives_space_to_a_neighbour() {
    let doc = ide();
    let without = remove_node(doc.root.as_ref(), "left").unwrap();
    assert_eq!(ids(&without), vec!["stage", "outline"]);
    close(without.as_split().unwrap().weights[0], 0.8, 9);
    assert_eq!(remove_node(doc.root.as_ref(), "stage").as_ref(), doc.root.as_ref());
    let emptied = remove_node(doc.root.as_ref(), "docs");
    assert!(find_stage(emptied.as_ref()).unwrap().child.is_none());
}

#[test]
fn inserts_beside_a_node_with_a_share() {
    let root = insert_beside(Some(&panel("a")), "a", panel("b"), Edge::Left, "s", 0.25);
    assert_eq!(ids(&root), vec!["b", "a"]);
    assert_eq!(root.as_split().unwrap().weights, vec![0.25, 0.75]);
    let below = insert_beside(Some(&root), "a", panel("c"), Edge::Bottom, "t", 0.5);
    assert_eq!(find_node(Some(&below), "t").unwrap().as_split().unwrap().axis, Axis::Y);
}

#[test]
fn clamps_boundary_resizes_to_minimum_sizes() {
    let s = raw_split(Axis::X, "s", vec![panel("a"), panel("b")], &[0.5, 0.5]);
    let s = s.as_split().unwrap();
    close(resize_boundary(s, 0, 0.3, default_min).weights[0], 0.3, 9);
    close(resize_boundary(s, 0, 0.01, |_| 0.2).weights[0], 0.2, 9);
    close(resize_boundary(s, 0, 0.99, |_| 0.2).weights[1], 0.2, 9);
}

#[test]
fn closes_views_removing_empty_panels_but_keeping_the_stage() {
    let mut doc = close_view(&ide(), "a");
    assert_eq!(locate_panel(&doc, "docs").unwrap().panel().selected, "b");
    doc = close_view(&doc, "b");
    assert!(locate_panel(&doc, "docs").is_none());
    let stage = find_stage(doc.root.as_ref()).unwrap();
    assert_eq!(stage.id, "stage");
    assert!(stage.child.is_none());
    assert!(!doc.views.contains_key("a"));
}

#[test]
fn detaches_a_view_and_re_adds_it_as_a_tab_at_an_index() {
    let mut doc = detach_view(&ide(), "b");
    assert!(doc.views.contains_key("b"));
    doc = add_tab(&doc, "left", "b", Some(1), true);
    let p = locate_panel(&doc, "left").unwrap().panel().clone();
    assert_eq!(p.views, vec!["files", "b", "search"]);
    assert_eq!(p.selected, "b");
}

#[test]
fn selects_and_reorders_tabs() {
    let mut doc = select_view(&ide(), "b");
    assert_eq!(panel_of_view(&doc, "b").unwrap().selected, "b");
    doc = reorder_tabs(&doc, "docs", &["b".into(), "a".into()]);
    assert_eq!(panel_of_view(&doc, "a").unwrap().views, vec!["b", "a"]);
    assert_eq!(reorder_tabs(&doc, "docs", &["a".into()]), doc);
}

#[test]
fn docks_into_an_empty_stage_and_as_tabs_into_an_occupied_one() {
    let mut doc = close_view(&close_view(&ide(), "a"), "b");
    doc.views.insert("n".into(), rec());
    doc = insert_panel(&doc, panel_views("p1", &["n"]), &InsertTarget::Into { into: "stage".into(), index: None });
    assert_eq!(find_stage(doc.root.as_ref()).unwrap().child.as_ref().unwrap().id(), "p1");
    doc.views.insert("m".into(), rec());
    doc = insert_panel(&doc, panel_views("p2", &["m"]), &InsertTarget::Into { into: "stage".into(), index: None });
    assert_eq!(locate_panel(&doc, "p1").unwrap().panel().views, vec!["n", "m"]);
}

#[test]
fn floats_hides_and_restores_panels() {
    let mut doc = hide_panel(&ide(), "outline");
    assert_eq!(
        doc.hidden[0].restore,
        RestoreTarget::Docked { beside: "stage".into(), edge: Edge::Right, share: 0.2 / 0.8 }
    );
    assert!(!panels_of(doc.root.as_ref()).iter().any(|p| p.id == "outline"));
    doc = restore_panel(&doc, "outline", FloatingLayer::Overlay);
    let root = doc.root.as_ref().unwrap();
    assert_eq!(ids(root), vec!["left", "stage", "outline"]);
    close(root.as_split().unwrap().weights[2], 0.2, 9);
    let outline = locate_panel(&doc, "outline").unwrap().panel().clone();
    let floating = float_panel(&doc, outline, Rect::new(0.1, 0.1, 0.3, 0.3), FloatingLayer::Overlay);
    assert_eq!(floating.floating.len(), 1);
    let hidden = hide_panel(&floating, "outline");
    assert!(matches!(hidden.hidden[0].restore, RestoreTarget::Floating { layer: FloatingLayer::Overlay, .. }));
    assert_eq!(restore_panel(&hidden, "outline", FloatingLayer::Overlay).floating.len(), 1);
}

#[test]
fn sanitizes_broken_documents() {
    let broken = json!({
        "schema": 1,
        "root": {
            "kind": "split", "id": "s", "axis": "x", "weights": [null, 2],
            "children": [
                { "kind": "panel", "id": "p", "views": ["a", "ghost"], "selected": "a" },
                { "kind": "panel", "id": "q", "views": ["a"], "selected": "a" },
                { "kind": "stage", "id": "st1" },
                { "kind": "stage", "id": "st2" }
            ]
        },
        "floating": [{ "panel": { "kind": "panel", "id": "f", "views": ["c"], "selected": "c" },
                       "rect": { "x": 5, "y": -1, "w": 3, "h": 0 }, "z": 1, "layer": "weird" }],
        "hidden": [],
        "views": { "a": { "type": "x" }, "c": { "type": "x" }, "orphan": { "type": "x" } }
    });
    let doc = sanitize(&broken, &|_| true);
    let mut views = view_ids(&doc);
    views.sort();
    assert_eq!(views, vec!["a", "c"]);
    assert!(!doc.views.contains_key("orphan"));
    assert_eq!(panels_of(doc.root.as_ref()).iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), vec!["p"]);
    assert_eq!(doc.floating[0].layer, FloatingLayer::Overlay);
    assert!(doc.floating[0].rect.w <= 1.0);
    let text = serde_json::to_string(&doc.root).unwrap();
    assert_eq!(text.matches(r#""kind":"stage""#).count(), 1);
}

#[test]
fn documents_round_trip_through_json() {
    let doc = ide();
    let text = serde_json::to_string(&doc).unwrap();
    let back: Document = serde_json::from_str(&text).unwrap();
    assert_eq!(back, doc);
    assert_eq!(sanitize(&serde_json::from_str(&text).unwrap(), &|_| true), doc);
}
