//! A scene turned into shapes a GPU draws (ADR 0038, step G4).
//!
//! Pure and testable: the renderer (`ses-wgpu`) only uploads what comes out
//! of here. Two cuts, both at first (aj 2026-12-10):
//!
//! * **Flat slice**: one plane, face on. Links to other planes end in
//!   portals on the card's edge.
//! * **Stacked planes**: every plane, drawn as sheets one behind the other
//!   with an oblique projection; links between planes are threads.
//!
//! Text is not drawn here: [`Drawing::labels`] says where each piece of
//! text goes on screen, and the window places it (DOM text today; GPU text
//! is a later step). Semantic zoom: a card too small on screen loses its
//! subtitle, then its port names, then its title.

use std::collections::BTreeMap;

use serde::Serialize;
use ses_ports::NodeRef;

use crate::decl::Tone;
use crate::metrics::{HEADER_H, PAD, PORT_H};
use crate::scene::{Card, GraphScene, Rect, WireEnd};

/// How the planes are cut to the screen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case", tag = "cut")]
pub enum Cut {
    /// One plane, face on.
    Flat { plane: usize },
    /// Every plane, stacked; `tilt` 0 is face on, 1 the full oblique.
    Stacked { tilt: f64 },
}

/// Where the eye is. Canvas units are pixels at zoom 1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Eye {
    /// Canvas point at the middle of the viewport.
    pub centre: [f64; 2],
    /// Screen px per canvas unit.
    pub zoom: f64,
    /// Viewport in CSS px.
    pub viewport: [f64; 2],
    pub cut: Cut,
}

/// How far a plane's depth shifts it on screen, per canvas unit of depth,
/// at full tilt: right and up, so sheets fan out behind the first one.
const OBLIQUE: [f64; 2] = [0.30, -0.45];
/// At full tilt the sheets are squashed vertically by this much.
const SQUASH: f64 = 0.55;
/// Fitting never zooms out further than this: titles stay readable.
pub const MIN_FIT: f64 = 0.45;

impl Eye {
    pub fn new(viewport: [f64; 2]) -> Self {
        Self {
            centre: [0.0, 0.0],
            zoom: 1.0,
            viewport,
            cut: Cut::Stacked { tilt: 1.0 },
        }
    }

    fn tilt(&self) -> f64 {
        match self.cut {
            Cut::Flat { .. } => 0.0,
            Cut::Stacked { tilt } => tilt.clamp(0.0, 1.0),
        }
    }

    /// Screen px = `m * (x, y, z, 1)`, as two rows. The GPU gets the same
    /// numbers.
    pub fn matrix(&self) -> [[f64; 4]; 2] {
        let t = self.tilt();
        let z = self.zoom;
        let sy = 1.0 - SQUASH * t;
        let [cx, cy] = self.centre;
        let [w, h] = self.viewport;
        [
            [z, 0.0, OBLIQUE[0] * t * z, w / 2.0 - cx * z],
            [0.0, z * sy, OBLIQUE[1] * t * z, h / 2.0 - cy * z * sy],
        ]
    }

