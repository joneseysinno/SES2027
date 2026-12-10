//! Pointer and keys for the node editor window (ADR 0038, G4). Pure: the
//! wasm window feeds DOM events in and draws when a call answers `true`.
//!
//! * Drag empty space (or middle / right drag anywhere): pan.
//! * Wheel: zoom about the pointer.
//! * Click a card: pick it. Double-click: ask to open or close it.
//! * Drag from a card to another card: propose a wire between them.
//! * Keys: `F` fit, `S` stacked / flat, `[` `]` previous / next plane in
//!   the flat cut, `T` tilt between face-on and the full oblique (stacked).

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;

use crate::draw::{Cut, Drawing, Eye, draw};
use crate::scene::GraphScene;

/// Something the host should act on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum Said {
    /// A card was clicked (None: empty space).
    Picked { node: Option<NodeRef> },
    /// Open or close this container (the host asks for a new scene).
    Toggle { node: NodeRef },
    /// A wire was dragged from one card to another: the host asks the
    /// server what may be drawn and sends the proposal.
    Wire { from: NodeRef, to: NodeRef },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    Pan {
        from: [f64; 2],
        centre: [f64; 2],
    },
    Maybe {
        at: [f64; 2],
        node: Option<NodeRef>,
    },
    /// Dragging a wire out of `from`.
    Wire {
        from: NodeRef,
        start: [f64; 2],
        now: [f64; 2],
    },
}

/// How far the pointer may move and still be a click, CSS px.
const CLICK_SLOP: f64 = 4.0;
/// Two clicks this close in time are a double-click, ms.
const DOUBLE_MS: f64 = 350.0;

pub struct Controls {
    pub eye: Eye,
    pub scene: Option<GraphScene>,
    pub picked: Option<NodeRef>,
    drag: Option<Drag>,
    last_click: Option<(f64, Option<NodeRef>)>,
    said: Vec<Said>,
    drawing: Drawing,
    /// Where the plane depth is for picking in the stacked cut: the hits
    /// already carry screen rects, so nothing else is needed.
    dirty: bool,
}

impl Controls {
    pub fn new(viewport: [f64; 2]) -> Self {
        Self {
            eye: Eye::new(viewport),
            scene: None,
            picked: None,
            drag: None,
            last_click: None,
            said: Vec::new(),
            drawing: Drawing::default(),
            dirty: true,
        }
    }

    /// A new scene. `fit` looks at all of it; otherwise the eye stays.
    pub fn set_scene(&mut self, scene: GraphScene, fit: bool) {
        if let Cut::Flat { plane } = self.eye.cut
            && plane >= scene.planes.len()
        {
            self.eye.cut = Cut::Flat { plane: 0 };
        }
        if fit {
            self.eye.fit_scene(&scene);
        }
        if self
            .picked
            .is_some_and(|p| scene.cards.iter().all(|c| c.node != p))
        {
            self.picked = None;
        }
        self.scene = Some(scene);
        self.dirty = true;
    }

    pub fn resize(&mut self, viewport: [f64; 2]) {
        self.eye.viewport = viewport;
        self.dirty = true;
    }

    /// This frame's shapes (rebuilt only after a change).
    pub fn drawing(&mut self) -> &Drawing {
        if self.dirty {
            self.drawing = match &self.scene {
                Some(s) => draw(s, &self.eye),
                None => Drawing::default(),
            };
            if let Some(p) = self.picked {
                self.drawing.outline(p);
            }
            if let Some(Drag::Wire { start, now, from }) = self.drag {
                let depth = self
                    .scene
                    .as_ref()
                    .and_then(|s| Some(s.planes.get(s.card(&from)?.plane)?.z))
                    .unwrap_or(0.0);
                let a = self.eye.to_canvas(start, depth);
                let b = self.eye.to_canvas(now, depth);
                self.drawing.segments.push(crate::draw::Segment {
                    a: [a[0] as f32, a[1] as f32, depth as f32],
                    b: [b[0] as f32, b[1] as f32, depth as f32],
                    color: crate::draw::palette::PICKED,
                    width_px: 2.5,
                });
            }
            self.dirty = false;
        }
        &self.drawing
    }

    /// The front card under a screen point.
    pub fn card_at(&mut self, at: [f64; 2]) -> Option<NodeRef> {
        self.drawing()
            .hits
            .iter()
            .rev()
            .find(|(_, r)| {
                let (x0, x1) = (r[0].min(r[0] + r[2]), r[0].max(r[0] + r[2]));
                let (y0, y1) = (r[1].min(r[1] + r[3]), r[1].max(r[1] + r[3]));
                at[0] >= x0 && at[0] <= x1 && at[1] >= y0 && at[1] <= y1
            })
            .map(|(n, _)| *n)
    }

