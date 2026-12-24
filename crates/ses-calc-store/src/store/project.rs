//! One project, one set of numbers: what sheets give each other, and
//! keeping them all up to date (ADR 0163).
//!
//! * **Gives.** The results a method lists ([`ses_calc::Method::gives`])
//!   are shared values owned by the calc, written in the same command as its
//!   result. A value is rewritten only when its number moves, so a sheet
//!   that read a reaction is stale when that reaction moved and not before.
//! * **Names.** An expression in any number box may name any value of the
//!   project: a criteria value by its key (`seismic_sds`), a result by its
//!   sheet and key (`roof_trusses_left_dead`). What was read is a
//!   `calc.input` edge at port `name:<name>`.
//! * **Refresh.** After a change, every sheet that is stale and not issued is
//!   run again, each after the sheets it reads.

use std::collections::{BTreeMap, BTreeSet};

use ses_calc::exprs::{Exprs, ProjectValue};
use ses_calc::gives::part;
use ses_calc::schema::Schema;
use ses_codes::SharedValue;
use ses_codes::registry::kinds::VALUE_OF;
use ses_ports::GraphExt;

use super::*;

/// Bindings of project values named in expressions are `name:<name>`.
pub(super) const NAME_PREFIX: &str = "name:";

/// Longest sheet part of a value's name.
const HANDLE_LEN: usize = 32;

/// A value of the project: a criteria value, or a result of one of its
/// sheets.
#[derive(Debug, Clone)]
pub struct ProjectEntry {
    pub value: SharedValue,
    /// The sheet that gives it, and its title. `None`: the design criteria.
    pub calc: Option<(NodeRef, String)>,
}

impl ProjectEntry {
    fn named(&self) -> ProjectValue {
        ProjectValue {
            key: self.value.key.clone(),
            label: self.value.label.clone(),
            value: self.value.value,
            unit: self.value.unit.clone(),
            typed: self.value.concept.is_some(),
        }
    }
}

/// What `calc` gives now, from the values it owns.
fn outputs(graph: &dyn Graph, calc: NodeRef) -> SesResult<Vec<SharedValue>> {
    Ok(ses_codes::values_of(graph, &calc)?)
}

/// The sheet part of a value key (`b2_11/left/dead` is `b2_11`).
fn handle_of(key: &str) -> &str {
    key.split('/').next().unwrap_or(key)
}

/// A sheet's title as the first part of its values' names.
fn slug(title: &str) -> String {
    let mut s = part(title);
    if !s.starts_with(|c: char| c.is_ascii_alphabetic()) {
        s = format!("sheet_{s}").trim_end_matches('_').to_string();
    }
    s.truncate(HANDLE_LEN);
    s.trim_end_matches('_').to_string()
}

/// `handle` is `slug`, or `slug` with a number.
fn is_handle_of(handle: &str, slug: &str) -> bool {
    handle
        .strip_prefix(slug)
        .is_some_and(|rest| rest.is_empty() || rest.strip_prefix('_').is_some_and(|n| n.parse::<u32>().is_ok()))
}

/// What naming project values in `input`'s expressions came to.
pub(super) struct Named {
    pub bindings: BTreeMap<String, BindingRec>,
}

impl CalcStore {
    /// The calcs of `project`, unsorted.
    pub(super) fn calcs_of(&self, project: NodeRef) -> SesResult<Vec<NodeRef>> {
        let mut out: Vec<NodeRef> =
            self.graph.edges_at(&project, Some(kinds::ABOUT))?.iter().filter_map(|e| e.role("run")).collect();
        out.sort();
        out.dedup();
        Ok(out)
    }

