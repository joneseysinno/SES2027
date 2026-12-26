//! The detailed result level of the retaining wall: every step of the sheet
//! with the free body it is worked from (ADR 0087).
//!
//! - The whole wall (stem, footing and, for a cantilever, the soil over the
//!   heel) cut free from the ground: the service case of the stability or
//!   bearing check, from [`crate::fbd::fbd`], so the picture, the force table
//!   and the sheet agree.
//! - The stem: a cantilever fixed in the footing, or a basement wall held by
//!   the floor and the slab, with the earth pressure as line loads and its
//!   shear and moment drawn along it.
//! - The toe and the heel (interior and soil-side projections) cut at the
//!   face of the stem, with the factored bearing pressure under them.
//!
//! Coordinates follow the sheet's free body: x from the toe (interior) edge
//! toward the backfill, y up from the bottom of the footing, ft. Soil pushes
//! toward −x.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{Diagram, FreeBody, Role, num};
use ses_calc::sketch::Fill;
use ses_calc::work::{StepCheck, Work, WorkStep};

use crate::calc::{Bearing, Combo, Group, Results, footing_service, footing_strength};
use crate::cantilever::{self, Lat, Model};
use crate::fbd::{Dir, fbd};
use crate::inputs::{Inputs, LoadPlace, WallType};
use crate::RetainingWallResult;

pub fn work(_input: &Value, outcome: &Outcome) -> Work {
    match serde_json::from_value::<RetainingWallResult>(outcome.result.clone()) {
        Ok(r) => work_of(&r.wall, &r.sheet),
        Err(_) => Work::default(),
    }
}

/// The sheet's steps under their group titles, each with its pictures.
pub fn work_of(inp: &Inputs, r: &Results) -> Work {
    let mut w = Work {
        steps: r.steps.iter().map(|s| step(s, r.kind)).collect(),
        ..Default::default()
    };
    if r.steps.is_empty() {
        return w;
    }
    let views = crate::describe::views(inp);
    let view = |id: &str| views.iter().find(|v| v.id == id).cloned();
    let whole = whole_body(inp, r);
    let cant = inp.kind == WallType::Cantilever;
    let stems = if cant { CantStem::new(inp) } else { None };
    let feet = Footings::new(inp, r);
    for (k, s) in r.steps.iter().enumerate() {
        let n = w.steps[k].number(k);
        let t = s.title.as_str();
        let add_view = |w: &mut Work, id: &str| {
            if let Some(v) = view(id) {
                w.add_view(&n, v);
            }
        };
        match s.group {
            Group::Soil | Group::Loads => {
                if t.to_ascii_lowercase().contains("seismic") {
                    add_view(&mut w, "seismic");
                } else {
                    add_view(&mut w, "pressure");
                }
                if let Some(b) = &whole {
                    w.add_body(&n, b.clone());
                }
            }
            Group::Stability => {
                if let Some(b) = &whole {
                    w.add_body(&n, b.clone());
                }
                if t.to_ascii_lowercase().contains("seismic") {
                    add_view(&mut w, "seismic");
                }
            }
            Group::Analysis => match &stems {
                Some(st) => w.add_body(&n, st.service.clone()),
                None => w.add_body(&n, propped_stem(inp, r)),
            },
            Group::WallFlexure | Group::WallShear => match &stems {
                Some(st) => {
                    if t.starts_with("Service deflection") {
                        w.add_body(&n, st.service.clone());
                    } else if s.group == Group::WallShear {
                        w.add_body(&n, st.shear.clone());
                    } else {
                        w.add_body(&n, st.flexure.clone());
                        if let Some(b) = &st.front {
                            w.add_body(&n, b.clone());
                        }
                    }
                }
                None => {
                    w.add_body(&n, propped_stem(inp, r));
                    if s.group == Group::WallFlexure && t.contains("slender") {
                        add_view(&mut w, "supports");
                    }
                }
            },
            Group::WallDetailing => {
                if t.starts_with("Development") || t.starts_with("Lap splice") {
                    add_view(&mut w, "section");
                } else {
                    add_view(&mut w, "bars");
                    add_view(&mut w, "section");
                }
            }
            Group::Footing => {
                let lower = t.to_ascii_lowercase();
                let toe = lower.contains("toe") || lower.contains("interior projection");
                let heel = lower.contains("heel") || lower.contains("soil-side projection");
                let shear = lower.contains("shear");
                if lower.starts_with("service vertical") || lower.starts_with("soil bearing") {
                    if let Some(b) = &whole {
                        w.add_body(&n, b.clone());
                    }
                } else if lower.starts_with("factored bearing") {
                    for b in [&feet.toe_m, &feet.heel_m].into_iter().flatten() {
                        w.add_body(&n, b.clone());
                    }
                } else if toe {
                    if let Some(b) = if shear { &feet.toe_v } else { &feet.toe_m } {
                        w.add_body(&n, b.clone());
                    }
                } else if heel {
                    if let Some(b) = if shear { &feet.heel_v } else { &feet.heel_m } {
                        w.add_body(&n, b.clone());
                    }
                }
                if w.figures_for(&n).next().is_none() {
                    add_view(&mut w, "section");
                }
            }
        }
        if w.figures_for(&n).next().is_none() {
            add_view(&mut w, "section");
        }
    }
    w.key = key(inp, r);
    w.basis = crate::opened::basis(inp);
    w.checks = crate::opened::checks(inp, r);
    w.tables = crate::opened::tables(inp, r, &w.steps);
    w.passes_on = Some(crate::opened::passes_on(inp, r));
    w.diagram = w.figures.iter().find(|f| f.body.as_ref().is_some_and(|b| b.id == "stem-propped" || b.id == "stem-service")).map(|f| f.view.clone());
    w.second = crate::opened::second(inp, r);
    w
}

