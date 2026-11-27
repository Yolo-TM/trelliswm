// Derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

//! The layout document. Serializes to the same JSON shape as Trellis's `LayoutDocument`.
//! Views are windows: a view id is the shim's stable key for a window.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::geom::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
}

impl Axis {
    pub fn cross(self) -> Axis {
        match self {
            Axis::X => Axis::Y,
            Axis::Y => Axis::X,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];

    pub fn axis(self) -> Axis {
        match self {
            Edge::Left | Edge::Right => Axis::X,
            Edge::Top | Edge::Bottom => Axis::Y,
        }
    }

    /// Whether the incoming node goes before the target (left or top).
    pub fn before(self) -> bool {
        matches!(self, Edge::Left | Edge::Top)
    }
}

/// A weighted row (`x`) or column (`y`) of panels, splits and at most one stage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitNode {
    pub id: String,
    pub axis: Axis,
    /// Relative sizes. Normalized to sum to 1.
    pub weights: Vec<f64>,
    pub children: Vec<Node>,
}

/// A tab group of one or more windows. The unit users drag, dock and float.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PanelNode {
    pub id: String,
    pub views: Vec<String>,
    pub selected: String,
}

/// The Desktop: the region where windows float. Never collapses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageNode {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child: Option<Box<Node>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Node {
    Split(SplitNode),
    Panel(PanelNode),
    Stage(StageNode),
}

impl Node {
    pub fn id(&self) -> &str {
        match self {
            Node::Split(s) => &s.id,
            Node::Panel(p) => &p.id,
            Node::Stage(s) => &s.id,
        }
    }

    pub fn panel(id: impl Into<String>, views: &[&str]) -> Node {
        Node::Panel(PanelNode {
            id: id.into(),
            views: views.iter().map(|v| v.to_string()).collect(),
            selected: views.first().map(|v| v.to_string()).unwrap_or_default(),
        })
    }

    pub fn split(id: impl Into<String>, axis: Axis, weights: &[f64], children: Vec<Node>) -> Node {
        Node::Split(SplitNode { id: id.into(), axis, weights: weights.to_vec(), children })
    }

    pub fn stage(id: impl Into<String>, child: Option<Node>) -> Node {
        Node::Stage(StageNode { id: id.into(), child: child.map(Box::new) })
    }

    pub fn as_split(&self) -> Option<&SplitNode> {
        match self {
            Node::Split(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_panel(&self) -> Option<&PanelNode> {
        match self {
            Node::Panel(p) => Some(p),
            _ => None,
        }
    }

    pub fn is_stage(&self) -> bool {
        matches!(self, Node::Stage(_))
    }

    /// A stage that holds docked content (which then is the navigation level, not the stage).
    pub fn is_filled_stage(&self) -> bool {
        matches!(self, Node::Stage(StageNode { child: Some(_), .. }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingLayer {
    Stage,
    Overlay,
}

/// Panels outside the tree still carry `"kind": "panel"` in JSON, as in Trellis.
mod tagged_panel {
    use super::{Node, PanelNode};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(panel: &PanelNode, s: S) -> Result<S::Ok, S::Error> {
        Node::Panel(panel.clone()).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<PanelNode, D::Error> {
        match Node::deserialize(d)? {
            Node::Panel(p) => Ok(p),
            _ => Err(serde::de::Error::custom("expected a panel")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FloatingPanel {
    #[serde(with = "tagged_panel")]
    pub panel: PanelNode,
    /// Fractions of the stage (layer `stage`) or of the workspace (layer `overlay`).
    pub rect: Rect,
    pub z: f64,
    pub layer: FloatingLayer,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RestoreTarget {
    Floating { rect: Rect, layer: FloatingLayer },
    Docked { beside: String, edge: Edge, share: f64 },
    Tab { panel: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HiddenPanel {
    #[serde(with = "tagged_panel")]
    pub panel: PanelNode,
    pub restore: RestoreTarget,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct ViewRecord {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Framing {
    pub id: String,
    pub name: String,
    pub frame: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Navigation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framings: Option<Vec<Framing>>,
}

/// The complete, serializable state of one arrangement (one output + desktop).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub schema: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<serde_json::Value>,
    pub root: Option<Node>,
    pub floating: Vec<FloatingPanel>,
    pub hidden: Vec<HiddenPanel>,
    pub views: IndexMap<String, ViewRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation: Option<Navigation>,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            schema: 1,
            version: None,
            root: None,
            floating: Vec::new(),
            hidden: Vec::new(),
            views: IndexMap::new(),
            navigation: None,
        }
    }
}
