//! Free body diagram of the whole wall: stem, footing and (for a cantilever)
//! the soil over the heel, cut free from the ground. Every force is a service
//! value per foot of wall with its line of action, so that the diagram, the
//! force table and the stability or bearing steps of the sheet agree.
//!
//! Cantilever: the D + H case of the overturning and sliding checks (dead
//! load resists, earth pressure and surcharge drive). Propped wall: the
//! service case of the bearing check, with the diaphragm and slab reactions
//! of the wall analysis.
//!
//! Coordinates: x from the toe (interior) edge of the footing toward the
//! backfill, y up from the bottom of the footing, ft.

use std::fmt::Write;

use crate::calc::{Results, commas, footing_service};
use crate::cantilever::{self, Model, What, what_label};
use crate::inputs::{BaseFixity, Factors, Inputs, LoadKind, WallType};
use crate::math::text_html;

/// Which way a force acts on the free body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Down,
    Up,
    /// Toward the toe (the way the soil pushes).
    TowardToe,
    /// Toward the backfill (the way a support pushes back).
    TowardSoil,
}

impl Dir {
    fn arrow(self) -> &'static str {
        match self {
            Dir::Down => "↓",
            Dir::Up => "↑",
            Dir::TowardToe => "←",
            Dir::TowardSoil => "→",
        }
    }
}

/// One force on the free body.
#[derive(Debug, Clone, PartialEq)]
pub struct Force {
    /// Short symbol drawn on the diagram: W₁, Pₐₕ, N.
    pub sym: String,
    pub what: String,
    /// lb/ft, always positive; `dir` gives the sense.
    pub value: f64,
    pub dir: Dir,
    /// Point on the line of action, ft (x from the toe, y from the bottom of the footing).
    pub x: f64,
    pub y: f64,
    /// Moment about the toe, lb-ft/ft: + resisting, − overturning. None when
    /// the force is not part of the overturning check.
    pub m_toe: Option<f64>,
}

/// The free body diagram data.
#[derive(Debug, Clone, PartialEq)]
pub struct Fbd {
    pub kind: WallType,
    /// Load case the forces are for.
    pub case: String,
    pub forces: Vec<Force>,
    /// Geometry, ft: footing width and thickness, toe projection, stem
    /// thickness and height, soil height at the stem and at the heel edge.
    pub b: f64,
    pub tf: f64,
    pub toe: f64,
    pub t: f64,
    pub l: f64,
    pub hs: f64,
    pub hv: f64,
    /// Lateral pressure on the back, psf: at the top (surcharge only) and at the bottom.
    pub p_top: f64,
    pub p_bot: f64,
    /// Height of the back the pressure acts on, ft, and its base above the bottom of footing.
    pub p_height: f64,
    pub p_base: f64,
    /// Service bearing pressure at the toe and heel edges, psf.
    pub q_toe: f64,
    pub q_heel: f64,
    /// Equilibrium and check sums for the table foot: (label, value text).
    pub sums: Vec<(String, String)>,
    pub notes: Vec<String>,
}

/// The free body for the analysed wall, or None when the sheet is empty.
pub fn fbd(inp: &Inputs, r: &Results) -> Option<Fbd> {
    if r.steps.is_empty() {
        return None;
    }
    Some(match inp.kind {
        WallType::Cantilever => cantilever_fbd(inp),
        WallType::Propped => propped_fbd(inp, r),
    })
}

fn sub(n: usize) -> String {
    const D: [char; 10] = ['₀', '₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉'];
    n.to_string()
        .chars()
        .map(|c| D[c.to_digit(10).unwrap_or(0) as usize])
        .collect()
}