/// One sheet step in the shared shape. A detailing step whose answer is its
/// check prints the check as the answer.
fn step(s: &crate::calc::Step, kind: WallType) -> WorkStep {
    let result = if s.result.trim().is_empty() {
        s.check.as_ref().map(|c| c.text.clone()).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "See the note.".into())
    } else {
        s.result.clone()
    };
    WorkStep {
        n: s.n.clone(),
        group: s.group.title_for(kind),
        title: s.title.clone(),
        formula: s.formula.clone(),
        subst: s.subst.clone(),
        result,
        refs: s
            .refs
            .iter()
            .map(|c| {
                let q = if c.confirm { " (?)" } else { "" };
                format!("{} {} — {}{q}", c.source.short(), c.loc, c.title)
            })
            .collect(),
        check: s.check.as_ref().map(|c| StepCheck { ok: c.ok, text: c.text.clone(), ratio: c.ratio }),
        note: s.note.clone(),
    }
}

fn key(inp: &Inputs, r: &Results) -> Vec<(String, String)> {
    let (wl, ft) = (&inp.wall, &inp.footing);
    let mut k = vec![
        ("Wall".to_string(), format!("{} ft high, {} in. stem", num(wl.height), num(wl.thickness))),
        (if crate::cantilever::single(inp) && wl.curtain == crate::inputs::Curtain::Center { "Stem bars, centered" } else { "Stem bars, soil face" }.to_string(), wl.vert_outside.label()),
        ("Footing".to_string(), format!("{} ft wide × {} in.", num(ft.width), num(ft.thickness))),
        ("Footing bars".to_string(), ft.bars.label()),
    ];
    // Next to no net push: the safety factor is only a very large number.
    let fs = |v: f64, needs: f64| format!("{}{} (needs {})", if v >= crate::cantilever::FS_MOST { "over " } else { "" }, num(v), num(needs));
    if let Some(c) = &r.cant {
        k.push(("Overturning FS".into(), fs(c.fs_ot_min, c.fs_ot_req)));
        if !c.slab {
            k.push(("Sliding FS".into(), fs(c.fs_sl_min, c.fs_sl_req)));
        }
        if c.pbh > 0.0 {
            k.push(("Backfilling".into(), if c.fill_lead > 0.0 { format!("both sides together, within {} ft of each other", num(c.fill_lead)) } else { "both sides together, in thin even lifts".into() }));
        }
    } else {
        k.push(("Floor reaction at the top".into(), format!("{} lb per ft (service)", num(r.r_top))));
        k.push(("Slab reaction at the base".into(), format!("{} lb per ft (service)", num(r.r_bot))));
    }
    k
}

