use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The public identity of a node: the space (which kind of record) and a
/// 128-bit id that is unique across the whole ledger.
///
/// The id is the infinite-db `NodeId` of the node's claims, so another suite,
/// a reader profile, or a code library can name the same node without a
/// lookup table. New ids are random (see `Graph::alloc_node`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeRef {
    pub space: u16,
    pub id: u128,
}

impl NodeRef {
    pub const fn new(space: u16, id: u128) -> Self {
        Self { space, id }
    }

    pub fn is_in(&self, space: SpaceDecl) -> bool {
        self.space == space.id
    }
}

impl fmt::Display for NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:032x}", self.space, self.id)
    }
}

impl fmt::Debug for NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid node reference: {0}")]
pub struct ParseNodeRefError(pub String);

impl FromStr for NodeRef {
    type Err = ParseNodeRefError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || ParseNodeRefError(s.to_string());
        let (space, id) = s.split_once('.').ok_or_else(bad)?;
        let space: u16 = space.parse().map_err(|_| bad())?;
        if id.is_empty() || id.len() > 32 {
            return Err(bad());
        }
        let id = u128::from_str_radix(id, 16).map_err(|_| bad())?;
        Ok(Self { space, id })
    }
}

impl Serialize for NodeRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for NodeRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// A space a suite stores nodes in. Ids are assigned centrally below so two
/// suites can never claim the same one; the graph rejects duplicates at start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpaceDecl {
    pub id: u16,
    pub name: &'static str,
}

impl SpaceDecl {
    pub const fn new(id: u16, name: &'static str) -> Self {
        Self { id, name }
    }
}

/// Registry of every space id in use. A new suite adds its spaces here.
///
/// Each space is stored as its own infinite-db scope (`SpaceId`) with claim
/// kind `ses.<name>`. Id 0 and ids from `RESERVED_SPACE_MIN` up are kept for
/// the graph itself (relationships live in `LINK_SPACE_ID`).
pub mod spaces {
    use super::SpaceDecl;

    pub const MAX_SPACE_ID: u16 = 999;
    pub const RESERVED_SPACE_MIN: u16 = 1000;
    /// Scope that holds relationship (edge) claims.
    pub const LINK_SPACE_ID: u16 = 1000;

    // Shared spaces whose NodeRef format every suite may use.
    pub const PERSON: SpaceDecl = SpaceDecl::new(1, "person");
    pub const CLIENT: SpaceDecl = SpaceDecl::new(3, "client");
    pub const PROJECT: SpaceDecl = SpaceDecl::new(4, "project");

    // Owned by the server's auth module.
    pub const SESSION: SpaceDecl = SpaceDecl::new(2, "session");

    // Owned by the project suite.
    pub const TASK: SpaceDecl = SpaceDecl::new(5, "task");
    pub const TIME_ENTRY: SpaceDecl = SpaceDecl::new(6, "time_entry");
    pub const ACTIVITY: SpaceDecl = SpaceDecl::new(7, "activity");

    // Owned by the invoice suite.
    pub const RATE: SpaceDecl = SpaceDecl::new(8, "rate");
    pub const INVOICE: SpaceDecl = SpaceDecl::new(10, "invoice");
    pub const INVOICE_LINE: SpaceDecl = SpaceDecl::new(11, "invoice_line");
    pub const PAYMENT: SpaceDecl = SpaceDecl::new(12, "payment");

    // Owned by the analysis suite.
    pub const ANALYSIS_RUN: SpaceDecl = SpaceDecl::new(9, "analysis_run");
    pub const ANALYSIS_CRITERIA: SpaceDecl = SpaceDecl::new(13, "analysis_criteria");
    pub const ANALYSIS_SURFACE: SpaceDecl = SpaceDecl::new(14, "analysis_surface");
    pub const ANALYSIS_REVISION: SpaceDecl = SpaceDecl::new(19, "analysis_revision");

