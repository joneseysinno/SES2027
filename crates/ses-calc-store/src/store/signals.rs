//! What a workflow may wait for from calculations (ADR 0133).

use ses_ports::{GraphExt, NodeRef, Proof, SesError, SesResult, SignalDecl, SignalSource, SignalState, spaces};

use super::{CalcStore, Currents, record};
use crate::dto::CalcNodeDto;
use crate::kinds;

const ISSUED: &str = "analysis.issued";
const PASSES: &str = "analysis.passes";

impl CalcStore {
    /// The project's calcs whose title or method contains every word of
    /// `detail`.
    fn calcs_like(&self, project: NodeRef, detail: &str) -> SesResult<Vec<CalcNodeDto>> {
        let words: Vec<String> = detail.split_whitespace().map(str::to_lowercase).collect();
        let mut currents = Currents::new();
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::ABOUT))? {
            let Some(id) = edge.role("run") else { continue };
            let Some(rec) = record::read(self.graph.as_ref(), id, kinds::INPUT)? else { continue };
            let calc = self.dto(id, project, &rec, &mut currents)?;
            let hay = format!("{} {}", calc.title, calc.method_name).to_lowercase();
            if words.iter().all(|w| hay.contains(w)) {
                out.push(calc);
            }
        }
        out.sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));
        Ok(out)
    }
}

impl SignalSource for CalcStore {
    fn signals(&self) -> Vec<SignalDecl> {
        let hint = "name contains";
        vec![
            SignalDecl::new(ISSUED, "Analysis", "every calculation is issued").detail(hint).items(),
            SignalDecl::new(PASSES, "Analysis", "every calculation passes").detail(hint).items(),
        ]
    }

    /// A calc whose inputs moved on since counts for neither. No calc at all
    /// proves nothing.
    fn read(&self, project: NodeRef, signal: &str, detail: &str) -> SesResult<SignalState> {
        let (good, word): (fn(&CalcNodeDto) -> bool, &str) = match signal {
            ISSUED => (|c| c.issued_at.is_some() && !c.stale, "issued"),
            PASSES => (|c| c.passes == Some(true) && !c.stale, "pass"),
            _ => return Err(SesError::Invalid(format!("Analysis does not answer \"{signal}\""))),
        };
        let all = self.calcs_like(project, detail)?;
        let proof: Vec<Proof> = all
            .iter()
            .filter(|c| good(c))
            .map(|c| Proof { node: c.id, version: c.revision, title: c.title.clone() })
            .collect();
        Ok(SignalState {
            met: !all.is_empty() && proof.len() == all.len(),
            says: match all.len() {
                0 => "no such calculation yet".into(),
                n => format!("{} of {n} {word}", proof.len()),
            },
            proof,
        })
    }

    fn title(&self, node: NodeRef) -> SesResult<Option<String>> {
        if node.space != spaces::ANALYSIS_RUN.id {
            return Ok(None);
        }
        // A saved revision is a calc's too, so ask for the project it is on.
        if self.graph.follow(&node, kinds::ABOUT, "project")?.is_none() {
            return Ok(None);
        }
        Ok(record::read(self.graph.as_ref(), node, kinds::INPUT)?.map(|r| r.title))
    }
}