    /// A canvas point on plane depth `z`, in screen px.
    pub fn to_screen(&self, p: [f64; 2], depth: f64) -> [f64; 2] {
        let m = self.matrix();
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * depth + m[0][3],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * depth + m[1][3],
        ]
    }

    /// The canvas point on plane depth `z` under a screen point.
    pub fn to_canvas(&self, s: [f64; 2], depth: f64) -> [f64; 2] {
        let m = self.matrix();
        [
            (s[0] - m[0][2] * depth - m[0][3]) / m[0][0],
            (s[1] - m[1][2] * depth - m[1][3]) / m[1][1],
        ]
    }

    /// Zoom by `factor` keeping the canvas point under `at` (screen px,
    /// on the first plane) still.
    pub fn zoom_at(&mut self, at: [f64; 2], factor: f64) {
        let before = self.to_canvas(at, 0.0);
        self.zoom = (self.zoom * factor).clamp(0.05, 8.0);
        let after = self.to_canvas(at, 0.0);
        self.centre[0] += before[0] - after[0];
        self.centre[1] += before[1] - after[1];
    }

    /// Fit every plane this cut shows into the viewport.
    pub fn fit_scene(&mut self, scene: &GraphScene) {
        let shown: Vec<_> = scene
            .planes
            .iter()
            .enumerate()
            .filter(|(i, _)| match self.cut {
                Cut::Flat { plane } => *i == plane,
                Cut::Stacked { .. } => true,
            })
            .map(|(_, p)| p)
            .collect();
        let t = self.tilt();
        let sy = 1.0 - SQUASH * t;
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &shown {
            let r = p.bounds;
            for (x, y) in [
                (r.x, r.y),
                (r.x + r.w, r.y),
                (r.x, r.y + r.h),
                (r.x + r.w, r.y + r.h),
            ] {
                let s = [x + OBLIQUE[0] * t * p.z, sy * y + OBLIQUE[1] * t * p.z];
                for k in 0..2 {
                    lo[k] = lo[k].min(s[k]);
                    hi[k] = hi[k].max(s[k]);
                }
            }
        }
        if shown.is_empty() {
            return;
        }
        let margin = 64.0;
        let zx = (self.viewport[0] - 2.0 * margin) / (hi[0] - lo[0]).max(1.0);
        let zy = (self.viewport[1] - 2.0 * margin) / (hi[1] - lo[1]).max(1.0);
        let fit = zx.min(zy).clamp(0.05, 2.0);
        if fit >= MIN_FIT {
            self.zoom = fit;
            self.centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0 / sy];
            return;
        }
        // Too big to read whole: start readable, at the top left, and let
        // the person pan (a far view is one wheel turn away).
        self.zoom = MIN_FIT;
        let half = [
            self.viewport[0] / 2.0 / MIN_FIT,
            self.viewport[1] / 2.0 / MIN_FIT,
        ];
        let m = margin / MIN_FIT;
        let cx = if hi[0] - lo[0] + 2.0 * m <= 2.0 * half[0] {
            (lo[0] + hi[0]) / 2.0
        } else {
            lo[0] - m + half[0]
        };
        let cy = if hi[1] - lo[1] + 2.0 * m <= 2.0 * half[1] {
            (lo[1] + hi[1]) / 2.0
        } else {
            lo[1] - m + half[1]
        };
        self.centre = [cx, cy / sy];
    }

    /// Fit `r` (canvas units on the first plane) into the viewport.
    pub fn fit(&mut self, r: Rect) {
        let margin = 48.0;
        let zx = (self.viewport[0] - 2.0 * margin) / r.w.max(1.0);
        let zy = (self.viewport[1] - 2.0 * margin) / r.h.max(1.0);
        self.zoom = zx.min(zy).clamp(0.05, 2.0);
        self.centre = r.centre();
    }
}

/// A rounded box on one plane: cards, ports, planes, blobs, badges.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BoxShape {
    /// Canvas rect on the plane.
    pub rect: [f32; 4],
    /// Plane depth.
    pub depth: f32,
    /// Corner radius, canvas units.
    pub radius: f32,
    pub fill: [f32; 4],
    pub stroke: [f32; 4],
    /// Border width, CSS px.
    pub stroke_px: f32,
    /// Height of the coloured title band, canvas units (0: none).
    pub band: f32,
    pub band_fill: [f32; 4],
}

/// A straight piece of a wire or thread, ends on their planes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Segment {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub color: [f32; 4],
    /// CSS px.
    pub width_px: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    Left,
    Centre,
    Right,
}

/// Text the window places over the canvas.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Label {
    /// Screen px of the anchor point (vertical middle of the text).
    pub at: [f64; 2],
    pub text: String,
    /// CSS px.
    pub size: f64,
    pub color: [f32; 4],
    pub anchor: Anchor,
    pub bold: bool,
    /// Clip to this width, CSS px (0: no clip).
    pub max_w: f64,
}

/// One frame's shapes, in draw order (back to front within each list;
/// back, segments, boxes, overlay, then labels).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Drawing {
    /// Plane sheets and blobs, under the wires.
    pub back: Vec<BoxShape>,
    /// Cards, ports and badges, over the wires.
    pub boxes: Vec<BoxShape>,
    pub segments: Vec<Segment>,
    /// Boxes over the wires: portals and hubs.
    pub overlay: Vec<BoxShape>,
    pub labels: Vec<Label>,
    /// Cards drawn, with their screen rect (for picking), front last.
    pub hits: Vec<(NodeRef, [f64; 4])>,
    /// Each card's canvas rect (to ring the picked one).
    #[serde(skip)]
    pub card_boxes: BTreeMap<NodeRef, [f32; 4]>,
}

