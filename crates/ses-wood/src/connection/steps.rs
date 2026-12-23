//! The worked steps and notes of a connection.

use ses_check::{Check, CodeRef, Source, Step, awc, awc_confirm, cite};

use super::fasteners::Distance;
use super::hardware::DURATIONS;
use super::{CASES, ConnItem, ConnectionInput, ConnectionResult, Direction, Fastener, FastenerCalc, HardwareCalc, Kind, Layout, Main, Moisture, Side};

/// Whole pounds with commas.
fn n0(x: f64) -> String {
    let digits = format!("{:.0}", x.abs());
    let mut out = String::new();
    for (k, ch) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if x < -0.5 { format!("-{out}") } else { out }
}

/// Up to three decimals, no trailing zeros.
fn n3(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn by_case(v: &[f64; 6]) -> String {
    let list: Vec<String> = CASES.iter().zip(v).filter(|(_, v)| **v != 0.0).map(|(c, v)| format!("{c} {} lb", n0(*v))).collect();
    if list.is_empty() { "none".into() } else { list.join(", ") }
}

fn ok(x: &ConnItem) -> Option<Check> {
    let text = match x.unit.as_str() {
        "lb" => format!("{} ≤ {} lb", n0(x.demand), n0(x.capacity)),
        "in" => format!("{} in needed, {} in there", n3(x.demand), n3(x.capacity)),
        _ => format!("{:.2} ≤ 1.0", x.demand),
    };
    Some(Check { ok: x.ratio <= 1.0, text, ratio: Some(x.ratio) })
}

struct List(Vec<Step>);

impl List {
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, title: &str, refs: Vec<CodeRef>, formula: &str, subst: String, result: String, check: Option<Check>, note: &str) {
        let n = (self.0.len() + 1).to_string();
        self.0.push(Step { n, title: title.into(), refs, formula: formula.into(), subst, result, check, note: note.into() });
    }
}

pub(super) fn steps(i: &ConnectionInput, r: &ConnectionResult) -> Vec<Step> {
    let mut out = List(Vec::new());
    let own = i.replaced();
    if !own.is_empty() {
        let (title, formula, subst, result) = crate::own::own_step(&own, &i.own.why);
        out.add(&title, vec![], &formula, subst, result, None, "Each value is the engineer's and is used as typed.");
    }
    forces(&mut out, i, r);
    if let Some(f) = &r.fastener {
        dowel(&mut out, i, r, f);
    }
    if let Some(h) = &r.hardware {
        connector(&mut out, i, r, h);
    }
    out.0
}

fn item<'a>(r: &'a ConnectionResult, name: &str) -> Option<&'a ConnItem> {
    r.items.iter().find(|x| x.name == name)
}

fn cd_of(r: &ConnectionResult, combo: &str) -> f64 {
    r.combos.iter().find(|c| c.name == combo).map_or(1.0, |c| c.cd)
}

fn forces(out: &mut List, i: &ConnectionInput, r: &ConnectionResult) {
    let mut given = format!("force: {}", by_case(&r.main));
    if r.pull.iter().any(|v| *v != 0.0) {
        given += &format!(";  {}: {}", if i.kind == Kind::Fasteners { "pull" } else { "uplift" }, by_case(&r.pull));
    }
    if i.lateral_w_lb != 0.0 || i.lateral_e_lb != 0.0 {
        given += &format!(";  sideways: W {} lb, E {} lb", n0(i.lateral_w_lb), n0(i.lateral_e_lb));
    }
    let mut worst: Vec<String> = Vec::new();
    for (k, name) in i.kind.slots().iter().enumerate() {
        if let Some(c) = r.combos.iter().filter(|c| c.demand[k] > 0.0).max_by(|a, b| a.demand[k].total_cmp(&b.demand[k])) {
            worst.push(format!("largest {} {} lb ({})", name.to_lowercase(), n0(c.demand[k]), c.name));
        }
    }
    let (formula, note) = match i.kind {
        Kind::Fasteners => ("V = |ΣkP gravity| + |ΣkP lateral|;  T = ΣkT", "Wind and seismic push both ways, so they add to gravity. Pull is along the fastener."),
        Kind::Angle => ("V = |ΣkV gravity| + |ΣkV lateral|", "Wind and seismic push both ways, so they add to gravity."),
        Kind::Strap => ("T = ΣkT gravity + |ΣkT lateral|", "Wind and seismic pull both ways. A dead load typed as a negative number holds the strap down."),
        _ => ("P = Σk(download − uplift);  uplift where P < 0", "Dead load works against uplift only by the 0.6 of its combination."),
    };
    out.add(
        "Forces on the connection",
        vec![cite(Source::Asce, "2.4.1", "ASD load combinations"), awc("Table 2.3.2", "Load duration factors")],
        formula,
        given,
        if worst.is_empty() { "no force on the connection yet".into() } else { worst.join(";  ") },
        None,
        note,
    );
}

