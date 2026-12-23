//! The textbook on the graph, and the marks people make on it.
//!
//! Books, topics and textbooks are nodes in `BOOK_ITEM` at
//! content-addressed ids ([`crate::ids`]). Structure is edges:
//! `book.has` (book, topic) and `book.cites` (topic, source), where a
//! source is a textbook node or a provision node of the code library, so
//! "which topics rest on NDS Eq. 3.3-6?" is a walk from that provision.
//!
//! [`seed`] imports the release's `.book` files once per release (a stamp
//! holds their hash). It writes only what differs: a rewritten topic is a
//! new revision of the same node, and the ledger keeps the old text.
//!
//! A mark is a small record in `BOOK_MARK` (when, who, agree or not, the
//! hash of the topic text it was made against, an optional note), tied to
//! the topic and the person by one `book.verifies` edge whose `point`
//! attribute says what was verified: a cite (`cite:<edge id>`), the
//! derivation, or the worked example. Each engineer's newest mark on a point
//! is what they say of it; older ones are its history. A point is verified
//! once [`AUDITORS`] different engineers agree and none disagrees
//! (ADR 0131).

use std::collections::BTreeMap;

use minicbor::{Decode, Encode};
use serde::{Deserialize, Serialize};
use ses_ports::{Edge, EdgeId, Endpoint, Graph, GraphError, GraphExt, GraphResult, NewEdge, NodeRef, Op};

use crate::audit::ProvenView;
use crate::parse::{Library, Part, Source, release};
use crate::{BOOK_ITEM, BOOK_MARK, ids, kinds};

/// Payload of a `BOOK_ITEM` node.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub enum BookRec {
    #[n(0)]
    Source {
        #[n(0)]
        key: String,
        #[n(1)]
        title: String,
        #[n(2)]
        by: String,
        #[n(3)]
        note: String,
    },
    #[n(1)]
    Book {
        #[n(0)]
        method: String,
        #[n(1)]
        title: String,
        #[n(2)]
        intro: String,
    },
    #[n(2)]
    Topic {
        #[n(0)]
        method: String,
        #[n(1)]
        key: String,
        #[n(2)]
        title: String,
        #[n(3)]
        steps: Vec<String>,
        #[n(4)]
        views: Vec<String>,
        #[n(5)]
        eqs: Vec<String>,
        #[n(6)]
        parts: Vec<PartRec>,
        /// Hash of everything a reader verifies (text, equations, cites).
        #[n(7)]
        hash: u64,
    },
    #[n(3)]
    Stamp {
        #[n(0)]
        hash: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PartRec {
    #[n(0)]
    pub kind: String,
    #[n(1)]
    pub text: String,
}

/// A stored mark.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MarkRec {
    /// Unix seconds.
    #[n(0)]
    pub at: u64,
    /// The person's name when they marked it.
    #[n(1)]
    pub by: String,
    /// 0 cleared, 1 agrees, 2 does not agree.
    #[n(2)]
    pub state: u8,
    /// The topic's text hash when it was marked.
    #[n(3)]
    pub hash: u64,
    #[n(4)]
    pub note: String,
}

/// How many different engineers must agree on a point.
pub const AUDITORS: usize = 2;

/// The points of a topic that are not cites.
pub const DERIVATION: &str = "derivation";
pub const EXAMPLE: &str = "example";

/// Import the release built into this binary. Returns the ops applied.
pub fn seed(graph: &dyn Graph) -> GraphResult<usize> {
    let hash = ids::hash64(&crate::SOURCES.iter().map(|(_, t)| *t).collect::<Vec<_>>());
    seed_library(graph, release(), hash)
}