/// Colours. One place, so a light theme is one more constant.
pub mod palette {
    pub const BACKGROUND: [f32; 4] = [0.067, 0.075, 0.094, 1.0];
    pub const PLANE: [f32; 4] = [0.12, 0.14, 0.18, 0.55];
    pub const PLANE_EDGE: [f32; 4] = [0.35, 0.40, 0.50, 0.7];
    pub const CARD: [f32; 4] = [0.16, 0.18, 0.22, 0.97];
    pub const CARD_EDGE: [f32; 4] = [0.30, 0.33, 0.40, 1.0];
    pub const OPEN_CARD: [f32; 4] = [0.13, 0.15, 0.19, 0.85];
    pub const FADED: f32 = 0.25;
    pub const TEXT: [f32; 4] = [0.92, 0.93, 0.95, 1.0];
    pub const TEXT_DIM: [f32; 4] = [0.62, 0.66, 0.72, 1.0];
    pub const WIRE: [f32; 4] = [0.62, 0.70, 0.82, 0.85];
    pub const THREAD: [f32; 4] = [0.95, 0.75, 0.35, 0.75];
    pub const PORTAL: [f32; 4] = [0.95, 0.75, 0.35, 1.0];
    pub const HUB: [f32; 4] = [0.80, 0.62, 0.95, 1.0];
    pub const BLOB: [f32; 4] = [0.40, 0.70, 0.95, 0.10];
    pub const BLOB_EDGE: [f32; 4] = [0.40, 0.70, 0.95, 0.55];
    pub const PICKED: [f32; 4] = [0.94, 0.71, 0.27, 1.0];
    pub const PORT: [f32; 4] = [0.55, 0.60, 0.70, 1.0];
}

/// A suite's colour, from its name, so a new suite gets one with no table.
pub fn suite_color(suite: &str) -> [f32; 4] {
    let h = suite
        .bytes()
        .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let hue = (h % 360) as f32 / 360.0;
    let (r, g, b) = hsl(hue, 0.55, 0.42);
    [r, g, b, 1.0]
}

fn hsl(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h * 6.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h * 6.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (r + m, g + m, b + m)
}

pub fn tone_color(tone: Tone) -> [f32; 4] {
    match tone {
        Tone::Neutral => [0.45, 0.48, 0.55, 1.0],
        Tone::Good => [0.25, 0.65, 0.40, 1.0],
        Tone::Warn => [0.90, 0.65, 0.20, 1.0],
        Tone::Bad => [0.85, 0.30, 0.30, 1.0],
        Tone::Busy => [0.30, 0.55, 0.90, 1.0],
    }
}

fn faded(mut c: [f32; 4], yes: bool) -> [f32; 4] {
    if yes {
        c[3] *= palette::FADED;
    }
    c
}

/// Where a wire meets a card: the named port's dot, else the card's edge
/// facing the other end.
fn anchor(card: &Card, port: Option<&str>, toward: [f64; 2], output: bool) -> [f64; 2] {
    let r = card.rect;
    if !card.open
        && let Some(name) = port
        && let Some(i) = card.ports.iter().position(|p| p.name == name)
    {
        let y = r.y + HEADER_H + PORT_H * (i as f64 + 0.5);
        let x = if card.ports[i].output { r.x + r.w } else { r.x };
        return [x, y];
    }
    let c = r.centre();
    let right = if (toward[0] - c[0]).abs() < 1.0 {
        output
    } else {
        toward[0] > c[0]
    };
    [if right { r.x + r.w } else { r.x }, r.y + HEADER_H / 2.0]
}

/// A wire's path: a horizontal-tangent cubic, cut into `n` pieces.
pub fn curve(a: [f64; 2], b: [f64; 2], n: usize) -> Vec<[f64; 2]> {
    let dx = ((b[0] - a[0]).abs() * 0.5).max(40.0);
    let sign = if b[0] >= a[0] { 1.0 } else { -1.0 };
    let c1 = [a[0] + dx * sign, a[1]];
    let c2 = [b[0] - dx * sign, b[1]];
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            [
                w[0] * a[0] + w[1] * c1[0] + w[2] * c2[0] + w[3] * b[0],
                w[0] * a[1] + w[1] * c1[1] + w[2] * c2[1] + w[3] * b[1],
            ]
        })
        .collect()
}

fn f4(r: Rect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.w as f32, r.h as f32]
}

