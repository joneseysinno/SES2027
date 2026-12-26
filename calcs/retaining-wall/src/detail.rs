//! Printable wall section detail, drawn to scale as a self-contained SVG.
//!
//! The sheet is proportioned for US Letter portrait (8.5 x 11 in.).

use crate::calc::{Results, commas};
use crate::inputs::{
    BaseFixity, Inputs, LateralMode, LoadKind, LoadLine, LoadPlace, SoilValue, ValueSource,
    WallType,
};
use crate::rebar::trim;
use std::fmt::Write;

const W: f64 = 1000.0;
const H: f64 = 1294.0;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

struct Svg(String);

impl Svg {
    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, class: &str) {
        let _ = write!(
            self.0,
            r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" class="{class}"/>"#
        );
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, class: &str) {
        let _ = write!(
            self.0,
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" class="{class}"/>"#
        );
    }
    fn poly(&mut self, pts: &[(f64, f64)], class: &str) {
        let p = pts
            .iter()
            .map(|(x, y)| format!("{x:.1},{y:.1}"))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(self.0, r#"<polygon points="{p}" class="{class}"/>"#);
    }
    fn polyline(&mut self, pts: &[(f64, f64)], class: &str) {
        let p = pts
            .iter()
            .map(|(x, y)| format!("{x:.1},{y:.1}"))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(self.0, r#"<polyline points="{p}" class="{class}"/>"#);
    }
    fn dot(&mut self, x: f64, y: f64, r: f64) {
        let _ = write!(
            self.0,
            r#"<circle cx="{x:.1}" cy="{y:.1}" r="{r:.1}" class="bar-dot"/>"#
        );
    }
    fn text(&mut self, x: f64, y: f64, s: &str, class: &str, anchor: &str) {
        let _ = write!(
            self.0,
            r#"<text x="{x:.1}" y="{y:.1}" class="{class}" text-anchor="{anchor}">{}</text>"#,
            esc(s)
        );
    }
    fn vtext(&mut self, x: f64, y: f64, s: &str, class: &str) {
        let _ = write!(
            self.0,
            r#"<text x="{x:.1}" y="{y:.1}" class="{class}" text-anchor="middle" transform="rotate(-90 {x:.1} {y:.1})">{}</text>"#,
            esc(s)
        );
    }
    /// Arrow from (x1,y1) to (x2,y2) with a head at the second point.
    fn arrow(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, class: &str) {
        let _ = write!(
            self.0,
            r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" class="{class}" marker-end="url(#ah)"/>"#
        );
    }
    /// Leader: text at (tx, ty) with a line to the target.
    fn leader(&mut self, tx: f64, ty: f64, x: f64, y: f64, s: &str) {
        self.line(tx - 6.0, ty - 5.0, tx - 22.0, ty - 5.0, "thin");
        let _ = write!(
            self.0,
            r#"<line x1="{:.1}" y1="{:.1}" x2="{x:.1}" y2="{y:.1}" class="thin" marker-end="url(#dotend)"/>"#,
            tx - 22.0,
            ty - 5.0
        );
        self.text(tx, ty, s, "t", "start");
    }
    /// Horizontal dimension.
    fn hdim(&mut self, x1: f64, x2: f64, y: f64, s: &str) {
        self.line(x1, y, x2, y, "dim");
        self.line(x1, y - 6.0, x1, y + 6.0, "dim");
        self.line(x2, y - 6.0, x2, y + 6.0, "dim");
        self.text((x1 + x2) / 2.0, y + 18.0, s, "t", "middle");
    }
    /// Vertical dimension.
    fn vdim(&mut self, x: f64, y1: f64, y2: f64, s: &str) {
        self.line(x, y1, x, y2, "dim");
        self.line(x - 6.0, y1, x + 6.0, y1, "dim");
        self.line(x - 6.0, y2, x + 6.0, y2, "dim");
        self.vtext(x - 7.0, (y1 + y2) / 2.0, s, "t");
    }
}

fn ft_in(ft: f64) -> String {
    let total = (ft * 12.0 * 4.0).round() / 4.0;
    let f = (total / 12.0).floor();
    let i = total - f * 12.0;
    if f > 0.0 {
        format!("{}'-{}\"", f as i64, trim(i))
    } else {
        format!("{}\"", trim(i))
    }
}

/// Inside bend diameter of a standard hook, in bar diameters (ACI 318-19
/// Table 25.3.1).
fn bend_ratio(bar_number: u32) -> f64 {
    match bar_number {
        0..=8 => 6.0,
        9..=11 => 8.0,
        _ => 10.0,
    }
}

/// Enlarged view of the soil-face bars hooked into the footing at the base of
/// the wall, drawn to its own scale, with the development length ℓ_dh
/// (ACI 318-19 25.4.3.1) worked beside it. `pos` is the bar centre from the
/// soil face, in.; `what` names the bars; `moment` says what the hook develops.
/// The box is (x0, y0) to (x0 + bw, y0 + bh).
#[allow(clippy::too_many_arguments)]
fn hook_inset(
    s: &mut Svg,
    inp: &Inputs,
    hooked: crate::rebar::Layer,
    pos: f64,
    what: &str,
    moment: &str,
    x0: f64,
    y0: f64,
    bw: f64,
    bh: f64,
) {
    let (w, ft) = (&inp.wall, &inp.footing);
    let hk = crate::cantilever::hook_for(inp, hooked);
    let db = hk.db;
    let dbb = ft.bars.bar.dia();
    let hf = ft.thickness;
    let t = w.thickness;
    let bend = bend_ratio(hooked.bar.number());
    let rc = bend * db / 2.0 + db / 2.0; // bend radius to the bar centreline
    let tail = 12.0 * db;
    let up = (hf * 0.3).clamp(4.0, 8.0);
    let right = (pos + rc + tail + 4.0).max(t + 4.0);

    s.text(
        x0,
        y0 + 14.0,
        "HOOK AT BASE OF WALL — DEVELOPS THE BASE MOMENT (ENLARGED, NOT TO SECTION SCALE)",
        "tb",
        "start",
    );
    let top = y0 + 30.0;
    let gut = 70.0; // dimensions, left of the soil face
    let dw = 300.0_f64.min(bw * 0.38);
    let k = ((dw - gut) / right).min((bh - 52.0) / (hf + up)).max(0.5);
    let ox = x0 + gut; // soil face
    let oy = top + up * k; // top of footing
    let xr = ox + right * k;
    let yb = oy + hf * k;
    // concrete: footing with the stem standing on it (broken above)
    s.poly(
        &[
            (x0, oy),
            (ox, oy),
            (ox, top),
            (ox + t * k, top),
            (ox + t * k, oy),
            (xr, oy),
            (xr, yb),
            (x0, yb),
        ],
        "conc",
    );
    s.line(ox - 4.0, top, ox + t * k + 4.0, top, "brk");
    // bottom mat
    let y_mat = oy + (hf - ft.cover - dbb / 2.0) * k;
    let _ = write!(
        s.0,
        r#"<line x1="{:.1}" y1="{y_mat:.1}" x2="{:.1}" y2="{y_mat:.1}" class="bar" style="stroke-width:{:.1}"/>"#,
        x0 + 3.0,
        xr - 3.0,
        (dbb * k).max(2.0)
    );
    // the hooked bar
    let bx = ox + pos * k;
    let yc = oy + (hf - ft.cover - dbb - db / 2.0) * k; // centreline of the tail
    let r = rc * k;
    let _ = write!(
        s.0,
        r#"<path d="M{bx:.1},{top:.1} L{bx:.1},{:.1} A{r:.1},{r:.1} 0 0 0 {:.1},{yc:.1} L{:.1},{yc:.1}" class="bar" style="stroke-width:{:.1}"/>"#,
        yc - r,
        bx + r,
        bx + r + tail * k,
        (db * k).max(2.0)
    );
    // ℓ_dh required and provided, from the top of footing (critical section)
    let y_req = oy + hk.ldh * k;
    let y_out = oy + hk.avail * k; // outside of the hook
    let ok = hk.ldh <= hk.avail + 1e-9;
    s.line(x0 + 18.0, y_req, bx, y_req, "hid");
    s.line(x0 + 46.0, y_out, bx - db * k / 2.0, y_out, "dim");
    s.vdim(x0 + 22.0, oy, y_req, &format!("ℓdh {}\"", commas(hk.ldh, 1)));
    s.vdim(x0 + 50.0, oy, y_out, &format!("prov. {}\"", commas(hk.avail, 1)));
    s.line(bx + r + tail * k / 2.0, yc, bx + r + tail * k / 2.0, yb + 4.0, "thin");
    s.text(
        bx + r + tail * k / 2.0,
        yb + 16.0,
        &format!("12d_b = {}\"", trim(round_q(tail))),
        "ts",
        "middle",
    );

    // worked development length
    let tx = x0 + dw + 24.0;
    let vl = crate::own::Vals::of(inp);
    let sq = vl.root;
    let eq = w.fy * hk.psi_r * hk.psi_c / (55.0 * sq) * db.powf(1.5);
    let floor = (8.0 * db).max(6.0);
    let lines = [
        format!("{} {}, STANDARD 90° HOOK", hooked.label().to_uppercase(), what),
        moment.to_string(),
        "ℓdh = f_y ψe ψr ψo ψc d_b^1.5 / (55 λ √f′c) ≥ 8d_b, 6 in.  (ACI 318-19 25.4.3.1)".into(),
        format!(
            "ψe = ψo = λ = 1.0 ; ψr = {} (s = {} in. {} 6d_b = {} in.) ; ψc = {}",
            trim(hk.psi_r),
            trim(hk.s),
            if hk.s >= 6.0 * db - 1e-9 { "≥" } else { "<" },
            commas(6.0 * db, 2),
            commas(hk.psi_c, 3)
        ),
        format!(
            "ℓdh = {} × {} × {} / (55 × {}) × {}^1.5 = {} in. ; {} → {} in.",
            commas(w.fy, 0),
            trim(hk.psi_r),
            commas(hk.psi_c, 3),
            commas(sq, 1),
            commas(db, 3),
            commas(eq, 1),
            if inp.own.ldh.is_some() { "set by the engineer".to_string() } else { format!("min {} in.", commas(floor, 1)) },
            commas(hk.ldh, 1)
        ),
        format!(
            "Provided = h_f − cover − d_b,bot = {} − {} − {} = {} in.",
            trim(hf),
            trim(ft.cover),
            commas(dbb, 3),
            commas(hk.avail, 1)
        ),
        format!(
            "Tail 12d_b = {} in. ; inside bend dia. {}d_b = {} in. (25.3.1)",
            trim(round_q(tail)),
            trim(bend),
            trim(round_q(bend * db))
        ),
        "Measured from the top of footing to the outside of the hook; bar rests on the bottom mat.".into(),
    ];
    let mut y = top + 12.0;
    for l in &lines {
        s.text(tx, y, l, "ts", "start");
        y += 17.0;
    }
    s.text(
        tx,
        y + 4.0,
        &format!(
            "{} in. provided {} {} in. required — {}",
            commas(hk.avail, 1),
            if ok { "≥" } else { "<" },
            commas(hk.ldh, 1),
            if ok { "OK" } else { "NG: THICKEN FOOTING" }
        ),
        if ok { "pass" } else { "fail" },
        "start",
    );
}

/// Rounds to the nearest quarter inch.
fn round_q(x: f64) -> f64 {
    (x * 4.0).round() / 4.0
}

const STYLE: &str = r#"
.sheet{fill:#fff}
.border{fill:none;stroke:#111;stroke-width:2}
.conc{fill:#e6e6e3;stroke:#111;stroke-width:2}
.slab{fill:#f0f0ee;stroke:#111;stroke-width:1.4}
.soil{fill:url(#soil);stroke:none}
.grade{stroke:#111;stroke-width:2;fill:none}
.bar{stroke:#111;stroke-width:3;fill:none;stroke-linecap:round}
.bar-dot{fill:#111}
.thin{stroke:#111;stroke-width:1;fill:none}
.dim{stroke:#111;stroke-width:1;fill:none}
.hid{stroke:#a11818;stroke-width:1;fill:none;stroke-dasharray:5 3}
.brk{stroke:#111;stroke-width:1;fill:none;stroke-dasharray:2 3}
.press{fill:#c9d7e8;fill-opacity:.75;stroke:#2a4a73;stroke-width:1.4}
.parrow{stroke:#2a4a73;stroke-width:1.3;fill:none}
.load{stroke:#111;stroke-width:1.8;fill:none}
.axis{stroke:#111;stroke-width:1.2;fill:none}
.vfill{fill:#d9d2c3;fill-opacity:.8;stroke:#5a4a2a;stroke-width:1.4}
.mfill{fill:#c9d7e8;fill-opacity:.8;stroke:#2a4a73;stroke-width:1.4}
.t{font:15px Arial,Helvetica,sans-serif;fill:#111}
.ts{font:13px Arial,Helvetica,sans-serif;fill:#111}
.tb{font:bold 16px Arial,Helvetica,sans-serif;fill:#111}
.th{font:bold 22px Arial,Helvetica,sans-serif;fill:#111}
.tblue{font:14px Arial,Helvetica,sans-serif;fill:#1f3a5f}
.pass{font:bold 16px Arial,Helvetica,sans-serif;fill:#14602f}
.fail{font:bold 16px Arial,Helvetica,sans-serif;fill:#a11818}
"#;

pub fn detail_svg(inp: &Inputs, r: &Results) -> String {
    if inp.kind == WallType::Cantilever {
        return cantilever_detail_svg(inp, r);
    }
    let one = crate::cantilever::single(inp);
    let inp = &crate::cantilever::centered(inp);
    let mut s = Svg(String::with_capacity(24_000));
    let _ = write!(
        s.0,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" class="detail-svg" role="img" aria-label="Basement retaining wall section detail"><defs><style>{STYLE}</style><marker id="ah" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,1 L10,5 L0,9 z" fill="context-stroke"/></marker><marker id="dotend" viewBox="0 0 6 6" refX="3" refY="3" markerWidth="5" markerHeight="5"><circle cx="3" cy="3" r="2.5" fill="#111"/></marker><pattern id="soil" width="16" height="16" patternUnits="userSpaceOnUse" patternTransform="rotate(35)"><line x1="0" y1="0" x2="0" y2="16" stroke="#8a8272" stroke-width="1"/><circle cx="8" cy="8" r="1" fill="#8a8272"/></pattern></defs>"##
    );
    s.rect(0.0, 0.0, W, H, "sheet");
    s.rect(24.0, 24.0, W - 48.0, H - 48.0, "border");

    let w = &inp.wall;
    let ft = &inp.footing;
    let so = &inp.soil;
    let ld = &inp.loads;

    if r.steps.is_empty() {
        s.text(
            W / 2.0,
            H / 2.0,
            "Enter valid inputs to draw the detail.",
            "tb",
            "middle",
        );
        s.0.push_str("</svg>");
        return s.0;
    }

    // ---------- title
    s.text(
        48.0,
        62.0,
        "BASEMENT RETAINING WALL — SECTION AND DESIGN DIAGRAMS",
        "th",
        "start",
    );
    let fixed = w.base == BaseFixity::Fixed;
    s.text(
        48.0,
        84.0,
        if fixed {
            "Wall propped by floor diaphragm at top; base fixed to the footing and restrained by slab-on-grade. 1 ft design strip. Drawn to scale."
        } else {
            "Wall propped by floor diaphragm at top; base restrained by slab-on-grade. 1 ft design strip. Section drawn to scale."
        },
        "ts",
        "start",
    );

    // ---------- scale and datum
    let lc = w.height;
    let hs = w.backfill.clamp(0.0, lc);
    let h_ft = w.thickness / 12.0;
    let tf = ft.thickness / 12.0;
    let heel = (ft.heel / 12.0).max(0.0);
    let bw = ft.width;
    // A fixed base leaves room at the top for the enlarged hook.
    let top_y = if fixed { 420.0 } else { 178.0 };
    let bot_y = 990.0; // underside of footing
    let sc = ((bot_y - top_y) / (lc + tf))
        .min(300.0 / bw.max(h_ft + heel))
        .min(60.0);
    let y_ftg_top = bot_y - tf * sc;
    let y_top = y_ftg_top - lc * sc;
    let y_grade = y_ftg_top - hs * sc;
    let xs = 330.0; // soil face of wall
    let xi = xs + h_ft * sc; // interior face
    let xf0 = xs - heel * sc;
    let xf1 = xf0 + bw * sc;

    // ---------- soil
    let soil_left = 92.0;
    s.rect(
        soil_left,
        y_grade,
        xs - soil_left,
        y_ftg_top - y_grade,
        "soil",
    );
    s.rect(
        soil_left,
        y_ftg_top,
        (xf0 - soil_left).max(0.0),
        tf * sc,
        "soil",
    );
    s.rect(
        soil_left,
        bot_y,
        (xf1 + 40.0 - soil_left).min(560.0),
        22.0,
        "soil",
    );
    s.line(soil_left, y_grade, xs, y_grade, "grade");
    s.text(
        soil_left + 6.0,
        y_grade + 20.0,
        "RETAINED SOIL",
        "ts",
        "start",
    );
    s.text(
        soil_left + 6.0,
        y_grade + 36.0,
        &so.description,
        "ts",
        "start",
    );
    s.text(
        soil_left + 6.0,
        y_grade + 52.0,
        &format!("γ = {} pcf, φ = {}°", trim(so.gamma), trim(so.phi)),
        "ts",
        "start",
    );

    // ---------- concrete
    s.rect(xf0, y_ftg_top, bw * sc, tf * sc, "conc");
    s.rect(xs, y_top, h_ft * sc, lc * sc, "conc");
    // slab on grade (interior) and floor diaphragm
    let slab = (ft.slab / 12.0 * sc).max(4.0);
    let slab_len = 190.0;
    s.rect(xi, y_ftg_top - slab, slab_len, slab, "slab");
    let dia_t = (8.0 / 12.0 * sc).max(8.0);
    s.rect(xi, y_top, slab_len, dia_t, "slab");
    s.text(
        xi + slab_len + 8.0,
        y_top + dia_t / 2.0 + 5.0,
        "FLOOR DIAPHRAGM",
        "ts",
        "start",
    );
    s.arrow(
        xi + 150.0,
        y_top + dia_t + 22.0,
        xi + 60.0,
        y_top + dia_t + 22.0,
        "load",
    );
    s.text(
        xi + 156.0,
        y_top + dia_t + 27.0,
        &format!("R_top = {} lb/ft (service)", commas(r.r_top, 0)),
        "t",
        "start",
    );
    s.arrow(
        xi + 150.0,
        y_ftg_top - slab - 16.0,
        xi + 60.0,
        y_ftg_top - slab - 16.0,
        "load",
    );
    s.text(
        xi + 156.0,
        y_ftg_top - slab - 11.0,
        &format!("R_base = {} lb/ft (service)", commas(r.r_bot, 0)),
        "t",
        "start",
    );
    s.text(
        xi + 156.0,
        y_ftg_top - slab - 30.0,
        &format!("{} in. SLAB-ON-GRADE (RESTRAINT)", trim(ft.slab)),
        "ts",
        "start",
    );
    if fixed {
        s.text(
            xi + 156.0,
            y_ftg_top - slab - 50.0,
            &format!(
                "FIXED BASE: M_b = {} kip-ft/ft",
                commas(r.m_base / 1000.0, 2)
            ),
            "t",
            "start",
        );
    }

    // ---------- reinforcement
    let px = |inches: f64| inches / 12.0 * sc;
    let x_in = xi - px(w.cover_inside + w.vert_inside.bar.dia() / 2.0);
    let x_out = xs + px(w.cover_outside + w.vert_outside.bar.dia() / 2.0);
    let y_bar_top = y_top + px(2.0);
    s.line(x_in, y_bar_top, x_in, y_ftg_top + 2.0, "bar");
    if !fixed && !one {
        s.line(x_out, y_bar_top, x_out, y_ftg_top + 2.0, "bar");
    }
    // horizontal bars (dots), each face, outside the verticals
    let nh = ((lc * 12.0 - 6.0) / w.horiz.spacing).floor().max(0.0) as usize;
    let dot_r = (px(w.horiz.bar.dia()) / 2.0).max(1.8);
    for i in 0..=nh.min(400) {
        let y = y_ftg_top - px(3.0 + i as f64 * w.horiz.spacing);
        if y < y_top + 4.0 {
            break;
        }
        s.dot(x_in - dot_r - 2.5, y, dot_r);
        if !one {
            s.dot(x_out + dot_r + 2.5, y, dot_r);
        }
    }
    // footing bottom bars + dowels
    let y_fb = bot_y - px(ft.cover + ft.bars.bar.dia() / 2.0);
    s.line(xf0 + px(3.0), y_fb, xf1 - px(3.0), y_fb, "bar");
    let n_long = ft.long_count.clamp(0, 40) as usize;
    for i in 0..n_long {
        let frac = if n_long > 1 {
            i as f64 / (n_long - 1) as f64
        } else {
            0.5
        };
        let x = xf0 + px(5.0) + frac * (bw * sc - px(10.0));
        s.dot(
            x,
            y_fb - px(ft.bars.bar.dia() / 2.0 + ft.long_bar.dia() / 2.0) - 2.0,
            (px(ft.long_bar.dia()) / 2.0).max(1.8),
        );
    }
    // hooked dowel matching the interior-face verticals
    let lap = px(30.0).min(lc * sc * 0.25);
    let x_dw = x_in - 5.0;
    s.polyline(
        &[
            (x_dw, y_ftg_top - lap),
            (x_dw, y_fb - 5.0),
            ((x_dw + px(12.0)).min(xf1 - px(3.0)), y_fb - 5.0),
        ],
        "bar",
    );
    let base_bars = if fixed { w.base_bars } else { None };
    if fixed {
        // Fixed base: the soil-face bars in tension at the base run into the
        // footing and hook toward the interior, resting on the bottom mat. With
        // base bars (V3) those are hooked and the full-height bars (V2) stop at
        // the top of footing.
        let hooked = base_bars.unwrap_or(w.vert_outside);
        let y_hook = y_fb - px(ft.bars.bar.dia() / 2.0 + hooked.bar.dia() / 2.0) - 2.0;
        let rb = px(bend_ratio(hooked.bar.number()) * hooked.bar.dia() / 2.0).max(3.0);
        let tail = px(12.0 * hooked.bar.dia()).max(10.0);
        let (xh, y_from) = match base_bars {
            Some(_) => {
                s.line(x_out, y_bar_top, x_out, y_ftg_top + 2.0, "bar");
                (
                    x_out + 4.0,
                    (y_ftg_top - r.base_bar_top * sc).max(y_bar_top),
                )
            }
            None => (x_out, y_bar_top),
        };
        let _ = write!(
            s.0,
            r#"<path d="M{xh:.1},{y_from:.1} L{xh:.1},{:.1} A{rb:.1},{rb:.1} 0 0 0 {:.1},{y_hook:.1} L{:.1},{y_hook:.1}" class="bar"/>"#,
            y_hook - rb,
            xh + rb,
            (xh + rb + tail).min(xf1 - px(3.0))
        );
        if base_bars.is_some() {
            s.line(xh - 5.0, y_from, xh + 5.0, y_from, "thin");
        }
        // ℓ_dh, from the top of footing, beside the hook
        let hk = crate::cantilever::hook_for(inp, hooked);
        let xd = xh + rb + tail + 14.0;
        s.vdim(
            xd.min(xf1 - 10.0),
            y_ftg_top,
            y_ftg_top + px(hk.ldh).min(tf * sc),
            "ℓdh",
        );
    }

    // ---------- lateral pressure diagram (against the soil face)
    let p_tot = r.p_soil + r.p_sur;
    if p_tot > 0.0 {
        let pmax_px = 150.0;
        let k = pmax_px / p_tot;
        let x_top = xs - r.p_sur * k;
        let x_bot = xs - p_tot * k;
        s.poly(
            &[
                (xs, y_grade),
                (x_top, y_grade),
                (x_bot, y_ftg_top),
                (xs, y_ftg_top),
            ],
            "press",
        );
        let n = 7;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let y = y_grade + t * (y_ftg_top - y_grade);
            let x = x_top + t * (x_bot - x_top);
            if xs - x > 12.0 {
                s.arrow(x, y - 1.0, xs - 1.0, y - 1.0, "parrow");
            }
        }
        s.text(
            x_bot,
            y_ftg_top + 18.0,
            &format!("{} psf", commas(p_tot, 0)),
            "tblue",
            "middle",
        );
        s.text(
            x_bot - 4.0,
            y_ftg_top - 26.0,
            &format!("soil {}", commas(r.p_soil, 0)),
            "tblue",
            "end",
        );
        s.text(
            x_bot - 4.0,
            y_ftg_top - 10.0,
            &format!("+ surcharge {}", commas(r.p_sur, 0)),
            "tblue",
            "end",
        );
        let kname = match so.lateral {
            LateralMode::AtRest => "K₀",
            LateralMode::Active => "Kₐ",
            LateralMode::EquivalentFluid => "K (from EFP)",
            LateralMode::IbcTable => "K (IBC table)",
        };
        s.text(
            soil_left + 6.0,
            (y_grade + y_ftg_top) / 2.0,
            &format!("{} = {}", kname, commas(r.k, 3)),
            "tblue",
            "start",
        );
        s.text(
            soil_left + 6.0,
            (y_grade + y_ftg_top) / 2.0 + 17.0,
            "p = K(γz + q)",
            "tblue",
            "start",
        );
    }

    // ---------- surcharge and axial load
    let surcharges: Vec<LoadLine> = ld
        .entries()
        .into_iter()
        .filter(|l| l.place == LoadPlace::Backfill && l.value != 0.0)
        .collect();
    if !surcharges.is_empty() {
        let y0 = y_grade - 30.0;
        s.line(soil_left + 10.0, y0, xs - 6.0, y0, "load");
        let n = 6;
        for i in 0..=n {
            let x = soil_left + 10.0 + (xs - 16.0 - soil_left) * i as f64 / n as f64;
            s.arrow(x, y0, x, y_grade - 3.0, "load");
        }
        for (i, l) in surcharges.iter().rev().enumerate() {
            s.text(
                soil_left + 10.0,
                y0 - 8.0 - 16.0 * i as f64,
                &format!(
                    "{} ({}) q = {} psf",
                    l.title.to_uppercase(),
                    l.kind.symbol(),
                    trim(l.value)
                ),
                "ts",
                "start",
            );
        }
    }
    let tops: Vec<LoadLine> = ld
        .entries()
        .into_iter()
        .filter(|l| l.place == LoadPlace::WallTop && l.value != 0.0)
        .collect();
    if !tops.is_empty() {
        let xc = (xs + xi) / 2.0;
        s.arrow(xc, y_top - 52.0, xc, y_top - 3.0, "load");
        let n = tops.len() as f64;
        for (i, l) in tops.iter().enumerate() {
            s.text(
                xc + 10.0,
                y_top - 22.0 - 16.0 * (n - 1.0 - i as f64),
                &format!(
                    "{} ({}) = {} plf",
                    l.title,
                    l.kind.symbol(),
                    commas(l.value, 0)
                ),
                "ts",
                "start",
            );
        }
    }

    // ---------- callouts
    let cx = xi + 46.0;
    let mid = (y_top + y_ftg_top) / 2.0;
    // Callouts start clear of the floor diaphragm and R_top.
    let cy = (mid - 250.0).max(y_top + 80.0);
    s.leader(
        cx,
        cy,
        x_in,
        cy,
        &if one { format!("{} VERT. CENTERED", w.vert_inside.label().to_uppercase()) } else { format!("{} VERT. INSIDE FACE", w.vert_inside.label().to_uppercase()) },
    );
    s.text(
        cx,
        cy + 18.0,
        &format!(
            "{} in. CLR  (d = {} in.)",
            trim(w.cover_inside),
            commas(r.d_wall, 2)
        ),
        "ts",
        "start",
    );
    if !one {
    s.leader(
        cx,
        cy + 60.0,
        x_out,
        cy + 60.0,
        &format!("{} VERT. SOIL FACE", w.vert_outside.label().to_uppercase()),
    );
    s.text(
        cx,
        cy + 78.0,
        &if fixed {
            match base_bars {
                Some(_) => format!(
                    "{} in. CLR (V2) — STOPS AT TOP OF FOOTING",
                    trim(w.cover_outside)
                ),
                None => format!(
                    "{} in. CLR — HOOKED INTO FOOTING, SEE HOOK DETAIL",
                    trim(w.cover_outside)
                ),
            }
        } else {
            format!("{} in. CLR", trim(w.cover_outside))
        },
        "ts",
        "start",
    );
    }
    if let Some(bb) = base_bars {
        let y_cut = (y_ftg_top - r.base_bar_top * sc).max(y_bar_top);
        let ty = ((y_cut + y_ftg_top) / 2.0)
            .min(y_ftg_top - lap - 70.0)
            .max(cy + 160.0);
        s.leader(
            cx,
            ty,
            x_out + 4.0,
            (y_cut + y_ftg_top) / 2.0,
            &format!("{} BASE BARS (V3), SOIL FACE", bb.label().to_uppercase()),
        );
        s.text(
            cx,
            ty + 18.0,
            &format!(
                "HOOKED, CUT OFF {} ABOVE FTG — SEE HOOK DETAIL",
                ft_in(r.base_bar_top)
            ),
            "ts",
            "start",
        );
    }
    if fixed {
        let hooked = base_bars.unwrap_or(w.vert_outside);
        hook_inset(
            &mut s,
            inp,
            hooked,
            w.cover_outside + hooked.bar.dia() / 2.0,
            if base_bars.is_some() {
                "BASE BARS (V3) AT THE SOIL FACE"
            } else {
                "SOIL FACE (V2)"
            },
            &format!(
                "Soil face in tension at the base: fixed-base moment M_b = {} kip-ft/ft (service).",
                commas(r.m_base.abs() / 1000.0, 2)
            ),
            48.0,
            96.0,
            904.0,
            (y_top - 178.0).clamp(176.0, 330.0),
        );
    }
    s.leader(
        cx,
        cy + 120.0,
        x_in - dot_r - 2.5,
        y_ftg_top - px(3.0 + (nh * 2 / 3) as f64 * w.horiz.spacing),
        &format!("{} HORIZ.{}", w.horiz.label().to_uppercase(), if one { "" } else { " EACH FACE" }),
    );
    s.leader(
        cx,
        y_ftg_top - lap - 26.0,
        x_dw,
        y_ftg_top - lap * 0.6,
        &format!("{} HOOKED DOWELS,", w.vert_inside.label().to_uppercase()),
    );
    s.text(
        cx,
        y_ftg_top - lap - 8.0,
        &format!(
            "CLASS B LAP WITH VERT. — {} MIN.",
            ft_in(crate::schedule::lap_length(inp, w.vert_inside, w.cover_inside) / 12.0)
        ),
        "ts",
        "start",
    );
    s.leader(
        xf1 + 62.0,
        y_fb + 40.0,
        xf1 - px(6.0),
        y_fb,
        &format!(
            "{} BOTTOM, {} in. CLR",
            ft.bars.label().to_uppercase(),
            trim(ft.cover)
        ),
    );
    if n_long > 0 {
        s.text(
            xf1 + 62.0,
            y_fb + 58.0,
            &format!("({}) {} LONGITUDINAL", n_long, ft.long_bar.label()),
            "ts",
            "start",
        );
    }

    // ---------- dimensions
    s.vdim(xi + 26.0, y_top, y_ftg_top, &format!("ℓc = {}", ft_in(lc)));
    s.line(xs, y_top - 64.0, xi, y_top - 64.0, "dim");
    s.line(xs, y_top - 70.0, xs, y_top - 58.0, "dim");
    s.line(xi, y_top - 70.0, xi, y_top - 58.0, "dim");
    s.text(
        xs - 8.0,
        y_top - 59.0,
        &format!("h = {}", ft_in(h_ft)),
        "t",
        "end",
    );
    s.hdim(xf0, xf1, bot_y + 34.0, &format!("B = {}", ft_in(bw)));
    if heel > 0.0 {
        s.hdim(xf0, xs, bot_y + 60.0, &ft_in(heel));
    }
    s.vdim(xf1 + 24.0, y_ftg_top, bot_y, &ft_in(tf));
    if (hs - lc).abs() > 1e-6 {
        s.vdim(
            soil_left - 14.0,
            y_grade,
            y_ftg_top,
            &format!("Hₛ = {}", ft_in(hs)),
        );
    }
    // bearing pressure under footing
    let qmax = r.q_heel.max(r.q_toe);
    if qmax > 0.0 {
        let k = 26.0 / qmax;
        let yb = bot_y + 92.0;
        s.poly(
            &[
                (xf0, yb),
                (xf1, yb),
                (xf1, yb + r.q_toe * k),
                (xf0, yb + r.q_heel * k),
            ],
            "press",
        );
        s.text(
            xf0 - 6.0,
            yb + 14.0,
            &format!("{} psf", commas(r.q_heel, 0)),
            "tblue",
            "end",
        );
        s.text(
            xf1 + 6.0,
            yb + 14.0,
            &format!(
                "{} psf   service bearing (q_a = {} psf)",
                commas(r.q_toe, 0),
                commas(so.q_allow, 0)
            ),
            "tblue",
            "start",
        );
    }

    // ---------- shear and moment diagrams
    let vmax = r.diagram.iter().map(|d| d.1.abs()).fold(1.0, f64::max);
    let mmax = r.diagram.iter().map(|d| d.2.abs()).fold(1.0, f64::max);
    let yy = |y_ft: f64| y_ftg_top - y_ft * sc;
    // shear: zero axis with room both sides
    let xv = 800.0;
    let kv = 62.0 / vmax;
    let mut pts = vec![(xv, yy(0.0))];
    pts.extend(r.diagram.iter().map(|d| (xv + d.1 * kv, yy(d.0))));
    pts.push((xv, yy(lc)));
    s.poly(&pts, "vfill");
    s.line(xv, y_top - 8.0, xv, y_ftg_top + 8.0, "axis");
    s.text(xv, y_top - 34.0, "SHEAR V", "tb", "middle");
    s.text(xv, y_top - 17.0, "(service, lb/ft)", "ts", "middle");
    s.text(
        xv + 4.0,
        y_ftg_top + 24.0,
        &commas(r.r_bot, 0),
        "t",
        "start",
    );
    s.text(
        xv - r.r_top * kv - 5.0,
        y_top + 96.0,
        &format!("−{}", commas(r.r_top, 0)),
        "t",
        "end",
    );
    // moment
    // A fixed base adds a negative (soil-face) lobe at the bottom: move the axis
    // right and tighten the scale so it clears the shear diagram.
    let (xm, km, xm_head) = if fixed {
        (915.0, 50.0 / mmax, 908.0)
    } else {
        (880.0, 76.0 / mmax, 910.0)
    };
    let mut pts = vec![(xm, yy(0.0))];
    pts.extend(r.diagram.iter().map(|d| (xm + d.2 * km, yy(d.0))));
    pts.push((xm, yy(lc)));
    s.poly(&pts, "mfill");
    s.line(xm, y_top - 8.0, xm, y_ftg_top + 8.0, "axis");
    s.text(xm_head, y_top - 34.0, "MOMENT M", "tb", "middle");
    s.text(
        xm_head,
        y_top - 17.0,
        "(service, kip-ft/ft)",
        "ts",
        "middle",
    );
    let ym = yy(r.y_max);
    s.line(xv - 8.0, ym, xm + r.m_max * km, ym, "thin");
    if fixed {
        // The axis sits close to the border here, so label to the left of it.
        s.text(
            xm - 6.0,
            ym - 8.0,
            &format!("M_max = {}", commas(r.m_max / 1000.0, 2)),
            "t",
            "end",
        );
        s.text(
            xm - 6.0,
            ym + 18.0,
            &format!("y₀ = {} ft", commas(r.y_max, 2)),
            "ts",
            "end",
        );
        s.text(xm - 6.0, ym + 34.0, "above base", "ts", "end");
    } else {
        s.text(
            xm + r.m_max * km - 4.0,
            ym - 8.0,
            &format!("M_max = {}", commas(r.m_max / 1000.0, 2)),
            "t",
            "end",
        );
        s.text(
            xm + 6.0,
            ym + 18.0,
            &format!("y₀ = {} ft", commas(r.y_max, 2)),
            "ts",
            "start",
        );
        s.text(xm + 6.0, ym + 34.0, "above base", "ts", "start");
    }
    if fixed {
        s.text(
            W - 30.0,
            y_ftg_top + 24.0,
            &format!("M_b = −{}", commas(r.m_base / 1000.0, 2)),
            "t",
            "end",
        );
        s.text(
            W - 30.0,
            y_ftg_top + 44.0,
            "tension: soil face at base,",
            "ts",
            "end",
        );
        s.text(
            W - 30.0,
            y_ftg_top + 60.0,
            "interior face in span",
            "ts",
            "end",
        );
    } else {
        s.text(xm + 4.0, y_ftg_top + 44.0, "tension on", "ts", "start");
        s.text(xm + 4.0, y_ftg_top + 60.0, "interior face", "ts", "start");
    }

    // ---------- notes + title block
    let ny = 1150.0;
    s.line(24.0, ny - 22.0, W - 24.0, ny - 22.0, "thin");
    let lateral = match so.lateral {
        LateralMode::AtRest => format!("at-rest, K₀ = {}", commas(r.k, 3)),
        LateralMode::Active => format!("Rankine active, Kₐ = {}", commas(r.k, 3)),
        LateralMode::EquivalentFluid => format!("equivalent fluid {} pcf", trim(so.efp)),
        LateralMode::IbcTable => format!("IBC Table 1610.1, {} pcf", trim(inp.fluid_pcf())),
    };
    // Say where q_a came from on the drawing; an estimate must not read as a report value.
    let qa_basis = match so.source_of(SoilValue::QAllow) {
        ValueSource::General => " (presumptive)".to_string(),
        ValueSource::Report => {
            if so.report.trim().is_empty() {
                " per geotechnical report".to_string()
            } else {
                format!(" per geotechnical report {}", so.report.trim())
            }
        }
        ValueSource::Estimated => {
            " (estimated by engineer; not from a geotechnical report — verify in field)".to_string()
        }
    };
    let mut notes = vec![
        format!("1. Concrete f′c = {} psi normalweight; reinforcement f_y = {} ksi.", commas(w.fc, 0), trim(w.fy / 1000.0)),
        format!("2. Soil: {} — γ = {} pcf, φ = {}°, {}; allowable bearing {} psf{}.", so.description, trim(so.gamma), trim(so.phi), lateral, commas(so.q_allow, 0), qa_basis),
        if so.seismic.computes() && so.kh > 0.0 {
            format!(
                "3. Drained backfill assumed: provide wall drainage. Seismic earth pressure ({}) with k_h = {} included in seismic combinations.",
                so.seismic.name(),
                trim(so.kh)
            )
        } else {
            "3. Drained backfill assumed: provide wall drainage. No hydrostatic pressure included.".to_string()
        },
        "4. Do not backfill until the floor diaphragm and slab-on-grade are in place, or brace the wall.".to_string(),
        "5. Design per ACI 318-19; earth pressure and bearing per Bowles, Foundation Analysis and Design, 5th ed.".to_string(),
    ];
    if fixed {
        notes.push("6. Base designed as fixed: develop soil-face vertical bars into the footing; footing resists M_b.".to_string());
    }
    for (i, n) in notes.iter().enumerate() {
        s.text(48.0, ny + i as f64 * 19.0, n, "ts", "start");
    }
    // title block (right)
    let tx = 700.0;
    s.rect(
        tx,
        ny - 22.0,
        W - 24.0 - tx,
        H - 24.0 - (ny - 22.0),
        "border",
    );
    s.text(
        tx + 12.0,
        ny,
        if inp.meta.project.is_empty() {
            "Untitled project"
        } else {
            &inp.meta.project
        },
        "tb",
        "start",
    );
    s.text(
        tx + 12.0,
        ny + 22.0,
        &format!("By: {}", inp.meta.engineer),
        "ts",
        "start",
    );
    s.text(
        tx + 12.0,
        ny + 40.0,
        &format!("Date: {}", inp.meta.date),
        "ts",
        "start",
    );
    s.text(
        tx + 12.0,
        ny + 58.0,
        &format!("Sheet: {}", inp.meta.sheet),
        "ts",
        "start",
    );
    let failing = r
        .steps
        .iter()
        .filter(|st| st.check.as_ref().map(|c| !c.ok).unwrap_or(false))
        .count();
    if r.all_ok {
        s.text(tx + 12.0, ny + 84.0, "ALL CHECKS PASS", "pass", "start");
    } else {
        s.text(
            tx + 12.0,
            ny + 84.0,
            &format!("{} CHECK(S) NOT SATISFIED", failing.max(1)),
            "fail",
            "start",
        );
    }
    s.0.push_str("</svg>");
    s.0
}

fn svg_open(label: &str) -> Svg {
    let mut s = Svg(String::with_capacity(24_000));
    let _ = write!(
        s.0,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" class="detail-svg" role="img" aria-label="{label}"><defs><style>{STYLE}</style><marker id="ah" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,1 L10,5 L0,9 z" fill="context-stroke"/></marker><marker id="dotend" viewBox="0 0 6 6" refX="3" refY="3" markerWidth="5" markerHeight="5"><circle cx="3" cy="3" r="2.5" fill="#111"/></marker><pattern id="soil" width="16" height="16" patternUnits="userSpaceOnUse" patternTransform="rotate(35)"><line x1="0" y1="0" x2="0" y2="16" stroke="#8a8272" stroke-width="1"/><circle cx="8" cy="8" r="1" fill="#8a8272"/></pattern></defs>"##
    );
    s.rect(0.0, 0.0, W, H, "sheet");
    s.rect(24.0, 24.0, W - 48.0, H - 48.0, "border");
    s
}

/// Section of a cantilever retaining wall with its earth pressure, stability
/// results, bearing and the stem shear and moment.
fn cantilever_detail_svg(inp: &Inputs, r: &Results) -> String {
    let mut s = svg_open("Cantilever retaining wall section detail");
    let (w, ft, so, ld, cp) = (&inp.wall, &inp.footing, &inp.soil, &inp.loads, &inp.cant);
    let c = match (&r.cant, r.steps.is_empty()) {
        (Some(c), false) => c.clone(),
        _ => {
            s.text(
                W / 2.0,
                H / 2.0,
                "Enter valid inputs to draw the detail.",
                "tb",
                "middle",
            );
            for (i, wn) in r.warnings.iter().enumerate() {
                s.text(
                    W / 2.0,
                    H / 2.0 + 24.0 + 18.0 * i as f64,
                    wn,
                    "ts",
                    "middle",
                );
            }
            s.0.push_str("</svg>");
            return s.0;
        }
    };
    s.text(
        48.0,
        62.0,
        "CANTILEVER RETAINING WALL — SECTION AND DESIGN DIAGRAMS",
        "th",
        "start",
    );
    s.text(48.0, 84.0, "Stem fixed in the footing; stability from self-weight and the soil over the heel. 1 ft design strip. Section drawn to scale.", "ts", "start");

    let l = w.height;
    let hs = w.backfill.clamp(0.0, l);
    let t = w.thickness / 12.0;
    let tf = ft.thickness / 12.0;
    let heel = (ft.heel / 12.0).max(0.0);
    let bw = ft.width;
    let toe = (bw - heel - t).max(0.0);
    let tb = cp.slope.max(0.0).to_radians().tan();
    let top_y = 190.0;
    let rise = heel * tb; // soil rise over the heel
    let tall = l.max(hs + rise) + tf;
    // Fit the height, keep the stem left of x ≈ 470 (callouts) and the toe clear of the diagrams.
    let sc = ((690.0 - top_y) / tall)
        .min(310.0 / (heel + t).max(0.5))
        .min(470.0 / bw.max(0.5))
        .min(60.0);
    let bot_y = (top_y + tall * sc).min(690.0);
    let y_ftg = bot_y - tf * sc;
    let y_top = y_ftg - l * sc;
    let y_grade = y_ftg - hs * sc;
    let x0 = 160.0; // heel edge
    let xs = x0 + heel * sc; // soil face of stem
    let xi = xs + t * sc; // exposed face
    let xf1 = x0 + bw * sc; // toe edge
    let px = |inches: f64| inches / 12.0 * sc;

    // soil behind the wall (sloping) and in front of the toe
    let x_left = 40.0;
    let y_left = y_grade - (xs - x_left) * tb;
    s.poly(
        &[
            (xs, y_grade),
            (x_left, y_left.max(110.0)),
            (x_left, bot_y + 20.0),
            (x0, bot_y + 20.0),
            (x0, y_ftg),
            (xs, y_ftg),
        ],
        "soil",
    );
    s.line(xs, y_grade, x_left, y_left.max(110.0), "grade");
    s.rect(x0, bot_y, bw * sc + 40.0, 20.0, "soil");
    if cp.toe_soil > 0.0 {
        let y_ts = y_ftg - cp.toe_soil * sc;
        s.rect(xi, y_ts, (xf1 + 40.0 - xi).max(0.0), y_ftg - y_ts, "soil");
        s.rect(xf1, y_ftg, 40.0, tf * sc, "soil");
        s.line(xi, y_ts, xf1 + 40.0, y_ts, "grade");
    }
    s.text(x0 + 8.0, y_ftg - 30.0, "RETAINED SOIL", "ts", "start");
    s.text(
        x0 + 8.0,
        y_ftg - 14.0,
        &format!("γ = {} pcf, φ = {}°", trim(so.gamma), trim(so.phi)),
        "ts",
        "start",
    );
    if cp.slope > 0.0 {
        s.text(
            xs - 60.0,
            y_grade - (60.0) * tb + 22.0,
            &format!("β = {}°", trim(cp.slope)),
            "ts",
            "end",
        );
    }

    // concrete
    s.rect(x0, y_ftg, bw * sc, tf * sc, "conc");
    s.rect(xs, y_top, t * sc, l * sc, "conc");
    if cp.slab {
        let ts = px(ft.slab.max(4.0));
        let y_s = y_ftg - cp.toe_soil.max(0.0) * sc - ts;
        s.rect(xi, y_s, (xf1 + 40.0 - xi).max(0.0), ts, "slab");
        s.arrow(xf1 + 90.0, y_s + ts / 2.0, xi + 4.0, y_s + ts / 2.0, "load");
        s.text(
            xf1 + 96.0,
            y_s + ts / 2.0 - 4.0,
            "FLOOR SLAB",
            "ts",
            "start",
        );
        s.text(
            xf1 + 96.0,
            y_s + ts / 2.0 + 12.0,
            &format!("R = {} lb/ft", commas(c.r_slab, 0)),
            "ts",
            "start",
        );
    }
    if c.w_top > 0.0 || c.e_top > 0.0 {
        let ya = y_top - 16.0;
        let xm = (xs + xi) / 2.0;
        s.arrow(xm, ya, xm - 60.0, ya, "load");
        s.arrow(xm, ya, xm + 60.0, ya, "load");
        let mut parts = vec![];
        if c.w_top > 0.0 {
            parts.push(format!("W = {}", commas(c.w_top, 0)));
        }
        if c.e_top > 0.0 {
            parts.push(format!("E = {}", commas(c.e_top, 0)));
        }
        s.text(
            xm + 66.0,
            ya + 4.0,
            &format!("{} plf, BOTH WAYS (STRENGTH)", parts.join(", ")),
            "ts",
            "start",
        );
    }

    // reinforcement
    let one = crate::cantilever::single(inp);
    let x_out = xs + px(crate::cantilever::soil_layer_pos(inp));
    let x_in = xi - px(w.cover_inside + w.vert_inside.bar.dia() / 2.0);
    let y_bar_top = y_top + px(2.0);
    let y_fb = bot_y - px(ft.cover + ft.bars.bar.dia() / 2.0);
    let y_ft = y_ftg + px(ft.top_cover + ft.top_bars.bar.dia() / 2.0);
    let hook_len = px(12.0 * w.vert_outside.bar.dia()).max(10.0);
    s.polyline(
        &[
            (x_out, y_bar_top),
            (x_out, y_fb - 5.0),
            ((x_out + hook_len).min(xf1 - px(3.0)), y_fb - 5.0),
        ],
        "bar",
    );
    {
        let hk = crate::cantilever::hook_for(inp, w.vert_outside);
        s.vdim(
            x_out - 10.0,
            y_ftg,
            y_ftg + px(hk.ldh).min(tf * sc),
            "",
        );
    }
    if !one {
        s.polyline(
            &[
                (x_in, y_bar_top),
                (x_in, y_fb - 5.0),
                (
                    (x_in + px(12.0 * w.vert_inside.bar.dia())).min(xf1 - px(3.0)),
                    y_fb - 5.0,
                ),
            ],
            "bar",
        );
    }
    let nh = ((l * 12.0 - 6.0) / w.horiz.spacing).floor().max(0.0) as usize;
    let dot_r = (px(w.horiz.bar.dia()) / 2.0).max(1.8);
    for i in 0..=nh.min(400) {
        let y = y_ftg - px(3.0 + i as f64 * w.horiz.spacing);
        if y < y_top + 4.0 {
            break;
        }
        if one {
            // One layer, on the exposed-face side of the curtain.
            s.dot(x_out + dot_r + 2.5, y, dot_r);
        } else {
            s.dot(x_in - dot_r - 2.5, y, dot_r);
            s.dot(x_out + dot_r + 2.5, y, dot_r);
        }
    }
    s.line(x0 + px(3.0), y_fb, xf1 - px(3.0), y_fb, "bar");
    s.line(x0 + px(3.0), y_ft, xf1 - px(3.0), y_ft, "bar");
    let n_long = ft.long_count.clamp(0, 40) as usize;
    let n_bot = n_long.div_ceil(2);
    for (row, n, y) in [
        (
            0,
            n_bot,
            y_fb - px(ft.bars.bar.dia() / 2.0 + ft.long_bar.dia() / 2.0) - 2.0,
        ),
        (
            1,
            n_long - n_bot,
            y_ft + px(ft.top_bars.bar.dia() / 2.0 + ft.long_bar.dia() / 2.0) + 2.0,
        ),
    ] {
        let _ = row;
        for i in 0..n {
            let frac = if n > 1 {
                i as f64 / (n - 1) as f64
            } else {
                0.5
            };
            s.dot(
                x0 + px(5.0) + frac * (bw * sc - px(10.0)),
                y,
                (px(ft.long_bar.dia()) / 2.0).max(1.8),
            );
        }
    }

    // earth pressure on the virtual back (heel edge)
    let y_vb = y_ftg - c.h_heel * sc;
    let p_tot = c.p_virtual + c.p_virtual_q;
    if p_tot > 0.0 {
        let k = 100.0 / p_tot;
        let x_top = x0 - c.p_virtual_q * k;
        let x_bot = x0 - p_tot * k;
        s.poly(
            &[(x0, y_vb), (x_top, y_vb), (x_bot, bot_y), (x0, bot_y)],
            "press",
        );
        for i in 1..=6 {
            let f = i as f64 / 6.0;
            let y = y_vb + f * (bot_y - y_vb);
            let x = x_top + f * (x_bot - x_top);
            if x0 - x > 12.0 {
                s.arrow(x, y, x0 - 1.0, y, "parrow");
            }
        }
        // The soil on the other side pushes back, at the same scale.
        let m = crate::cantilever::Model::new(inp);
        if m.ho > 0.0 {
            let (p_b, y_b) = (m.kh_b * m.hb, y_ftg - m.ho * sc);
            s.poly(&[(xf1, y_b), (xf1 + p_b * k, bot_y), (xf1, bot_y)], "press");
            for i in 1..=6 {
                let f = i as f64 / 6.0;
                let y = y_b + f * (bot_y - y_b);
                if f * p_b * k > 12.0 {
                    s.arrow(xf1 + f * p_b * k, y, xf1 + 1.0, y, "parrow");
                }
            }
            s.text(xf1 + 4.0, bot_y + 40.0, &format!("{} psf", commas(p_b, 0)), "tblue", "start");
        }
        s.line(x0, y_vb - 10.0, x0, bot_y, "thin");
        s.vtext(x0 + 12.0, (y_vb + y_ftg) / 2.0, "VIRTUAL BACK", "ts");
        s.text(
            x_bot.max(40.0),
            bot_y + 40.0,
            &format!("{} psf", commas(p_tot, 0)),
            "tblue",
            "start",
        );
    }

    // loads on top of the wall
    let tops: Vec<LoadLine> = ld
        .entries()
        .into_iter()
        .filter(|l| l.place == LoadPlace::WallTop && l.value != 0.0)
        .collect();
    if !tops.is_empty() {
        let xc = (xs + xi) / 2.0 + px(cp.top_ecc);
        s.arrow(xc, y_top - 52.0, xc, y_top - 3.0, "load");
        for (i, line) in tops.iter().enumerate() {
            s.text(
                xc + 10.0,
                y_top - 22.0 - 16.0 * (tops.len() - 1 - i) as f64,
                &format!(
                    "{} ({}) = {} plf",
                    line.title,
                    line.kind.symbol(),
                    commas(line.value, 0)
                ),
                "ts",
                "start",
            );
        }
        if cp.top_ecc != 0.0 {
            s.text(
                xc + 10.0,
                y_top - 6.0,
                &format!("e = {} in.", trim(cp.top_ecc)),
                "ts",
                "start",
            );
        }
    }
    let surs: Vec<LoadLine> = ld
        .entries()
        .into_iter()
        .filter(|l| l.place == LoadPlace::Backfill && l.value != 0.0)
        .collect();
    if !surs.is_empty() {
        let yq = |x: f64| y_grade - (xs - x) * tb - 26.0;
        let (xa, xb) = (x_left + 20.0, xs - 8.0);
        s.line(xa, yq(xa), xb, yq(xb), "load");
        for j in 0..=5 {
            let x = xa + (xb - xa) * j as f64 / 5.0;
            s.arrow(x, yq(x), x, yq(x) + 22.0, "load");
        }
        for (i, line) in surs.iter().enumerate() {
            s.text(
                xa,
                yq(xa) - 8.0 - 16.0 * i as f64,
                &format!(
                    "{} ({}) q = {} psf",
                    line.title.to_uppercase(),
                    line.kind.symbol(),
                    trim(line.value)
                ),
                "ts",
                "start",
            );
        }
    }

    // callouts on the exposed side, kept short so they clear the diagrams
    let cx = xi + 58.0;
    let mid = (y_top + y_ftg) / 2.0;
    let bar = |l: &crate::rebar::Layer| format!("{} @ {}", l.bar.label(), trim(l.spacing));
    s.leader(
        cx,
        mid - 110.0,
        x_out,
        mid - 110.0,
        &format!(
            "{} {}",
            bar(&w.vert_outside),
            match w.curtain {
                crate::inputs::Curtain::Double => "SOIL FACE",
                crate::inputs::Curtain::SoilFace => "SINGLE CURTAIN, SOIL FACE",
                crate::inputs::Curtain::Center => "SINGLE CURTAIN, CENTERED",
            }
        ),
    );
    s.text(
        cx,
        mid - 94.0,
        &format!(
            "{} in. CLR, HOOKED — SEE HOOK DETAIL",
            trim(crate::cantilever::clear_covers(inp).0)
        ),
        "ts",
        "start",
    );
    if !one {
        s.leader(
            cx,
            mid - 58.0,
            x_in,
            mid - 58.0,
            &format!("{} EXPOSED FACE", bar(&w.vert_inside)),
        );
        s.text(
            cx,
            mid - 42.0,
            &format!("{} in. CLR", trim(w.cover_inside)),
            "ts",
            "start",
        );
    }
    s.leader(
        cx,
        mid - 6.0,
        if one {
            x_out + dot_r + 2.5
        } else {
            x_in - dot_r - 2.5
        },
        y_ftg - px(3.0 + (nh / 2) as f64 * w.horiz.spacing),
        &format!("{} HORIZ.{}", bar(&w.horiz), if one { "" } else { " E.F." }),
    );

    // dimensions
    s.vdim(xi + 22.0, y_top, y_ftg, &ft_in(l));
    s.line(xs, y_top - 64.0, xi, y_top - 64.0, "dim");
    s.line(xs, y_top - 70.0, xs, y_top - 58.0, "dim");
    s.line(xi, y_top - 70.0, xi, y_top - 58.0, "dim");
    s.text(
        xs - 8.0,
        y_top - 59.0,
        &format!("h = {}", ft_in(t)),
        "t",
        "end",
    );
    s.hdim(x0, xf1, bot_y + 70.0, &format!("B = {}", ft_in(bw)));
    s.hdim(x0, xs, bot_y + 98.0, &format!("HEEL {}", ft_in(heel)));
    if toe > 0.0 {
        s.hdim(xi, xf1, bot_y + 98.0, &format!("TOE {}", ft_in(toe)));
    }
    s.vdim(xf1 + 58.0, y_ftg, bot_y, &ft_in(tf));
    if (hs - l).abs() > 1e-6 || cp.slope > 0.0 {
        s.vdim(xs - 18.0, y_grade, y_ftg, &format!("Hₛ = {}", ft_in(hs)));
    }

    // bearing under the footing
    let qmax = r.q_heel.max(r.q_toe);
    if qmax > 0.0 {
        let k = 30.0 / qmax;
        let yb = bot_y + 128.0;
        s.poly(
            &[
                (x0, yb),
                (xf1, yb),
                (xf1, yb + r.q_toe * k),
                (x0, yb + r.q_heel * k),
            ],
            "press",
        );
        s.text(
            x0 - 6.0,
            yb + 14.0,
            &format!("{} psf", commas(r.q_heel, 0)),
            "tblue",
            "end",
        );
        s.text(
            xf1 + 6.0,
            yb + 14.0,
            &format!("{} psf", commas(r.q_toe, 0)),
            "tblue",
            "start",
        );
        s.text(
            x0,
            yb + 50.0,
            &format!("SERVICE BEARING (q_a = {} psf)", commas(so.q_allow, 0)),
            "ts",
            "start",
        );
    }
    // footing bars, listed under the bearing diagram
    let yl = bot_y + 200.0;
    s.text(48.0, yl, "FOOTING:", "tb", "start");
    s.text(
        140.0,
        yl,
        &format!(
            "{} TOP (HEEL), {} in. CLR — EXTEND PAST STEM INTO TOE",
            bar(&ft.top_bars),
            trim(ft.top_cover)
        ),
        "ts",
        "start",
    );
    s.text(
        140.0,
        yl + 18.0,
        &format!(
            "{} BOTTOM (TOE), {} in. CLR ;  ({}) {} LONGITUDINAL, SPLIT TOP AND BOTTOM",
            bar(&ft.bars),
            trim(ft.cover),
            n_long,
            ft.long_bar.label()
        ),
        "ts",
        "start",
    );

    // the hook that fixes the stem to the footing, enlarged
    {
        let y0 = bot_y + 226.0;
        hook_inset(
            &mut s,
            inp,
            w.vert_outside,
            crate::cantilever::soil_layer_pos(inp),
            if one { "SINGLE CURTAIN AT THE SOIL FACE" } else { "AT THE SOIL FACE" },
            &format!(
                "Soil face in tension at the base: stem moment M = {} kip-ft/ft (service).",
                commas(c.m_stem / 1000.0, 2)
            ),
            48.0,
            y0,
            904.0,
            (1114.0 - y0).max(150.0),
        );
    }

    // stem shear and moment
    let vmax = r.diagram.iter().map(|d| d.1.abs()).fold(1.0, f64::max);
    let mmax = r.diagram.iter().map(|d| d.2.abs()).fold(1.0, f64::max);
    let yy = |y: f64| y_ftg - y * sc;
    let (xv, xm) = (790.0, 880.0);
    let kv = 60.0 / vmax;
    let km = 70.0 / mmax;
    let mut pts = vec![(xv, yy(0.0))];
    pts.extend(r.diagram.iter().map(|d| (xv + d.1 * kv, yy(d.0))));
    pts.push((xv, yy(l)));
    s.poly(&pts, "vfill");
    s.line(xv, y_top - 8.0, xv, y_ftg + 8.0, "axis");
    s.text(xv, y_top - 34.0, "STEM SHEAR", "tb", "middle");
    s.text(xv, y_top - 17.0, "(service, lb/ft)", "ts", "middle");
    s.text(xv + 4.0, y_ftg + 24.0, &commas(c.v_stem, 0), "t", "start");
    let mut pts = vec![(xm, yy(0.0))];
    pts.extend(r.diagram.iter().map(|d| (xm + d.2.abs() * km, yy(d.0))));
    pts.push((xm, yy(l)));
    s.poly(&pts, "mfill");
    s.line(xm, y_top - 8.0, xm, y_ftg + 8.0, "axis");
    s.text(xm + 30.0, y_top - 34.0, "STEM MOMENT", "tb", "middle");
    s.text(
        xm + 30.0,
        y_top - 17.0,
        "(service, kip-ft/ft)",
        "ts",
        "middle",
    );
    s.text(
        xm + 4.0,
        y_ftg + 24.0,
        &commas(c.m_stem / 1000.0, 2),
        "t",
        "start",
    );
    s.text(W - 32.0, y_ftg + 42.0, "tension: soil face", "ts", "end");

    // stability box, in the right column under the diagrams (clear of the
    // footing bar list and the notes however tall the section is drawn)
    let bx = 706.0;
    let by = bot_y + 100.0;
    s.text(bx, by, "STABILITY (SERVICE)", "tb", "start");
    let ok = |v: f64, req: f64| if v >= req - 1e-9 { "OK" } else { "NG" };
    let sl_req = if cp.passive {
        cp.fs_sliding.max(crate::own::Vals::of(inp).fs_passive)
    } else {
        cp.fs_sliding
    };
    let (fs_ot, ot_req) = if c.fs_ot_min > 0.0 {
        (c.fs_ot_min, c.fs_ot_req)
    } else {
        (c.fs_overturning, cp.fs_overturning)
    };
    s.text(
        bx,
        by + 20.0,
        &format!(
            "Overturning FS = {} ≥ {}  {}",
            commas(fs_ot, 2),
            trim(ot_req),
            ok(fs_ot, ot_req)
        ),
        "ts",
        "start",
    );
    let sliding = if c.slab {
        format!("Sliding: held by slab, R = {} lb/ft", commas(c.r_slab, 0))
    } else {
        let (fs_sl, req) = if c.fs_sl_min > 0.0 {
            (c.fs_sl_min, c.fs_sl_req)
        } else {
            (c.fs_sliding, sl_req)
        };
        format!(
            "Sliding FS = {} ≥ {}  {}",
            commas(fs_sl, 2),
            trim(req),
            ok(fs_sl, req)
        )
    };
    s.text(bx, by + 38.0, &sliding, "ts", "start");
    s.text(
        bx,
        by + 56.0,
        &format!(
            "Pₐₕ = {}, P_q = {}{} lb/ft{}",
            commas(c.pah, 0),
            commas(c.pqh, 0),
            if c.pbh > 0.0 { format!(", other side −{}", commas(c.pbh, 0)) } else { String::new() },
            if c.delta_pah > 0.0 {
                format!("; ΔP_AE = {} at 0.6H′", commas(c.delta_pah, 0))
            } else {
                String::new()
            }
        ),
        "ts",
        "start",
    );
    s.text(
        bx,
        by + 74.0,
        &format!("on H′ = {}", ft_in(c.h_virtual)),
        "ts",
        "start",
    );
    s.text(
        bx,
        by + 92.0,
        &format!("Stem top Δ ≈ {} in. (bending)", commas(c.defl_top, 2)),
        "ts",
        "start",
    );

    // notes and title block
    let ny = 1150.0;
    s.line(24.0, ny - 22.0, W - 24.0, ny - 22.0, "thin");
    let lateral = match so.lateral {
        LateralMode::AtRest => format!("at-rest, K₀ = {}", commas(r.k, 3)),
        LateralMode::Active => format!("Rankine active, Kₐ = {}", commas(r.k, 3)),
        LateralMode::EquivalentFluid => format!("equivalent fluid {} pcf", trim(so.efp)),
        LateralMode::IbcTable => format!("IBC Table 1610.1, {} pcf", trim(inp.fluid_pcf())),
    };
    let notes = [
        format!("1. Concrete f′c = {} psi normalweight; reinforcement f_y = {} ksi.", commas(w.fc, 0), trim(w.fy / 1000.0)),
        format!("2. Soil: {} — {}; allowable bearing {} psf.", so.description, lateral, commas(so.q_allow, 0)),
        if c.delta_pah > 0.0 {
            format!(
                "3. Drained backfill assumed: provide weep holes or a drain. Seismic earth-pressure increment ΔP_AE = {} lb/ft at 0.6H′ included in seismic combinations.",
                commas(c.delta_pah, 0)
            )
        } else {
            "3. Drained backfill assumed: provide weep holes or a drain. No hydrostatic pressure included.".to_string()
        },
        "4. Provide vertical contraction joints in the stem. Footing top bars extend past the stem into the toe.".to_string(),
        "5. Design per ACI 318-19; earth pressure, stability and bearing per Bowles, 5th ed.".to_string(),
    ];
    let mut notes = notes.to_vec();
    if cp.slab {
        notes.push("6. Place the floor slab against the stem before backfilling, or brace the wall until it is in.".to_string());
    }
    for (i, n) in notes.iter().enumerate() {
        s.text(48.0, ny + i as f64 * 19.0, n, "ts", "start");
    }
    let tx = 700.0;
    s.rect(
        tx,
        ny - 22.0,
        W - 24.0 - tx,
        H - 24.0 - (ny - 22.0),
        "border",
    );
    s.text(
        tx + 12.0,
        ny,
        if inp.meta.project.is_empty() {
            "Untitled project"
        } else {
            &inp.meta.project
        },
        "tb",
        "start",
    );
    s.text(
        tx + 12.0,
        ny + 22.0,
        &format!("By: {}", inp.meta.engineer),
        "ts",
        "start",
    );
    s.text(
        tx + 12.0,
        ny + 40.0,
        &format!("Date: {}", inp.meta.date),
        "ts",
        "start",
    );
    s.text(
        tx + 12.0,
        ny + 58.0,
        &format!("Sheet: {}", inp.meta.sheet),
        "ts",
        "start",
    );
    let failing = r
        .steps
        .iter()
        .filter(|st| st.check.as_ref().map(|c| !c.ok).unwrap_or(false))
        .count();
    if r.all_ok {
        s.text(tx + 12.0, ny + 84.0, "ALL CHECKS PASS", "pass", "start");
    } else {
        s.text(
            tx + 12.0,
            ny + 84.0,
            &format!("{} CHECK(S) NOT SATISFIED", failing.max(1)),
            "fail",
            "start",
        );
    }
    s.0.push_str("</svg>");
    s.0
}

const LOADS_W: f64 = 1000.0;
const LOADS_H: f64 = 900.0;

const LOADS_STYLE: &str = r#"
.k-D{stroke:#3a3a3a;fill:#3a3a3a}
.k-L{stroke:#1f4e79;fill:#1f4e79}
.k-Lr{stroke:#2f7a3a;fill:#2f7a3a}
.k-S{stroke:#6a3d9a;fill:#6a3d9a}
.k-E{stroke:#a13d2d;fill:#a13d2d}
.karrow{stroke-width:1.8;fill:none}
.tk{font:bold 12px Arial,Helvetica,sans-serif;fill:#fff}
.press2{fill:#e7d9bd;fill-opacity:.8;stroke:#8a5a12;stroke-width:1.2}
"#;

/// Section of the solved wall with every load called out by title and class.
pub fn loads_svg(inp: &Inputs, r: &Results) -> String {
    let (w, ft, so, ld) = (&inp.wall, &inp.footing, &inp.soil, &inp.loads);
    let mut s = Svg(String::with_capacity(16_000));
    let _ = write!(
        s.0,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {LOADS_W} {LOADS_H}" class="loads-svg" role="img" aria-label="Loads on the wall"><defs><style>{STYLE}{LOADS_STYLE}</style><marker id="ah" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,1 L10,5 L0,9 z" fill="context-stroke"/></marker><pattern id="soil" width="16" height="16" patternUnits="userSpaceOnUse" patternTransform="rotate(35)"><line x1="0" y1="0" x2="0" y2="16" stroke="#8a8272" stroke-width="1"/><circle cx="8" cy="8" r="1" fill="#8a8272"/></pattern></defs>"##
    );
    s.rect(0.0, 0.0, LOADS_W, LOADS_H, "sheet");
    s.text(
        32.0,
        40.0,
        "LOADS ON THE WALL — BY TITLE AND KIND",
        "th",
        "start",
    );
    let seismic_line = if r.delta_pah > 0.0 {
        format!(
            " Service values on a 1 ft strip. Seismic earth-pressure increment ΔP_AE = {} lb/ft (E) at {} above the pressure base is drawn for the seismic combinations.",
            commas(r.delta_pah, 0),
            ft_in(r.delta_arm)
        )
    } else if so.seismic == crate::SeismicMethod::IncludedInReport {
        " Service values on a 1 ft strip. Seismic earth pressure is included in the reported lateral pressure (no separate ΔP_AE).".to_string()
    } else {
        " Service values on a 1 ft strip. Section drawn to scale with the sizes chosen by the designer.".to_string()
    };
    s.text(32.0, 62.0, &seismic_line, "ts", "start");
    // legend
    let mut lx = 32.0;
    for k in LoadKind::ALL {
        tag(&mut s, lx, 86.0, k);
        s.text(lx + 34.0, 90.0, k.name(), "ts", "start");
        lx += 120.0;
    }
    // Earthquake class for the seismic earth-pressure increment (not a LoadKind line).
    if r.delta_pah > 0.0 {
        let _ = write!(
            s.0,
            r#"<rect x="{lx:.1}" y="78.0" width="28" height="16" rx="3" class="k-E"/>"#
        );
        s.text(lx + 14.0, 90.5, "E", "tk", "middle");
        s.text(lx + 34.0, 90.0, "Seismic earth (ΔP_AE)", "ts", "start");
    }

    if r.steps.is_empty() {
        s.text(
            LOADS_W / 2.0,
            LOADS_H / 2.0,
            "Enter valid inputs to draw the loads.",
            "tb",
            "middle",
        );
        s.0.push_str("</svg>");
        return s.0;
    }

    let lc = w.height;
    let hs = w.backfill.clamp(0.0, lc);
    let h_ft = w.thickness / 12.0;
    let tf = ft.thickness / 12.0;
    let heel = (ft.heel / 12.0).max(0.0);
    let bw = ft.width;
    let bot_y = 740.0;
    let sc = ((bot_y - 270.0) / (lc + tf))
        .min(300.0 / bw.max(h_ft + heel))
        .min(40.0);
    let y_ftg_top = bot_y - tf * sc;
    let y_top = y_ftg_top - lc * sc;
    let y_grade = y_ftg_top - hs * sc;
    let xs = 440.0;
    let xi = xs + h_ft * sc;
    let xf0 = xs - heel * sc;
    let xf1 = xf0 + bw * sc;
    let soil_left = 150.0;

    // soil, concrete, slab and diaphragm
    s.rect(
        soil_left,
        y_grade,
        xs - soil_left,
        y_ftg_top - y_grade,
        "soil",
    );
    s.rect(
        soil_left,
        y_ftg_top,
        (xf0 - soil_left).max(0.0),
        tf * sc,
        "soil",
    );
    s.line(soil_left, y_grade, xs, y_grade, "grade");
    s.rect(xf0, y_ftg_top, bw * sc, tf * sc, "conc");
    s.rect(xs, y_top, h_ft * sc, lc * sc, "conc");
    let cant = inp.kind == WallType::Cantilever;
    let slab = if cant {
        0.0
    } else {
        (ft.slab / 12.0 * sc).max(3.0)
    };
    if cant {
        if inp.cant.toe_soil > 0.0 {
            let y_ts = y_ftg_top - inp.cant.toe_soil * sc;
            s.rect(
                xi,
                y_ts,
                (xf1 + 30.0 - xi).max(0.0),
                y_ftg_top - y_ts,
                "soil",
            );
            s.line(xi, y_ts, xf1 + 30.0, y_ts, "grade");
        }
        if inp.cant.slab {
            let ts = (ft.slab.max(4.0) / 12.0 * sc).max(3.0);
            let y_s = y_ftg_top - inp.cant.toe_soil.max(0.0) * sc - ts;
            s.rect(xi, y_s, (xf1 + 30.0 - xi).max(0.0), ts, "slab");
            if let Some(c) = &r.cant {
                s.arrow(xf1 + 70.0, y_s + ts / 2.0, xi + 3.0, y_s + ts / 2.0, "load");
                s.text(
                    xf1 + 76.0,
                    y_s + ts / 2.0 + 4.0,
                    &format!("Slab reaction R = {} lb/ft", commas(c.r_slab, 0)),
                    "ts",
                    "start",
                );
            }
        }
    } else {
        s.rect(xi, y_ftg_top - slab, 150.0, slab, "slab");
        s.rect(xi, y_top, 150.0, (8.0 / 12.0 * sc).max(6.0), "slab");
    }

    // self-weight, drawn as dead load
    let w_wall = w.gamma_c * h_ft * lc;
    let w_ftg = w.gamma_c * tf * bw;
    tag(
        &mut s,
        xi + 160.0,
        (y_top + y_ftg_top) / 2.0 - 4.0,
        LoadKind::Dead,
    );
    s.text(
        xi + 194.0,
        (y_top + y_ftg_top) / 2.0,
        &format!("Wall self-weight = {} lb/ft", commas(w_wall, 0)),
        "ts",
        "start",
    );
    tag(
        &mut s,
        xf1 + 12.0,
        bot_y - tf * sc / 2.0 - 4.0,
        LoadKind::Dead,
    );
    s.text(
        xf1 + 46.0,
        bot_y - tf * sc / 2.0,
        &format!("Footing self-weight = {} lb/ft", commas(w_ftg, 0)),
        "ts",
        "start",
    );

    // loads on top of the wall: one arrow and one label per line
    let tops: Vec<LoadLine> = ld
        .entries()
        .into_iter()
        .filter(|l| l.place == LoadPlace::WallTop)
        .collect();
    let xc = (xs + xi) / 2.0;
    if !tops.is_empty() {
        let n = tops.len() as f64;
        // Labels stack upward from the wall top and stop short of the legend at y ≈ 100.
        let step = ((y_top - 56.0 - 112.0) / (n - 1.0).max(1.0)).clamp(10.0, 20.0);
        for (i, l) in tops.iter().enumerate() {
            let x = xc + (i as f64 - (n - 1.0) / 2.0) * 5.0;
            s.arrow(
                x,
                y_top - 46.0,
                x,
                y_top - 3.0,
                &format!("karrow k-{}", l.kind.symbol()),
            );
            let y = y_top - 56.0 - step * (n - 1.0 - i as f64);
            tag(&mut s, xi + 30.0, y - 4.0, l.kind);
            s.text(
                xi + 64.0,
                y,
                &format!("{} = {} plf", label(&l.title), commas(l.value, 0)),
                "t",
                "start",
            );
        }
    }
    let top_totals: Vec<String> = LoadKind::ALL
        .iter()
        .filter(|&&k| ld.total(LoadPlace::WallTop, k) != 0.0)
        .map(|&k| {
            format!(
                "{} {}",
                k.symbol(),
                commas(ld.total(LoadPlace::WallTop, k), 0)
            )
        })
        .collect();
    if !top_totals.is_empty() {
        s.text(
            xi + 30.0,
            y_top - 22.0,
            &format!("Σ on wall: {} plf", top_totals.join(" + ")),
            "ts",
            "start",
        );
    }

    // horizontal load at the top of a cantilever stem, both ways
    if let Some(c) = r
        .cant
        .as_ref()
        .filter(|c| cant && (c.w_top > 0.0 || c.e_top > 0.0))
    {
        let ya = y_top + 10.0;
        s.arrow(xs - 70.0, ya, xs - 2.0, ya, "load");
        s.arrow(xi + 70.0, ya + 14.0, xi + 2.0, ya + 14.0, "load");
        let mut parts = vec![];
        if c.w_top > 0.0 {
            parts.push(format!("W = {}", commas(c.w_top, 0)));
        }
        if c.e_top > 0.0 {
            parts.push(format!("E = {}", commas(c.e_top, 0)));
        }
        s.text(
            xi + 76.0,
            ya + 18.0,
            &format!("{} plf at the top (strength), either way", parts.join(", ")),
            "ts",
            "start",
        );
    }

    // backfill surcharges, one row of arrows per line
    let surs: Vec<LoadLine> = ld
        .entries()
        .into_iter()
        .filter(|l| l.place == LoadPlace::Backfill)
        .collect();
    for (i, l) in surs.iter().enumerate() {
        let y0 = y_grade - 24.0 - 34.0 * i as f64;
        let cls = format!("karrow k-{}", l.kind.symbol());
        s.line(soil_left + 10.0, y0, xs - 8.0, y0, &cls);
        for j in 0..=5 {
            let x = soil_left + 10.0 + (xs - 18.0 - soil_left) * j as f64 / 5.0;
            s.arrow(x, y0, x, y0 + 20.0, &cls);
        }
        tag(&mut s, soil_left + 10.0, y0 - 14.0, l.kind);
        s.text(
            soil_left + 44.0,
            y0 - 10.0,
            &format!("{} q = {} psf", label(&l.title), commas(l.value, 0)),
            "ts",
            "start",
        );
    }

    // lateral pressure on the soil face: soil triangle plus surcharge block
    let p_tot = r.p_soil + r.p_sur;
    if p_tot > 0.0 && hs > 0.0 {
        let k = 120.0 / p_tot;
        let xq = xs - r.p_sur * k;
        if r.p_sur > 0.0 {
            s.poly(
                &[
                    (xs, y_grade),
                    (xq, y_grade),
                    (xq, y_ftg_top),
                    (xs, y_ftg_top),
                ],
                "press2",
            );
        }
        let x_base = xq - r.p_soil * k;
        let m = crate::cantilever::Model::new(inp);
        if cant && m.ho > 0.0 {
            let p_b = m.kh_b * m.ho;
            s.poly(&[(xi, y_ftg_top - m.ho * sc), (xi + p_b * k, y_ftg_top), (xi, y_ftg_top)], "press");
            s.text(xi + p_b * k + 6.0, y_ftg_top - 6.0, &format!("other side K γ hₛ = {} psf", commas(p_b, 0)), "tblue", "start");
        }
        s.poly(
            &[(xq, y_grade), (x_base, y_ftg_top), (xq, y_ftg_top)],
            "press",
        );
        s.text(
            x_base - 6.0,
            y_ftg_top - 22.0,
            &format!("soil K γ Hₛ = {} psf", commas(r.p_soil, 0)),
            "tblue",
            "end",
        );
        if r.p_sur > 0.0 {
            s.text(
                x_base - 6.0,
                y_ftg_top - 6.0,
                &format!("+ surcharge K q = {} psf", commas(r.p_sur, 1)),
                "ts",
                "end",
            );
        }
    }

    // Seismic earth-pressure increment ΔP_AE as a point load at its resultant height.
    // For a cantilever the arm is from the bottom of the footing (virtual back);
    // for a basement wall it is from the top of footing (stem base).
    if r.delta_pah > 0.0 {
        let y_base = if cant { bot_y } else { y_ftg_top };
        let ya = (y_base - r.delta_arm * sc).clamp(y_top + 8.0, y_ftg_top - 4.0);
        s.arrow(xs - 90.0, ya, xs - 2.0, ya, "karrow k-E");
        let _ = write!(
            s.0,
            r#"<rect x="{:.1}" y="{:.1}" width="28" height="16" rx="3" class="k-E"/>"#,
            soil_left + 10.0,
            ya - 8.0
        );
        s.text(soil_left + 24.0, ya + 4.5, "E", "tk", "middle");
        s.text(
            soil_left + 44.0,
            ya + 4.0,
            &format!(
                "ΔP_AE = {} lb/ft at {} (seismic earth pressure)",
                commas(r.delta_pah, 0),
                ft_in(r.delta_arm)
            ),
            "ts",
            "start",
        );
    }

    // solved sizes
    s.vdim(
        xi + 18.0,
        y_top,
        y_ftg_top,
        &format!("{} = {}", if cant { "stem" } else { "ℓc" }, ft_in(lc)),
    );
    if cant && inp.cant.slope > 0.0 {
        s.text(
            soil_left + 6.0,
            y_grade + 18.0,
            &format!(
                "Backfill slopes up at β = {}° (drawn level)",
                trim(inp.cant.slope)
            ),
            "ts",
            "start",
        );
    }
    s.hdim(xf0, xf1, bot_y + 30.0, &format!("B = {}", ft_in(bw)));
    if heel > 0.0 {
        s.hdim(
            xf0,
            xs,
            bot_y + 56.0,
            &format!(
                "{} {}",
                ft_in(heel),
                if cant { "heel" } else { "soil side" }
            ),
        );
    }
    s.vdim(xf0 - 16.0, y_ftg_top, bot_y, &ft_in(tf));
    if (hs - lc).abs() > 1e-6 {
        s.vdim(
            soil_left - 16.0,
            y_grade,
            y_ftg_top,
            &format!("Hₛ = {}", ft_in(hs)),
        );
    }
    let y_lab = if cant {
        y_ftg_top - inp.cant.toe_soil.max(0.0) * sc - 10.0
    } else {
        y_ftg_top - slab
    };
    s.text(
        xi + 30.0,
        y_lab - 46.0,
        &format!(
            "{} h = {} in.",
            if cant { "STEM" } else { "WALL" },
            trim(w.thickness)
        ),
        "tb",
        "start",
    );
    if cant {
        s.text(
            xi + 30.0,
            y_lab - 28.0,
            &if crate::cantilever::single(inp) {
                format!(
                    "{}: {} ;  horiz. {}",
                    w.curtain.name(),
                    w.vert_outside.label(),
                    w.horiz.label()
                )
            } else {
                format!(
                    "Soil face {} ;  exposed face {} ;  horiz. {} E.F.",
                    w.vert_outside.label(),
                    w.vert_inside.label(),
                    w.horiz.label()
                )
            },
            "ts",
            "start",
        );
        s.text(
            xi + 30.0,
            y_lab - 12.0,
            &format!(
                "Footing {} × {} in., bottom {}, top {}",
                ft_in(bw),
                trim(ft.thickness),
                ft.bars.label(),
                ft.top_bars.label()
            ),
            "ts",
            "start",
        );
    } else {
        s.text(
            xi + 30.0,
            y_lab - 28.0,
            &if crate::cantilever::single(inp) {
                format!("{}: {} ;  horiz. {}", w.curtain.name(), w.vert_outside.label(), w.horiz.label())
            } else {
                format!(
                    "Inside {} ;  soil face {} ;  horiz. {} E.F.",
                    w.vert_inside.label(),
                    w.vert_outside.label(),
                    w.horiz.label()
                )
            },
            "ts",
            "start",
        );
        s.text(
            xi + 30.0,
            y_lab - 12.0,
            &format!(
                "Footing {} × {} in., bottom {}",
                ft_in(bw),
                trim(ft.thickness),
                ft.bars.label()
            ),
            "ts",
            "start",
        );
    }

    // service bearing under the footing
    let qmax = r.q_heel.max(r.q_toe);
    if qmax > 0.0 {
        let k = 24.0 / qmax;
        let yb = bot_y + 82.0;
        s.poly(
            &[
                (xf0, yb),
                (xf1, yb),
                (xf1, yb + r.q_toe * k),
                (xf0, yb + r.q_heel * k),
            ],
            "press",
        );
        s.text(
            xf0 - 6.0,
            yb + 14.0,
            &format!("{} psf", commas(r.q_heel, 0)),
            "tblue",
            "end",
        );
        s.text(
            xf1 + 6.0,
            yb + 14.0,
            &format!(
                "{} psf  service bearing, q_a = {} psf",
                commas(r.q_toe, 0),
                commas(so.q_allow, 0)
            ),
            "tblue",
            "start",
        );
    }
    s.0.push_str("</svg>");
    s.0
}

/// Coloured class badge, 28 × 16, with its top-left corner at (x, y − 8).
fn tag(s: &mut Svg, x: f64, y: f64, k: LoadKind) {
    let _ = write!(
        s.0,
        r#"<rect x="{x:.1}" y="{:.1}" width="28" height="16" rx="3" class="k-{}"/>"#,
        y - 8.0,
        k.symbol()
    );
    s.text(x + 14.0, y + 4.5, k.symbol(), "tk", "middle");
}

fn label(title: &str) -> String {
    let t = title.trim();
    if t.is_empty() {
        "Untitled load".into()
    } else {
        t.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::analyze;

    #[test]
    fn loads_sheet_names_every_line() {
        let mut i = Inputs::default();
        i.loads.lines.push(LoadLine::new(
            "Roof snow",
            LoadKind::Snow,
            LoadPlace::WallTop,
            300.0,
        ));
        i.loads.lines.push(LoadLine::new(
            "Driveway <A&B>",
            LoadKind::Live,
            LoadPlace::Backfill,
            100.0,
        ));
        let r = analyze(&i);
        let svg = loads_svg(&i, &r);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        for t in [
            "Dead load on top of wall = 516 plf",
            "Roof snow = 300 plf",
            "Driveway &lt;A&amp;B&gt; q = 100 psf",
            "Σ on wall: D 516 + L 480 + S 300 plf",
        ] {
            assert!(svg.contains(t), "missing {t}");
        }
        assert!(!svg.contains("NaN") && !svg.contains("\"inf"));
    }

    #[test]
    fn loads_sheet_shows_seismic_earth_pressure() {
        use crate::inputs::SeismicMethod;
        let mut i = Inputs::cantilever_example();
        i.soil.seismic = SeismicMethod::SeedWhitman;
        i.soil.kh = 0.2;
        let r = analyze(&i);
        assert!(r.delta_pah > 0.0);
        let svg = loads_svg(&i, &r);
        assert!(svg.contains("ΔP_AE"), "missing ΔP_AE label");
        assert!(svg.contains("k-E"), "missing seismic class");
        assert!(
            svg.contains("seismic earth pressure"),
            "missing seismic note in header or callout"
        );
        assert!(!svg.contains("NaN") && !svg.contains("\"inf"));
    }

    #[test]
    fn svg_is_well_formed_enough() {
        let i = Inputs::default();
        let r = analyze(&i);
        let svg = detail_svg(&i, &r);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains("R_top = 3,420 lb/ft"));
        assert!(!svg.contains("NaN") && !svg.contains("\"inf"));
        assert_eq!(ft_in(18.0), "18'-0\"");
        assert_eq!(ft_in(1.0), "1'-0\"");
        assert_eq!(ft_in(0.5), "6\"");
    }

    #[test]
    fn fixed_base_is_drawn() {
        let mut i = Inputs::default();
        i.wall.base = BaseFixity::Fixed;
        let r = analyze(&i);
        let svg = detail_svg(&i, &r);
        assert!(svg.contains("FIXED BASE: M_b = 24.14 kip-ft/ft"));
        assert!(svg.contains("R_top = 2,079 lb/ft"));
        assert!(!svg.contains("NaN") && !svg.contains("\"inf"));
        assert!(
            !detail_svg(&Inputs::default(), &analyze(&Inputs::default())).contains("FIXED BASE")
        );
    }

    /// The hook that fixes the wall to the footing is drawn enlarged with
    /// ℓ_dh required and provided, on the fixed-base and cantilever sheets.
    #[test]
    fn base_hook_detail_shows_development_length() {
        let mut i = Inputs::default();
        i.wall.base = BaseFixity::Fixed;
        let d = crate::design::solve(&i).inputs;
        let r = analyze(&d);
        let svg = detail_svg(&d, &r);
        let hooked = d.wall.base_bars.unwrap_or(d.wall.vert_outside);
        let hk = crate::cantilever::hook_for(&d, hooked);
        assert!(svg.contains("HOOK AT BASE OF WALL"));
        assert!(svg.contains(&format!("ℓdh {}&quot;", commas(hk.ldh, 1))));
        assert!(svg.contains(&format!("prov. {}&quot;", commas(hk.avail, 1))));
        assert!(svg.contains("25.4.3.1"));
        assert!(!svg.contains("NaN"));
        // A pinned base has no fixing moment, so no hook detail.
        assert!(!detail_svg(&Inputs::default(), &analyze(&Inputs::default()))
            .contains("HOOK AT BASE OF WALL"));
        // Cantilever: always.
        for h in [6.0, 12.0, 18.0] {
            let mut c = Inputs::cantilever_example();
            c.wall.height = h;
            c.wall.backfill = h;
            let c = crate::design::solve(&c).inputs;
            let svg = detail_svg(&c, &analyze(&c));
            assert!(svg.contains("HOOK AT BASE OF WALL") && svg.contains("SEE HOOK DETAIL"));
            assert!(!svg.contains("NaN"));
        }
    }

    #[test]
    fn escapes_user_text() {
        let mut i = Inputs::default();
        i.meta.project = "A <b> & \"C\"".into();
        let r = analyze(&i);
        let svg = detail_svg(&i, &r);
        assert!(svg.contains("A &lt;b&gt; &amp; &quot;C&quot;"));
    }

    /// The drawings used to show each line's first `value` after the load
    /// list was edited, which is 0.
    #[test]
    fn the_drawings_show_the_loads_by_type() {
        use ses_calc::loads::CaseAmount;
        let mut i = Inputs::default();
        let mut wall = LoadLine::new("Roof", LoadKind::Dead, LoadPlace::WallTop, 0.0);
        wall.cases = vec![CaseAmount::new("dead", 1234.0, "plf"), CaseAmount::new("snow", 2345.0, "plf")];
        let mut soil = LoadLine::new("Drive", LoadKind::Dead, LoadPlace::Backfill, 0.0);
        soil.cases = vec![CaseAmount::new("live", 77.0, "psf")];
        i.loads.lines = vec![wall, soil];
        let r = analyze(&i);
        for svg in [detail_svg(&i, &r), loads_svg(&i, &r)] {
            assert!(svg.contains("1,234 plf") && svg.contains("2,345 plf"), "top loads");
            assert!(svg.contains("77 psf"), "surcharge");
        }
        let pod = format!("{:?}", crate::describe::sketch(&i));
        assert!(pod.contains("3579 plf") && pod.contains("77 psf"), "{pod}");
    }
}
