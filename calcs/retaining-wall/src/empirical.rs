//! The wall beside Utah's empirical foundation wall table (IBC Table
//! 1807.1.6.4, added by Utah Code 15A-3-108). The table is a second way to
//! comply for small wood-framed buildings, so this step reports what matches
//! and what does not and never changes the sheet's verdict.

use crate::calc::{Builder, Group, f0, f2, f3};
use crate::cantilever::{horiz_layers, single};
use crate::inputs::{Curtain, Inputs, LateralMode, WallType};
use crate::rebar::{Bar, Layer};
use crate::refs::ibc;

const KEY: &str = "utah-ibc-2024";
/// Footnotes 1 and 7 of the table.
const MIN_FC: f64 = 3000.0;
const MIN_FY: f64 = 60000.0;
const MIN_FOOTING_W: f64 = 20.0;
const MIN_FOOTING_T: f64 = 9.0;
/// Footnote 8: the backfill classes the table is for.
const SOILS: [&str; 2] = ["GW_GP", "SW_SP"];

struct Entry {
    height: f64,
    held: bool,
    t: f64,
    /// Spacing of the #4 vertical bars, in. None: dowels only.
    sv: Option<f64>,
    /// Number of #4 horizontal bars.
    nh: f64,
}

fn entries() -> Vec<Entry> {
    let Some(table) = ses_codes::catalog()
        .edition_by_key(KEY)
        .and_then(|e| e.provision("Table 1807.1.6.4"))
        .and_then(|p| p.lookups.first())
    else {
        return Vec::new();
    };
    table
        .rows
        .iter()
        .filter_map(|r| {
            let of = |name: &str| {
                let i = table.outputs.iter().position(|o| o == name)?;
                r.values.get(i).copied().flatten()
            };
            Some(Entry { height: r.keys.first()?.parse().ok()?, held: r.keys.get(1)? != "none", t: of("t")?, sv: of("sv"), nh: of("nh")? })
        })
        .collect()
}

/// The lowest row that covers the wall. A wall with a free top may only use
/// the rows that need no support at the top.
fn entry(inp: &Inputs) -> Option<Entry> {
    entries()
        .into_iter()
        .filter(|e| e.height + 1e-9 >= inp.wall.height && (!e.held || inp.kind == WallType::Propped))
        .min_by(|a, b| a.height.total_cmp(&b.height))
}

/// What of the wall falls short of the row; empty when it meets it.
fn short_of(inp: &Inputs, e: &Entry) -> Vec<String> {
    let (w, f) = (&inp.wall, &inp.footing);
    let mut out = Vec::new();
    if w.thickness < e.t - 1e-9 {
        out.push(format!("stem {} in. < {} in.", f2(w.thickness), f0(e.t)));
    }
    if let Some(sv) = e.sv {
        let need = Layer { bar: Bar::N4, spacing: sv };
        let layers = if single(inp) { vec![w.vert_outside] } else { vec![w.vert_outside, w.vert_inside] };
        let area: f64 = layers.iter().map(|l| l.as_per_ft()).sum();
        if area < need.as_per_ft() - 1e-9 {
            out.push(format!("vertical steel {} < {} in²/ft", f3(area), f3(need.as_per_ft())));
        }
        if layers.iter().any(|l| l.spacing > sv + 1e-9) {
            out.push(format!("vertical bars wider apart than {} in.", f0(sv)));
        }
        if !(single(inp) && w.curtain == Curtain::Center) {
            out.push("bars are not in the centre of the wall".into());
        }
    }
    let have = horizontal_bars(inp);
    if have * w.horiz.bar.area() < e.nh * Bar::N4.area() - 1e-9 {
        out.push(format!("{} horizontal bars {} < {} #4", f0(have), w.horiz.bar.label(), f0(e.nh)));
    }
    if w.fc < MIN_FC || w.fy < MIN_FY {
        out.push("concrete under 3,000 psi or bars under Grade 60".into());
    }
    if f.width * 12.0 < MIN_FOOTING_W - 1e-9 {
        out.push(format!("footing {} in. wide < {} in.", f0(f.width * 12.0), f0(MIN_FOOTING_W)));
    }
    if f.thickness < MIN_FOOTING_T - 1e-9 {
        out.push(format!("footing {} in. thick < {} in.", f0(f.thickness), f0(MIN_FOOTING_T)));
    }
    if inp.soil.lateral == LateralMode::IbcTable && !SOILS.contains(&inp.soil.ibc_class.as_str()) {
        out.push(format!("backfill {} is not GW, GP, SW or SP", inp.soil.ibc_class.replace('_', ", ")));
    }
    out
}