/// Turn a scene into shapes for this eye.
pub fn draw(scene: &GraphScene, eye: &Eye) -> Drawing {
    let mut out = Drawing::default();
    let depth_of = |plane: usize| -> f64 { scene.planes.get(plane).map_or(0.0, |p| p.z) };
    let visible = |plane: usize| match eye.cut {
        Cut::Flat { plane: shown } => plane == shown,
        Cut::Stacked { .. } => true,
    };
    let at: BTreeMap<NodeRef, &Card> = scene.cards.iter().map(|c| (c.node, c)).collect();
    let px = eye.zoom;

    // Planes, back to front (deepest first).
    let stacked = matches!(eye.cut, Cut::Stacked { .. });
    for (i, plane) in scene.planes.iter().enumerate().rev() {
        if !visible(i) {
            continue;
        }
        let r = plane.bounds;
        let pad = 40.0;
        let sheet = Rect {
            x: r.x - pad,
            y: r.y - pad - 24.0,
            w: r.w + 2.0 * pad,
            h: r.h + 2.0 * pad + 24.0,
        };
        if stacked && scene.planes.len() > 1 {
            out.back.push(BoxShape {
                rect: f4(sheet),
                depth: plane.z as f32,
                radius: 16.0,
                fill: palette::PLANE,
                stroke: palette::PLANE_EDGE,
                stroke_px: 1.0,
                band: 0.0,
                band_fill: [0.0; 4],
            });
        }
        if !plane.label.is_empty() {
            out.labels.push(Label {
                at: eye.to_screen([sheet.x + 12.0, sheet.y + 14.0], plane.z),
                text: plane.label.clone(),
                size: 13.0,
                color: palette::TEXT_DIM,
                anchor: Anchor::Left,
                bold: true,
                max_w: 0.0,
            });
        }
    }

    // Blobs: a soft box around their members on one plane.
    for blob in &scene.blobs {
        let members: Vec<&Card> = blob
            .members
            .iter()
            .filter_map(|m| at.get(&m.card).copied())
            .filter(|c| visible(c.plane))
            .collect();
        let Some(first) = members.first() else {
            continue;
        };
        let hull = members
            .iter()
            .map(|c| c.rect)
            .reduce(|a, b| a.union(&b))
            .unwrap_or(first.rect);
        let pad = 14.0;
        out.back.push(BoxShape {
            rect: f4(Rect {
                x: hull.x - pad,
                y: hull.y - pad,
                w: hull.w + 2.0 * pad,
                h: hull.h + 2.0 * pad,
            }),
            depth: depth_of(first.plane) as f32,
            radius: 28.0,
            fill: palette::BLOB,
            stroke: palette::BLOB_EDGE,
            stroke_px: 1.5,
            band: 0.0,
            band_fill: [0.0; 4],
        });
    }

    // Cards, outer before inner so children sit on their open parent.
    let mut cards: Vec<&Card> = scene.cards.iter().filter(|c| visible(c.plane)).collect();
    cards.sort_by_key(|c| (std::cmp::Reverse(c.plane), c.depth));
    for card in &cards {
        let depth = depth_of(card.plane);
        let fade = card.out_of_slice;
        let band = suite_color(&card.suite);
        out.boxes.push(BoxShape {
            rect: f4(card.rect),
            depth: depth as f32,
            radius: 8.0,
            fill: faded(
                if card.open {
                    palette::OPEN_CARD
                } else {
                    palette::CARD
                },
                fade,
            ),
            stroke: faded(palette::CARD_EDGE, fade),
            stroke_px: 1.0,
            band: HEADER_H as f32,
            band_fill: faded(band, fade),
        });
        out.card_boxes.insert(card.node, f4(card.rect));
        let r = card.rect;
        let screen_h = HEADER_H * px;
        // Ports: dots on the edges.
        if !card.open {
            for (i, port) in card.ports.iter().enumerate() {
                let y = r.y + HEADER_H + PORT_H * (i as f64 + 0.5);
                let x = if port.output { r.x + r.w } else { r.x };
                out.boxes.push(BoxShape {
                    rect: [x as f32 - 4.0, y as f32 - 4.0, 8.0, 8.0],
                    depth: depth as f32,
                    radius: 4.0,
                    fill: faded(palette::PORT, fade),
                    stroke: [0.0; 4],
                    stroke_px: 0.0,
                    band: 0.0,
                    band_fill: [0.0; 4],
                });
                if PORT_H * px >= 11.0 {
                    let (lx, anchor) = if port.output {
                        (r.x + r.w - PAD, Anchor::Right)
                    } else {
                        (r.x + PAD, Anchor::Left)
                    };
                    out.labels.push(Label {
                        at: eye.to_screen([lx, y], depth),
                        text: port.label.clone(),
                        size: (PORT_H * px * 0.6).min(12.0),
                        color: faded(palette::TEXT_DIM, fade),
                        anchor,
                        bold: false,
                        max_w: r.w * px / 2.0,
                    });
                }
            }
        }
        // Badge: a pill at the right end of the title band.
        if let Some(badge) = &card.badge {
            let w = 12.0 + 6.5 * badge.text.chars().count() as f64;
            let pill = Rect {
                x: r.x + r.w - w - 6.0,
                y: r.y + 7.0,
                w,
                h: HEADER_H - 14.0,
            };
            out.boxes.push(BoxShape {
                rect: f4(pill),
                depth: depth as f32,
                radius: ((HEADER_H - 14.0) / 2.0) as f32,
                fill: faded(tone_color(badge.tone), fade),
                stroke: [0.0; 4],
                stroke_px: 0.0,
                band: 0.0,
                band_fill: [0.0; 4],
            });
            if screen_h >= 18.0 {
                out.labels.push(Label {
                    at: eye.to_screen(pill.centre(), depth),
                    text: badge.text.clone(),
                    size: ((HEADER_H - 14.0) * px * 0.7).min(11.0),
                    color: faded(palette::TEXT, fade),
                    anchor: Anchor::Centre,
                    bold: true,
                    max_w: 0.0,
                });
            }
        }
        // Title, then subtitle (semantic zoom).
        if screen_h >= 12.0 {
            let mut title = card.title.clone();
            if card.hidden_children > 0 && !card.open {
                title = format!("{title}  ▸{}", card.hidden_children);
            }
            out.labels.push(Label {
                at: eye.to_screen([r.x + PAD, r.y + HEADER_H / 2.0], depth),
                text: title,
                size: (HEADER_H * px * 0.45).min(15.0),
                color: faded(palette::TEXT, fade),
                anchor: Anchor::Left,
                bold: true,
                max_w: (r.w - 2.0 * PAD) * px * 0.7,
            });
        }
        if screen_h >= 26.0 && !card.subtitle.is_empty() && !card.open {
            out.labels.push(Label {
                at: eye.to_screen([r.x + PAD, r.y + r.h - PAD], depth),
                text: card.subtitle.clone(),
                size: (PORT_H * px * 0.6).min(11.0),
                color: faded(palette::TEXT_DIM, fade),
                anchor: Anchor::Left,
                bold: false,
                max_w: (r.w - 2.0 * PAD) * px,
            });
        }
        let s0 = eye.to_screen([r.x, r.y], depth);
        let s1 = eye.to_screen([r.x + r.w, r.y + r.h], depth);
        out.hits
            .push((card.node, [s0[0], s0[1], s1[0] - s0[0], s1[1] - s0[1]]));
    }

    // Wires on one plane are curves; between planes, threads.
    let end = |e: &WireEnd, toward: [f64; 2], output: bool| -> Option<([f64; 2], usize)> {
        let card = at.get(&e.card)?;
        Some((anchor(card, e.port.as_deref(), toward, output), card.plane))
    };
    for wire in &scene.wires {
        let (Some(fc), Some(tc)) = (at.get(&wire.from.card), at.get(&wire.to.card)) else {
            continue;
        };
        let Some((a, pa)) = end(&wire.from, tc.rect.centre(), true) else {
            continue;
        };
        let Some((b, pb)) = end(&wire.to, fc.rect.centre(), false) else {
            continue;
        };
        match (visible(pa), visible(pb)) {
            (true, true) if pa == pb => {
                let z = depth_of(pa) as f32;
                let pts = curve(a, b, 24);
                for w in pts.windows(2) {
                    out.segments.push(Segment {
                        a: [w[0][0] as f32, w[0][1] as f32, z],
                        b: [w[1][0] as f32, w[1][1] as f32, z],
                        color: palette::WIRE,
                        width_px: 2.0,
                    });
                }
                if wire.directed {
                    arrow(&mut out, &pts, z, palette::WIRE);
                }
            }
            (true, true) => out.segments.push(Segment {
                a: [a[0] as f32, a[1] as f32, depth_of(pa) as f32],
                b: [b[0] as f32, b[1] as f32, depth_of(pb) as f32],
                color: palette::THREAD,
                width_px: 1.5,
            }),
            // Flat slice: the far end is on another plane, so a portal.
            (true, false) => {
                let side = if a[0] >= fc.rect.centre()[0] {
                    1.0
                } else {
                    -1.0
                };
                portal(&mut out, eye, a, depth_of(pa), side, &tc.title, &tc.suite);
            }
            (false, true) => {
                let side = if b[0] >= tc.rect.centre()[0] {
                    1.0
                } else {
                    -1.0
                };
                portal(&mut out, eye, b, depth_of(pb), side, &fc.title, &fc.suite);
            }
            (false, false) => {}
        }
    }
    for p in &scene.portals {
        let Some(card) = at.get(&p.card) else {
            continue;
        };
        if !visible(card.plane) {
            continue;
        }
        let toward = [
            card.rect.x
                + if p.outward {
                    card.rect.w + 100.0
                } else {
                    -100.0
                },
            card.rect.y,
        ];
        let a = anchor(card, p.port.as_deref(), toward, p.outward);
        let side = if a[0] >= card.rect.centre()[0] {
            1.0
        } else {
            -1.0
        };
        portal(
            &mut out,
            eye,
            a,
            depth_of(card.plane),
            side,
            &p.target_title,
            "",
        );
    }
    for hub in &scene.hubs {
        if !visible(hub.plane) {
            continue;
        }
        let z = depth_of(hub.plane);
        for (_, spoke) in &hub.spokes {
            if let Some((p, plane)) = end(spoke, hub.at, false) {
                out.segments.push(Segment {
                    a: [hub.at[0] as f32, hub.at[1] as f32, z as f32],
                    b: [p[0] as f32, p[1] as f32, depth_of(plane) as f32],
                    color: palette::HUB,
                    width_px: 1.5,
                });
            }
        }
        out.overlay.push(BoxShape {
            rect: [hub.at[0] as f32 - 7.0, hub.at[1] as f32 - 7.0, 14.0, 14.0],
            depth: z as f32,
            radius: 3.0,
            fill: palette::HUB,
            stroke: [0.0; 4],
            stroke_px: 0.0,
            band: 0.0,
            band_fill: [0.0; 4],
        });
    }
    out
}

