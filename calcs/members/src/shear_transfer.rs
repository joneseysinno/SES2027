//! Diaphragm to wall top plate shear transfer (method
//! `wood.shear_transfer`): the check a floor-to-wall-top detail's
//! connection role names (ADR 0091). Engine: `ses_wood::shear_transfer`.

use serde_json::Value;
use ses_calc::fbd::{FreeBody, Role, num};
use ses_calc::sketch::Fill;
use ses_calc::work::{StepCheck, Work, WorkStep};
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};
use ses_check::CalcError;
use ses_wood::shear_transfer::{TransferCheck, TransferInput, check};

pub mod page;

pub const ID: &str = "wood.shear_transfer";

pub struct ShearTransferCalc;

impl Method for ShearTransferCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Diaphragm to wall shear transfer"
    }

    fn description(&self) -> &'static str {
        "Wood diaphragm to wall top plate (NDS, ASD): the diaphragm's line force at a wall as unit shear, edge nails into the blocking (yield limit equations) and clips from the blocking to the plate, per foot."
    }

    fn ports(&self) -> &'static [ses_calc::Port] {
        const PORTS: &[ses_calc::Port] = &[ses_calc::Port::CRITERIA];
        PORTS
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-23): nail Fyb was one step low for its diameter
        // (0.148 in takes 90,000 psi, not 80,000), so nails gain up to 6%;
        // the clips come from the maker's table, with A34 and LTP5 added.
        MethodVersion::new(2, 0, 0)
    }

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        g.read(result, "/v", "shear", "Edge", "Shear along the edge, ASD", "plf");
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(TransferInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut input: TransferInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            input.asce7 = k;
        }
        let r = check(&input).map_err(CalcError::Invalid)?;
        let gov = r
            .items
            .iter()
            .map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0))
            .collect();
        Ok(Outcome::of(&r)?.governing(gov))
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: TransferInput = serde_json::from_value(input.clone()).ok()?;
        let r: TransferCheck = serde_json::from_value(outcome.result.clone()).ok()?;
        Some(page::kernels(&i, &r))
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> Work {
        match (
            serde_json::from_value::<TransferInput>(input.clone()),
            serde_json::from_value::<TransferCheck>(outcome.result.clone()),
        ) {
            (Ok(i), Ok(r)) => work(&i, &r),
            _ => Work::from_result(&outcome.result),
        }
    }
}

fn step(title: &str, formula: &str, subst: String, result: String, refs: &[&str]) -> WorkStep {
    WorkStep {
        title: title.into(),
        formula: formula.into(),
        subst,
        result,
        refs: refs.iter().map(|r| r.to_string()).collect(),
        ..Default::default()
    }
}

/// The strip of blocking along the wall: the diaphragm pushes along it at
/// v, the fasteners into the plate hold it back at v.
pub fn strip(i: &TransferInput, r: &TransferCheck) -> FreeBody {
    let l = i.length_ft.max(0.5);
    let mut b = FreeBody::new("fbd-strip", "Free body, blocking line along the wall (ASD)");
    b.node("A", [0.0, 0.0]);
    b.node("B", [l, 0.0]);
    b.member("m", "A", "B", 0.0, Fill::Structure);
    if b.line(
        "m",
        0.0,
        l,
        r.v,
        r.v,
        [1.0, 0.0],
        format!("Diaphragm shear v, {}", r.governs),
        Role::Applied,
    ) {
        b.tag("v");
    }
    if b.line(
        "m",
        0.0,
        l,
        r.v,
        r.v,
        [-1.0, 0.0],
        "Top plate on the fasteners",
        Role::Reaction,
    ) {
        b.tag("R");
    }
    b.balanced()
}

/// One fastener: its share of the strip, held by the plate.
pub fn one(id: &str, title: &str, share: f64, what: &str) -> FreeBody {
    let mut b = FreeBody::new(id, title);
    b.node("F", [0.0, 0.0]);
    b.node("P", [0.5, 0.0]);
    b.member("m", "F", "P", 0.0, Fill::Structure);
    b.force("F", [share, 0.0], what.to_string(), Role::Applied);
    b.force(
        "P",
        [-share, 0.0],
        "Held by the main member".to_string(),
        Role::Reaction,
    );
    b.balanced()
}

fn checked(mut s: WorkStep, ratio: f64) -> WorkStep {
    s.check = Some(StepCheck {
        ok: ratio <= 1.0,
        text: format!("demand / capacity = {:.2}", ratio),
        ratio: Some(ratio),
    });
    s
}