fn dowel(out: &mut List, i: &ConnectionInput, r: &ConnectionResult, f: &FastenerCalc) {
    let nail = i.fastener == Fastener::Nail;
    let small = f.d < 0.25;
    // Penetration.
    if i.fastener == Fastener::Bolt {
        out.add(
            "Penetration and bearing lengths",
            vec![awc_confirm("12.3.5", "Dowel bearing length")],
            "ℓs = side member;  ℓm = main member",
            format!("side {} in{};  main {} in", n3(f.ls), if f.double { " on each side" } else { "" }, n3(f.lm)),
            format!("ℓs = {} in, ℓm = {} in", n3(f.ls), n3(f.lm)),
            None,
            if i.main == Main::Concrete { "ℓm is the anchor's embedment. The concrete's own breakout is not checked here." } else { "A bolt bears on the full thickness of each member." },
        );
    } else {
        let (formula, subst) = if i.toe_nail {
            ("ℓs = L/3;  p = L·cos 30° − L/3;  ℓm = p − E/2", format!("L = {} in;  p = {} × 0.866 − {} / 3;  E = {} in", n3(f.len), n3(f.len), n3(f.len), n3(f.tip)))
        } else {
            ("p = L − ℓs;  ℓm = p − E/2", format!("p = {} − {} in;  E = {} in", n3(f.len), n3(f.ls), n3(f.tip)))
        };
        let least = if i.fastener == Fastener::Lag { "4D, tip not counted" } else { "6D" };
        out.add(
            "Penetration and bearing lengths",
            vec![awc_confirm("12.3.5", "Dowel bearing length"), awc_confirm("12.1.6", "Nails: penetration and toe-nails")],
            formula,
            subst,
            format!("penetration {} in (needs {}, {} in);  ℓs = {} in, ℓm = {} in", n3(f.p), least, n3(f.p_min), n3(f.ls), n3(f.lm)),
            item(r, "Penetration").and_then(ok),
            if i.main_t_in < f.len - f.ls { "The point comes through, so ℓm is the main member's thickness." } else { "The tapered point E holds about half as well as the shank, so half of it is left out." },
        );
    }
    // Bearing.
    let fe = |g: f64, a: f64, steel: bool, concrete: bool| {
        if steel {
            "steel sheet".to_string()
        } else if concrete {
            "concrete".to_string()
        } else if small {
            format!("16,600 × {}^1.84", n3(g))
        } else {
            format!("G = {}, D = {} in, θ = {}°", n3(g), n3(f.d), n3(a))
        }
    };
    out.add(
        "Dowel bearing and fastener bending strength",
        vec![awc("Table 12.3.3", "Dowel bearing strengths"), awc_confirm("12.3.6", "Dowel bending yield strength")],
        if small { "Fe = 16,600 G^1.84;  Fyb by diameter" } else { "Fe∥ = 11,200 G;  Fe⊥ = 6,100 × G^1.45 × D^−0.5;  Feθ = Fe∥Fe⊥/(Fe∥ sin²θ + Fe⊥ cos²θ)" },
        format!(
            "main: {};  side: {}",
            fe(f.g_main, i.main_angle, false, i.main == Main::Concrete),
            fe(f.g_side, i.side_angle, i.side == Side::Steel, false)
        ),
        format!("Fem = {} psi, Fes = {} psi, Fyb = {} psi", n0(f.fem), n0(f.fes), n0(f.fyb)),
        None,
        if small { "Under 1/4 in the grain direction makes no difference." } else { "A large dowel crushes wood across the grain at well under half its strength along it." },
    );
    out.add(
        "Reduction term",
        vec![awc_confirm("Table 12.3.1B", "Reduction term Rd")],
        if small { "Rd = KD = 2.2 for D ≤ 0.17 in, else 10D + 0.5" } else { "Kθ = 1 + 0.25 θ/90;  Rd = 4Kθ (I), 3.6Kθ (II), 3.2Kθ (III, IV)" },
        if small { format!("D = {} in", n3(f.dr)) } else { format!("Kθ = 1 + 0.25 × {} / 90 = {}", n3(f.theta), n3(f.k_theta)) },
        if f.rd[0] == f.rd[2] { format!("Rd = {} for every mode", n3(f.rd[0])) } else { format!("Rd = {}, {}, {}", n3(f.rd[0]), n3(f.rd[1]), n3(f.rd[2])) },
        None,
        "Rd turns the yield load into an allowable one. A thread's root diameter is used where there is one.",
    );
    // Modes.
    let shown: Vec<String> = f.modes.iter().map(|(n, z)| format!("{n} {} lb", n0(*z))).collect();
    out.add(
        "Yield modes",
        vec![awc("Table 12.3.1A", "Yield limit equations")],
        if f.double {
            "Im = Dℓm Fem/Rd;  Is = 2Dℓs Fes/Rd;  IIIs = 2k3 Dℓs Fem/((2+Re)Rd);  IV = (2D²/Rd) × (2FemFyb/(3(1+Re)))^0.5"
        } else {
            "Im = Dℓm Fem/Rd;  Is = Dℓs Fes/Rd;  II = k1 Dℓs Fes/Rd;  IIIm = k2 Dℓm Fem/((1+2Re)Rd);  IIIs = k3 Dℓs Fem/((2+Re)Rd);  IV = (D²/Rd) × (2FemFyb/(3(1+Re)))^0.5"
        },
        format!("D = {} in, Re = {}, Rt = {}, k1 = {}, k2 = {}, k3 = {};  {}", n3(f.dr), n3(f.re), n3(f.rt), n3(f.k1), n3(f.k2), n3(f.k3), shown.join(", ")),
        format!("Z = {} lb, mode {}", n0(f.z), f.governs),
        None,
        match f.governs.as_str() {
            "Im" => "The main member crushes: a thicker main member or denser wood helps, a stronger fastener does not.",
            "Is" => "The side member crushes: a thicker side member helps.",
            "II" => "The fastener turns in both members like a loose lever: thicker members help.",
            "IIIm" => "The fastener bends once in the main member while the side member holds it.",
            "IIIs" => "The fastener bends once near the shear plane and crushes the side member: a thicker side member helps most.",
            _ => "The fastener bends twice: only a larger one helps, thicker wood does not.",
        },
    );
    // Geometry.
    if !f.distances.is_empty() {
        let list = |g: &dyn Fn(&Distance) -> String| f.distances.iter().map(g).collect::<Vec<_>>().join(";  ");
        let mut refs: Vec<CodeRef> = f.distances.iter().map(|d| awc_confirm(&d.table, &d.name)).collect();
        refs.insert(0, awc_confirm("12.5.1", "Geometry factor"));
        out.add(
            "Spacing, end and edge distances",
            refs,
            "CΔ = smallest of (there ÷ full value), 1.0 at most",
            list(&|d| format!("{} {} in (least {}, full {})", d.name.to_lowercase(), n3(d.have), n3(d.least), n3(d.full))),
            format!("CΔ = {}", n3(f.c_delta)),
            item(r, "Spacing and distances").and_then(ok),
            "Under the least value the joint may split and is not allowed at all.",
        );
    }
    if f.u > 0.0 {
        out.add(
            "Group action",
            vec![awc_confirm("11.3.6", "Group action factor"), awc_confirm("Eq. 11.3-1", "Group action factor")],
            "u = 1 + γ(s/2)(1/EmAm + 1/EsAs);  m = u − √(u² − 1);  Cg by Eq. 11.3-1",
            format!("γ = {} lb/in, s = {} in, n = {};  EmAm = {} lb, EsAs = {} lb;  u = {:.4}, m = {:.4}", n0(f.gamma), n3(i.spacing_in), f.per_row, n0(f.ea_main), n0(f.ea_side), f.u, f.m),
            format!("Cg = {}", n3(f.cg)),
            None,
            "The members stretch between fasteners, so the ones at the ends of a row take more than their share.",
        );
    }
    out.add(
        "Adjusted lateral value",
        vec![awc("Table 11.3.1", "Adjustment factors for connections"), awc_confirm("Table 11.3.3", "Wet service factors"), awc_confirm("Table 11.3.4", "Temperature factors"), awc_confirm("12.5.2", "End grain factor"), awc_confirm("12.5.4", "Toe-nail factor")],
        "Z′ = Z × CM × Ct × Cg × CΔ × Ceg × Ctn × C;  CD comes with each combination",
        format!("Z′ = {:.1} × {} × {} × {} × {} × {} × {} × {}", f.z, n3(f.cm), n3(f.ct), n3(f.cg), n3(f.c_delta), n3(f.ceg), n3(f.ctn), n3(f.other)),
        format!("Z′ = {:.1} lb each, before CD", f.z_all),
        None,
        "The diaphragm factor Cdi is not taken, which is the safe side.",
    );
    let many = if i.layout == Layout::Line { format!("n = {} × 12 / {} × {} = {}", n3(i.run_ft), n3(i.spacing_in), f.rows, n3(f.n)) } else { format!("n = {} × {} = {}", f.rows, f.per_row, f.n) };
    if let Some(x) = item(r, "Lateral load") {
        let cd = cd_of(r, &x.combo);
        out.add(
            &format!("Lateral load, {}", x.combo),
            vec![awc("12.3", "Lateral design values"), awc("Table 2.3.2", "Load duration factors")],
            "capacity = n × CD × Z′;  V/capacity ≤ 1",
            format!("{many};  {} × {} × {:.1} lb = {} lb", n3(f.n), n3(cd), f.z_all, n0(x.capacity)),
            format!("V = {} lb against {} lb", n0(x.demand), n0(x.capacity)),
            ok(x),
            "",
        );
    }
    if let Some(x) = item(r, "Withdrawal") {
        let cd = cd_of(r, &x.combo);
        let (loc, formula) = match i.fastener {
            Fastener::Lag => ("12.2.1", "W = 1,800 G^1.5 D^0.75;  capacity = n × CD × W × p × CM × Ct × Ceg"),
            Fastener::WoodScrew => ("12.2.2", "W = 2,850 G² D;  capacity = n × CD × W × p × CM × Ct"),
            _ => ("12.2.3", "W = 1,380 G^2.5 D;  capacity = n × CD × W × p × CM × Ct × Ctn"),
        };
        out.add(
            &format!("Withdrawal, {}", x.combo),
            vec![awc_confirm(loc, "Withdrawal design values")],
            formula,
            format!("G = {}, D = {} in: W = {:.1} lb/in;  {} × {} × {:.1} × {} × {} × {} × {} × {} = {} lb", n3(f.g_main), n3(f.d), f.w, n3(f.n), n3(cd), f.w, n3(f.pt), n3(f.cm_w), n3(f.ct), n3(f.ceg_w), n3(f.ctn_w), n0(x.capacity)),
            format!("T = {} lb against {} lb", n0(x.demand), n0(x.capacity)),
            ok(x),
            if nail { "A smooth nail holds only by friction, so its value in withdrawal is small and drops to a quarter when wood dries around it." } else { "Only the thread in the main member counts." },
        );
    }
    if let Some(x) = item(r, "Head pull-through") {
        let cd = cd_of(r, &x.combo);
        out.add(
            &format!("Head pull-through, {}", x.combo),
            vec![awc_confirm("12.2.5", "Head pull-through")],
            "WH = 690π DH G² t, with t no more than 2.5 DH;  capacity = n × CD × WH × CM × Ct",
            format!("DH = {} in, G = {}, t = {} in: WH = {:.1} lb;  {} × {} × {:.1} × {} × {} = {} lb", n3(f.head_d), n3(f.g_side), n3(f.ls.min(2.5 * f.head_d)), f.head, n3(f.n), n3(cd), f.head, n3(f.cm), n3(f.ct), n0(x.capacity)),
            format!("T = {} lb against {} lb", n0(x.demand), n0(x.capacity)),
            ok(x),
            "A thin side member lets the head through before the shank pulls out.",
        );
    }
    if let Some(x) = item(r, "Lateral and withdrawal together")
        && let Some(c) = r.combos.iter().find(|c| c.name == x.combo)
    {
        let (z, w) = (f.n * c.cd * f.z_all, f.n * c.cd * f.w_all);
        out.add(
            &format!("Lateral and withdrawal together, {}", x.combo),
            vec![if f.lag { awc_confirm("12.4.1", "Lag screws under both loads") } else { awc_confirm("12.4.2", "Nails and wood screws under both loads") }],
            if f.lag { "Zα′ = W′p Z′/(W′p cos²α + Z′ sin²α);  R/Zα′ ≤ 1" } else { "T/W′p + V/Z′ ≤ 1" },
            format!("V = {} lb, T = {} lb;  Z′ = {} lb, W′p = {} lb", n0(c.demand[0]), n0(c.demand[1]), n0(z), n0(w)),
            format!("ratio {:.2}", x.demand),
            ok(x),
            "",
        );
    }
}