    // Owned by the planning suite.
    pub const PLAN_TEMPLATE: SpaceDecl = SpaceDecl::new(15, "plan_template");
    pub const PLAN: SpaceDecl = SpaceDecl::new(16, "plan");

    // Project suite: a person's running timer.
    pub const TIMER: SpaceDecl = SpaceDecl::new(17, "timer");

    // Invoice suite: the office rate schedule (rates by type of work).
    pub const RATE_SCHEDULE: SpaceDecl = SpaceDecl::new(18, "rate_schedule");

    // Owned by the drafting suite: one assembly (its parts' fields) per node.
    pub const DRAFT_ASSEMBLY: SpaceDecl = SpaceDecl::new(20, "draft_assembly");

    // Owned by ses-codes: editions, quantity concepts, symbols (shared by all projects).
    pub const CODE_LIBRARY: SpaceDecl = SpaceDecl::new(21, "code_library");

    // Analysis suite: one shared value (f'c, V, a surface's snow load...) per node.
    // Calculators link to these instead of copying them.
    pub const CRITERIA_VALUE: SpaceDecl = SpaceDecl::new(22, "criteria_value");

    // Owned by ses-codes: one check of a code-library item against a printed
    // copy (who, when, what, before/after).
    pub const CODE_CHECK: SpaceDecl = SpaceDecl::new(23, "code_check");

    // Analysis suite: one building part (a block with its roof) of a
    // project's criteria; steps between parts are `part.adjoins` edges.
    pub const BUILDING_PART: SpaceDecl = SpaceDecl::new(24, "building_part");

    // Analysis suite: data fetched for a project's site from its
    // coordinates (ADR 0014). A survey is one fill; it found observations
    // (one fetched number each, e.g. USGS ground elevation) and terrain
    // grids (bare-earth elevation around the site, for Kzt).
    pub const SITE_SURVEY: SpaceDecl = SpaceDecl::new(25, "site_survey");
    pub const SITE_OBSERVATION: SpaceDecl = SpaceDecl::new(26, "site_observation");
    pub const TERRAIN_GRID: SpaceDecl = SpaceDecl::new(27, "terrain_grid");

    // Framing (ADR 0015): the framing system a floor part calls out (its
    // template and what this floor changes), linked by `part.system`.
    // Members are derived, never stored.
    pub const FRAMING_SYSTEM: SpaceDecl = SpaceDecl::new(28, "framing_system");

    // Building drafting: the company library of templates (relational
    // subtrees an assembly calls out; no project, the whole company uses
    // it). ADR 0017 stored it as coordinate items; ADR 0018 as templates.
    // Nothing writes or shows it since ADR 0210; what was saved is kept.
    pub const DRAFT_LIBRARY: SpaceDecl = SpaceDecl::new(29, "draft_library");
    // Retired with ADR 0018 (round 1 drawings placed items by
    // coordinates). Kept declared so the ids are never reused.
    pub const DRAWING: SpaceDecl = SpaceDecl::new(30, "drawing");
    pub const DRAWING_ITEM: SpaceDecl = SpaceDecl::new(31, "drawing_item");

    // Building tree (ADR 0018): one tree per project (its assemblies'
    // numbers) and one node per element, layer or part under the building's
    // assemblies. Nodes hold no position: `draft.rel` edges between faces
    // place them. Read only since ADR 0210, to draw it in the 3D model.
    pub const BUILDING_TREE: SpaceDecl = SpaceDecl::new(32, "building_tree");
    pub const TREE_NODE: SpaceDecl = SpaceDecl::new(33, "tree_node");
    // Node editor (ADR 0019): higraph regions of a tree (members joined by
    // a `draft.region` hyperedge), function nodes (a named formula), and the
    // editor's view (where nodes were dragged on the canvas; never on a
    // building node). Detail nodes (ADR 0020): a connection from the office
    // detail library, joined to its members by a `draft.detail_at`
    // hyperedge. Kept as saved since ADR 0210; only values are read.
    pub const TREE_REGION: SpaceDecl = SpaceDecl::new(34, "tree_region");
    pub const TREE_VALUE: SpaceDecl = SpaceDecl::new(35, "tree_value");
    pub const EDITOR_VIEW: SpaceDecl = SpaceDecl::new(36, "editor_view");
    pub const TREE_DETAIL: SpaceDecl = SpaceDecl::new(37, "tree_detail");