/// Horizontal bars in the whole height, 3 in. clear of the top and bottom.
fn horizontal_bars(inp: &Inputs) -> f64 {
    let run = (inp.wall.height * 12.0 - 6.0).max(0.0);
    horiz_layers(inp) * ((run / inp.wall.horiz.spacing.max(1.0)).floor() + 1.0)
}

pub(crate) fn step(b: &mut Builder, inp: &Inputs) {
    if !inp.design.utah_table {
        return;
    }
    let w = &inp.wall;
    let refs = vec![ibc("1807.1.6", "Prescriptive foundation walls; Utah adds Table 1807.1.6.4 (Utah Code 15A-3-108)")];
    let title = "Utah empirical foundation wall table (comparison)";
    let formula = "Wall, bars and footing against the row for the wall height";
    let note = "Utah lets a Group R-3 building of up to three stories, or a Group U building, with repetitive wood or cold-formed framing, use this table in place of a design. It is a separate way to comply: meeting it does not change a failing check above, and missing it does not fail an engineered wall. The backfill must be GW, GP, SW or SP and never saturated.";
    let Some(e) = entry(inp) else {
        b.add(Group::WallDetailing, title, refs, formula, format!("wall height = {} ft", f2(w.height)), "No row covers this height and top support: engineering is required".into(), None, note);
        return;
    };
    let short = short_of(inp, &e);
    b.add(
        Group::WallDetailing,
        title,
        refs,
        formula,
        format!(
            "{} ft row, {}: {} in. stem, {}, {} #4 horizontal, footing {} × {} in.",
            f0(e.height),
            if e.held { "floor or roof diaphragm at the top" } else { "no support at the top" },
            f0(e.t),
            e.sv.map_or("#4 dowels at 32 in. only".to_string(), |s| format!("#4 at {} in.", f0(s))),
            f0(e.nh),
            f0(MIN_FOOTING_W),
            f0(MIN_FOOTING_T)
        ),
        if short.is_empty() { "The wall meets the row".into() } else { format!("The wall does not meet the row: {}", short.join("; ")) },
        None,
        note,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::analyze;

    fn six_foot() -> Inputs {
        let mut i = Inputs::default();
        i.wall.height = 6.0;
        i.wall.backfill = 5.5;
        i.wall.thickness = 8.0;
        i.wall.curtain = Curtain::Center;
        i.wall.vert_outside = Layer { bar: Bar::N4, spacing: 18.0 };
        i.wall.horiz = Layer { bar: Bar::N4, spacing: 12.0 };
        i.wall.fc = 3000.0;
        i.footing.width = 20.0 / 12.0;
        i.footing.thickness = 10.0;
        i.design.utah_table = true;
        i
    }

    #[test]
    fn the_row_follows_the_height_and_the_top() {
        let mut i = six_foot();
        let e = entry(&i).unwrap();
        assert_eq!((e.height, e.held, e.t, e.sv, e.nh), (6.0, true, 8.0, Some(24.0), 5.0));
        i.wall.height = 9.5;
        assert!(entry(&i).is_none(), "over 9 ft needs engineering");
        i.kind = WallType::Cantilever;
        i.wall.height = 6.0;
        assert!(entry(&i).is_none(), "a free 6 ft wall has no row");
        i.wall.height = 2.0;
        assert_eq!(entry(&i).unwrap().sv, None);
    }

    #[test]
    fn it_names_what_falls_short_and_leaves_the_verdict_alone() {
        let mut i = six_foot();
        assert!(short_of(&i, &entry(&i).unwrap()).is_empty());
        i.footing.width = 1.5;
        assert_eq!(short_of(&i, &entry(&i).unwrap()), vec!["footing 18 in. wide < 20 in.".to_string()]);
        let with = analyze(&i);
        i.design.utah_table = false;
        let without = analyze(&i);
        assert_eq!(with.all_ok, without.all_ok);
        assert_eq!(with.steps.len(), without.steps.len() + 1);
    }

    /// The shared rules a house wall leans on.
    #[test]
    fn earthquake_pressure_is_asked_for_only_above_six_feet() {
        let title = "Seismic Design Category requires earthquake earth pressure";
        let ok = |backfill: f64, kind: WallType| {
            let mut i = six_foot();
            i.set_kind(kind);
            i.wall.height = 8.0;
            i.wall.backfill = backfill;
            let r = crate::analyze_for(&i, Some("D"));
            r.steps.iter().find(|s| s.title == title).unwrap().check.as_ref().unwrap().ok
        };
        for kind in [WallType::Propped, WallType::Cantilever] {
            assert!(ok(6.0, kind) && !ok(6.1, kind), "{kind:?}");
        }
    }

    #[test]
    fn the_ibc_table_follows_the_top_of_the_wall() {
        let mut i = six_foot();
        i.soil.lateral = LateralMode::IbcTable;
        assert_eq!(i.table_pcf(), Some(60.0), "held by a slab: at rest");
        i.soil.flexible_top = true;
        assert_eq!(i.table_pcf(), Some(45.0), "wood floor, to 8 ft: active");
        i.wall.height = 9.0;
        i.wall.backfill = 8.5;
        assert_eq!(i.table_pcf(), Some(60.0), "deeper than 8 ft: at rest again");
        i.set_kind(WallType::Cantilever);
        assert_eq!(i.table_pcf(), Some(45.0));
        i.soil.ibc_class = "CH".into();
        assert_eq!(i.table_pcf(), None);
        assert!(!analyze(&i).all_ok, "a clay the table calls unsuitable");
    }

    /// d = h/2, one layer in the steel ratios, and nothing at the soil face.
    #[test]
    fn one_centered_curtain_in_a_held_wall() {
        let i = six_foot();
        let r = analyze(&i);
        assert_eq!(r.d_wall, 4.0);
        let find = |t: &str| r.steps.iter().find(|s| s.title == t).unwrap();
        assert!(find("Minimum vertical reinforcement").subst.contains("0.133 / (12 × 8.00)"));
        assert!(find("Minimum horizontal reinforcement").subst.contains("0.200 / (12 × 8.00)"));
        let mut thick = i.clone();
        thick.wall.thickness = 12.0;
        assert!(!analyze(&thick).all_ok, "over 10 in. takes two layers");
        let mut d = i.clone();
        d.design.curtain = Some(Curtain::Center);
        let s = crate::optimize(&d);
        assert!(s.ok && s.inputs.wall.curtain == Curtain::Center, "{}", s.message);
        let marks: Vec<_> = crate::schedule(&s.inputs).into_iter().map(|r| r.mark).collect();
        assert!(!marks.contains(&"V2"), "{marks:?}");
    }

    #[test]
    fn snow_is_at_service_level_in_bearing() {
        use crate::inputs::{LoadKind, LoadPlace};
        let mut i = six_foot();
        i.loads.lines = vec![crate::LoadLine::new("Snow", LoadKind::Snow, LoadPlace::WallTop, 1000.0)];
        i.asce7 = "asce-7-22".into();
        assert!((i.service(LoadPlace::WallTop) - 700.0).abs() < 1e-9);
        i.asce7 = "asce-7-16".into();
        assert!((i.service(LoadPlace::WallTop) - 1000.0).abs() < 1e-9);
    }

    /// 8 in. with #4 at 18 in.: φM_n < M_cr rules out 11.8, not the wall.
    #[test]
    fn a_lightly_reinforced_held_wall_uses_the_chapter_6_magnifier() {
        let r = analyze(&six_foot());
        let find = |t: &str| r.steps.iter().find(|s| s.title == t).unwrap();
        let cond = find("Conditions for the slender-wall method");
        assert!(cond.check.is_none() && cond.result.contains("φM_n < M_cr"), "{}", cond.result);
        let mag = find("Magnified design moment");
        assert!(mag.result.contains("δ = ") && mag.check.as_ref().unwrap().ok, "{}", mag.result);
        // P_c = π² 0.4 E_c I_g / 2 / ℓ² on the 6 ft height.
        let i = six_foot();
        let (h, fc) = (i.wall.thickness, i.wall.fc);
        let pc = std::f64::consts::PI.powi(2) * 0.2 * 57000.0 * fc.sqrt() * h.powi(3) / (i.wall.height * 12.0).powi(2);
        let pu: f64 = r.steps.iter().find(|s| s.title.starts_with("Factored axial")).unwrap().result.split("P_u = ").nth(1).unwrap().split(" lb").next().unwrap().replace(',', "").parse().unwrap();
        assert!((r.magnifier - 1.0 / (1.0 - pu / (0.75 * pc))).abs() < 1e-5);
    }

    /// Crack control from the calculated bar stress, capped at two thirds of f_y.
    #[test]
    fn crack_control_uses_the_service_stress() {
        let mut i = six_foot();
        i.set_kind(WallType::Cantilever);
        i.wall.height = 4.0;
        i.wall.backfill = 3.5;
        i.wall.thickness = 6.0;
        i.wall.curtain = Curtain::Center;
        i.wall.vert_outside.spacing = 18.0;
        let low = crate::cantilever::soil_crack_stress(&i);
        assert!(low < 20000.0, "{low}");
        i.wall.height = 12.0;
        i.wall.backfill = 11.5;
        assert_eq!(crate::cantilever::soil_crack_stress(&i), 40000.0);
        i.own.fs_share = Some(0.5);
        assert_eq!(crate::cantilever::soil_crack_stress(&i), 30000.0);
    }
}