fn cantilever_fbd(inp: &Inputs) -> Fbd {
    let m = Model::new(inp);
    let st = cantilever::stability(inp, &m);
    let b = m.b;
    let mut forces = vec![];
    let mut n = 0;
    let mut dead_v = 0.0;
    for it in m
        .items
        .iter()
        .filter(|it| it.kind == LoadKind::Dead && it.force > 0.0)
    {
        n += 1;
        let sym = match it.what {
            What::Top(_) | What::Surcharge(_) => format!("P{}", sub(n)),
            _ => format!("W{}", sub(n)),
        };
        let x = b - it.x;
        dead_v += it.force;
        // Arrow tip: the centroid of a weight, the surface a load sits on.
        let y = match it.what {
            What::Stem => m.tf + m.l / 2.0,
            What::Footing => m.tf / 2.0,
            What::SoilHeel => m.tf + m.hs / 2.0,
            What::SoilSlope => m.tf + m.hs + (m.hv - m.hs) / 3.0,
            What::SoilToe => m.tf + inp.cant.toe_soil / 2.0,
            What::Top(_) => m.tf + m.l,
            What::Surcharge(_) => m.tf + m.hv,
        };
        forces.push(Force {
            sym,
            what: what_label(inp, it.what),
            value: it.force,
            dir: Dir::Down,
            x,
            y,
            m_toe: Some(it.force * x),
        });
    }
    if m.pav > 0.0 {
        forces.push(Force {
            sym: "Pₐᵥ".into(),
            what: "Earth thrust, vertical part (sloping backfill)".into(),
            value: m.pav,
            dir: Dir::Down,
            x: b,
            y: m.hh,
            m_toe: Some(m.pav * b),
        });
    }
    forces.push(Force {
        sym: "Pₐₕ".into(),
        what: format!("Earth thrust on the virtual back, K = {}", commas(m.k, 3)),
        value: m.pah,
        dir: Dir::TowardToe,
        x: b,
        y: m.hh / 3.0,
        m_toe: Some(-m.pah * m.hh / 3.0),
    });
    if m.pqh > 0.0 {
        forces.push(Force {
            sym: "P_q".into(),
            what: format!("Surcharge thrust, q = {} psf", commas(m.q, 0)),
            value: m.pqh,
            dir: Dir::TowardToe,
            x: b,
            y: m.hh / 2.0,
            m_toe: Some(-m.pqh * m.hh / 2.0),
        });
    }
    if m.pbh_s() > 0.0 {
        forces.push(Force {
            sym: "P_b".into(),
            what: "Push from the soil on the other side".into(),
            value: m.pbh_s(),
            dir: Dir::TowardSoil,
            x: 0.0,
            y: m.hb / 3.0,
            m_toe: Some(m.pbh_s() * m.hb / 3.0),
        });
    }
    let h = m.h_net();
    if m.slab {
        forces.push(Force {
            sym: "R_slab".into(),
            what: "Floor slab against the stem at the top of the footing".into(),
            value: h,
            dir: Dir::TowardSoil,
            x: m.toe,
            y: m.tf,
            m_toe: Some(h * m.tf),
        });
    }
    if m.pp > 0.0 {
        forces.push(Force {
            sym: "P_p".into(),
            what: "Passive resistance at the toe (sliding only)".into(),
            value: m.pp,
            dir: Dir::TowardSoil,
            x: 0.0,
            y: m.dp / 3.0,
            m_toe: None,
        });
    }
    let case = &st.cases[0];
    let x_n = b - case.xr;
    forces.push(Force {
        sym: "N".into(),
        what: format!(
            "Soil reaction, resultant of the bearing pressure (e = {} ft)",
            commas(case.brg.e, 2)
        ),
        value: case.v,
        dir: Dir::Up,
        x: x_n,
        y: 0.0,
        m_toe: None,
    });
    if !m.slab {
        let f = (h - m.pp).max(0.0);
        forces.push(Force {
            sym: "F".into(),
            what: format!(
                "Base friction needed; available μN = {} × {} = {} lb/ft",
                commas(m.mu, 2),
                commas(st.n, 0),
                commas(m.mu * st.n, 0)
            ),
            value: f,
            dir: Dir::TowardSoil,
            x: b / 2.0,
            y: 0.0,
            m_toe: None,
        });
    }
    // The push from the other side comes off the driving moment: the safety
    // factors are on the net push (IBC 1807.2.3).
    let mr: f64 = forces
        .iter()
        .filter(|f| f.sym != "P_b")
        .filter_map(|f| f.m_toe)
        .filter(|v| *v > 0.0)
        .sum();
    let mo: f64 = -forces
        .iter()
        .filter_map(|f| f.m_toe)
        .filter(|v| *v < 0.0)
        .sum::<f64>()
        - m.pbh_s() * m.hb / 3.0;
    let mut sums = vec![
        (
            "ΣV".to_string(),
            format!("{} lb/ft", commas(dead_v + m.pav, 0)),
        ),
        (
            if m.pbh_s() > 0.0 { "ΣH (net push)" } else { "ΣH (driving)" }.to_string(),
            format!("{} lb/ft", commas(h, 0)),
        ),
        (
            "ΣM_R about the toe".to_string(),
            format!("{} lb-ft/ft", commas(mr, 0)),
        ),
        (
            "ΣM_O about the toe".to_string(),
            format!("{} lb-ft/ft", commas(mo, 0)),
        ),
        (
            "FS overturning = ΣM_R / ΣM_O".to_string(),
            format!(
                "{} (required {})",
                fs_text(st.fs_ot),
                commas(inp.cant.fs_overturning, 2)
            ),
        ),
    ];
    if !m.slab {
        sums.push((
            "FS sliding = (μN + P_p) / ΣH".to_string(),
            format!(
                "{} (required {})",
                fs_text(st.fs_sl),
                commas(st.fs_sl_req, 2)
            ),
        ));
    }
    let mut notes = vec![
        "Dead load only on the resisting side; live loads on the wall and the heel may be absent, so they are left out of this case.".to_string(),
        "The soil over the heel moves with the wall and is part of the free body; earth pressure acts on the vertical plane through the heel edge (the virtual back).".to_string(),
    ];
    if m.w_top > 0.0 || m.e_top > 0.0 || m.delta_pah > 0.0 {
        notes.push("Wind, seismic and seismic earth-pressure cases add their forces to this one; see the stability steps of the sheet.".into());
    }
    let brg = case.brg;
    Fbd {
        kind: WallType::Cantilever,
        case: format!("{} (service, overturning and sliding)", case.name),
        forces,
        b,
        tf: m.tf,
        toe: m.toe,
        t: m.t,
        l: m.l,
        hs: m.hs,
        hv: m.hv,
        p_top: m.kh_q * m.q,
        p_bot: m.kh_q * m.q + m.kh_g * m.hh,
        p_height: m.hh,
        p_base: 0.0,
        q_toe: brg.q(b),
        q_heel: brg.q(0.0),
        sums,
        notes,
    }
}