/// Node and member names drawn small: P₁, Pₐₕ stay as the sheet writes
/// them; `P_q` style names lose the underscore.
fn tag_of(sym: &str) -> String {
    sym.replace('_', "")
}

/// The whole wall cut free from the ground, from the sheet's force table.
pub fn whole_body(inp: &Inputs, r: &Results) -> Option<FreeBody> {
    let f = fbd(inp, r)?;
    let cant = f.kind == WallType::Cantilever;
    let mut b = FreeBody::new("whole-wall", format!("Whole wall, {}", f.case));
    let (bw, tf, toe, t, l, hs) = (f.b, f.tf, f.toe, f.t, f.l, f.hs);
    b.node("Ft", [0.0, tf / 2.0]);
    b.node("Fh", [bw, tf / 2.0]);
    b.member("footing", "Ft", "Fh", tf, Fill::Concrete);
    b.node("Sb", [toe + t / 2.0, tf]);
    b.node("St", [toe + t / 2.0, tf + l]);
    b.member("stem", "Sb", "St", t, Fill::Concrete);
    let heel = bw - toe - t;
    let soil_on = if cant { true } else { inp.footing.gross_bearing };
    if soil_on && heel > 1e-6 && hs > 1e-6 {
        let xc = toe + t + heel / 2.0;
        b.node("Hb", [xc, tf]);
        b.node("Ht", [xc, tf + hs]);
        b.member("soil", "Hb", "Ht", heel, Fill::Soil);
    }
    let h_drive: f64 = f.forces.iter().filter(|x| x.dir == Dir::TowardToe).map(|x| x.value).sum::<f64>()
        - f.forces.iter().filter(|x| x.sym == "P_b").map(|x| x.value).sum::<f64>();
    for (k, x) in f.forces.iter().enumerate() {
        // Passive resistance is a sliding check only (its small moment is
        // not in the bearing resultant); the base takes it with the friction.
        if x.sym == "P_p" || x.sym == "F" {
            continue;
        }
        let v = match x.dir {
            Dir::Down => [0.0, -x.value],
            Dir::Up => [0.0, x.value],
            Dir::TowardToe => [-x.value, 0.0],
            Dir::TowardSoil => [x.value, 0.0],
        };
        let reaction = matches!(x.sym.as_str(), "N" | "R_slab" | "R_top" | "R_base");
        // Forces at one point share a node, so the drawing sets them side
        // by side instead of on top of each other.
        let id = match b.nodes.iter().find(|n| n.id.starts_with('f') && (n.at[0] - x.x).abs() < 1e-9 && (n.at[1] - x.y).abs() < 1e-9) {
            Some(n) => n.id.clone(),
            None => b.node(format!("f{k}"), [x.x, x.y]),
        };
        if b.force(&id, v, x.what.clone(), if reaction { Role::Reaction } else { Role::Applied }) {
            b.tag(&tag_of(&x.sym));
        }
    }
    if cant && !f.forces.iter().any(|x| x.sym == "R_slab") {
        b.node("base", [bw / 2.0, 0.0]);
        if b.force("base", [h_drive, 0.0], "Base resistance to sliding: friction μN plus passive at the toe", Role::Reaction) {
            b.tag("F");
        }
        if f.forces.iter().any(|x| x.sym == "P_p") {
            b.note("F is the friction and the toe passive resistance together, drawn at the base; the passive force acts a little higher (Dₚ/3), a moment the bearing check leaves out.");
        }
    }
    for (label, value) in &f.sums {
        b.note(format!("{label}: {value}"));
    }
    for n in &f.notes {
        b.note(n.clone());
    }
    b.balanced = true;
    Some(b)
}

/// Retags the reactions added last at `node`, in order.
fn retag(b: &mut FreeBody, node: &str, tags: &[&str]) {
    let mut k = 0;
    for a in b.actions.iter_mut() {
        if a.role == Role::Applied {
            continue;
        }
        if let ses_calc::fbd::On::Node { node: at } = &a.on
            && at == node
            && k < tags.len()
        {
            a.tag = tags[k].into();
            k += 1;
        }
    }
}

