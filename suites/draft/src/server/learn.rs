//! The learner on the graph (ADR 0059).
//!
//! | node (space) | record | edges (this role, other role) |
//! |---|---|---|
//! | profile (`read_profile`, 61) | name, when, ours | `read.from` (scan, profile) |
//! | style (`read_style`, 62) | a `ses_learn::StyleTally` | `read.style` (style, scan) |
//!
//! Lessons are not stored anywhere new: they are the scan finds a person
//! has answered (`scan.is` beside `scan.proposed`, the find's status). The
//! model is rebuilt from them when any set's review changes, and kept in
//! memory only until then.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

use ses_learn::{Case, Example, GroupStyle, Model, Settings, StyleTally, likeness};
use ses_ports::{Endpoint, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, spaces};

use super::DraftService;
use crate::learn::{EditProfile, LearnedDto, LearnedFind, NONE, ProfileDto, SetProfile, answer, case_of, rules};
use crate::scan::{ScanDto, ScanReview, Status};

/// Edge kinds.
pub mod kinds {
    /// A set (role `scan`) read from an office's drawings (role `profile`).
    pub const FROM: &str = "read.from";
    /// What a set (role `scan`) looks like (role `style`).
    pub const STYLE: &str = "read.style";
}

/// How alike a new set has to look to an office's sets to be linked to it
/// without asking, and by how much it has to beat the next office.
const AUTO_LINK: f64 = 0.7;
const AUTO_MARGIN: f64 = 0.15;

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct ProfileRec {
    #[n(0)]
    name: String,
    /// Unix seconds.
    #[n(1)]
    at: i64,
    /// The office's own style: structural sheets are drawn in it.
    #[n(2)]
    ours: bool,
}

fn edge(kind: &str, a: (&str, NodeRef), b: (&str, NodeRef)) -> NewEdge {
    NewEdge::new(kind, vec![Endpoint::new(a.0, a.1), Endpoint::new(b.0, b.1)])
}