    // Designs (ADR 0027): parts and elements made from scratch in the
    // drafting window. One node per design (found by project), per part
    // and per element (found by design). No part holds a position: one
    // `draft.sits_on` edge to another part places it.
    pub const DESIGN: SpaceDecl = SpaceDecl::new(38, "design");
    pub const DESIGN_PART: SpaceDecl = SpaceDecl::new(39, "design_part");
    pub const DESIGN_ELEMENT: SpaceDecl = SpaceDecl::new(40, "design_element");

    // A person's own UI preferences (ADR 0036), one CBOR node per person,
    // tied to them by a `prefs.of` edge. Kept in the graph, not in a file on
    // one machine, so they follow the person.
    pub const PERSON_PREFS: SpaceDecl = SpaceDecl::new(41, "person_prefs");

    // One card of a project's plan (ADR 0036): its schedule and checklist as
    // a CBOR body; `plan.item` (item, plan, task) ties it to its plan and
    // task, `plan.depends` (item, on) to the tasks it waits for. The id is a
    // content address of (plan, task).
    pub const PLAN_ITEM: SpaceDecl = SpaceDecl::new(42, "plan_item");

    // Kind libraries (ADR 0037): one content-addressed node per kind path.
    // Parents are `kind.is_a` edges (roles `child` and `parent`), never
    // fields on the record. Do not `alloc_node` in this space.
    pub const KIND_LIBRARY: SpaceDecl = SpaceDecl::new(43, "kind_library");

    // Things (ADR 0037). One node per thing for its life. Drafting spaces
    // 39 and 40 keep their own records until they are copied here.
    pub const SYSTEM_THING: SpaceDecl = SpaceDecl::new(44, "system_thing");

    // One head per project system (ADR 0037): its version is the system's
    // revision, checked with `Op::Expect` on every save. The id is a content
    // address of the project. Do not `alloc_node` in this space.
    pub const SYSTEM_HEAD: SpaceDecl = SpaceDecl::new(45, "system_head");

    // A saved node editor view (ADR 0038): axes, cut, scope, pins, open
    // cards and hidden suites as one CBOR record; `graph_view.of` (view,
    // project) ties it to its project.
    pub const GRAPH_VIEW: SpaceDecl = SpaceDecl::new(46, "graph_view");

    // Types (ADR 0037, system-core step 6): one content-addressed node per
    // type id; its graph version is the type's version. Do not `alloc_node`.
    pub const TYPE_DEF: SpaceDecl = SpaceDecl::new(47, "type_def");

    // Roles of a type: one content-addressed node per (type, role name),
    // tied by `type.role`. Do not `alloc_node`.
    pub const TYPE_ROLE: SpaceDecl = SpaceDecl::new(48, "type_role");

    // Criteria library (ADR 0047): one content-addressed node per criterion
    // and per option (`criteria/building.criteria`, or a code-table row),
    // tied by `criterion.option`. Do not `alloc_node`.
    pub const CRITERIA_LIBRARY: SpaceDecl = SpaceDecl::new(49, "criteria_library");

    // A project's pick (ADR 0047): one content-addressed node per (owner,
    // criterion); `pick.of` to the owner, `pick.is` to the chosen option.
    // Its version moves when the pick does, so linked calcs go stale.
    // Do not `alloc_node`.
    pub const CRITERIA_PICK: SpaceDecl = SpaceDecl::new(50, "criteria_pick");