    /// `button` 0 left, 1 middle, 2 right.
    pub fn pointer_down(&mut self, at: [f64; 2], button: i16) -> bool {
        let node = if button == 0 { self.card_at(at) } else { None };
        self.drag = Some(if button == 0 {
            Drag::Maybe { at, node }
        } else {
            Drag::Pan {
                from: at,
                centre: self.eye.centre,
            }
        });
        false
    }

    pub fn pointer_move(&mut self, at: [f64; 2]) -> bool {
        match self.drag {
            Some(Drag::Maybe { at: from, node }) => {
                let moved = (at[0] - from[0]).hypot(at[1] - from[1]) > CLICK_SLOP;
                match (moved, node) {
                    (false, _) => false,
                    (true, None) => {
                        self.drag = Some(Drag::Pan {
                            from,
                            centre: self.eye.centre,
                        });
                        self.pointer_move(at)
                    }
                    (true, Some(n)) => {
                        self.drag = Some(Drag::Wire {
                            from: n,
                            start: from,
                            now: at,
                        });
                        self.dirty = true;
                        true
                    }
                }
            }
            Some(Drag::Wire { from, start, .. }) => {
                self.drag = Some(Drag::Wire {
                    from,
                    start,
                    now: at,
                });
                self.dirty = true;
                true
            }
            Some(Drag::Pan { from, centre }) => {
                let z = self.eye.zoom;
                let m = self.eye.matrix();
                let sy = m[1][1] / z;
                self.eye.centre = [
                    centre[0] - (at[0] - from[0]) / z,
                    centre[1] - (at[1] - from[1]) / (z * sy),
                ];
                self.dirty = true;
                true
            }
            None => false,
        }
    }

    /// `now` in ms (for double-clicks).
    pub fn pointer_up(&mut self, at: [f64; 2], now: f64) -> bool {
        let drag = self.drag.take();
        if let Some(Drag::Wire { from, .. }) = drag {
            self.dirty = true;
            if let Some(to) = self.card_at(at)
                && to != from
            {
                self.said.push(Said::Wire { from, to });
            }
            return true;
        }
        let Some(Drag::Maybe { at: from, node }) = drag else {
            return false;
        };
        if (at[0] - from[0]).hypot(at[1] - from[1]) > CLICK_SLOP {
            return false;
        }
        let double = self
            .last_click
            .is_some_and(|(t, n)| now - t < DOUBLE_MS && n == node);
        self.last_click = Some((now, node));
        if double && let Some(n) = node {
            let container = self
                .scene
                .as_ref()
                .and_then(|s| s.card(&n))
                .is_some_and(|c| c.container);
            if container {
                self.said.push(Said::Toggle { node: n });
            }
            return false;
        }
        self.picked = node;
        self.said.push(Said::Picked { node });
        self.dirty = true;
        true
    }

    /// `dy` in px, positive away from the reader (zoom out).
    pub fn wheel(&mut self, at: [f64; 2], dy: f64) -> bool {
        self.eye.zoom_at(at, (-dy * 0.0015).exp());
        self.dirty = true;
        true
    }

    pub fn key(&mut self, key: &str) -> bool {
        let planes = self.scene.as_ref().map_or(0, |s| s.planes.len());
        match key {
            "f" | "F" => {
                if let Some(s) = &self.scene {
                    self.eye.fit_scene(s);
                }
            }
            "s" | "S" => {
                self.eye.cut = match self.eye.cut {
                    Cut::Flat { .. } => Cut::Stacked { tilt: 1.0 },
                    Cut::Stacked { .. } => Cut::Flat {
                        plane: self.picked_plane().unwrap_or(0),
                    },
                };
                if let Some(s) = &self.scene {
                    self.eye.fit_scene(s);
                }
            }
            "[" | "]" if planes > 0 => {
                let Cut::Flat { plane } = self.eye.cut else {
                    return false;
                };
                let next = if key == "]" {
                    (plane + 1) % planes
                } else {
                    (plane + planes - 1) % planes
                };
                self.eye.cut = Cut::Flat { plane: next };
                if let Some(s) = &self.scene {
                    self.eye.fit_scene(s);
                }
            }
            "t" | "T" => {
                let Cut::Stacked { tilt } = self.eye.cut else {
                    return false;
                };
                self.eye.cut = Cut::Stacked {
                    tilt: if tilt > 0.5 { 0.0 } else { 1.0 },
                };
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// Set the cut from outside (toolbar).
    pub fn set_cut(&mut self, cut: Cut) {
        self.eye.cut = cut;
        if let Some(s) = &self.scene {
            self.eye.fit_scene(s);
        }
        self.dirty = true;
    }

    fn picked_plane(&self) -> Option<usize> {
        let p = self.picked?;
        Some(self.scene.as_ref()?.card(&p)?.plane)
    }

    /// What happened since the last call, for the host.
    pub fn take_said(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.said)
    }
}