pub fn work(i: &TransferInput, r: &TransferCheck) -> Work {
    let mut w = Work::default();
    w.steps.push(step(
        "Unit shear at the wall",
        "v_W = k_W W / L;  v_E = k_E E / L;  v = max",
        format!(
            "v_W = {} × {} lb / {} ft;  v_E = {} × {} lb / {} ft",
            num(r.k_w),
            num(i.wind_lb),
            num(i.length_ft),
            num(r.k_e),
            num(i.seismic_lb),
            num(i.length_ft)
        ),
        format!(
            "v_W = {} plf, v_E = {} plf → v = {} plf ({})",
            num(r.v_w),
            num(r.v_e),
            num(r.v),
            r.governs
        ),
        &[&r.row_w, &r.row_e],
    ));
    w.add_body("1", strip(i, r));
    let y = &r.nail;
    w.steps.push(step(
        "Dowel bearing and nail yield strength",
        "Fe = 16,600 G^1.84;  Re = Fem / Fes;  Fyb by diameter",
        format!(
            "Fes = 16,600 × {}^1.84;  Fem = 16,600 × {}^1.84;  D = {} in.",
            num(i.sheathing_g),
            num(i.framing_g),
            num(y.d)
        ),
        format!(
            "Fes = {} psi, Fem = {} psi, Re = {}, Fyb = {} psi",
            num(y.fes),
            num(y.fem),
            num(y.fem / y.fes),
            num(y.fyb)
        ),
        &["NDS 2024 Table 12.3.3", "NDS 2024 Table 12.3.3B ?"],
    ));
    let mut list: Vec<String> = y
        .modes
        .iter()
        .map(|(n, z)| format!("{n} {}", num(*z)))
        .collect();
    list.push(format!(
        "ls = {} in., lm = {} in., Rd = {}",
        num(y.ls),
        num(y.lm),
        num(y.rd)
    ));
    w.steps.push(step(
        "Yield modes of one nail, single shear",
        "Z = min(Im, Is, II, IIIm, IIIs, IV), Rd = 2.2 for D ≤ 0.17 in.",
        list.join(";  "),
        format!("Z = {} lb (mode {})", num(y.z), y.governs),
        &["NDS 2024 Table 12.3.1A", "NDS 2024 Table 12.3.1B ?"],
    ));
    w.add_body(
        "2",
        one(
            "fbd-nail",
            "Free body, one edge nail (ASD)",
            r.v / r.nails_per_ft.max(1e-9),
            "Its share of v, sheathing to blocking",
        ),
    );
    w.add_body(
        "3",
        one(
            "fbd-nail",
            "Free body, one edge nail (ASD)",
            r.v / r.nails_per_ft.max(1e-9),
            "Its share of v, sheathing to blocking",
        ),
    );
    for (k, it) in r.items.iter().enumerate() {
        let n = (w.steps.len() + 1).to_string();
        let (formula, subst) = if k == 0 {
            (
                "Z′ = Z CD;  capacity = Z′ × 12 / s",
                format!(
                    "Z′ = {} × {} = {} lb;  {} × 12 / {} = {} plf",
                    num(y.z),
                    num(r.cd),
                    num(r.z_adj),
                    num(r.z_adj),
                    num(i.nail_spacing_in),
                    num(it.capacity)
                ),
            )
        } else {
            (
                "capacity = F_allow × 12 / s",
                format!(
                    "{}: {} × 12 / {} = {} plf",
                    r.clip_what,
                    num(r.clip_lb),
                    num(i.clip_spacing_in),
                    num(it.capacity)
                ),
            )
        };
        w.steps.push(checked(
            step(
                &it.name,
                formula,
                subst,
                format!(
                    "{} ≤ {} plf → {:.0}%",
                    num(it.demand),
                    num(it.capacity),
                    it.ratio * 100.0
                ),
                if k == 0 {
                    &["NDS 2024 Table 11.3.1", "NDS 2024 Table 2.3.2"]
                } else {
                    &["Maker's catalog"]
                },
            ),
            it.ratio,
        ));
        if k == 0 {
            w.add_body(
                &n,
                one(
                    "fbd-nail",
                    "Free body, one edge nail (ASD)",
                    r.v / r.nails_per_ft.max(1e-9),
                    "Its share of v, sheathing to blocking",
                ),
            );
        } else {
            w.add_body(
                &n,
                one(
                    "fbd-clip",
                    "Free body, one clip (ASD)",
                    r.v / r.clips_per_ft.max(1e-9),
                    "Its share of v, blocking to plate",
                ),
            );
        }
    }
    w.key = vec![
        (
            "Unit shear v (ASD)".into(),
            format!("{} plf, {}", num(r.v), r.governs),
        ),
        (
            "Edge nails".into(),
            format!(
                "{} @ {} in.: Z′ = {} lb",
                i.nail,
                num(i.nail_spacing_in),
                num(r.z_adj)
            ),
        ),
        (
            "Clips".into(),
            format!(
                "{} @ {} in.: {} lb each",
                i.clip,
                num(i.clip_spacing_in),
                num(r.clip_lb)
            ),
        ),
    ];
    for it in &r.items {
        w.key
            .push((it.name.clone(), format!("{:.0}%", it.ratio * 100.0)));
    }
    w
}