    // A project's rule for sharing one analysis sheet among alike members
    // (ADR 0049): one content-addressed node per project, `rule.of` to the
    // project. Do not `alloc_node`.
    pub const SHEET_RULE: SpaceDecl = SpaceDecl::new(51, "sheet_rule");

    // Drawings read from a PDF (ADR 0051): one node per uploaded set
    // (`scan.of` to the project), one per plan view read on it (`scan.view`
    // to the set), one per find on a view (`scan.find` to the view; its kind
    // is a `scan.is` edge to the kind library, what the reader proposed a
    // `scan.proposed` edge, its host a `scan.in` edge, the thing it made a
    // `scan.made` edge).
    pub const SCAN: SpaceDecl = SpaceDecl::new(52, "scan");
    pub const SCAN_VIEW: SpaceDecl = SpaceDecl::new(53, "scan_view");
    pub const SCAN_FIND: SpaceDecl = SpaceDecl::new(54, "scan_find");

    // One outside document (ADR 0053): title, tags, and the link to its
    // bytes. The id is a content address of the file's sha256, so the same
    // PDF is one document. Do not `alloc_node`.
    pub const LIBRARY_DOC: SpaceDecl = SpaceDecl::new(55, "library_doc");

    // The file bytes, content-addressed by sha256. Listed never; opened by
    // id. Do not `alloc_node`.
    pub const LIBRARY_BLOB: SpaceDecl = SpaceDecl::new(56, "library_blob");

    // A project filing a library document. The id is a content address of
    // (project, document), so filing twice is the same node. Tags that
    // filter this project's list live here. Do not `alloc_node`.
    pub const LIBRARY_FILING: SpaceDecl = SpaceDecl::new(57, "library_filing");

    // A product stated by a document (a joist series, a hanger), used when
    // an element is sized. Content-addressed by (document, designation).
    // Do not `alloc_node`.
    pub const CATALOG_PRODUCT: SpaceDecl = SpaceDecl::new(58, "catalog_product");

    // One published number of a product (depth, allowable moment). A calc
    // can link this node. Content-addressed by (product, name).
    // Do not `alloc_node`.
    pub const CATALOG_VALUE: SpaceDecl = SpaceDecl::new(59, "catalog_value");

    // The choice that a thing is sized from a product. Content-addressed by
    // the thing, so a thing has one choice. Do not `alloc_node`.
    pub const CATALOG_USE: SpaceDecl = SpaceDecl::new(60, "catalog_use");

    // Reading profiles (ADR 0059): one node per office (or other source)
    // whose drawings are read, named by a person; a set links to it with
    // `read.from` (scan, profile). What the profile has learnt is not
    // stored: it is rebuilt from the answers on its sets' finds.
    pub const READ_PROFILE: SpaceDecl = SpaceDecl::new(61, "read_profile");

    // How one read set is drawn (text heights, pens, sheet size, layer
    // names), measured from the PDF when it was read; `read.style`
    // (style, scan). Kept because the PDF is not.
    pub const READ_STYLE: SpaceDecl = SpaceDecl::new(62, "read_style");

    // The audit textbook (ADR 0069): the commentary behind each
    // calculator, one node per book, topic and textbook source.
    // Content-addressed by key (`ses_book::ids`). Do not `alloc_node`.
    // `book.has` (book, topic), `book.cites` (topic, source: a textbook
    // here or a provision in CODE_LIBRARY).
    pub const BOOK_ITEM: SpaceDecl = SpaceDecl::new(63, "book_item");

    // A person's verification mark on one point of a topic (a cited
    // source, the derivation, the worked example): who, when, agree or
    // not. `book.verifies` (mark, topic, by). Allocated.
    pub const BOOK_MARK: SpaceDecl = SpaceDecl::new(64, "book_mark");

    // A published hazard grid kept in the library so a site can be read
    // offline (ADR 0071): the Utah Snow Load Study's ground snow loads,
    // downloaded once from USU. Found by its dataset key (tag 16). A site
    // observation read from it has an `observation.read` edge to it.
    // Allocated.
    pub const HAZARD_GRID: SpaceDecl = SpaceDecl::new(65, "hazard_grid");