/// The basement wall between the slab and the floor: earth and surcharge
/// pressure, held at the top by the diaphragm and at the base by the slab
/// (and fixed in the footing when the base is fixed). Service loads.
pub fn propped_stem(inp: &Inputs, r: &Results) -> FreeBody {
    let l = inp.wall.height.max(0.5);
    let hs = inp.wall.backfill.clamp(0.0, l);
    let t = inp.wall.thickness / 12.0;
    let mut b = FreeBody::new("stem-propped", "Wall between the slab and the floor (service)");
    b.node("B", [0.0, 0.0]);
    b.node("T", [0.0, l]);
    b.member("m", "B", "T", t, Fill::Concrete);
    if b.line("m", 0.0, hs, r.p_soil, 0.0, [-1.0, 0.0], format!("Earth, K = {}", num(r.k)), Role::Applied) {
        b.tag("p");
    }
    if b.line("m", 0.0, hs, r.p_sur, r.p_sur, [-1.0, 0.0], "Surcharge", Role::Applied) {
        b.tag("q");
    }
    if r.fixed && r.m_base.abs() > 1e-9 {
        // Tension on the soil face at the base: the footing turns the wall
        // back against the soil, clockwise with the soil on the right.
        b.moment("B", -r.m_base, "Fixing moment from the footing", Role::Reaction);
    }
    b.hold("B", "T", [1.0, 0.0]);
    retag(&mut b, "B", &["Mb", "Rbase"]);
    if !(r.fixed && r.m_base.abs() > 1e-9) {
        retag(&mut b, "B", &["Rbase"]);
    }
    retag(&mut b, "T", &["Rtop"]);
    b.note(format!("Service loads. The strength steps multiply the earth pressure and the surcharge by {} (ACI 318-19 5.3.8); the shape of V and M is the same.", crate::own::num(crate::own::Vals::of(inp).h)));
    b.with_diagrams("m", &[Diagram::Shear, Diagram::Moment])
}

/// The cantilever stem as the sheet works it: service, the combination
/// that governs flexure (and the reverse one, if any), and the one that
/// governs shear.
struct CantStem {
    service: FreeBody,
    flexure: FreeBody,
    front: Option<FreeBody>,
    shear: FreeBody,
}

impl CantStem {
    fn new(inp: &Inputs) -> Option<CantStem> {
        let m = Model::new(inp);
        if !m.geometry_ok || m.l <= 0.0 {
            return None;
        }
        let st = cantilever::stem(inp, &m);
        let service = {
            let p = inp.service(LoadPlace::WallTop);
            let mut b = stem_body(inp, &m, "stem-service", "Stem fixed in the footing (service)", Lat::soil(&m), m.p_top_service(), p, 0.0);
            b.note("Service loads: the earth pressure and surcharge as the sheet's step 4 takes them.");
            b
        };
        let by = |k: usize, id: &str, what: &str| {
            let c = &st.combos[k];
            let lat = Lat::of(c, &m);
            let p_top = inp.loads.factored(LoadPlace::WallTop, &c.f);
            let wt = c.f.d * inp.wall.gamma_c * m.t * m.l;
            let mut b = stem_body(inp, &m, &format!("stem-{id}-{}", c.name), &format!("Stem, {what}: {}", c.name), lat, lat.p, p_top, wt);
            b.note(format!("Factors: earth pressure × {}, surcharge × {}. The base moment is M_ua before the slenderness magnifier.", num(lat.fh), num(lat.fq)));
            b
        };
        Some(CantStem {
            service,
            flexure: by(st.gov, "flexure", "flexure governs"),
            front: st.gov_front.map(|k| by(k, "front", "exposed face in tension")),
            shear: by(st.vu_combo, "shear", "shear governs"),
        })
    }
}