fn connector(out: &mut List, i: &ConnectionInput, r: &ConnectionResult, h: &HardwareCalc) {
    let facts: Vec<String> = h.facts.iter().map(|(k, v)| format!("{k}: {v}")).collect();
    let wood = match i.kind {
        Kind::Hanger => format!("member {} × {} in on a {} in carrying member", n3(i.member_b_in), n3(i.member_d_in), n3(i.carrier_t_in)),
        Kind::Strap => format!("lumber {} in thick", n3(i.member_b_in)),
        Kind::Angle => format!("framing of {}", i.species.short()),
        Kind::PostBase => format!("post {} × {} in", n3(i.post_b_in), n3(i.post_d_in)),
        _ => format!("beam {} in wide, post {} × {} in", n3(i.member_b_in), n3(i.post_b_in), n3(i.post_d_in)),
    };
    out.add(
        "Connector",
        vec![],
        match i.kind {
            Kind::Hanger => "inside width within 3/16 in of the member;  height at least 60% of its depth",
            Kind::Strap | Kind::Angle => "every nail hole filled with the nail listed",
            _ => "made for this post and beam size",
        },
        wood,
        format!("{}: {}{}", h.model, h.fasteners, if facts.is_empty() { String::new() } else { format!(";  {}", facts.join(";  ")) }),
        None,
        if h.picked { "Picked by the sheet: of the models that fit and hold every combination, the one with the least to spare." } else { "The engineer's pick." },
    );
    let slots = i.kind.slots();
    for (k, name) in slots.iter().enumerate() {
        let Some(x) = item(r, name) else { continue };
        let row = crate::combos::asd(&i.asce7, true).ok().and_then(|a| a.into_iter().find(|c| c.name == x.combo));
        let dur = row.map_or("ten_minutes", |c| c.duration);
        let named = DURATIONS.iter().find(|d| d.0 == dur).map_or("", |d| d.1);
        let one = h.at(dur)[k];
        let note = match i.kind {
            Kind::Hanger if k == 0 => "The maker's floor, snow and roof columns already hold the load duration; dead alone takes 90% of floor, and wind takes the roof column.",
            Kind::PostBase | Kind::PostCap if k == 0 => "The maker allows no increase for a short load on a download.",
            Kind::Angle => "The maker's floor, roof and wind columns already hold the load duration. Snow takes the floor column.",
            _ => "The maker's load is for wind and seismic, with no further increase. A longer load takes CD/1.6 of it.",
        };
        out.add(
            &format!("{name}, {}", x.combo),
            vec![],
            "capacity = number × maker's load at this duration;  force/capacity ≤ 1",
            format!("{} × {} lb = {} lb  ({}; {}{})", n3(h.n), n0(one), n0(x.capacity), named.to_lowercase(), h.source, if h.kept < 1.0 { format!("; {} kept on a single 2x", n3(h.kept)) } else { String::new() }),
            format!("{} lb against {} lb", n0(x.demand), n0(x.capacity)),
            ok(x),
            note,
        );
    }
}