    /// Every value the sheets of `project` may use: the design criteria,
    /// then each sheet's results.
    pub fn project_values(&self, project: NodeRef) -> SesResult<Vec<ProjectEntry>> {
        for source in &self.sources {
            source.publish_values(project)?;
        }
        self.publish_gives(project)?;
        let graph = self.graph.as_ref();
        let mut out: Vec<ProjectEntry> =
            ses_codes::values_of(graph, &project)?.into_iter().map(|value| ProjectEntry { value, calc: None }).collect();
        for calc in self.calcs_of(project)? {
            let values = outputs(graph, calc)?;
            if values.is_empty() {
                continue;
            }
            let Some(rec) = record::read(graph, calc, kinds::INPUT)? else { continue };
            out.extend(values.into_iter().map(|value| ProjectEntry { value, calc: Some((calc, rec.title.clone())) }));
        }
        Ok(out)
    }

    /// Sheets saved before results were shared values give theirs now.
    fn publish_gives(&self, project: NodeRef) -> SesResult<()> {
        for calc in self.calcs_of(project)? {
            if !self.graph.edges_at(&calc, Some(VALUE_OF))?.is_empty() {
                continue;
            }
            let _lock = self.graph.command();
            let Some(rec) = record::read(self.graph.as_ref(), calc, kinds::INPUT)? else { continue };
            let Some(method) = self.registry.get(&rec.calculator) else { continue };
            if pinned(method.as_ref(), &rec).is_err() {
                continue;
            }
            let mut ops = Vec::new();
            self.gives_ops(calc, project, method.as_ref(), &rec, &mut ops)?;
            if !ops.is_empty() {
                self.graph.apply(ops)?;
            }
        }
        Ok(())
    }

    /// Ops that make the values `id` gives match its result.
    pub(super) fn gives_ops(
        &self,
        id: NodeRef,
        project: NodeRef,
        method: &dyn Method,
        rec: &Rec,
        ops: &mut Vec<Op>,
    ) -> SesResult<()> {
        let gives = method.gives(&rec.input, &rec.result);
        let have = outputs(self.graph.as_ref(), id)?;
        if gives.is_empty() && have.is_empty() {
            return Ok(());
        }
        let handle = self.handle_for(id, project, &rec.title, &have)?;
        let wanted: Vec<ses_codes::WantedValue> = gives
            .into_iter()
            .map(|g| ses_codes::WantedValue {
                key: format!("{handle}/{}", g.key),
                label: g.label,
                group: g.group,
                concept: String::new(),
                value: g.value,
                unit: g.unit.to_string(),
                source: method.name().to_string(),
                cites: Vec::new(),
                from: Vec::new(),
            })
            .collect();
        ops.extend(ses_codes::sync_values(
            self.graph.as_ref(),
            id,
            spaces::CALC_VALUE,
            &ses_codes::LibraryIndex::default(),
            &wanted,
        )?);
        Ok(())
    }

    /// The first part of the names of `id`'s values, from its title. It is
    /// unique in the project, and it holds still while any sheet uses one of
    /// them: renaming a beam does not break what reads its reaction.
    fn handle_for(&self, id: NodeRef, project: NodeRef, title: &str, have: &[SharedValue]) -> SesResult<String> {
        let want = slug(title);
        if let Some(now) = have.first().map(|v| handle_of(&v.key).to_string()) {
            let mut used = false;
            for v in have {
                used = used || used_as_input(self.graph.as_ref(), &v.node)?;
            }
            if used || is_handle_of(&now, &want) {
                return Ok(now);
            }
        }
        let mut taken: BTreeSet<String> =
            ses_codes::values_of(self.graph.as_ref(), &project)?.iter().map(|v| handle_of(&v.key).to_string()).collect();
        // Names written on other sheets that no value answers now (their
        // sheet was deleted): a new sheet does not step in for it unasked.
        let mut written: BTreeSet<String> = BTreeSet::new();
        for calc in self.calcs_of(project)? {
            if calc == id {
                continue;
            }
            if let Some(v) = outputs(self.graph.as_ref(), calc)?.first() {
                taken.insert(handle_of(&v.key).to_string());
            }
            if let Some(rec) = record::read(self.graph.as_ref(), calc, kinds::INPUT)? {
                let lost = rec.bindings.iter().filter(|(_, b)| b.lost);
                written.extend(lost.filter_map(|(port, _)| port.strip_prefix(NAME_PREFIX)).map(str::to_string));
            }
        }
        let free = |h: &str| !taken.contains(h) && !written.iter().any(|n| n.starts_with(&format!("{h}_")));
        if free(&want) {
            return Ok(want);
        }
        Ok((2..).map(|n| format!("{want}_{n}")).find(|h| free(h)).expect("there is always a next number"))
    }