/// The stem from the top of the footing B (0, 0) to its top T (0, ℓ):
/// earth pressure (and the seismic increment and inertia when present),
/// surcharge, the load at the top (+ toward the toe), the vertical load on
/// top at its eccentricity, the stem's weight; fixed at B.
#[allow(clippy::too_many_arguments)]
fn stem_body(inp: &Inputs, m: &Model, id: &str, title: &str, lat: Lat, p_side: f64, p_top: f64, weight: f64) -> FreeBody {
    let mut b = FreeBody::new(id, title);
    b.node("B", [0.0, 0.0]);
    b.node("T", [0.0, m.l]);
    b.member("m", "B", "T", m.t, Fill::Concrete);
    let left = [-1.0, 0.0];
    if b.line("m", 0.0, m.hs, lat.fh * m.kh_g * m.hs, 0.0, left, "Earth", Role::Applied) {
        b.tag("p");
    }
    if m.ho > 0.0 && b.line("m", 0.0, m.ho, lat.fb * m.kh_b * m.ho, 0.0, [1.0, 0.0], "Soil, other side", Role::Applied) {
        b.tag("pb");
    }
    if b.line("m", 0.0, m.hs, lat.fq * m.kh_q * m.q, lat.fq * m.kh_q * m.q, left, "Surcharge", Role::Applied) {
        b.tag("q");
    }
    let fe = if m.delta_pah > 0.0 { lat.pe / m.delta_pah } else { 0.0 };
    if b.line("m", 0.0, m.hs, fe * m.se_bot, fe * m.se_top, left, "Seismic increment ΔP_AE", Role::Applied) {
        b.tag("ΔpAE");
    }
    let fi = if m.pir > 0.0 { lat.pi / m.pir } else { 0.0 };
    if b.line("m", 0.0, m.l, fi * m.se_w, fi * m.se_w, left, "Stem inertia kₕ γc t", Role::Applied) {
        b.tag("pIR");
    }
    if b.force("T", [-p_side, 0.0], if p_side >= 0.0 { "Top load, to toe" } else { "Top load, to soil" }, Role::Applied) {
        b.tag("Pt");
    }
    if b.force("T", [0.0, -p_top], "Top load", Role::Applied) {
        b.tag("P");
    }
    // The top load bears e toward the toe (−x): its moment about the
    // centreline is +P e (counter-clockwise), the same sense as the soil.
    if b.moment("T", p_top * m.ecc, format!("P × {} in.", num(m.ecc * 12.0)), Role::Applied) {
        b.tag("Pe");
    }
    if weight > 0.0 {
        b.node("G", [0.0, m.l / 2.0]);
        if b.force("G", [0.0, -weight], "Stem weight", Role::Applied) {
            b.tag("W");
        }
    }
    let _ = inp;
    b.fix("B");
    retag(&mut b, "B", &["V", "N", "M"]);
    // The axial force is a number the step prints, not worth a diagram.
    b.with_diagrams("m", &[Diagram::Shear, Diagram::Moment])
}

/// The toe and heel cut at the face of the stem under the governing
/// factored bearing pressure.
#[derive(Default)]
struct Footings {
    toe_m: Option<FreeBody>,
    toe_v: Option<FreeBody>,
    heel_m: Option<FreeBody>,
    heel_v: Option<FreeBody>,
}

