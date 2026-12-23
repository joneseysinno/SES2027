//! Engineers' own views of results (ADR 0132): which parts of a sheet's
//! result graph to show, and how much of each. A view holds no results and
//! no project data, so the office shares it and it works on every sheet.

use std::collections::BTreeSet;

use ses_ports::{Endpoint, ExpectVersion, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, spaces};
use ses_report::{Slice, slice::Kind};

use super::AnalysisService;
use crate::dto::ResultViewDto;
use crate::kinds;

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct ViewRec {
    #[n(0)]
    name: String,
    /// [`Kind::id`]s.
    #[n(1)]
    show: Vec<String>,
    #[n(2)]
    answers_only: bool,
    #[n(3)]
    checks_only: bool,
    #[n(4)]
    one_picture: bool,
    #[n(5)]
    short_inputs: bool,
    #[n(6)]
    one_page: bool,
    #[n(7)]
    hide: Vec<String>,
    /// The maker's name as it was.
    #[n(8)]
    by: String,
}

impl ViewRec {
    fn of(s: &Slice, by: &str) -> ViewRec {
        ViewRec {
            name: s.name.trim().into(),
            show: s.show.iter().map(|k| k.id().to_string()).collect(),
            answers_only: s.answers_only,
            checks_only: s.checks_only,
            one_picture: s.one_picture,
            short_inputs: s.short_inputs,
            one_page: s.one_page,
            hide: s.hide.iter().cloned().collect(),
            by: by.into(),
        }
    }

    fn slice(&self) -> Slice {
        Slice {
            name: self.name.clone(),
            show: self.show.iter().filter_map(|k| Kind::parse(k)).collect::<BTreeSet<_>>(),
            answers_only: self.answers_only,
            checks_only: self.checks_only,
            one_picture: self.one_picture,
            short_inputs: self.short_inputs,
            one_page: self.one_page,
            hide: self.hide.iter().cloned().collect(),
        }
    }
}

impl AnalysisService {
    /// Every saved view, by name.
    pub fn result_views(&self) -> SesResult<Vec<ResultViewDto>> {
        let mut out = Vec::new();
        for (id, _) in self.graph.list(spaces::RESULT_VIEW)? {
            out.push(self.result_view(id)?);
        }
        out.sort_by_key(|v| v.slice.name.to_lowercase());
        Ok(out)
    }

    pub fn result_view(&self, id: NodeRef) -> SesResult<ResultViewDto> {
        let rec = self.view_rec(id)?;
        Ok(ResultViewDto { id, version: self.graph.version(&id)?, slice: rec.slice(), by: rec.by })
    }

    /// A new view, usually a copy of the one on screen. A name in use gets
    /// a number.
    pub fn create_result_view(&self, p: &Principal, slice: &Slice) -> SesResult<ResultViewDto> {
        engineer(p)?;
        let _lock = self.graph.command();
        let mut slice = slice.clone();
        let base = match slice.name.trim() {
            "" => "My view".to_string(),
            n => n.to_string(),
        };
        slice.name = base.clone();
        let mut n = 2;
        while self.name_taken(&slice.name, None)? {
            slice.name = format!("{base} {n}");
            n += 1;
        }
        let id = self.graph.alloc_node(spaces::RESULT_VIEW)?;
        self.graph.apply(vec![
            Op::put_cbor(id, &ViewRec::of(&slice, &p.name))?,
            Op::Link(NewEdge::new(
                kinds::VIEW_MADE_BY,
                vec![Endpoint::new("view", id), Endpoint::new("person", p.person)],
            )),
        ])?;
        self.result_view(id)
    }

    pub fn save_result_view(
        &self,
        p: &Principal,
        id: NodeRef,
        slice: &Slice,
        expect: ExpectVersion,
    ) -> SesResult<ResultViewDto> {
        engineer(p)?;
        let _lock = self.graph.command();
        let was = self.view_rec(id)?;
        if slice.name.trim().is_empty() {
            return Err(SesError::Invalid("A view needs a name.".into()));
        }
        if self.name_taken(&slice.name, Some(id))? {
            return Err(SesError::Invalid(format!("There is already a view named {}.", slice.name.trim())));
        }
        let mut ops: Vec<Op> = expect.op(id).into_iter().collect();
        ops.push(Op::put_cbor(id, &ViewRec::of(slice, &was.by))?);
        self.graph.apply(ops)?;
        self.result_view(id)
    }

    pub fn delete_result_view(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        engineer(p)?;
        let _lock = self.graph.command();
        self.view_rec(id)?;
        let mut ops: Vec<Op> =
            self.graph.edges_at(&id, Some(kinds::VIEW_MADE_BY))?.into_iter().map(|e| Op::Unlink(e.id)).collect();
        ops.push(Op::Delete { node: id });
        self.graph.apply(ops)?;
        Ok(())
    }

    fn view_rec(&self, id: NodeRef) -> SesResult<ViewRec> {
        let gone = || SesError::NotFound("That view was deleted.".into());
        if id.space != spaces::RESULT_VIEW.id {
            return Err(gone());
        }
        self.graph.get_cbor(&id)?.ok_or_else(gone)
    }

    fn name_taken(&self, name: &str, but: Option<NodeRef>) -> SesResult<bool> {
        let name = name.trim();
        Ok(Slice::built_in().iter().any(|s| s.name.eq_ignore_ascii_case(name))
            || self.result_views()?.iter().any(|v| Some(v.id) != but && v.slice.name.eq_ignore_ascii_case(name)))
    }
}

fn engineer(p: &Principal) -> SesResult<()> {
    if p.can_run_analysis() { Ok(()) } else { Err(SesError::Forbidden("Only engineers can change result views.".into())) }
}