    /// Work `exprs` out into `input`, with the project's values as names,
    /// and answer what they read. `id` is the calc itself: it cannot read its
    /// own results, or a sheet that reads them.
    pub(super) fn settle_names(
        &self,
        method: &dyn Method,
        project: NodeRef,
        id: Option<NodeRef>,
        input: &mut Value,
        exprs: &Exprs,
    ) -> SesResult<Named> {
        let mut out = Named { bindings: BTreeMap::new() };
        if exprs.is_empty() {
            return Ok(out);
        }
        let Some(schema): Option<Schema> = method.schema() else { return Ok(out) };
        let sheet = ses_calc::exprs::names_of(method, &schema, input);
        // Most sheets name nothing outside themselves.
        let outside = ses_calc::exprs::used_names(exprs).iter().any(|n| !sheet.iter().any(|s| s.name == *n));
        let entries = if outside { self.project_values(project)? } else { Vec::new() };
        let entries: Vec<&ProjectEntry> = entries.iter().filter(|e| e.calc.is_none() || e.calc.as_ref().map(|c| c.0) != id).collect();
        let values: Vec<ProjectValue> = entries.iter().map(|e| e.named()).collect();
        ses_calc::exprs::settle(method, &schema, input, exprs, |sheet| ses_calc::exprs::project_names(&values, sheet))
            .map_err(|p| SesError::Invalid(ses_calc::exprs::summary(&p)))?;
        if entries.is_empty() {
            return Ok(out);
        }
        let sheet = ses_calc::exprs::names_of(method, &schema, input);
        let globals = ses_calc::exprs::project_names(&values, &sheet);
        for (name, key) in ses_calc::exprs::project_values_used(&schema, input, exprs, &sheet, &globals) {
            let Some(e) = entries.iter().find(|e| e.value.key == key) else { continue };
            if let (Some(id), Some((from, title))) = (id, &e.calc)
                && self.reads(*from, id)?
            {
                return Err(SesError::Invalid(format!(
                    "{title} already uses a result of this sheet, so this sheet cannot use {name} from it: each would wait for the other. \
                     Type the number here, or unlink it there."
                )));
            }
            out.bindings.insert(
                format!("{NAME_PREFIX}{name}"),
                BindingRec { source: Some(e.value.node), version: Some(e.value.version), revision: 0, lost: false },
            );
        }
        Ok(out)
    }

    /// The calcs `calc` reads directly: whole (a diaphragm run) or one value.
    fn upstream_of(&self, calc: NodeRef) -> SesResult<BTreeSet<NodeRef>> {
        let mut out = BTreeSet::new();
        for kind in [kinds::INPUT, kinds::LINK] {
            for e in self.graph.edges_at(&calc, Some(kind))? {
                let Some(source) = e.role("source").filter(|_| e.role("consumer") == Some(calc)) else { continue };
                if source.space == spaces::ANALYSIS_RUN.id {
                    out.insert(source);
                } else if source.space == spaces::CALC_VALUE.id {
                    out.extend(ses_codes::owner_of(self.graph.as_ref(), &source)?);
                }
            }
        }
        Ok(out)
    }

    /// Whether `calc` reads `source`, directly or through other calcs.
    fn reads(&self, calc: NodeRef, source: NodeRef) -> SesResult<bool> {
        let mut seen = BTreeSet::from([calc]);
        let mut queue = vec![calc];
        while let Some(c) = queue.pop() {
            for up in self.upstream_of(c)? {
                if up == source {
                    return Ok(true);
                }
                if seen.insert(up) {
                    queue.push(up);
                }
            }
        }
        Ok(false)
    }