fn propped_fbd(inp: &Inputs, r: &Results) -> Fbd {
    let (w, ft) = (&inp.wall, &inp.footing);
    let fs = footing_service(inp, r.m_base);
    let b = ft.width;
    let tf = ft.thickness / 12.0;
    let t = w.thickness / 12.0;
    let toe = fs.toe;
    let l = w.height;
    let hs = w.backfill.clamp(0.0, l);
    let mut forces = vec![];
    let mut n = 0;
    let f: Factors = fs.service;
    let mut sum_v = 0.0;
    for (label, force, x, kind) in &fs.items {
        let v = f.of(*kind) * force;
        if v <= 0.0 {
            continue;
        }
        n += 1;
        sum_v += v;
        let y = if label.starts_with("Wall self") {
            tf + l / 2.0
        } else if label.starts_with("Footing self") {
            tf / 2.0
        } else if label.starts_with("Soil over") {
            tf + hs / 2.0
        } else if label.contains("over soil-side") {
            tf + hs
        } else {
            tf + l
        };
        forces.push(Force {
            sym: if label.contains("self-weight") || label.starts_with("Soil") {
                format!("W{}", sub(n))
            } else {
                format!("P{}", sub(n))
            },
            what: label.clone(),
            value: v,
            dir: Dir::Down,
            x: b - x,
            y,
            m_toe: None,
        });
    }
    let p1 = 0.5 * r.p_soil * hs;
    let p2 = r.p_sur * hs;
    forces.push(Force {
        sym: "Pₛ".into(),
        what: format!("Soil pressure resultant, K = {}", commas(r.k, 3)),
        value: p1,
        dir: Dir::TowardToe,
        x: toe + t,
        y: tf + hs / 3.0,
        m_toe: None,
    });
    if p2 > 0.0 {
        forces.push(Force {
            sym: "P_q".into(),
            what: "Surcharge pressure resultant".into(),
            value: p2,
            dir: Dir::TowardToe,
            x: toe + t,
            y: tf + hs / 2.0,
            m_toe: None,
        });
    }
    forces.push(Force {
        sym: "R_top".into(),
        what: "Floor diaphragm at the top of the wall".into(),
        value: r.r_top,
        dir: Dir::TowardSoil,
        x: toe,
        y: tf + l,
        m_toe: None,
    });
    forces.push(Force {
        sym: "R_base".into(),
        what: "Slab on grade at the base of the wall".into(),
        value: r.r_bot,
        dir: Dir::TowardSoil,
        x: toe,
        y: tf,
        m_toe: None,
    });
    forces.push(Force {
        sym: "N".into(),
        what: format!(
            "Soil reaction, resultant of the bearing pressure (e = {} ft)",
            commas(fs.e, 2)
        ),
        value: fs.vs,
        dir: Dir::Up,
        x: b - fs.xbar,
        y: 0.0,
        m_toe: None,
    });
    let mut sums = vec![
        ("ΣV = N".to_string(), format!("{} lb/ft", commas(sum_v, 0))),
        (
            "ΣH: R_top + R_base = Pₛ + P_q".to_string(),
            format!(
                "{} + {} = {} lb/ft",
                commas(r.r_top, 0),
                commas(r.r_bot, 0),
                commas(p1 + p2, 0)
            ),
        ),
        (
            "Bearing q_max".to_string(),
            format!(
                "{} psf (qₐ = {} psf)",
                commas(fs.brg.q_max(), 0),
                commas(inp.soil.q_allow, 0)
            ),
        ),
    ];
    let mut notes = vec![format!(
        "Service case {} for bearing. The wall spans from the slab to the floor diaphragm.",
        fs.service_name
    )];
    if w.base == BaseFixity::Fixed {
        sums.push((
            "Base fixing moment M_base".to_string(),
            format!("{} lb-ft/ft", commas(r.m_base, 0)),
        ));
        notes.push(
            "Fixed base: the fixing moment passes into the footing and moves the bearing resultant toward the interior."
                .into(),
        );
    }
    if fs.gross < 0.5 {
        notes.push("Net bearing basis: the soil over the soil-side projection is overburden, not footing load.".into());
    }
    Fbd {
        kind: WallType::Propped,
        case: format!("{} (service, bearing)", fs.service_name),
        forces,
        b,
        tf,
        toe,
        t,
        l,
        hs,
        hv: hs,
        p_top: r.p_sur,
        p_bot: r.p_sur + r.p_soil,
        p_height: hs,
        p_base: tf,
        q_toe: fs.brg.q(b),
        q_heel: fs.brg.q(0.0),
        sums,
        notes,
    }
}