/// Import `lib`, writing only what differs, and stamp it with `hash`.
pub fn seed_library(graph: &dyn Graph, lib: &Library, hash: u64) -> GraphResult<usize> {
    let _lock = graph.command();
    if let Some(BookRec::Stamp { hash: h }) = graph.get_cbor::<BookRec>(&ids::stamp())?
        && h == hash
    {
        return Ok(0);
    }
    let mut ops = Vec::new();
    let ensure = |ops: &mut Vec<Op>, node: NodeRef, rec: BookRec| -> GraphResult<()> {
        if graph.get_cbor::<BookRec>(&node)?.as_ref() != Some(&rec) {
            ops.push(Op::put_cbor(node, &rec)?);
        }
        Ok(())
    };
    for s in &lib.sources {
        ensure(
            &mut ops,
            ids::source(&s.key),
            BookRec::Source { key: s.key.clone(), title: s.title.clone(), by: s.by.clone(), note: s.note.clone() },
        )?;
    }
    let codes = ses_codes::outline::catalog();
    for b in &lib.books {
        let book = ids::book(&b.method);
        ensure(&mut ops, book, BookRec::Book { method: b.method.clone(), title: b.title.clone(), intro: b.intro.clone() })?;
        let mut has = Vec::new();
        for (seq, t) in b.topics.iter().enumerate() {
            let topic = ids::topic(&b.method, &t.key);
            ensure(
                &mut ops,
                topic,
                BookRec::Topic {
                    method: b.method.clone(),
                    key: t.key.clone(),
                    title: t.title.clone(),
                    steps: t.steps.clone(),
                    views: t.views.clone(),
                    eqs: t.eqs.clone(),
                    parts: t.parts.iter().map(|p| PartRec { kind: p.kind.clone(), text: p.text.clone() }).collect(),
                    hash: ids::hash64(&[&t.text_for_hash()]),
                },
            )?;
            has.push(ids::edge(
                NewEdge::new(kinds::HAS, vec![Endpoint::new("book", book), Endpoint::new("topic", topic)])
                    .attr("seq", seq.to_string()),
                &[],
            ));
            let mut cites = Vec::new();
            for (k, c) in t.cites.iter().enumerate() {
                let source = match codes.edition_by_key(&c.source) {
                    Some(ed) => {
                        let p = ses_codes::ids::provision(&ed.id, &c.at);
                        // The code library is imported first; a provision it
                        // lacks is caught by the parse test, not linked here.
                        if graph.get(&p)?.is_none() {
                            continue;
                        }
                        p
                    }
                    None => ids::source(&c.source),
                };
                let mut e = NewEdge::new(kinds::CITES, vec![Endpoint::new("topic", topic), Endpoint::new("source", source)])
                    .attr("at", c.at.clone())
                    .attr("claim", c.claim.clone())
                    .attr("seq", k.to_string());
                if c.verify {
                    e = e.attr("verify", "1");
                }
                cites.push(ids::edge(e, &["at"]));
            }
            reconcile(graph, &mut ops, topic, kinds::CITES, "topic", cites)?;
        }
        reconcile(graph, &mut ops, book, kinds::HAS, "book", has)?;
    }
    ensure(&mut ops, ids::stamp(), BookRec::Stamp { hash })?;
    let n = ops.len();
    if n > 0 {
        graph.apply(ops)?;
    }
    Ok(n)
}

/// Make the `kind` edges whose `role` is `subject` exactly `wanted`.
fn reconcile(graph: &dyn Graph, ops: &mut Vec<Op>, subject: NodeRef, kind: &str, role: &str, wanted: Vec<Edge>) -> GraphResult<()> {
    let have: BTreeMap<EdgeId, Edge> = graph
        .edges_at(&subject, Some(kind))?
        .into_iter()
        .filter(|e| e.role(role) == Some(subject))
        .map(|e| (e.id, e))
        .collect();
    for e in &wanted {
        match have.get(&e.id) {
            Some(old) if old.attrs == e.attrs && old.endpoints == e.endpoints => {}
            _ => ops.push(Op::LinkAs(e.clone())),
        }
    }
    for id in have.keys() {
        if !wanted.iter().any(|e| e.id == *id) {
            ops.push(Op::Unlink(*id));
        }
    }
    Ok(())
}

// ---- views --------------------------------------------------------------

/// A book in the list.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BookSummary {
    pub method: String,
    pub title: String,
    pub topics: usize,
    pub points: usize,
    pub verified: usize,
    /// One engineer agrees; a second is needed.
    #[serde(default)]
    pub once: usize,
    #[serde(default)]
    pub disputed: usize,
    pub stale: usize,
    #[serde(default)]
    pub proven: Option<ProvenView>,
}