    /// Bring the sheets of `project` up to date: every one that is stale is
    /// run again on what it reads now, each after the sheets it reads. An
    /// issued sheet is evidence and is left alone; so is one waiting for an
    /// upgrade. One that cannot run keeps its last result and stays marked.
    pub fn refresh(&self, p: &Principal, project: NodeRef) -> SesResult<RefreshDto> {
        engineer(p, "run analyses")?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        let mut out = RefreshDto::default();
        let calcs = self.calcs_of(project)?;
        // Upstream first.
        let mut order: Vec<NodeRef> = Vec::with_capacity(calcs.len());
        let mut seen = BTreeSet::new();
        for calc in &calcs {
            self.visit(*calc, &mut seen, &mut order)?;
        }
        for id in order {
            let Ok((of, rec)) = self.load(id) else { continue };
            if of != project || rec.issued_at.is_some() {
                continue;
            }
            // Read afresh for each: the sheets before it may have moved.
            let dto = self.dto(id, project, &rec, &mut Currents::new())?;
            if !dto.stale || dto.needs_upgrade {
                continue;
            }
            let (title, passed) = (rec.title.clone(), rec.passes);
            match self.run_again(id, project, rec, dto.revision) {
                Ok(now) => {
                    out.updated.push(id);
                    if passed == Some(true) && now == Some(false) {
                        out.now_fail.push(id);
                        self.record(project, p, &format!("{title} no longer passes: a value it uses changed"));
                    }
                }
                Err(e) => out.failed.push((id, e.to_string())),
            }
        }
        Ok(out)
    }

    fn visit(&self, calc: NodeRef, seen: &mut BTreeSet<NodeRef>, order: &mut Vec<NodeRef>) -> SesResult<()> {
        if seen.insert(calc) {
            for up in self.upstream_of(calc)? {
                self.visit(up, seen, order)?;
            }
            order.push(calc);
        }
        Ok(())
    }

    /// Run one sheet again on what it reads now, as [`Self::refresh`] does
    /// the stale ones. An issued sheet is left as it is.
    pub fn rerun(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        engineer(p, "run analyses")?;
        check_project_access(self.graph.as_ref(), p, self.load(id)?.0, true)?;
        // The background refresh may save it in between: go again on that.
        for last in [false, false, true] {
            let version = self.graph.version(&id)?;
            let (project, rec) = self.load(id)?;
            if rec.issued_at.is_some() {
                break;
            }
            match self.run_again(id, project, rec, version) {
                Err(SesError::Conflict(_)) if !last => {}
                done => return done.map(|_| ()),
            }
        }
        Ok(())
    }

    /// Run `id` on what it reads now and keep the result, unless someone
    /// saved it since it was read (their save runs it, on the same values).
    /// Answers whether it passes.
    pub(super) fn run_again(&self, id: NodeRef, project: NodeRef, mut rec: Rec, version: u64) -> SesResult<Option<bool>> {
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        pinned(method.as_ref(), &rec)?;
        let reads = self.reads_of(id)?;
        let had = self.links_of(id)?;
        let links = self.fill_blanks(method.as_ref(), project, &rec.input, &rec.exprs, &rec.starts, had.clone(), &reads)?;
        let mut ev = self.evaluate(method.as_ref(), project, Some(id), &rec.input, &rec.exprs, &links, &reads)?;
        // A size nobody kept follows what it now carries (ADR 0174).
        let tries = self.tries_of(id)?;
        if let Some(sized) = method.follow(ses_calc::Inputs::new(&ev.input, &ev.ports), tries.set.then_some(tries.tries.as_slice())) {
            ev = self.evaluate(method.as_ref(), project, Some(id), &sized, &rec.exprs, &links, &reads)?;
        }
        let mut ops: Vec<Op> = ExpectVersion { version: Some(version) }.op(id).into_iter().collect();
        // One history row per sitting, as when the engineer saves.
        if ev.input != rec.input || ev.outcome.result != rec.result {
            let now = now_ms();
            if now - rec.updated_at.unwrap_or(rec.created_at) >= SESSION_GAP_MS {
                self.snapshot(id, &rec, &mut ops)?;
            }
            rec.updated_at = Some(now);
        }
        rec.input = ev.input.clone();
        rec.starts = unlinked(std::mem::take(&mut rec.starts), &links);
        rec.apply(method.as_ref(), ev);
        ops.push(record::put(id, &rec)?);
        link_edges(id, &added(&had, &links), &mut ops);
        self.unlink_inputs(id, &mut ops)?;
        input_links(id, &rec.bindings, &mut ops);
        self.gives_ops(id, project, method.as_ref(), &rec, &mut ops)?;
        self.graph.apply(ops)?;
        Ok(rec.passes)
    }