fn bad(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn settings() -> Settings {
    Settings { none_label: Some(NONE.into()), ..Settings::default() }
}

/// What a PDF's line work looks like: sheet sizes, text heights, pens and
/// layers, in paper inches. A scan has no line work and measures empty.
pub(super) fn measure(bytes: &[u8]) -> Option<StyleTally> {
    let sheets = ses_plan_read::read_all(bytes).ok()?;
    let mut t = StyleTally { sets: 1, ..Default::default() };
    for s in &sheets {
        t.add_sheet(s.width / 72.0, s.height / 72.0);
        for x in &s.texts {
            t.add_text(x.size / 72.0);
        }
        for st in s.strokes.iter().filter(|st| st.stroked) {
            let len: f64 = st.pieces.iter().flat_map(|p| p.windows(2)).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
            t.add_line(&st.layer, st.width / 72.0, len / 72.0);
        }
    }
    Some(t)
}

/// One find, ready for the learner.
struct Seen {
    id: NodeRef,
    key: String,
    case: Case,
    status: Status,
    answer: Option<String>,
}

/// Every find of a set as a case, with what a person answered.
fn cases(dto: &ScanDto, review: &ScanReview, group: Option<String>) -> Vec<Seen> {
    let pick: BTreeMap<NodeRef, (Status, &str)> = review.finds.iter().map(|f| (f.id, (f.status, f.kind.as_str()))).collect();
    let label = |id: NodeRef| -> Option<String> {
        pick.get(&id).map(|(s, k)| if *s == Status::Rejected { NONE.to_string() } else { k.to_string() })
    };
    let mut out = Vec::new();
    for v in &dto.views {
        for f in &v.finds {
            let host = f.host.and_then(label);
            let holds: Vec<String> = v.finds.iter().filter(|o| o.host == Some(f.id)).filter_map(|o| label(o.id)).collect();
            let (status, kind) = pick.get(&f.id).copied().unwrap_or((Status::Unchecked, f.proposed.as_str()));
            out.push(Seen {
                id: f.id,
                key: f.key.clone(),
                case: case_of(f, v, host.as_deref(), &holds, group.clone(), &dto.summary.name),
                status,
                answer: answer(status, kind),
            });
        }
    }
    out
}

/// The last model built, by what it was built from.
type Cached = Mutex<Option<(u64, Arc<Model>)>>;
fn cache() -> &'static Cached {
    static C: OnceLock<Cached> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

impl DraftService {
    fn declare_learn(&self) -> SesResult<()> {
        self.graph.declare(&[spaces::SCAN, spaces::SCAN_VIEW, spaces::SCAN_FIND, spaces::KIND_LIBRARY, spaces::READ_PROFILE, spaces::READ_STYLE])?;
        Ok(())
    }

    /// The other ends of `node`'s `kind` edges where it plays `me`.
    fn ends(&self, node: NodeRef, kind: &str, me: &str, other: &str) -> SesResult<Vec<(NodeRef, ses_ports::Edge)>> {
        Ok(self.graph.edges_at(&node, Some(kind))?.into_iter().filter(|e| e.role(me) == Some(node)).filter_map(|e| e.role(other).map(|o| (o, e))).collect())
    }

    pub(super) fn profile_of(&self, scan: NodeRef) -> SesResult<Option<NodeRef>> {
        Ok(self.ends(scan, kinds::FROM, "scan", "profile")?.first().map(|(p, _)| *p))
    }

    fn profile_rec(&self, id: NodeRef) -> SesResult<ProfileRec> {
        if id.space != spaces::READ_PROFILE.id {
            return Err(bad("That is not a reading profile."));
        }
        self.graph.get_cbor::<ProfileRec>(&id)?.ok_or_else(|| SesError::NotFound("Reading profile not found".into()))
    }

    fn style_of(&self, scan: NodeRef) -> SesResult<Option<StyleTally>> {
        let Some((s, _)) = self.ends(scan, kinds::STYLE, "scan", "style")?.into_iter().next() else { return Ok(None) };
        Ok(self.graph.get_cbor::<StyleTally>(&s)?)
    }

    /// Nodes the learner keeps for a set, to delete with it.
    pub(super) fn learn_nodes(&self, scan: NodeRef) -> SesResult<Vec<NodeRef>> {
        Ok(self.ends(scan, kinds::STYLE, "scan", "style")?.into_iter().map(|(s, _)| s).collect())
    }

    /// Sets linked to a profile.
    fn profile_sets(&self, profile: NodeRef) -> SesResult<Vec<NodeRef>> {
        Ok(self.ends(profile, kinds::FROM, "profile", "scan")?.into_iter().map(|(s, _)| s).collect())
    }

    /// What a profile's sets look like together (leaving one set out).
    fn profile_style(&self, profile: NodeRef, except: Option<NodeRef>) -> SesResult<StyleTally> {
        let mut t = StyleTally::default();
        for s in self.profile_sets(profile)?.into_iter().filter(|s| Some(*s) != except) {
            if let Some(x) = self.style_of(s)? {
                t.merge(&x);
            }
        }
        Ok(t)
    }

    /// Profiles a measured set looks like, most alike first.
    fn likely(&self, tally: &StyleTally, except: NodeRef) -> SesResult<Vec<(NodeRef, String, f64)>> {
        let mut out = Vec::new();
        for (id, rec) in self.profiles_raw()? {
            if let Some(l) = likeness(tally, &self.profile_style(id, Some(except))?) {
                out.push((id, rec.name, l));
            }
        }
        out.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
        Ok(out)
    }

    fn profiles_raw(&self) -> SesResult<Vec<(NodeRef, ProfileRec)>> {
        let mut v: Vec<(NodeRef, ProfileRec)> = self.graph.list(spaces::READ_PROFILE)?.into_iter().filter_map(|(id, bytes)| ses_ports::cbor::decode::<ProfileRec>(&bytes).ok().map(|r| (id, r))).collect();
        v.sort_by(|a, b| a.1.name.to_ascii_lowercase().cmp(&b.1.name.to_ascii_lowercase()).then(a.0.cmp(&b.0)));
        Ok(v)
    }

    /// After a set is read: keep what it looks like, and link it to the
    /// office it clearly came from. Never fails the read.
    pub(super) fn after_read(&self, scan: NodeRef, bytes: &[u8]) {
        let run = || -> SesResult<()> {
            self.declare_learn()?;
            let Some(t) = measure(bytes) else { return Ok(()) };
            let node = self.graph.alloc_node(spaces::READ_STYLE)?;
            let mut ops = vec![Op::put_cbor(node, &t)?, Op::Link(edge(kinds::STYLE, ("style", node), ("scan", scan)))];
            let likely = self.likely(&t, scan)?;
            if let Some((p, _, l)) = likely.first()
                && *l >= AUTO_LINK
                && likely.get(1).is_none_or(|n| l - n.2 >= AUTO_MARGIN)
            {
                ops.push(Op::Link(edge(kinds::FROM, ("scan", scan), ("profile", *p))));
            }
            self.graph.apply(ops)?;
            Ok(())
        };
        if let Err(e) = run() {
            tracing::warn!("reading profile not updated for {scan}: {e}");
        }
    }

    /// The model, built from every answered find on every set.
    fn model(&self) -> SesResult<Arc<Model>> {
        self.declare_learn()?;
        let scans: Vec<NodeRef> = self.graph.list(spaces::SCAN)?.into_iter().map(|(id, _)| id).collect();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (Arc::as_ptr(&self.graph) as *const () as usize).hash(&mut h);
        for s in &scans {
            s.hash(&mut h);
            self.graph.version(s)?.hash(&mut h);
            self.profile_of(*s)?.hash(&mut h);
        }
        let key = h.finish();
        if let Some((k, m)) = cache().lock().ok().and_then(|c| c.clone())
            && k == key
        {
            return Ok(m);
        }
        let mut lessons = Vec::new();
        for s in scans {
            let dto = self.scan_dto(s, false)?;
            let review = self.review_of(s)?.review;
            let group = self.profile_of(s)?.map(|p| p.to_string());
            for seen in cases(&dto, &review, group) {
                if let Some(a) = seen.answer {
                    lessons.push(Example::new(seen.case, a));
                }
            }
        }
        let m = Arc::new(Model::train(lessons, rules(), settings()));
        if let Ok(mut c) = cache().lock() {
            *c = Some((key, m.clone()));
        }
        Ok(m)
    }

    /// What the learner makes of one set.
    pub fn learned(&self, p: &Principal, id: NodeRef) -> SesResult<LearnedDto> {
        let project = self.scan_project(id)?;
        self.access(p, project)?;
        let model = self.model()?;
        let dto = self.scan_dto(id, false)?;
        let review = self.review_of(id)?.review;
        let profile = self.profile_of(id)?;
        let seen = cases(&dto, &review, profile.map(|p| p.to_string()));
        let mut finds = Vec::new();
        let mut todo = Vec::new();
        for (i, s) in seen.iter().enumerate() {
            let f = LearnedFind::of(s.id, &s.key, &model.suggest(&s.case));
            if s.status == Status::Unchecked {
                todo.push((f.doubt, i, s.id));
            }
            finds.push(f);
        }
        todo.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let tally = self.style_of(id)?.filter(|t| !t.is_empty());
        Ok(LearnedDto {
            profile,
            profile_name: match profile {
                Some(p) => self.profile_rec(p)?.name,
                None => String::new(),
            },
            likely: match &tally {
                Some(t) => self.likely(t, id)?,
                None => Vec::new(),
            },
            lessons: model.len(),
            profile_lessons: profile.map(|p| model.group_len(&p.to_string())).unwrap_or(0),
            finds,
            order: todo.into_iter().map(|(_, _, id)| id).collect(),
            style: tally.map(|t| t.usual()),
            writes_as: self.writer(id)?.map(|(_, name, _)| name),
        })
    }

    fn profile_dto(&self, id: NodeRef, rec: ProfileRec, model: &Model) -> SesResult<ProfileDto> {
        let style = self.profile_style(id, None)?;
        let g = id.to_string();
        let mut answers = model.answers(Some(&g));
        answers.truncate(12);
        let mut words = model.telling_words(Some(&g), 3);
        words.truncate(12);
        Ok(ProfileDto {
            id,
            name: rec.name,
            ours: rec.ours,
            sets: self.profile_sets(id)?.len(),
            lessons: model.group_len(&g),
            style: (!style.is_empty()).then(|| style.usual()),
            answers,
            words,
        })
    }

    pub fn list_profiles(&self, p: &Principal) -> SesResult<Vec<ProfileDto>> {
        if !crate::drafts(p) {
            return Err(SesError::Forbidden("Reading profiles are for people who draft.".into()));
        }
        let model = self.model()?;
        self.profiles_raw()?.into_iter().map(|(id, rec)| self.profile_dto(id, rec, &model)).collect()
    }

    /// Rename a profile, or mark it as the office's own style.
    pub fn edit_profile(&self, p: &Principal, id: NodeRef, version: Option<u64>, body: EditProfile) -> SesResult<ProfileDto> {
        if !crate::drafts(p) {
            return Err(SesError::Forbidden("Reading profiles are for people who draft.".into()));
        }
        let _lock = self.graph.command();
        let mut rec = self.profile_rec(id)?;
        let now_v = self.graph.version(&id)?;
        if let Some(v) = version
            && v != now_v
        {
            return Err(SesError::Conflict(format!("Someone changed this profile since you opened it (revision {now_v}, yours {v}).")));
        }
        let mut ops = vec![Op::Expect { node: id, version: now_v }];
        if let Some(n) = body.name.map(|n| n.trim().to_string()) {
            if n.is_empty() || n.len() > 120 {
                return Err(bad("A profile needs a name of up to 120 characters."));
            }
            rec.name = n;
        }
        if let Some(o) = body.ours {
            // One office is ours.
            if o {
                for (other, mut r) in self.profiles_raw()?.into_iter().filter(|(o, r)| *o != id && r.ours) {
                    r.ours = false;
                    ops.push(Op::put_cbor(other, &r)?);
                }
            }
            rec.ours = o;
        }
        ops.push(Op::put_cbor(id, &rec)?);
        self.graph.apply(ops)?;
        drop(_lock);
        self.profile_dto(id, rec, &*self.model()?)
    }

    /// Link a set to an office (a new one when named), or to none.
    pub fn set_scan_profile(&self, p: &Principal, scan: NodeRef, body: SetProfile) -> SesResult<LearnedDto> {
        let project = self.scan_project(scan)?;
        self.edit_access(p, project)?;
        self.declare_learn()?;
        let _lock = self.graph.command();
        let mut ops = Vec::new();
        let target = match (body.new_name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()), body.profile) {
            (Some(name), _) => {
                if name.len() > 120 {
                    return Err(bad("A profile needs a name of up to 120 characters."));
                }
                let id = self.graph.alloc_node(spaces::READ_PROFILE)?;
                ops.push(Op::put_cbor(id, &ProfileRec { name, at: now(), ours: false })?);
                Some(id)
            }
            (None, Some(id)) => {
                self.profile_rec(id)?;
                Some(id)
            }
            (None, None) => None,
        };
        for (_, e) in self.ends(scan, kinds::FROM, "scan", "profile")? {
            ops.push(Op::Unlink(e.id));
        }
        if let Some(t) = target {
            ops.push(Op::Link(edge(kinds::FROM, ("scan", scan), ("profile", t))));
        }
        self.graph.apply(ops)?;
        drop(_lock);
        let name = self.scan_dto(scan, false)?.summary.name;
        match target {
            Some(t) => self.note(project, p, &format!("Linked \"{name}\" to reading profile \"{}\"", self.profile_rec(t)?.name)),
            None => self.note(project, p, &format!("Unlinked \"{name}\" from its reading profile")),
        }
        self.learned(p, scan)
    }

    /// The profile whose style the sheets are drawn in: the office's own
    /// when one is marked, else the set's office.
    fn writer(&self, scan: NodeRef) -> SesResult<Option<(NodeRef, String, StyleTally)>> {
        let ours = self.profiles_raw()?.into_iter().find(|(_, r)| r.ours);
        let pick = match ours {
            Some((id, r)) => Some((id, r.name)),
            None => match self.profile_of(scan)? {
                Some(id) => Some((id, self.profile_rec(id)?.name)),
                None => None,
            },
        };
        let Some((id, name)) = pick else { return Ok(None) };
        let t = self.profile_style(id, None)?;
        Ok((!t.is_empty()).then_some((id, name, t)))
    }

    /// The style to draw a set's structural sheets in, if one was learnt.
    pub(super) fn sheet_style(&self, scan: NodeRef) -> SesResult<Option<GroupStyle>> {
        self.declare_learn()?;
        Ok(self.writer(scan)?.map(|(_, _, t)| t.usual()))
    }
}
