//! Sheets of drawn members as drafting asks for them (ADR 0158).

use ses_calc_store::dto::{CalcNodeDto, CheckOf, NewCheck, ThingInput};
use ses_ports::{MarkedBeams, MemberCheck, MemberChecks, NodeRef, Principal, SesError, SesResult};
use ses_wood::beam::{PositionsTo, WoodBeamInput};

use super::AnalysisService;

const BEAM: &str = "wood.beam";
/// The role a beam plays for its sheet.
const ROLE: &str = "beam";

/// A member method keeps the section it settled on in its result as
/// `section`: words, or a record with a `label`. A method with no one
/// section has neither.
fn read(c: CalcNodeDto) -> MemberCheck {
    let size = ["/section/label", "/section"].iter().find_map(|at| c.result.pointer(at)?.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let bare = c.method == BEAM && c.input.get("loads").and_then(|l| l.as_array()).is_none_or(|l| l.is_empty());
    MemberCheck {
        sheet: c.id,
        title: c.title,
        size,
        ratio: c.governing.iter().map(|g| g.ratio).reduce(f64::max),
        passes: c.passes,
        stale: c.stale || c.needs_upgrade,
        not_ready: bare.then(|| "has no loads yet".to_string()),
    }
}

impl MemberChecks for AnalysisService {
    fn checks(&self, thing: NodeRef) -> SesResult<Vec<MemberCheck>> {
        Ok(self.calcs.checks_on(thing)?.into_iter().map(read).collect())
    }

    fn start(&self, p: &Principal, project: NodeRef, beams: &MarkedBeams) -> SesResult<NodeRef> {
        // Any opening's clear width makes it a header's sheet; the span of a
        // beam drawn post to post is then a little long, never short.
        let clear = beams.beams.iter().any(|b| b.clear);
        let input = WoodBeamInput { positions_to: if clear { PositionsTo::NearFace } else { PositionsTo::Center }, ..WoodBeamInput::default() };
        let input = serde_json::to_value(input).map_err(|e| SesError::Internal(e.to_string()))?;
        let new = NewCheck {
            method: BEAM.into(),
            title: format!("Beam {}", beams.mark),
            input: Some(input),
            of: beams.beams.iter().map(|b| CheckOf { thing: b.thing, role: ROLE.into() }).collect(),
            reads: beams.beams.iter().map(|b| ThingInput { field: "/supports/1/x_ft".into(), thing: b.span_of, reading: b.span.clone(), unit: "ft".into(), low: false }).collect(),
        };
        Ok(self.calcs.create_check(p, project, new)?.id)
    }
}