fn fs_text(v: f64) -> String {
    if v.is_finite() && v < 1e6 {
        commas(v, 2)
    } else {
        "∞".into()
    }
}

/// SVG text with a `_sub` subscript typeset: "R_top = 1,200" → R with "top" lowered.
fn svg_sym(s: &str) -> String {
    match s.split_once('_') {
        Some((a, rest)) => {
            let (sub, tail) = match rest.find(' ') {
                Some(i) => (&rest[..i], &rest[i..]),
                None => (rest, ""),
            };
            format!(
                r#"{}<tspan dy="3" font-size="8">{}</tspan><tspan dy="-3">{}</tspan>"#,
                esc(a),
                esc(sub),
                esc(tail)
            )
        }
        None => esc(s),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const W: f64 = 640.0;
const H: f64 = 460.0;

const STYLE: &str = r#"
.fbd-c{fill:#e6e6e6;stroke:#222;stroke-width:1.4}
.fbd-s{fill:none;stroke:#7a6f5a;stroke-width:1;stroke-dasharray:5 3}
.fbd-p{fill:rgba(176,108,32,.16);stroke:#b06c20;stroke-width:1}
.fbd-q{fill:rgba(40,96,170,.14);stroke:#2860aa;stroke-width:1}
.fbd-a{stroke:#111;stroke-width:1.6;fill:none}
.fbd-r{stroke:#1d6b35;stroke-width:1.8;fill:none}
.fbd-t{font:11px Arial,Helvetica,sans-serif;fill:#111;stroke:#fff;stroke-width:3px;paint-order:stroke;stroke-linejoin:round}
.fbd-g{font:10px Arial,Helvetica,sans-serif;fill:#555;stroke:#fff;stroke-width:3px;paint-order:stroke;stroke-linejoin:round}
.fbd-h{font:bold 12px Arial,Helvetica,sans-serif;fill:#111}
"#;

/// The free body diagram as SVG. Geometry is to scale; arrow lengths are not.
pub fn fbd_svg(inp: &Inputs, r: &Results) -> String {
    let Some(d) = fbd(inp, r) else {
        return format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} 60" class="fbd-svg"><text x="10" y="30">Enter valid inputs to draw the free body.</text></svg>"#
        );
    };
    let mut s = String::with_capacity(12_000);
    let _ = write!(
        s,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" class="fbd-svg" role="img" aria-label="Free body diagram"><defs><style>{STYLE}</style><marker id="fbd-ah" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,1 L10,5 L0,9 z" fill="context-stroke"/></marker></defs><rect x="0" y="0" width="{W}" height="{H}" fill="#fff"/>"##
    );
    let _ = write!(
        s,
        r#"<text x="12" y="18" class="fbd-h">FREE BODY — {}</text><text x="12" y="32" class="fbd-g">Service loads per ft of wall. Geometry to scale; arrows not to scale.</text>"#,
        esc(&d.case.to_uppercase())
    );
    // Drawing area.
    let (left, right, top, bottom) = (90.0, W - 200.0, 100.0, H - 95.0);
    let height = d.tf + d.l.max(d.hv + d.tf - d.tf);
    let sc = ((right - left) / d.b.max(0.5)).min((bottom - top) / height.max(0.5));
    let x0 = left;
    let y0 = bottom; // bottom of footing
    let px = |x: f64| x0 + x * sc;
    let py = |y: f64| y0 - y * sc;

    // Pressure on the back (drawn first, under the concrete outline).
    let xb = match d.kind {
        WallType::Cantilever => d.b,
        WallType::Propped => d.toe + d.t,
    };
    let pmax = d.p_bot.max(1.0);
    let pw = 70.0;
    let (pt, pb) = (d.p_top / pmax * pw, d.p_bot / pmax * pw);
    let (ya, yb) = (py(d.p_base + d.p_height), py(d.p_base));
    let _ = write!(
        s,
        r#"<polygon class="fbd-p" points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}"/>"#,
        px(xb),
        ya,
        px(xb) + pt,
        ya,
        px(xb) + pb,
        yb,
        px(xb),
        yb
    );
    let _ = write!(
        s,
        r#"<text x="{:.1}" y="{:.1}" class="fbd-g">{} psf</text>"#,
        px(xb) + pb + 4.0,
        yb - 2.0,
        commas(d.p_bot, 0)
    );
    if d.p_top > 0.5 {
        let _ = write!(
            s,
            r#"<text x="{:.1}" y="{:.1}" class="fbd-g">{} psf</text>"#,
            px(xb) + pt + 4.0,
            ya + 10.0,
            commas(d.p_top, 0)
        );
    }

    // Soil over the heel (cantilever free body), dashed.
    if d.kind == WallType::Cantilever {
        let xs = d.toe + d.t;
        let _ = write!(
            s,
            r#"<polygon class="fbd-s" points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}"/>"#,
            px(xs),
            py(d.tf),
            px(d.b),
            py(d.tf),
            px(d.b),
            py(d.tf + d.hv),
            px(xs),
            py(d.tf + d.hs)
        );
        // Virtual back.
        let _ = write!(
            s,
            r#"<line class="fbd-s" x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"/>"#,
            px(d.b),
            py(0.0),
            px(d.b),
            py(d.tf + d.hv)
        );
    }
    // Concrete.
    let _ = write!(
        s,
        r#"<rect class="fbd-c" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}"/><rect class="fbd-c" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}"/>"#,
        px(0.0),
        py(d.tf),
        d.b * sc,
        d.tf * sc,
        px(d.toe),
        py(d.tf + d.l),
        d.t * sc,
        d.l * sc
    );

    // Bearing pressure under the footing.
    let qmax = d.q_toe.max(d.q_heel).max(1.0);
    let qw = 45.0;
    let _ = write!(
        s,
        r#"<polygon class="fbd-q" points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}"/>"#,
        px(0.0),
        y0,
        px(d.b),
        y0,
        px(d.b),
        y0 + d.q_heel / qmax * qw,
        px(0.0),
        y0 + d.q_toe / qmax * qw
    );
    let _ = write!(
        s,
        r#"<text x="{:.1}" y="{:.1}" class="fbd-g" text-anchor="end">{} psf</text><text x="{:.1}" y="{:.1}" class="fbd-g">{} psf</text>"#,
        px(0.0) - 4.0,
        y0 + d.q_toe / qmax * qw + 4.0,
        commas(d.q_toe, 0),
        px(d.b) + 4.0,
        y0 + d.q_heel / qmax * qw + 4.0,
        commas(d.q_heel, 0)
    );

    // Arrows.
    let mut downs: Vec<f64> = vec![];
    for f in &d.forces {
        let (x, y) = (px(f.x), py(f.y));
        let label = format!("{} = {}", f.sym, commas(f.value, 0));
        match f.dir {
            Dir::Down => {
                // Weights point at their centroid; loads at the surface they sit on.
                // Loads on the same line of action get longer arrows and
                // labels alternating left and right so they stay readable.
                let y_end = y;
                let k = downs.iter().filter(|&&p| (p - x).abs() < 40.0).count();
                downs.push(x);
                let len = 24.0 + 15.0 * k as f64;
                let (lx, anchor) = if k % 2 == 0 {
                    (x - 4.0, "end")
                } else {
                    (x + 4.0, "start")
                };
                let _ = write!(
                    s,
                    r#"<line class="fbd-a" x1="{x:.1}" y1="{:.1}" x2="{x:.1}" y2="{y_end:.1}" marker-end="url(#fbd-ah)"/><text x="{lx:.1}" y="{:.1}" class="fbd-t" text-anchor="{anchor}">{}</text>"#,
                    y_end - len,
                    y_end - len + 4.0,
                    svg_sym(&label)
                );
            }
            Dir::Up => {
                let _ = write!(
                    s,
                    r#"<line class="fbd-r" x1="{x:.1}" y1="{:.1}" x2="{x:.1}" y2="{:.1}" marker-end="url(#fbd-ah)"/><text x="{x:.1}" y="{:.1}" class="fbd-t" text-anchor="middle">{}</text>"#,
                    y0 + 72.0,
                    y0 + 2.0,
                    y0 + 84.0,
                    svg_sym(&label)
                );
            }
            Dir::TowardToe => {
                // Soil thrusts: drawn on the pressure side, pointing at the back.
                let xs = x + 95.0;
                let _ = write!(
                    s,
                    r#"<line class="fbd-a" x1="{xs:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" marker-end="url(#fbd-ah)"/><text x="{:.1}" y="{:.1}" class="fbd-t">{}</text><text x="{:.1}" y="{:.1}" class="fbd-g">at {} ft</text>"#,
                    x + 2.0,
                    xs + 4.0,
                    y + 4.0,
                    svg_sym(&label),
                    xs + 4.0,
                    y + 16.0,
                    commas(f.y, 2)
                );
            }
            Dir::TowardSoil => {
                if f.y.abs() < 1e-9 {
                    // Base friction along the underside.
                    let _ = write!(
                        s,
                        r#"<line class="fbd-r" x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" marker-end="url(#fbd-ah)"/><text x="{:.1}" y="{:.1}" class="fbd-t">{}</text>"#,
                        x - 30.0,
                        y0 + 8.0,
                        x + 30.0,
                        y0 + 8.0,
                        x + 34.0,
                        y0 + 12.0,
                        svg_sym(&label)
                    );
                } else {
                    let _ = write!(
                        s,
                        r#"<line class="fbd-r" x1="{:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" marker-end="url(#fbd-ah)"/><text x="{:.1}" y="{:.1}" class="fbd-t" text-anchor="end">{}</text>"#,
                        x - 60.0,
                        x - 2.0,
                        x - 4.0,
                        y - 5.0,
                        svg_sym(&label)
                    );
                }
            }
        }
    }
    // Toe marker for the moments of the overturning check.
    if d.kind == WallType::Cantilever {
        let _ = write!(
            s,
            r##"<circle cx="{:.1}" cy="{y0:.1}" r="3" fill="#a11818"/><text x="{:.1}" y="{:.1}" class="fbd-g" text-anchor="end">toe (O)</text>"##,
            px(0.0),
            px(0.0) - 5.0,
            y0 - 5.0
        );
    }
    s.push_str("</svg>");
    s
}

/// The force table under the diagram.
pub fn fbd_table_html(inp: &Inputs, r: &Results) -> String {
    let Some(d) = fbd(inp, r) else {
        return String::new();
    };
    let cant = d.kind == WallType::Cantilever;
    let mut h = String::with_capacity(4096);
    h.push_str(r#"<table class="fbd-table"><thead><tr><th>Force</th><th>Description</th><th class="r">lb/ft</th><th>Dir.</th><th class="r">x from toe, ft</th><th class="r">y above base, ft</th>"#);
    if cant {
        h.push_str(r#"<th class="r">M about toe, lb-ft/ft</th>"#);
    }
    h.push_str("</tr></thead><tbody>");
    for f in &d.forces {
        let vertical = matches!(f.dir, Dir::Down | Dir::Up);
        let _ = write!(
            h,
            r#"<tr><td>{}</td><td>{}</td><td class="r">{}</td><td>{}</td><td class="r">{}</td><td class="r">{}</td>"#,
            text_html(&f.sym),
            text_html(&f.what),
            commas(f.value, 0),
            f.dir.arrow(),
            if vertical {
                commas(f.x, 2)
            } else {
                "—".into()
            },
            if vertical {
                "—".into()
            } else {
                commas(f.y, 2)
            },
        );
        if cant {
            let _ = write!(
                h,
                r#"<td class="r">{}</td>"#,
                f.m_toe.map(|m| commas(m, 0)).unwrap_or_else(|| "—".into())
            );
        }
        h.push_str("</tr>");
    }
    h.push_str("</tbody></table>");
    h.push_str(r#"<table class="fbd-sums"><tbody>"#);
    for (k, v) in &d.sums {
        let _ = write!(
            h,
            "<tr><th>{}</th><td>{}</td></tr>",
            text_html(k),
            text_html(v)
        );
    }
    h.push_str("</tbody></table>");
    for n in &d.notes {
        let _ = write!(h, r#"<p class="note">{}</p>"#, text_html(n));
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analyze, solve};

    #[test]
    fn cantilever_free_body_reproduces_the_overturning_check() {
        let d = solve(&Inputs::cantilever_example()).inputs;
        let r = analyze(&d);
        let f = fbd(&d, &r).unwrap();
        let st = cantilever::stability(&d, &Model::new(&d));
        let mr: f64 = f
            .forces
            .iter()
            .filter_map(|x| x.m_toe)
            .filter(|v| *v > 0.0)
            .sum();
        let mo: f64 = -f
            .forces
            .iter()
            .filter_map(|x| x.m_toe)
            .filter(|v| *v < 0.0)
            .sum::<f64>();
        assert!(
            (mr - st.m_r).abs() < 1e-6 * st.m_r.max(1.0),
            "{mr} vs {}",
            st.m_r
        );
        assert!(
            (mo - st.m_o).abs() < 1e-6 * st.m_o.max(1.0),
            "{mo} vs {}",
            st.m_o
        );
        // Vertical equilibrium: N balances the downward forces.
        let down: f64 = f
            .forces
            .iter()
            .filter(|x| x.dir == Dir::Down)
            .map(|x| x.value)
            .sum();
        let n = f.forces.iter().find(|x| x.sym == "N").unwrap().value;
        assert!((down - n).abs() < 1e-6 * n);
        // The bearing diagram integrates to N.
        assert!(((f.q_toe + f.q_heel) / 2.0 * f.b - n).abs() < 1e-3 * n);
        let svg = fbd_svg(&d, &r);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains("Pₐₕ"));
    }

    #[test]
    fn propped_free_body_is_in_horizontal_equilibrium() {
        let d = solve(&Inputs::default()).inputs;
        let r = analyze(&d);
        let f = fbd(&d, &r).unwrap();
        let toward_soil: f64 = f
            .forces
            .iter()
            .filter(|x| x.dir == Dir::TowardSoil)
            .map(|x| x.value)
            .sum();
        let toward_toe: f64 = f
            .forces
            .iter()
            .filter(|x| x.dir == Dir::TowardToe)
            .map(|x| x.value)
            .sum();
        assert!((toward_soil - toward_toe).abs() < 1e-6 * toward_toe.max(1.0));
        let down: f64 = f
            .forces
            .iter()
            .filter(|x| x.dir == Dir::Down)
            .map(|x| x.value)
            .sum();
        let n = f.forces.iter().find(|x| x.sym == "N").unwrap().value;
        assert!((down - n).abs() < 1e-6 * n);
        assert!(fbd_table_html(&d, &r).contains("Floor diaphragm"));
    }
}