    // A roof typed on the roof snow sheet (ADR 0073): its slope, shape,
    // thermal condition, exposure and surface. `criteria.roof` (criteria,
    // roof), `roof.follows` (roof, building part it reads blanks from).
    // Allocated.
    pub const SNOW_ROOF: SpaceDecl = SpaceDecl::new(66, "snow_roof");

    // The seismic sheet's story table (ADR 0076): one node per level of a
    // project (name, height above the base), content-addressed by
    // (project, level id). `story.level` (level, project), attr `order`.
    pub const STORY_LEVEL: SpaceDecl = SpaceDecl::new(67, "story_level");

    // One row of the story table: an area of a component at a level.
    // Content-addressed by (project, row id). `story.at` (item, level),
    // attr `order`; `story.uses` (item, surface): the Building loads
    // surface whose loads make its psf (none: the record's typed psf).
    pub const STORY_ITEM: SpaceDecl = SpaceDecl::new(68, "story_item");

    // What a sheet offers beside its own choice (ADR 0079): one node per
    // calc, content-addressed by the calc, `offer.of` (offer, calc) and
    // `offer.is` (offer, option) attr `rank`. Its record is the options'
    // labels, so its version moves when the offer does. Do not `alloc_node`.
    pub const CALC_OFFER: SpaceDecl = SpaceDecl::new(69, "calc_offer");

    // One choice of a method's choice fields (a section: member, size,
    // stock), content-addressed by method and values, shared by every
    // sheet that offers it. Do not `alloc_node`.
    pub const CALC_OPTION: SpaceDecl = SpaceDecl::new(70, "calc_option");

    // What a sheet's sizing table tries (ADR 0080): one node per calc,
    // content-addressed by the calc, `tries.of` (tries, calc) and
    // `size.tries` (tries, family) attr `rank`. Its record is the
    // families' values in order, so its version moves when they change.
    // Do not `alloc_node`.
    pub const CALC_TRIES: SpaceDecl = SpaceDecl::new(71, "calc_tries");

    // One family a sizing table can try (built-up 2x of a stock, a glulam
    // combination, a maker's product), content-addressed by method and
    // value, shared by every sheet that tries it. Do not `alloc_node`.
    pub const SIZE_FAMILY: SpaceDecl = SpaceDecl::new(72, "size_family");

    // What a drawing set's words say something is built of (ADR 0082): one
    // node per general note or plan label read as an assembly, `scan.note`
    // from the set; a plan label also `note.on` its view. Which finds a note
    // applies to is worked out from its scope words and where a label sits.
    pub const SCAN_NOTE: SpaceDecl = SpaceDecl::new(73, "scan_note");

    // Prototypes (ADR 0083): one node per prototype, content-addressed by
    // its id, so it keeps its node for life; its version moves when it or
    // any of its items changes. What it derives from, its kind and its
    // items are edges (`proto.derives`, `proto.is`, `proto.item`). Do not
    // `alloc_node`.
    pub const PROTO_DEF: SpaceDecl = SpaceDecl::new(74, "proto_def");

    // One item of a prototype: a value, a port, a generator, a held
    // prototype, a join or a note. Content-addressed by (prototype, what,
    // name). A port's or join's kind and a held prototype are edges.
    pub const PROTO_ITEM: SpaceDecl = SpaceDecl::new(75, "proto_item");

    // A value set on one thing made from a prototype (an override).
    // Content-addressed by (thing, name); `value.on` ties it to the thing.
    pub const VALUE_SET: SpaceDecl = SpaceDecl::new(76, "value_set");

    // One item inside a calculation page (ADR 0100): a pod, a value or a
    // compute node. NEVER STORED: a page is derived from its calc on read,
    // and these ids (a hash of the calc and the item) only name its items
    // in the node editor's scene.
    pub const PAGE_ITEM: SpaceDecl = SpaceDecl::new(77, "page_item");