/// A book as a page and a printed copy read it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BookView {
    pub method: String,
    pub title: String,
    pub intro: String,
    pub topics: Vec<TopicView>,
    /// The textbooks the topics cite.
    pub sources: Vec<Source>,
    pub points: usize,
    /// Points two engineers agree on.
    pub verified: usize,
    /// Points one engineer agrees on.
    #[serde(default)]
    pub once: usize,
    pub disputed: usize,
    pub stale: usize,
    /// Hash of every topic's text: what a "proven" was given for.
    #[serde(default)]
    pub hash: String,
    /// The calculator is marked proven. From the store this may be for an
    /// older version or text; [`BookView::settle`] moves such a one to
    /// `was_proven`.
    #[serde(default)]
    pub proven: Option<ProvenView>,
    /// It was proven until it changed.
    #[serde(default)]
    pub was_proven: Option<ProvenView>,
}

impl BookView {
    /// Two engineers agree on every point.
    pub fn audited(&self) -> bool {
        self.points > 0 && self.verified == self.points
    }

    /// Keep "proven" only when it is for this major version and text.
    pub fn settle(mut self, major: u32) -> Self {
        if !self.is_proven(major) {
            self.was_proven = self.proven.take();
        }
        self
    }

    /// "3 of 24 points checked by two engineers, 5 by one, 1 disputed".
    pub fn progress(&self) -> String {
        let mut out = format!("{} of {} points checked by two engineers", self.verified, self.points);
        for (n, what) in [(self.once, "by one"), (self.disputed, "disputed"), (self.stale, "to check again because the text changed")] {
            if n > 0 {
                out.push_str(&format!(", {n} {what}"));
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TopicView {
    pub node: Option<NodeRef>,
    pub key: String,
    pub title: String,
    pub steps: Vec<String>,
    pub views: Vec<String>,
    pub eqs: Vec<String>,
    pub parts: Vec<Part>,
    pub checks: Vec<CheckView>,
}

/// One point a reader verifies.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CheckView {
    /// `cite:<edge id>`, `derivation` or `example`.
    pub point: String,
    /// `code`, `book`, `derivation`, `example`.
    pub kind: String,
    /// What to open: "NDS 2024 Eq. 3.3-6 Beam stability factor".
    pub label: String,
    /// What it should support.
    pub claim: String,
    /// The location (page, chapter) is not confirmed.
    pub verify_loc: bool,
    /// The code provision, to open in the code library.
    pub provision: Option<NodeRef>,
    /// Each engineer's newest mark, oldest first. Withdrawn marks are left
    /// out.
    pub marks: Vec<MarkView>,
}

/// Where a point stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Open,
    /// One engineer agrees.
    Once,
    /// [`AUDITORS`] engineers agree.
    Verified,
    /// Someone does not agree.
    Disputed,
    /// Marked only against older text.
    Stale,
}

impl CheckView {
    /// Different engineers who agree with the text as it stands.
    pub fn agreed(&self) -> usize {
        self.marks.iter().filter(|m| m.agrees()).count()
    }

    pub fn state(&self) -> CheckState {
        if self.marks.iter().any(|m| m.state == "disagrees" && !m.stale) {
            CheckState::Disputed
        } else if self.agreed() >= AUDITORS {
            CheckState::Verified
        } else if self.agreed() > 0 {
            CheckState::Once
        } else if self.marks.is_empty() {
            CheckState::Open
        } else {
            CheckState::Stale
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MarkView {
    #[serde(default)]
    pub person: Option<NodeRef>,
    pub by: String,
    pub at: u64,
    /// `agrees`, `disagrees`, `cleared`.
    pub state: String,
    /// The topic changed after this mark.
    pub stale: bool,
    pub note: String,
}

impl MarkView {
    pub fn agrees(&self) -> bool {
        self.state == "agrees" && !self.stale
    }
}

/// A mark as asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkInput {
    pub topic: NodeRef,
    pub point: String,
    /// `agrees`, `disagrees` or `cleared`.
    pub state: String,
    #[serde(default)]
    pub note: String,
}

impl From<BookView> for BookSummary {
    fn from(v: BookView) -> Self {
        BookSummary {
            method: v.method,
            title: v.title,
            topics: v.topics.len(),
            points: v.points,
            verified: v.verified,
            once: v.once,
            disputed: v.disputed,
            stale: v.stale,
            proven: v.proven,
        }
    }
}

/// Every book on the graph, by title.
pub fn books(graph: &dyn Graph) -> GraphResult<Vec<BookView>> {
    let mut out = Vec::new();
    for (_, bytes) in graph.list(BOOK_ITEM)? {
        if let Ok(BookRec::Book { method, .. }) = ses_ports::cbor::decode::<BookRec>(&bytes)
            && let Some(v) = book_view(graph, &method)?
        {
            out.push(v);
        }
    }
    out.sort_by(|a, b| a.title.cmp(&b.title));
    Ok(out)
}

/// The book of `method`, with every point's newest mark. `None`: no book.
pub fn book_view(graph: &dyn Graph, method: &str) -> GraphResult<Option<BookView>> {
    let book = ids::book(method);
    let Some(BookRec::Book { title, intro, .. }) = graph.get_cbor::<BookRec>(&book)? else {
        return Ok(None);
    };
    let mut has: Vec<(usize, NodeRef)> = graph
        .edges_at(&book, Some(kinds::HAS))?
        .into_iter()
        .filter(|e| e.role("book") == Some(book))
        .filter_map(|e| Some((e.attr("seq")?.parse().ok()?, e.role("topic")?)))
        .collect();
    has.sort();
    let mut v = BookView { method: method.into(), title, intro, ..Default::default() };
    let mut sources: BTreeMap<String, Source> = BTreeMap::new();
    let mut hashes: Vec<String> = Vec::new();
    for (_, node) in has {
        let Some(BookRec::Topic { key, title, steps, views, eqs, parts, hash, .. }) = graph.get_cbor::<BookRec>(&node)? else {
            continue;
        };
        let marks = marks_by_person(graph, node, hash)?;
        hashes.push(hash.to_string());
        let mut checks = Vec::new();
        let mut cites: Vec<Edge> = graph
            .edges_at(&node, Some(kinds::CITES))?
            .into_iter()
            .filter(|e| e.role("topic") == Some(node))
            .collect();
        cites.sort_by_key(|e| e.attr("seq").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0));
        for e in cites {
            let Some(src) = e.role("source") else { continue };
            let at = e.attr("at").unwrap_or_default().to_string();
            let (kind, label, provision) = if src.space == BOOK_ITEM.id {
                let Some(BookRec::Source { key, title, by, note }) = graph.get_cbor::<BookRec>(&src)? else {
                    continue;
                };
                let label = format!("{title}, {at}");
                sources.entry(key.clone()).or_insert(Source { key, title, by, note });
                ("book", label, None)
            } else {
                let label = match graph.get_cbor::<ses_codes::store::LibRec>(&src)? {
                    Some(ses_codes::store::LibRec::Provision { edition, loc, title, .. }) => format!("{edition} {loc}, {title}"),
                    _ => at.clone(),
                };
                ("code", label, Some(src))
            };
            let point = format!("cite:{:032x}", e.id.0);
            checks.push(CheckView {
                marks: marks.get(&point).cloned().unwrap_or_default(),
                point,
                kind: kind.into(),
                label,
                claim: e.attr("claim").unwrap_or_default().into(),
                verify_loc: e.attr("verify") == Some("1"),
                provision,
            });
        }
        if parts.iter().any(|p| p.kind == DERIVATION) {
            checks.push(CheckView {
                point: DERIVATION.into(),
                kind: DERIVATION.into(),
                label: "Derivation".into(),
                claim: "Each line of the derivation follows from the one before, and its assumptions are stated.".into(),
                marks: marks.get(DERIVATION).cloned().unwrap_or_default(),
                ..Default::default()
            });
        }
        if !steps.is_empty() {
            checks.push(CheckView {
                point: EXAMPLE.into(),
                kind: EXAMPLE.into(),
                label: "Worked example".into(),
                claim: "Done again by hand from this topic's equations, the example gives the same numbers as SES.".into(),
                marks: marks.get(EXAMPLE).cloned().unwrap_or_default(),
                ..Default::default()
            });
        }
        for c in &checks {
            v.points += 1;
            match c.state() {
                CheckState::Verified => v.verified += 1,
                CheckState::Once => v.once += 1,
                CheckState::Disputed => v.disputed += 1,
                CheckState::Stale => v.stale += 1,
                CheckState::Open => {}
            }
        }
        v.topics.push(TopicView {
            node: Some(node),
            key,
            title,
            steps,
            views,
            eqs,
            parts: parts.into_iter().map(|p| Part { kind: p.kind, text: p.text }).collect(),
            checks,
        });
    }
    v.sources = sources.into_values().collect();
    v.hash = format!("{:016x}", ids::hash64(&hashes.iter().map(String::as_str).collect::<Vec<_>>()));
    v.proven = crate::audit::proven(graph, book)?;
    Ok(Some(v))
}

/// The release's book of `method` as a view with no marks, read from the
/// built-in `.book` files instead of the graph: for a print when the
/// server cannot be reached, and for tests. Points are numbered the same
/// way the graph numbers them only for the derivation and the example.
pub fn preview(method: &str) -> Option<BookView> {
    let lib = release();
    let b = lib.book(method)?;
    let codes = ses_codes::outline::catalog();
    let mut v = BookView { method: b.method.clone(), title: b.title.clone(), intro: b.intro.clone(), ..Default::default() };
    let mut sources: BTreeMap<String, Source> = BTreeMap::new();
    for t in &b.topics {
        let mut checks = Vec::new();
        for (k, c) in t.cites.iter().enumerate() {
            let (kind, label) = match codes.edition_by_key(&c.source) {
                Some(ed) => {
                    let title = ed.provision(&c.at).map(|p| p.title.clone()).unwrap_or_default();
                    ("code", format!("{} {}, {title}", ed.id, c.at))
                }
                None => {
                    let s = lib.source(&c.source)?;
                    sources.entry(s.key.clone()).or_insert_with(|| s.clone());
                    ("book", format!("{}, {}", s.title, c.at))
                }
            };
            checks.push(CheckView {
                point: format!("cite#{k}"),
                kind: kind.into(),
                label,
                claim: c.claim.clone(),
                verify_loc: c.verify,
                ..Default::default()
            });
        }
        if t.parts.iter().any(|p| p.kind == DERIVATION) {
            checks.push(CheckView { point: DERIVATION.into(), kind: DERIVATION.into(), label: "Derivation".into(), claim: "Each line of the derivation follows from the one before, and its assumptions are stated.".into(), ..Default::default() });
        }
        if !t.steps.is_empty() {
            checks.push(CheckView { point: EXAMPLE.into(), kind: EXAMPLE.into(), label: "Worked example".into(), claim: "Done again by hand from this topic's equations, the example gives the same numbers as SES.".into(), ..Default::default() });
        }
        v.points += checks.len();
        v.topics.push(TopicView {
            node: None,
            key: t.key.clone(),
            title: t.title.clone(),
            steps: t.steps.clone(),
            views: t.views.clone(),
            eqs: t.eqs.clone(),
            parts: t.parts.clone(),
            checks,
        });
    }
    v.sources = sources.into_values().collect();
    Some(v)
}

fn state_name(s: u8) -> &'static str {
    match s {
        1 => "agrees",
        2 => "disagrees",
        _ => "cleared",
    }
}

/// point → each person's newest mark on `topic`, withdrawn ones left out.
fn marks_by_person(graph: &dyn Graph, topic: NodeRef, hash: u64) -> GraphResult<BTreeMap<String, Vec<MarkView>>> {
    let mut best: BTreeMap<(String, NodeRef), (u64, u64, MarkView)> = BTreeMap::new();
    for e in graph.edges_at(&topic, Some(kinds::VERIFIES))? {
        if e.role("topic") != Some(topic) {
            continue;
        }
        let (Some(point), Some(mark), Some(person)) = (e.attr("point"), e.role("mark"), e.role("by")) else { continue };
        let Some(rec) = graph.get_cbor::<MarkRec>(&mark)? else { continue };
        // Same second: the later-written mark (its ledger version) wins.
        let order = graph.version(&mark).unwrap_or(0);
        let view = MarkView {
            person: Some(person),
            by: rec.by,
            at: rec.at,
            state: state_name(rec.state).into(),
            stale: rec.hash != hash,
            note: rec.note,
        };
        let key = (rec.at, mark.id as u64 ^ order);
        match best.get(&(point.to_string(), person)) {
            Some((at, tie, _)) if (*at, *tie) >= key => {}
            _ => {
                best.insert((point.to_string(), person), (key.0, key.1, view));
            }
        }
    }
    let mut out: BTreeMap<String, Vec<MarkView>> = BTreeMap::new();
    for ((point, _), (_, _, v)) in best {
        if v.state != "cleared" {
            out.entry(point).or_default().push(v);
        }
    }
    for v in out.values_mut() {
        v.sort_by_key(|m| m.at);
    }
    Ok(out)
}

/// Record a mark by `person` (named `name`) at unix time `at`.
pub fn record_mark(graph: &dyn Graph, input: &MarkInput, person: NodeRef, name: &str, at: u64) -> GraphResult<MarkView> {
    let bad = |m: &str| GraphError::Invalid(m.to_string());
    let state = match input.state.as_str() {
        "agrees" => 1,
        "disagrees" => 2,
        "cleared" => 0,
        _ => return Err(bad("state is agrees, disagrees or cleared")),
    };
    if state == 2 && input.note.trim().is_empty() {
        return Err(bad("say what does not agree"));
    }
    let _lock = graph.command();
    let Some(BookRec::Topic { method, hash, parts, steps, .. }) = graph.get_cbor::<BookRec>(&input.topic)? else {
        return Err(bad("that is not a textbook topic"));
    };
    let known = match input.point.as_str() {
        DERIVATION => parts.iter().any(|p| p.kind == DERIVATION),
        EXAMPLE => !steps.is_empty(),
        p => p.strip_prefix("cite:").and_then(|h| u128::from_str_radix(h, 16).ok()).is_some_and(|id| {
            graph
                .edge(EdgeId(id))
                .ok()
                .flatten()
                .is_some_and(|e| e.kind == kinds::CITES && e.role("topic") == Some(input.topic))
        }),
    };
    if !known {
        return Err(bad(&format!("no such point on this topic of {method}")));
    }
    let rec = MarkRec { at, by: name.to_string(), state, hash, note: input.note.trim().to_string() };
    let node = graph.alloc_node(BOOK_MARK)?;
    graph.apply(vec![
        Op::put_cbor(node, &rec)?,
        Op::Link(
            NewEdge::new(
                kinds::VERIFIES,
                vec![Endpoint::new("mark", node), Endpoint::new("topic", input.topic), Endpoint::new("by", person)],
            )
            .attr("point", input.point.clone()),
        ),
    ])?;
    Ok(MarkView { person: Some(person), by: rec.by, at, state: state_name(state).into(), stale: false, note: rec.note })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_all;
    use ses_ports::spaces;

    fn graph() -> (tempfile::TempDir, ses_graph::GraphDb) {
        let dir = tempfile::tempdir().unwrap();
        let g = ses_graph::GraphDb::open(dir.path()).unwrap();
        g.declare(&[ses_codes::CODE_LIBRARY, BOOK_ITEM, BOOK_MARK, spaces::AUDIT_RECORD, spaces::PERSON]).unwrap();
        ses_codes::seed_document(&g).unwrap();
        (dir, g)
    }

    #[test]
    fn release_seeds_once_and_links_code_and_textbooks() {
        let (_d, g) = graph();
        let n = seed(&g).unwrap();
        assert!(n > 10, "{n}");
        assert_eq!(seed(&g).unwrap(), 0, "a second start writes nothing");
        let v = book_view(&g, "wood.beam").unwrap().expect("wood beam book");
        assert!(v.topics.len() >= 8, "{}", v.topics.len());
        let lib = release().book("wood.beam").unwrap();
        let cited: usize = lib.topics.iter().map(|t| t.cites.len()).sum();
        let linked: usize = v.topics.iter().flat_map(|t| &t.checks).filter(|c| c.point.starts_with("cite:")).count();
        assert_eq!(cited, linked, "every cite is an edge to its source");
        assert!(v.topics.iter().flat_map(|t| &t.checks).any(|c| c.kind == "code" && c.provision.is_some()));
        assert!(!v.sources.is_empty());
        assert_eq!(v.verified, 0);
        // The offline preview has the same topics and points.
        let p = preview("wood.beam").unwrap();
        assert_eq!(p.topics.len(), v.topics.len());
        assert_eq!(p.points, v.points);
        // A provision knows which topics rest on it.
        let p = ses_codes::ids::provision("NDS 2024", "Eq. 3.3-6");
        assert!(g.edges_at(&p, Some(kinds::CITES)).unwrap().iter().any(|e| e.role("source") == Some(p)));
    }

    #[test]
    fn a_point_needs_two_engineers_and_goes_stale_on_new_text() {
        let (_d, g) = graph();
        let aj = g.alloc_node(spaces::PERSON).unwrap();
        let text = |claim: &str| {
            format!(
                "book m.t | T\ntopic a | A\nsteps Bending\ncite nds-2024 @ 3.3 | {claim}\nidea\n  i\nderivation\n  d\n"
            )
        };
        let lib = parse_all(&[("t", &text("flexure"))]).unwrap();
        seed_library(&g, &lib, 1).unwrap();
        let v = book_view(&g, "m.t").unwrap().unwrap();
        let t = &v.topics[0];
        assert_eq!(t.checks.len(), 3, "a cite, the derivation, the example");
        let cite = t.checks[0].point.clone();
        let topic = t.node.unwrap();
        let kim = g.alloc_node(spaces::PERSON).unwrap();
        let by = |who, name: &str, point: &str, state: &str, note: &str, at| {
            record_mark(&g, &MarkInput { topic, point: point.into(), state: state.into(), note: note.into() }, who, name, at)
        };
        let m = |point: &str, state: &str, note: &str, at| by(aj, "aj", point, state, note, at);
        m(&cite, "agrees", "", 10).unwrap();
        m(DERIVATION, "agrees", "", 10).unwrap();
        assert!(m("example", "disagrees", "", 11).is_err(), "a disagreement needs a note");
        m("example", "disagrees", "M is off by 2%", 11).unwrap();
        assert!(m("cite:00", "agrees", "", 12).is_err());
        let v = book_view(&g, "m.t").unwrap().unwrap();
        assert_eq!((v.points, v.verified, v.once, v.disputed, v.stale), (3, 0, 2, 1, 0), "one engineer is not enough");
        m(&cite, "agrees", "again", 12).unwrap();
        assert_eq!(book_view(&g, "m.t").unwrap().unwrap().verified, 0, "the same engineer twice is still one");
        by(kim, "Kim", &cite, "agrees", "", 12).unwrap();
        by(kim, "Kim", DERIVATION, "agrees", "", 12).unwrap();
        by(kim, "Kim", "example", "agrees", "", 12).unwrap();
        let v = book_view(&g, "m.t").unwrap().unwrap();
        assert_eq!((v.verified, v.once, v.disputed), (2, 0, 1), "a second tick does not hide the first engineer's objection");
        assert_eq!(v.topics[0].checks[0].marks.len(), 2, "both names show");
        // Untick the derivation.
        m(DERIVATION, "cleared", "", 13).unwrap();
        let v = book_view(&g, "m.t").unwrap().unwrap();
        assert_eq!((v.verified, v.once), (1, 1));
        // New text: the old ticks show as stale.
        let lib = parse_all(&[("t", &text("flexure, rewritten"))]).unwrap();
        assert!(seed_library(&g, &lib, 2).unwrap() > 0);
        let v = book_view(&g, "m.t").unwrap().unwrap();
        assert_eq!(v.topics[0].checks[0].point, cite, "same cite, same point");
        assert_eq!((v.verified, v.stale), (0, 3));
    }
}