    /// Ops that delete what `id` gives.
    pub(super) fn ungive_ops(&self, id: NodeRef, ops: &mut Vec<Op>) -> SesResult<()> {
        ops.extend(ses_codes::sync_values(self.graph.as_ref(), id, spaces::CALC_VALUE, &ses_codes::LibraryIndex::default(), &[])?);
        Ok(())
    }
}

/// Runs [`CalcStore::refresh`] behind the save that asked for it, one at a
/// time for a project. A save made while it runs is picked up after it.
#[derive(Default)]
pub(super) struct Refresher {
    /// Projects being brought up to date, and whether one must go again.
    running: std::sync::Mutex<BTreeMap<NodeRef, bool>>,
}

impl CalcStore {
    /// Keep every project up to date by itself: after a change, the sheets
    /// downstream of it are run again in the background.
    pub fn with_auto_refresh(mut self) -> Self {
        self.refresher = Some(Refresher::default());
        self
    }

    /// `project` changed: bring its sheets up to date soon. Nothing happens
    /// on a store that does not keep projects up to date by itself.
    pub fn changed(self: &Arc<Self>, p: &Principal, project: NodeRef) {
        let Some(r) = &self.refresher else { return };
        {
            let mut running = r.running.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(again) = running.get_mut(&project) {
                *again = true;
                return;
            }
            running.insert(project, false);
        }
        let (store, p) = (self.clone(), p.clone());
        std::thread::spawn(move || {
            loop {
                // A calculator that panics must not end refreshing for good.
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| store.refresh(&p, project)));
                match done {
                    Ok(Ok(r)) => {
                        for (id, why) in &r.failed {
                            tracing::debug!("{id} was not brought up to date: {why}");
                        }
                    }
                    Ok(Err(e)) => tracing::warn!("could not bring the sheets of {project} up to date: {e}"),
                    Err(_) => tracing::warn!("a calculator panicked while the sheets of {project} were brought up to date"),
                }
                let Some(r) = &store.refresher else { return };
                let mut running = r.running.lock().unwrap_or_else(|e| e.into_inner());
                match running.get_mut(&project) {
                    Some(again) if *again => *again = false,
                    _ => {
                        running.remove(&project);
                        return;
                    }
                }
            }
        });
    }

    /// The project a calc belongs to.
    pub fn project_of_calc(&self, id: NodeRef) -> SesResult<NodeRef> {
        self.graph
            .follow(&id, kinds::ABOUT, "project")?
            .ok_or_else(|| SesError::NotFound("That calculation does not exist.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_becomes_a_name_part() {
        assert_eq!(slug("B2-11"), "b2_11");
        assert_eq!(slug("Roof trusses: great room"), "roof_trusses_great_room");
        assert_eq!(slug("2nd floor"), "sheet_2nd_floor");
        assert_eq!(slug("  "), "sheet");
        assert!(slug(&"long title ".repeat(9)).len() <= HANDLE_LEN);
        assert!(is_handle_of("wood_beam_2", "wood_beam") && is_handle_of("wood_beam", "wood_beam"));
        assert!(!is_handle_of("wood_beam_garage", "wood_beam"));
    }
}