impl Drawing {
    /// Ring the picked card.
    pub fn outline(&mut self, node: NodeRef) {
        let Some(rect) = self.card_boxes.get(&node).copied() else {
            return;
        };
        if let Some(card) = self.boxes.iter().find(|b| b.band > 0.0 && b.rect == rect) {
            let mut ring = *card;
            ring.fill = [0.0; 4];
            ring.band = 0.0;
            ring.stroke = palette::PICKED;
            ring.stroke_px = 2.5;
            self.overlay.push(ring);
        }
    }
}

/// A dot where a link leaves the view, named for where it goes (`side`
/// +1: the name goes right of the dot, -1: left).
#[allow(clippy::too_many_arguments)]
fn portal(
    out: &mut Drawing,
    eye: &Eye,
    at: [f64; 2],
    depth: f64,
    side: f64,
    title: &str,
    suite: &str,
) {
    if eye.zoom >= 0.5 && !title.is_empty() {
        let text = if suite.is_empty() {
            format!("→ {title}")
        } else {
            format!("→ {title} ({suite})")
        };
        let s = eye.to_screen([at[0] + 12.0 * side, at[1]], depth);
        out.labels.push(Label {
            at: s,
            text,
            size: 11.0,
            color: palette::PORTAL,
            anchor: if side > 0.0 {
                Anchor::Left
            } else {
                Anchor::Right
            },
            bold: false,
            max_w: 220.0,
        });
    }
    out.overlay.push(BoxShape {
        rect: [at[0] as f32 - 6.0, at[1] as f32 - 6.0, 12.0, 12.0],
        depth: depth as f32,
        radius: 6.0,
        fill: palette::PORTAL,
        stroke: palette::BACKGROUND,
        stroke_px: 2.0,
        band: 0.0,
        band_fill: [0.0; 4],
    });
}

/// Two short strokes at the end of a curve.
fn arrow(out: &mut Drawing, pts: &[[f64; 2]], z: f32, color: [f32; 4]) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let (tip, back) = (pts[n - 1], pts[n - 2]);
    let d = [tip[0] - back[0], tip[1] - back[1]];
    let len = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-6);
    let u = [d[0] / len, d[1] / len];
    for side in [-1.0, 1.0] {
        let p = [
            tip[0] - u[0] * 10.0 - u[1] * 5.0 * side,
            tip[1] - u[1] * 10.0 + u[0] * 5.0 * side,
        ];
        out.segments.push(Segment {
            a: [tip[0] as f32, tip[1] as f32, z],
            b: [p[0] as f32, p[1] as f32, z],
            color,
            width_px: 2.0,
        });
    }
}