    // A drawing made by pulling (ses-draw, ADR 0128): its name and
    // revision. `draft.pulled_for` (drawing, project). Allocated.
    pub const PULL_DRAWING: SpaceDecl = SpaceDecl::new(78, "pull_drawing");

    // One piece of such a drawing: its shape, its pull and where on its
    // face it starts. `draft.piece_of` (piece, drawing); `draft.on_face`
    // (piece, on), attr `face`: the piece it sits on (none: the ground),
    // and attrs `across`, `along`: what keeps it there on that face.
    // Never where it is in space. Allocated.
    pub const PULL_PIECE: SpaceDecl = SpaceDecl::new(79, "pull_piece");

    // A results view an engineer made (ADR 0132): its name and what it
    // shows. Office wide, no project's data. `result_view.made_by`
    // (view, person).
    // Allocated.
    pub const RESULT_VIEW: SpaceDecl = SpaceDecl::new(80, "result_view");

    // An audit record (ses-book, ADR 0132): a calculator marked proven
    // (`audit.proves`: record, book, by), or a sheet picked at random that
    // an engineer checked (`audit.checks`: record, sheet, book, by).
    // Allocated.
    pub const AUDIT_RECORD: SpaceDecl = SpaceDecl::new(81, "audit_record");

    // How two faces join, used wherever they meet (ADR 0134): a plate's
    // and bolts' sizes. `draft.detail_of` (detail, drawing);
    // `draft.made_to` (piece, detail), and `draft.joins_face` (piece,
    // over), attr `face`: what a joint joins besides what it sits on.
    // Allocated.
    pub const PULL_DETAIL: SpaceDecl = SpaceDecl::new(82, "pull_detail");

    // Where a person left off on a card: their own note (ADR 0146) and, on an
    // approval, what they had seen of it (ADR 0141). Content-addressed by (card, person);
    // `plan.look` (look, item, person). Read by that person only. Do not
    // `alloc_node`.
    pub const PLAN_LOOK: SpaceDecl = SpaceDecl::new(83, "plan_look");
    // Drafting: one of the systems a project's drawn assemblies are in
    // (ADR 0144). A shipped one is content-addressed by (project, id); one a
    // person named is allocated (ADR 0188). `draft.system_of` (system,
    // project), `draft.in_system` (thing, system).
    pub const BUILDING_SYSTEM: SpaceDecl = SpaceDecl::new(84, "building_system");

    // A camera kept in a pulled drawing (ADR 0145): the eye, what it looks
    // at and its lens, in the axes of what it is held to.
    // `draft.view_of` (view, drawing); `draft.looks_at` (view, at), attr
    // `face`: the piece or detail it is held to (none: the ground).
    // Allocated.
    pub const PULL_VIEW: SpaceDecl = SpaceDecl::new(85, "pull_view");

    // One result a calculation gives the rest of its project (a reaction, a
    // drag, a hold-down pull): the same record and edges as a criteria value,
    // `value.of` its calc. Allocated.
    pub const CALC_VALUE: SpaceDecl = SpaceDecl::new(86, "calc_value");

    // An assembly a person made of drawn things, pulled pieces and other
    // assemblies, to any depth (ADR 0188). `draft.drawn_assembly_of`
    // (assembly, project); `draft.in_assembly` (thing, assembly), at most one for each
    // thing. Allocated. Next free id: 95.
    pub const DRAWN_ASSEMBLY: SpaceDecl = SpaceDecl::new(87, "drawn_assembly");

    // The key the file store seals files with, in an encrypted ledger
    // (ADR 0198). One node, id 1. The server alone reads it.
    pub const FILES_KEY: SpaceDecl = SpaceDecl::new(88, "files_key");

    // One edition of a library document: its label and which file it is
    // (ADR 0203). Content address of the document, the project that made it
    // if one did, and the sha256.
    pub const LIBRARY_EDITION: SpaceDecl = SpaceDecl::new(89, "library_edition");

