//! Floor joist sheets before 2.0.0 → 2.0.0.
//!
//! Old sheets entered a centre-to-centre span and one joist. The new sheet
//! enters the clear span and the bearing: 1.5 in at each end, the least the
//! code allows, so clear = span − 1.5 in and the design span is the old one. An
//! I-joist gets the 1 3/4 in its maker asks for.

use serde_json::Value;
use ses_calc::exprs::Exprs;
use ses_check::CalcError;
use ses_wood::floor_joist::{FloorJoistInput, JoistKind};
use ses_wood::joist::{JoistDemand, JoistSection};

pub fn to_v2(v: Value) -> Result<Value, CalcError> {
    let bad = |e: serde_json::Error| CalcError::Invalid(format!("floor joist before 2.0.0: {e}"));
    let d: JoistDemand = serde_json::from_value(v["demand"].clone()).map_err(bad)?;
    let s: JoistSection = serde_json::from_value(v["section"].clone()).map_err(bad)?;
    let mut i = FloorJoistInput { dead_psf: d.dead_psf, live_psf: d.live_psf, ..Default::default() };
    let b = &mut i.beam;
    b.spacing_in = Some(d.spacing_in);
    b.live_limit = d.live_limit;
    b.total_limit = d.total_limit;
    b.kept = true;
    b.plies = s.plies() as f64;
    let seat = if matches!(s, JoistSection::IJoist { .. }) { 1.75 } else { 1.5 };
    for e in &mut b.supports {
        e.length_in = seat;
    }
    b.supports[1].x_ft = d.span_ft - seat / 12.0;
    match s {
        JoistSection::Sawn { nominal, species, grade, .. } => {
            b.nominal = nominal;
            b.species = species;
            b.grade = grade;
        }
        JoistSection::IJoist { key, .. } => {
            i.kind = JoistKind::IJoist;
            i.ijoist = key;
        }
    }
    serde_json::to_value(i).map_err(bad)
}

/// The boxes that only moved keep their expressions. The span's meaning
/// changed, so its number is kept and its expression is not.
pub fn exprs_to_v2(exprs: Exprs) -> Exprs {
    exprs
        .into_iter()
        .filter_map(|(path, e)| match path.strip_prefix("/demand/") {
            Some("span_ft") | None => None,
            Some(field) => Some((format!("/{field}"), e)),
        })
        .collect()
}
