// In the spirit of Trellis test/sanitize-fuzz.test.ts (@55bb3f2b), LicenseRef-Danfessler-NonCommercial-1.0.
//! Saved layouts come back from disk and older versions. Whatever arrives, sanitize must not
//! panic, and must return a document the engine can trust.

use std::collections::HashSet;

use fractal_core::document::{sanitize, view_ids};
use fractal_core::Node;
use proptest::prelude::*;
use serde_json::{json, Value};

fn junk() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<f64>().prop_map(|f| serde_json::Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null)),
        any::<i64>().prop_map(Value::from),
        prop_oneof![Just("panel"), Just("split"), Just("stage"), Just("x"), Just("y"), Just(""), Just("a"), Just("b")]
            .prop_map(Value::from),
    ];
    leaf.prop_recursive(5, 64, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
            prop::collection::btree_map(
                prop_oneof![
                    Just("kind"), Just("id"), Just("views"), Just("selected"), Just("children"),
                    Just("weights"), Just("axis"), Just("child"), Just("panel"), Just("rect"),
                    Just("restore"), Just("type"), Just("layer"), Just("z"),
                ]
                .prop_map(String::from),
                inner,
                0..6,
            )
            .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

fn base() -> Value {
    json!({
        "schema": 1,
        "root": { "kind": "split", "id": "r", "axis": "x", "weights": [1, 3, 1], "children": [
            { "kind": "panel", "id": "left", "views": ["files", "search"], "selected": "search" },
            { "kind": "split", "id": "c", "axis": "y", "weights": [2, 1], "children": [
                { "kind": "stage", "id": "st", "child": { "kind": "panel", "id": "docs", "views": ["a", "b"], "selected": "a" } },
                { "kind": "panel", "id": "t", "views": ["t"], "selected": "t" }
            ]},
            { "kind": "panel", "id": "o", "views": ["outline"], "selected": "outline" }
        ]},
        "floating": [{ "panel": { "kind": "panel", "id": "fl", "views": ["float"], "selected": "float" },
                       "rect": { "x": 0.1, "y": 0.1, "w": 0.3, "h": 0.3 }, "z": 2, "layer": "overlay" }],
        "hidden": [{ "panel": { "kind": "panel", "id": "hid", "views": ["gone"], "selected": "gone" },
                     "restore": { "kind": "docked", "beside": "left", "edge": "right", "share": 0.3 } }],
        "views": { "files": {"type": "f"}, "search": {"type": "s"}, "a": {"type": "e"}, "b": {"type": "e"},
                   "t": {"type": "t"}, "outline": {"type": "o"}, "float": {"type": "f"}, "gone": {"type": "s"} },
        "navigation": { "frame": ["docs"], "framings": [{ "id": "f1", "name": "Docs", "frame": ["docs"] }] }
    })
}

/// Replace the value at a random path in `doc` with `junk`.
fn mutate(doc: &mut Value, path: &[usize], junk: Value) {
    let mut at = doc;
    for (depth, &i) in path.iter().enumerate() {
        let next = match at {
            Value::Object(m) if !m.is_empty() => {
                let key = m.keys().nth(i % m.len()).unwrap().clone();
                m.get_mut(&key).unwrap()
            }
            Value::Array(a) if !a.is_empty() => {
                let len = a.len();
                &mut a[i % len]
            }
            _ => break,
        };
        if depth + 1 == path.len() {
            *next = junk;
            return;
        }
        at = next;
    }
}

fn check(doc: &fractal_core::Document) {
    // Every shown window has a record and is shown once.
    let ids = view_ids(doc);
    let unique: HashSet<&String> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len());
    for id in &ids {
        assert!(doc.views.contains_key(id));
    }
    assert_eq!(doc.views.len(), ids.len());
    // At most one stage, no empty panels, finite positive weights, unique node ids.
    fn walk(n: &Node, stages: &mut usize, ids: &mut HashSet<String>) {
        assert!(ids.insert(n.id().to_owned()), "duplicate id {}", n.id());
        match n {
            Node::Panel(p) => {
                assert!(!p.views.is_empty());
                assert!(p.views.contains(&p.selected));
            }
            Node::Stage(s) => {
                *stages += 1;
                if let Some(c) = &s.child {
                    walk(c, stages, ids);
                }
            }
            Node::Split(s) => {
                assert!(s.children.len() >= 2);
                assert_eq!(s.children.len(), s.weights.len());
                assert!(s.weights.iter().all(|w| w.is_finite() && *w > 0.0));
                for c in &s.children {
                    walk(c, stages, ids);
                }
            }
        }
    }
    let mut stages = 0;
    if let Some(root) = &doc.root {
        walk(root, &mut stages, &mut HashSet::new());
    }
    assert!(stages <= 1);
    for f in &doc.floating {
        assert!(f.rect.w > 0.0 && f.rect.w <= 1.0 && f.rect.h > 0.0 && f.rect.h <= 1.0);
    }
    // And it round-trips.
    let again = sanitize(&serde_json::to_value(doc).unwrap(), &|_| true);
    assert_eq!(view_ids(&again), view_ids(doc));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn sanitize_survives_random_damage(path in prop::collection::vec(0usize..16, 1..7), junk in junk()) {
        let mut doc = base();
        mutate(&mut doc, &path, junk);
        check(&sanitize(&doc, &|_| true));
    }

    #[test]
    fn sanitize_survives_pure_junk(junk in junk()) {
        check(&sanitize(&junk, &|_| true));
    }
}

#[test]
fn the_undamaged_document_keeps_everything() {
    let doc = sanitize(&base(), &|_| true);
    check(&doc);
    assert_eq!(view_ids(&doc).len(), 8);
}