pub(super) fn notes(i: &ConnectionInput, r: &ConnectionResult) -> Vec<String> {
    let mut out = Vec::new();
    let own = i.replaced();
    if !own.is_empty() {
        out.push(crate::own::own_note(&own, &i.own.why));
    }
    out.extend(crate::own::left_out_notes(&i.left_out(), &r.label));
    if r.combos.iter().all(|c| c.demand == [0.0; 3]) {
        out.push("No force is on this connection yet. Type one, or link it to the member above.".into());
    }
    if let Some(f) = &r.fastener {
        if f.d < 0.25 {
            out.push("Space nails and screws so the wood does not split; predrill dense or dry pieces near an end. NDS gives no minimum distances under 1/4 in.".into());
        } else if f.n > 2.0 {
            out.push("Tear-out of a row or group and the net section of the wood (NDS Appendix E) are not checked here. Check them where a large group sits near an end.".into());
        }
        if i.moisture == Moisture::Wet && i.fastener == Fastener::Nail {
            out.push("Withdrawal takes the factor for wood that wets and dries. Wood that stays wet all its life may take 1.0.".into());
        }
        if i.toe_nail {
            out.push("In Seismic Design Category D to F, toe-nails may not carry more than 150 plf of diaphragm or wall shear (SDPWS 4.1.7 ?): use framing angles past that.".into());
        }
        if i.side == Side::Steel && r.pull.iter().any(|v| *v > 0.0) {
            out.push("The head pulling through the steel is not checked.".into());
        }
        if i.main == Main::Concrete {
            out.push("This is the sill plate side of the anchor. The concrete side (ACI 318 Chapter 17) belongs to the footing sheet.".into());
        }
    }
    if let Some(h) = &r.hardware {
        out.push(format!("Loads are from {}. They hold with every fastener listed: {}.", h.source, h.fasteners));
        match i.kind {
            Kind::Strap => out.push("The nails are half at each end. Across a gap, the nails over the gap are lost: use the maker's clear span table there.".into()),
            Kind::Angle if i.direction == Direction::Least => out.push("The lower of the angle's two directions is used until the direction of the force is picked.".into()),
            Kind::PostCap if h.bears => out.push("The maker prints no download for this cap: the beam bears on the post. Check that bearing on the column and beam sheets.".into()),
            Kind::PostBase if r.items.iter().any(|x| x.name == "Lateral force" && x.capacity <= 0.0) => {
                out.push("The maker prints no sideways load for this base. Brace the post, or type a load you have for it.".into())
            }
            _ => {}
        }
        if matches!(i.kind, Kind::PostBase | Kind::PostCap) && r.items.iter().any(|x| x.name == "Uplift") {
            out.push("The anchor into the concrete and the post itself must carry the uplift too.".into());
        }
    }
    out
}