    // One mark a person drew over a filed PDF (ADR 0199). `mark.on` (mark,
    // filing, edition; attribute `page`), `mark.by` (mark, person). The screen
    // picks the random id, so a mark sent twice is one mark. Never deleted: one
    // taken off says so.
    pub const SHEET_MARK: SpaceDecl = SpaceDecl::new(90, "sheet_mark");

    // The scales of one page of a filing (ADR 0199). A content address of
    // (filing, edition, page): do not `alloc_node`. `scales.on` (scales,
    // filing, edition; attribute `page`).
    pub const SHEET_SCALES: SpaceDecl = SpaceDecl::new(91, "sheet_scales");

    // A file someone offers to the shared library, and what a keeper
    // answered (ADR 0203). Allocated.
    pub const LIBRARY_OFFER: SpaceDecl = SpaceDecl::new(92, "library_offer");

    // What the office starts every new project with (ADR 0222): its usual
    // materials. Office wide, one node, id 1. Owned by the analysis suite.
    // Do not `alloc_node`.
    pub const OFFICE_DEFAULTS: SpaceDecl = SpaceDecl::new(93, "office_defaults");

    // A copy of the office's defaults as they were when a project was made,
    // so a later change never reaches it (ADR 0222). `office.start` (start,
    // project). Allocated with the project, and never written again.
    pub const OFFICE_START: SpaceDecl = SpaceDecl::new(95, "office_start");

    // An engineering symbol someone made (ADR 0220). The screen picks the
    // random id. `symbol.by` and `symbol.last` (symbol, person), and `symbol.for` (symbol,
    // project) when it is kept for one project. Never deleted: placed
    // symbols name the version they were made from.
    pub const SHEET_SYMBOL: SpaceDecl = SpaceDecl::new(94, "sheet_symbol");

    // What someone answered to a mark (ADR 0230). `reply.on` (reply, mark,
    // filing, edition; attribute `page`), `reply.by` and `reply.last`
    // (reply, person). The screen picks the random id. Never deleted: one
    // taken off says so.
    pub const SHEET_REPLY: SpaceDecl = SpaceDecl::new(96, "sheet_reply");

    // A sheet someone is building (ADR 0233), as it is now. `program.by` and
    // `program.last` (program, person). Office wide. Allocated.
    pub const PROGRAM: SpaceDecl = SpaceDecl::new(97, "program");

    // A version of a program somebody kept: the content address of the
    // program and its number, so do not `alloc_node`. Never written again:
    // sheets name it. `program.version_of` (version, program; attribute
    // `number`), `program.kept_by` (version, person), `program.cites`
    // (version, provision; attribute `step`).
    pub const PROGRAM_VERSION: SpaceDecl = SpaceDecl::new(98, "program_version");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_round_trip() {
        let n = NodeRef::new(12, 0x1234_5678_9abc_def0_1122_3344_5566_7788);
        let s = n.to_string();
        assert_eq!(s, "12.123456789abcdef01122334455667788");
        assert_eq!(s.parse::<NodeRef>().unwrap(), n);
        let json = serde_json::to_string(&n).unwrap();
        assert_eq!(serde_json::from_str::<NodeRef>(&json).unwrap(), n);
    }

    #[test]
    fn short_ids_parse_and_print_padded() {
        let n: NodeRef = "4.1".parse().unwrap();
        assert_eq!(n, NodeRef::new(4, 1));
        assert_eq!(n.to_string(), format!("4.{:032x}", 1));
    }

    #[test]
    fn rejects_bad_text() {
        assert!("4.".parse::<NodeRef>().is_err());
        assert!("x.1".parse::<NodeRef>().is_err());
        assert!(format!("4.{}", "f".repeat(33)).parse::<NodeRef>().is_err());
        assert!("4.zz".parse::<NodeRef>().is_err());
    }
}
