//! The second copy of a read set, brought into the 3D model (ADR 0192).
//!
//! Earlier versions built a checked set as a "takeoff" beside the drawn
//! model, and drew the structural sheets from it. What people picked on the
//! sheets and the calculations of its members hang on that copy. Once the
//! set is drawn in the model, they move to the things drawn from the same
//! finds, and the copy goes.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{Endpoint, NewEdge, NodeRef, Op, Principal, SesResult};
use ses_system::ThingId;

use super::DraftService;
use super::scan::kinds;
use crate::scan::is_diaphragm;
use crate::scan::model::drawn_id;
use crate::scan::place::over_opening;

/// A piece of the copy and the drawn thing that stands for it.
struct Pair {
    old: NodeRef,
    new: NodeRef,
    /// It is the header over `new`.
    header: bool,
}

impl DraftService {
    /// Move what hangs on the older copy of `scan` to the drawn model and
    /// take the copy out. Answers what a person has to know. Nothing is done
    /// where there is no copy, or where the model has nothing of the set.
    pub(super) fn bring_in(&self, p: &Principal, project: NodeRef, scan: NodeRef) -> SesResult<Vec<String>> {
        let saved = self.system().load(p, project)?;
        let Some(root) = self.old_copy(scan, &saved.model)? else { return Ok(Vec::new()) };
        let now = self.drawn_from_model(p, project, scan, &saved)?;
        let node = |t: &ThingId| t.as_str().parse::<NodeRef>().ok();
        let (mut pairs, mut floors): (Vec<Pair>, BTreeMap<String, String>) = Default::default();
        for f in self.get_scan(p, scan)?.views.iter().flat_map(|v| &v.finds) {
            let Some(first) = f.made.as_deref().and_then(|t| saved.model.get(&ThingId::new(t))) else { continue };
            if is_diaphragm(&f.proposed) {
                if let Some(to) = now.things.get(&f.id) {
                    floors.insert(format!("floor:{}", first.id), format!("floor:{to}"));
                }
                continue;
            }
            let new: Vec<NodeRef> = self.drawn_from(f.id)?.into_iter().filter(|n| saved.model.get(&ThingId::new(n.to_string())).is_some()).collect();
            // A split bay is several things in each, in the same order.
            for (k, old) in super::scan::split_pieces(&saved.model, &root, first).into_iter().enumerate() {
                if let (Some(old), Some(new)) = (node(&old.id), new.get(k).or(new.last())) {
                    pairs.push(Pair { old, new: *new, header: over_opening(&f.proposed) });
                }
            }
        }
        let mut sheets: BTreeMap<(u8, NodeRef), (String, Vec<&Pair>)> = BTreeMap::new();
        for x in &pairs {
            for c in self.members.checks(x.old)? {
                // What stands on a thing runs before it does.
                let kind = saved.model.get(&ThingId::new(x.old.to_string())).map(|t| t.kind.as_str().to_string()).unwrap_or_default();
                let order = if kind.contains("beam") { 0 } else if kind.contains("column") { 1 } else { 2 };
                sheets.entry((order, c.sheet)).or_insert_with(|| (c.title.clone(), Vec::new())).1.push(x);
            }
        }
        if !sheets.is_empty() && !p.can_run_analysis() {
            return Ok(vec!["The structural sheets are still drawn from the copy an earlier version made, because its calculations have to move to the 3D model with it. Have an engineer press Done on this set once.".into()]);
        }

        // What the copy's posts hand to their pads, the drawn ones do too.
        let to: BTreeMap<ThingId, ThingId> = pairs.iter().map(|x| (ThingId::new(x.old.to_string()), ThingId::new(x.new.to_string()))).collect();
        let mut flows = saved.flows.clone();
        for f in &saved.flows {
            let mut f = f.clone();
            let all = std::iter::once(&mut f.from).chain(&mut f.to).map(|port| to.get(&port.thing).map(|t| port.thing = t.clone())).filter(Option::is_none).count();
            if all == 0 && !flows.iter().any(|g| g.from == f.from) {
                flows.push(f);
            }
        }
        let revision = self.system().save(p, project, saved.revision, saved.root.as_ref(), &saved.model, &flows)?.revision;

        let mut notes = Vec::new();
        let mut left = Vec::new();
        for ((_, sheet), (title, on)) in &sheets {
            // One that was verified in the window has its own sheet there.
            let mut swap: Vec<(NodeRef, Option<NodeRef>)> = Vec::new();
            for x in on {
                let own = self.members.checks(x.new)?.iter().any(|c| c.sheet != *sheet);
                swap.push((x.old, (!own).then_some(x.new)));
            }
            if swap.iter().all(|s| s.1.is_none()) {
                left.push(format!("\"{title}\""));
                continue;
            }
            if let Err(e) = self.members.swap(p, *sheet, &swap) {
                notes.push(format!("\"{title}\" stays as it was and checks nothing drawn now: {e}"));
            }
        }
        if !left.is_empty() {
            notes.push(format!("Verified in the 3D window since, so these older sheets are no longer used: {}. Delete them in Analysis if you do not need them.", left.join(", ")));
        }

        let mut ops = Vec::new();
        for e in self.graph.edges_at(&scan, Some(kinds::PICK))? {
            let Some(sheet) = e.attr("sheet") else { continue };
            let key = floors.get(sheet).cloned().unwrap_or_else(|| sheet.to_string());
            let mut ends = vec![Endpoint::new("scan", scan)];
            let mut part = None;
            match (e.role("piece"), e.role("view")) {
                (Some(n), _) => {
                    let Some(x) = pairs.iter().find(|x| x.old == n) else { continue };
                    ends.push(Endpoint::new("piece", x.new));
                    part = x.header.then_some("header");
                }
                (_, Some(v)) if key != sheet => ends.push(Endpoint::new("view", v)),
                _ => continue,
            }
            let mut new = NewEdge::new(kinds::PICK, ends).attr("sheet", key).attr("show", e.attr("show").unwrap_or("true"));
            if let Some(t) = e.attr("piece") {
                new = new.attr("piece", t);
            }
            if let Some(part) = part {
                new = new.attr("part", part);
            }
            ops.extend([Op::Unlink(e.id), Op::Link(new)]);
        }
        let mut gone: BTreeSet<ses_ports::EdgeId> = BTreeSet::new();
        for (find, kind) in self.finds_of(scan)?.into_iter().map(|f| (f, kinds::MADE)).chain([(scan, kinds::BUILT)]) {
            gone.extend(self.graph.edges_at(&find, Some(kind))?.into_iter().map(|e| e.id));
        }
        ops.extend(gone.into_iter().map(Op::Unlink));

        let mut model = saved.model.clone();
        model.things.retain(|t| !saved.model.within(&t.id, &root));
        let stays = |t: &ThingId| model.get(t).is_some();
        flows.retain(|f| stays(&f.from.thing) && f.to.iter().all(|t| stays(&t.thing)));
        self.system().save_then(p, project, revision, saved.root.as_ref(), &model, &flows, move |_| Ok(ops))?;
        notes.insert(0, "The structural sheets are drawn from the 3D model now. What was picked on them and their calculations came along, and the older second copy is gone.".into());
        Ok(notes)
    }

    /// The drawn thing a sheet's piece is, and whether it is the header over
    /// it, when `model` has it.
    pub(super) fn piece_in(model: &ses_system::Model, piece: &str) -> Option<(NodeRef, bool)> {
        let (id, header) = drawn_id(piece);
        model.get(&ThingId::new(id))?;
        Some((id.parse().ok()?, header))
    }
}
