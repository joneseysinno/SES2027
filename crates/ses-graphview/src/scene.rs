//! What the renderer draws. Plain data, rebuilt on every change.

use serde::{Deserialize, Serialize};
use ses_ports::{EdgeId, NodeRef};

use crate::decl::{Badge, PortInfo};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn centre(&self) -> [f64; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }

    pub fn union(&self, other: &Rect) -> Rect {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = (self.x + self.w).max(other.x + other.w);
        let y1 = (self.y + self.h).max(other.y + other.h);
        Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }
}

/// One node drawn as a card. `rect` is on the canvas of its plane, in
/// absolute canvas units (children of an open card sit inside its rect).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub node: NodeRef,
    pub title: String,
    pub subtitle: String,
    pub suite: String,
    pub badge: Option<Badge>,
    pub ports: Vec<PortInfo>,
    pub rect: Rect,
    /// The open card it is drawn inside, if any.
    pub parent: Option<NodeRef>,
    /// Nesting depth below the scope (0 = laid out on the plane).
    pub depth: usize,
    /// Its plane (index into [`GraphScene::planes`]).
    pub plane: usize,
    /// It has children in the lens.
    pub container: bool,
    /// Its children are drawn inside it.
    pub open: bool,
    /// Children it hides while closed.
    pub hidden_children: usize,
    /// Links that start and end inside it while it is closed.
    pub inner_links: usize,
    /// Placed by a pin, not by the axes.
    pub pinned: bool,
    /// Its values on sliced axes differ from the slice: drawn faded.
    pub out_of_slice: bool,
}

/// One end of a wire: a card, and the port it lands on if it has one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireEnd {
    pub card: NodeRef,
    pub port: Option<String>,
    /// The node the edge really names (the card is it or a closed
    /// container of it).
    pub node: NodeRef,
}

/// A two-ended link between visible cards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wire {
    pub edge: EdgeId,
    pub kind: String,
    pub label: String,
    pub from: WireEnd,
    pub to: WireEnd,
    /// Declared with a direction (from role to to role).
    pub directed: bool,
    /// Its ends are on different planes: a thread between planes in the
    /// stacked view, a portal at each end in the flat view.
    pub across: bool,
    /// Wires with the same bundle key run together and split near the
    /// ends: the renderer draws them as one bundle.
    pub bundle: (NodeRef, NodeRef),
}

/// A link with three or more ends: a hub with spokes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hub {
    pub edge: EdgeId,
    pub kind: String,
    pub label: String,
    pub at: [f64; 2],
    pub plane: usize,
    pub spokes: Vec<(String, WireEnd)>,
    /// Ends that are not on screen.
    pub away: Vec<(String, NodeRef)>,
}

/// A link whose other end is not on screen (outside the scope, on
/// another plane in the flat view, or out of the slice). Drawn as a small
/// dot on the card's edge; clicking it goes there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Portal {
    pub edge: EdgeId,
    pub kind: String,
    pub label: String,
    pub card: NodeRef,
    pub port: Option<String>,
    pub target: NodeRef,
    pub target_title: String,
    /// True when the link points out of this card.
    pub outward: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlobMember {
    pub card: NodeRef,
    /// The blob's region this member is in (orthogonal regions are split
    /// by a dashed line).
    pub region: Option<u64>,
}

/// A higraph blob: a soft shape around the cards it encloses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneBlob {
    pub blob: NodeRef,
    pub title: String,
    pub members: Vec<BlobMember>,
    /// Enclosed nodes with no card on screen.
    pub away: usize,
}

/// One value of the plane axis. In the stacked view planes are drawn one
/// behind the other, `PLANE_GAP` apart; in the flat view one at a time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    pub label: String,
    pub z: f64,
    pub bounds: Rect,
}

/// Something the reading or the layout found wrong. Shown, never repaired.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Flag {
    pub node: Option<NodeRef>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct GraphScene {
    pub cards: Vec<Card>,
    pub wires: Vec<Wire>,
    pub hubs: Vec<Hub>,
    pub portals: Vec<Portal>,
    pub blobs: Vec<SceneBlob>,
    pub planes: Vec<Plane>,
    /// Columns of the x axis per plane, for the axis ruler: (label, x).
    pub columns: Vec<(usize, String, f64)>,
    pub flags: Vec<Flag>,
}

impl GraphScene {
    pub fn card(&self, node: &NodeRef) -> Option<&Card> {
        self.cards.iter().find(|c| c.node == *node)
    }
}