/// A downward load over the projection: (from, to, w at from, w at to,
/// what, tag), x from the soil-side (heel) edge.
type Down = (f64, f64, f64, f64, String, &'static str);

impl Footings {
    fn new(inp: &Inputs, r: &Results) -> Footings {
        match inp.kind {
            WallType::Cantilever => Footings::cantilever(inp),
            WallType::Propped => Footings::propped(inp, r),
        }
    }

    fn cantilever(inp: &Inputs) -> Footings {
        let m = Model::new(inp);
        if !m.geometry_ok || m.b <= 0.0 {
            return Footings::default();
        }
        let foot = cantilever::footing(inp, &m);
        if foot.res.is_empty() {
            return Footings::default();
        }
        let x_front = m.heel + m.t;
        let d = foot.d_bot / 12.0;
        let toe = |k: usize, at_d: bool| {
            let c = &foot.combos[k];
            let brg = m.bearing(&c.f, Lat::of(c, &m));
            let w_ftg = c.f.d * inp.wall.gamma_c * m.tf;
            let downs = vec![(x_front, m.b, w_ftg, w_ftg, "Footing weight".to_string(), "wf")];
            let cut = if at_d { (x_front + d).min(m.b) } else { x_front };
            let what = if at_d { "toe cut at d from the stem" } else { "toe cut at the front face of the stem" };
            projection(&format!("toe-{}-{}", if at_d { "v" } else { "m" }, c.name), &format!("Toe, {what}: {}", c.name), &m_b(&m), &brg, cut, m.b, &downs, &[], true, m.tf)
        };
        let heel = |k: usize| {
            let c = &foot.combos[k];
            let lat = Lat::of(c, &m);
            let brg = m.bearing(&c.f, lat);
            let w_ftg = c.f.d * inp.wall.gamma_c * m.tf;
            let soil = c.f.d * inp.soil.gamma * m.hs;
            let q_u = inp.loads.factored(LoadPlace::Backfill, &c.f);
            let wedge = c.f.d * inp.soil.gamma * m.beta.tan() * m.heel;
            let downs: Vec<Down> = vec![
                (0.0, m.heel, w_ftg, w_ftg, "Footing weight".into(), "wf"),
                (0.0, m.heel, soil, soil, "Soil over heel".into(), "ws"),
                (0.0, m.heel, q_u, q_u, "Surcharge".into(), "wq"),
                (0.0, m.heel, wedge, 0.0, "Sloping backfill wedge".into(), "wβ"),
            ];
            let pts = [(0.0, lat.fh * m.pav, "Vertical earth thrust at the heel edge", "Pav")];
            projection(&format!("heel-{}", c.name), &format!("Heel, cut at the back face of the stem: {}", c.name), &m_b(&m), &brg, 0.0, m.heel, &downs, &pts, false, m.tf)
        };
        Footings {
            toe_m: Some(toe(foot.toe_m().0, false)),
            toe_v: Some(toe(foot.toe_v().0, true)),
            heel_m: (m.heel > 1e-6).then(|| heel(foot.heel_m().0)),
            heel_v: (m.heel > 1e-6).then(|| heel(foot.heel_v().0)),
        }
    }

    fn propped(inp: &Inputs, r: &Results) -> Footings {
        let fs = footing_service(inp, r.m_base);
        if !fs.geometry_ok || inp.footing.width <= 0.0 {
            return Footings::default();
        }
        let fst = footing_strength(inp, &fs, r.fixed);
        if fst.res.is_empty() {
            return Footings::default();
        }
        let bw = inp.footing.width;
        let tf = inp.footing.thickness / 12.0;
        let t = inp.wall.thickness / 12.0;
        let x_face = fs.heel + t;
        let d = (inp.footing.thickness - inp.footing.cover - inp.footing.bars.bar.dia() / 2.0) / 12.0;
        let hs = inp.wall.backfill.clamp(0.0, inp.wall.height);
        let bearing = |c: &Combo| {
            let (vu, mu) = fs.sum(&c.f, c.fh);
            Bearing { b: bw, v: vu, e: if vu > 0.0 { bw / 2.0 - mu / vu } else { 0.0 } }
        };
        let geo = Geo { b: bw };
        let toe = |k: usize, at_d: bool| {
            let c = &fst.combos[k];
            let w = c.f.d * inp.wall.gamma_c * tf;
            let downs = vec![(x_face, bw, w, w, "Footing weight".to_string(), "wf")];
            let cut = if at_d { (x_face + d).min(bw) } else { x_face };
            let what = if at_d { "interior projection cut at d from the wall" } else { "interior projection cut at the face of the wall" };
            projection(&format!("toe-{}-{}", if at_d { "v" } else { "m" }, c.name), &format!("Footing, {what}: {}", c.name), &geo, &bearing(c), cut, bw, &downs, &[], true, tf)
        };
        let heel_k = (0..fst.res.len()).fold(0, |best, i| if fst.res[i].mu_heel.abs() > fst.res[best].mu_heel.abs() { i } else { best });
        let heel = |k: usize| {
            let c = &fst.combos[k];
            let w = c.f.d * inp.wall.gamma_c * tf;
            let soil = fs.gross * c.f.d * inp.soil.gamma * hs;
            let q_u = fs.gross * inp.loads.factored(LoadPlace::Backfill, &c.f);
            let downs: Vec<Down> = vec![
                (0.0, fs.heel, w, w, "Footing weight".into(), "wf"),
                (0.0, fs.heel, soil, soil, "Soil".into(), "ws"),
                (0.0, fs.heel, q_u, q_u, "Surcharge".into(), "wq"),
            ];
            projection(&format!("heel-{}", c.name), &format!("Footing, soil-side projection cut at the face of the wall: {}", c.name), &geo, &bearing(c), 0.0, fs.heel, &downs, &[], false, tf)
        };
        let vk = (0..fst.res.len()).fold(0, |best, i| if fst.res[i].vu_toe > fst.res[best].vu_toe { i } else { best });
        Footings {
            toe_m: Some(toe(fst.governing(), false)),
            toe_v: Some(toe(vk, true)),
            heel_m: (fs.heel > 1e-6).then(|| heel(heel_k)),
            heel_v: None,
        }
    }
}

/// Footing width for drawing the projection bodies.
struct Geo {
    b: f64,
}

fn m_b(m: &Model) -> Geo {
    Geo { b: m.b }
}

/// One projection of the footing, x0..x1 from the soil-side edge, cut at
/// `x0` (toe: the cut is at the stem side, `cut_low`) or at `x1` (heel).
/// Drawn with the toe on the left like the whole-wall body: X = B − x.
/// Upward factored bearing, the downward loads, and the forces the cut
/// exposes (V, M found by statics; the sheet's M_u and V_u).
#[allow(clippy::too_many_arguments)]
fn projection(id: &str, title: &str, g: &Geo, brg: &Bearing, x0: f64, x1: f64, downs: &[Down], points: &[(f64, f64, &str, &str)], cut_low: bool, tf: f64) -> FreeBody {
    let mut b = FreeBody::new(id, title);
    let to_x = |x: f64| g.b - x;
    // Member from the cut to the free edge, so distances run from the cut.
    let (cut, free) = if cut_low { (x0, x1) } else { (x1, x0) };
    b.node("C", [to_x(cut), 0.0]);
    b.node("E", [to_x(free), 0.0]);
    b.member("m", "C", "E", tf, Fill::Concrete);
    let len = (x1 - x0).abs();
    let s_of = |x: f64| (x - cut).abs();
    // Bearing: linear between its breakpoints (the end of contact).
    let mut xs = vec![x0, x1];
    if !brg.full_contact() && !brg.off_footing() {
        let reach = 3.0 * (brg.b / 2.0 - brg.e.abs());
        let z = if brg.e > 0.0 { reach } else { brg.b - reach };
        if z > x0 && z < x1 {
            xs.push(z);
        }
    }
    xs.sort_by(f64::total_cmp);
    let mut first = true;
    for p in xs.windows(2) {
        let (a, c) = (p[0], p[1]);
        let (sa, sc) = (s_of(a), s_of(c));
        let (from, to, w0, w1) = if sa <= sc { (sa, sc, brg.q(a), brg.q(c)) } else { (sc, sa, brg.q(c), brg.q(a)) };
        if b.line("m", from, to, w0, w1, [0.0, 1.0], "Factored bearing pressure", Role::Applied) && first {
            b.tag("qu");
            first = false;
        }
    }
    for (a, c, wa, wc, what, tag) in downs {
        let (sa, sc) = (s_of(*a), s_of(*c));
        let (from, to, w0, w1) = if sa <= sc { (sa, sc, *wa, *wc) } else { (sc, sa, *wc, *wa) };
        if b.line("m", from.min(len), to.min(len), w0, w1, [0.0, -1.0], what.clone(), Role::Applied) {
            b.tag(tag);
        }
    }
    for (k, (x, p, what, tag)) in points.iter().enumerate() {
        let id = format!("p{k}");
        b.node(id.clone(), [to_x(*x), 0.0]);
        if b.force(&id, [0.0, -p], *what, Role::Applied) {
            b.tag(tag);
        }
    }
    b.cut("C");
    retag(&mut b, "C", &["Vu", "Mu"]);
    // The horizontal cut force is zero (no horizontal load on the strip).
    b.with_diagrams("m", &[Diagram::Shear, Diagram::Moment])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evaluate_retaining_wall;
    use ses_criteria::DesignCriteria;

    fn walls() -> Vec<Inputs> {
        let mut fixed = Inputs::default();
        fixed.wall.base = crate::inputs::BaseFixity::Fixed;
        vec![Inputs::cantilever_example().with_optimized_sizes(), Inputs::default().with_optimized_sizes(), fixed.with_optimized_sizes()]
    }

    fn peak(b: &FreeBody, f: impl Fn(&ses_calc::fbd::Station) -> f64) -> f64 {
        b.stations("m", 400).iter().map(|s| f(s).abs()).fold(0.0, f64::max)
    }

    #[test]
    fn every_body_closes_and_every_step_has_a_picture() {
        for i in walls() {
            let r = evaluate_retaining_wall(&i, &DesignCriteria::default());
            let w = work_of(&r.wall, &r.sheet);
            assert!(!w.steps.is_empty());
            assert!(w.bare_steps().is_empty(), "{:?}: {:?}", i.kind, w.bare_steps());
            assert!(w.incomplete_steps().is_empty(), "{:?}: {:?}", i.kind, w.incomplete_steps());
            assert!(w.open_bodies().is_empty(), "{:?}: {:?}", i.kind, w.open_bodies());
        }
    }

    #[test]
    fn the_cantilever_stem_and_footing_bodies_give_the_sheet_numbers() {
        let i = Inputs::cantilever_example().with_optimized_sizes();
        let r = evaluate_retaining_wall(&i, &DesignCriteria::default());
        let inp = &r.wall;
        let m = Model::new(inp);
        let st = cantilever::stem(inp, &m);
        let cs = CantStem::new(inp).unwrap();
        let mb = peak(&cs.flexure, |s| s.m);
        assert!((mb * 12.0 - st.g().mua).abs() < 1e-3 * st.g().mua, "{mb} vs {}", st.g().mua / 12.0);
        let (v0, m0) = m.stem_vm(0.0);
        assert!((peak(&cs.service, |s| s.v) - (v0 + m.p_top_service())).abs() < 1.0);
        assert!(peak(&cs.service, |s| s.m) >= m0 - 1.0);
        let foot = cantilever::footing(inp, &m);
        let f = Footings::new(inp, &r.sheet);
        let toe = f.toe_m.unwrap();
        let mt = foot.res[foot.toe_m().0].mu_toe;
        assert!((peak(&toe, |s| s.m) - mt.abs()).abs() < 2e-3 * mt.abs(), "{} vs {mt}", peak(&toe, |s| s.m));
        let heel = f.heel_m.unwrap();
        let mh = foot.res[foot.heel_m().0].mu_heel;
        assert!((peak(&heel, |s| s.m) - mh.abs()).abs() < 2e-3 * mh.abs().max(1.0), "{} vs {mh}", peak(&heel, |s| s.m));
    }

    #[test]
    fn the_propped_stem_reactions_are_the_sheet_reactions() {
        for i in walls().into_iter().skip(1) {
            let r = evaluate_retaining_wall(&i, &DesignCriteria::default());
            let b = propped_stem(&r.wall, &r.sheet);
            let fx = |node: &str| -> f64 {
                b.actions
                    .iter()
                    .filter(|a| a.role != Role::Applied && matches!(&a.on, ses_calc::fbd::On::Node { node: n } if n == node))
                    .map(|a| match a.load {
                        ses_calc::fbd::Load::Force { f } => f[0],
                        _ => 0.0,
                    })
                    .sum()
            };
            let (rt, rb) = (fx("T"), fx("B"));
            assert!((rt - r.sheet.r_top).abs() < 1e-3 * r.sheet.r_top.max(1.0), "fixed {}: top {rt} vs {}", r.sheet.fixed, r.sheet.r_top);
            assert!((rb - r.sheet.r_bot).abs() < 1e-3 * r.sheet.r_bot.max(1.0), "fixed {}: base {rb} vs {}", r.sheet.fixed, r.sheet.r_bot);
        }
    }
}
