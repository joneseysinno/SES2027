//! What crosses the wire between the drafting server and its screens.
//!
//! Bulk numbers (point clouds, section grids) travel as base64 so a whole
//! assembly's view is a few hundred kilobytes, not tens of megabytes of JSON
//! number text. `view` builds them; the screens hand the strings straight to
//! the WebGL view, which decodes them into typed arrays.

use serde::{Deserialize, Serialize};
use ses_ports::{NodeRef, SystemFunction};

use crate::geom::V3;
use crate::model::Assembly;
use crate::relate::Relations;

/// A starter assembly that can seed a project's drafting.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StarterDto {
    pub key: String,
    pub name: String,
    pub parts: usize,
    pub beads: usize,
    pub zones: usize,
}

/// One assembly in a project's list.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AssemblySummary {
    pub id: NodeRef,
    pub project: NodeRef,
    pub name: String,
    pub units: String,
    pub parts: usize,
    pub beads: usize,
    pub zones: usize,
    /// Goes up by one on every saved change; a save names the revision it
    /// was based on, so two people cannot silently overwrite each other.
    pub revision: u32,
    #[serde(default)]
    pub starter: Option<String>,
    pub updated_at: i64,
    /// It is in the project's 3D model (ADR 0196).
    #[serde(default)]
    pub in_model: bool,
}

/// An assembly with its fields: the record of truth.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AssemblyDto {
    #[serde(flatten)]
    pub summary: AssemblySummary,
    pub assembly: Assembly,
    /// The caller may change it.
    pub can_edit: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NewAssembly {
    /// Start from a bundled starter (see `GET /api/draft/starters`) ...
    #[serde(default)]
    pub starter: Option<String>,
    /// ... or from a whole assembly (imported, or written by an AI).
    #[serde(default)]
    pub assembly: Option<Assembly>,
    /// Overrides the starter's or assembly's own name.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SaveAssembly {
    pub revision: u32,
    pub assembly: Assembly,
}

/// Move one part. Its welds stay where they are, so moving a plate away
/// from its weld shows up at once as a bead on one part only.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MovePart {
    pub revision: u32,
    pub by: V3,
}

/// Change a part's words (not its field).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct EditPart {
    pub revision: u32,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub material: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RelationsDto {
    pub revision: u32,
    /// How long finding them took, for keeping an eye on speed.
    pub millis: u64,
    pub relations: Relations,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SolidKind {
    Part,
    Bead,
    Zone,
}

/// One solid's point cloud, ready for the GPU.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ViewSolid {
    pub mark: String,
    pub kind: SolidKind,
    /// The part's role, the zone's kind, or "fillet".
    pub role: String,
    pub count: usize,
    /// base64 of little-endian i16 triples: coordinate / `ViewDto::quantum`.
    pub points: String,
    /// base64 of i8 triples: unit normal × 127.
    pub normals: String,
}

/// Everything the field view draws.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ViewDto {
    pub revision: u32,
    pub units: String,
    pub spacing: f64,
    /// Model units per i16 step.
    pub quantum: f64,
    pub min: V3,
    pub max: V3,
    pub solids: Vec<ViewSolid>,
}

/// A planar section through the field: `origin + i·step·u + j·step·v`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SliceRequest {
    #[serde(default)]
    pub name: String,
    pub origin: V3,
    pub u: V3,
    pub v: V3,
    pub width: f64,
    pub height: f64,
    pub step: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SliceDto {
    pub name: String,
    pub origin: V3,
    pub u: V3,
    pub v: V3,
    pub step: f64,
    pub nu: usize,
    pub nv: usize,
    /// base64 of little-endian f32 distances, row-major (v rows of u).
    pub dist: String,
    /// base64 of little-endian u16 indexes into `owners`.
    pub owner: String,
    /// Marks: parts first, then beads.
    pub owners: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SimilarKind {
    Part,
    Joint,
}

/// "Find me things like this": by a part's mark, or by a joint as `A|B`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SimilarQuery {
    pub kind: SimilarKind,
    pub key: String,
    #[serde(default = "ten")]
    pub k: usize,
}

fn ten() -> usize {
    10
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SimilarHit {
    pub assembly: NodeRef,
    pub assembly_name: String,
    pub project: NodeRef,
    /// Part mark, or `A|B` for a joint.
    pub key: String,
    /// Cosine similarity, 1 is identical.
    pub score: f32,
}

// --- building tree (ADR 0018) ---------------------------------------------

use crate::tree::{Template, Tree};

/// One template of the library: built in (ships with SES) or the company's
/// own. A template is a relational subtree an assembly calls out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LibraryEntry {
    /// None for a built-in.
    pub id: Option<NodeRef>,
    pub builtin: bool,
    pub template: Template,
    pub revision: u32,
    pub updated_at: i64,
    pub can_edit: bool,
}

impl LibraryEntry {
    /// What a node made from it records as its source.
    pub fn source(&self) -> String {
        match self.id {
            Some(id) => format!("library:{id}"),
            None => format!("builtin:{}", self.template.key),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SaveLibraryItem {
    /// 0 for a new template; otherwise the revision this edit is based on.
    pub revision: u32,
    pub template: Template,
}

/// A project's building: the assemblies (owned by the criteria, read
/// only here) and the tree of elements hung under them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TreeDto {
    pub project: NodeRef,
    /// `ses_criteria::parts::Structure` JSON; null when the criteria have
    /// no building yet.
    pub building: Option<serde_json::Value>,
    pub tree: Tree,
    /// Where nodes were dragged on the node editor's canvas.
    #[serde(default)]
    pub view: crate::tree::canvas::EditorView,
    /// 0 until the tree is first saved.
    pub revision: u32,
    pub updated_at: i64,
    pub can_edit: bool,
}

/// A number of a building assembly changed from the drawing view (a
/// foundation's length, a wall's height, a roof's pitch). Lengths in ft,
/// pitch in rise per 12.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BuildingEdit {
    pub part: String,
    pub key: String,
    pub value: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SaveTree {
    /// The revision this edit is based on (0 for the first save).
    pub revision: u32,
    pub tree: Tree,
    /// The editor's view; `None` leaves it as stored.
    #[serde(default)]
    pub view: Option<crate::tree::canvas::EditorView>,
}

/// A design in a project's list (ADR 0027).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DesignSummary {
    pub id: NodeRef,
    pub name: String,
    pub parts: usize,
    pub revision: u32,
    pub updated_at: i64,
    /// It is in the project's 3D model (ADR 0196).
    #[serde(default)]
    pub in_model: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DesignDto {
    pub id: NodeRef,
    pub project: NodeRef,
    pub design: crate::design::Design,
    pub revision: u32,
    pub updated_at: i64,
    pub can_edit: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NewDesign {
    pub name: String,
    /// "imperial" (default) or "metric": what a bare number means.
    #[serde(default)]
    pub metric: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SaveDesign {
    pub revision: u32,
    pub design: crate::design::Design,
}

// --- drawings made by pulling (ses-draw, ADR 0128) --------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DrawingSummary {
    pub id: NodeRef,
    pub name: String,
    pub pieces: usize,
    pub revision: u32,
    pub updated_at: i64,
    /// Its shapes are in the project's 3D model (ADR 0196).
    #[serde(default)]
    pub in_model: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DrawingDto {
    pub id: NodeRef,
    pub project: NodeRef,
    pub name: String,
    #[serde(with = "by_id")]
    pub drawing: ses_draw::Drawing,
    pub revision: u32,
    pub updated_at: i64,
    pub can_edit: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NewDrawing {
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SaveDrawing {
    pub revision: u32,
    pub name: String,
    #[serde(with = "by_id")]
    pub drawing: ses_draw::Drawing,
}

/// A drawing on the wire: its pieces by id (`7`), its details (`d1`) and kept
/// views (`v1`) by theirs, and its rows by their first piece (`even1`,
/// `same1`), not lists, so the save path merges two people's changes piece by
/// piece.
mod by_id {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use serde::de::Error;
    use serde_json::Value;
    use ses_draw::{Common, Drawing};

    #[derive(Serialize)]
    #[serde(untagged)]
    enum Part<'a> {
        Piece(&'a ses_draw::Piece),
        Detail(&'a ses_draw::Detail),
        View(&'a ses_draw::View),
        Set(&'a ses_draw::Set),
    }

    pub fn serialize<S: Serializer>(d: &Drawing, s: S) -> Result<S::Ok, S::Error> {
        let pieces = d.pieces.iter().map(|p| (p.id.to_string(), Part::Piece(p)));
        let details = d.details.iter().map(|x| (format!("d{}", x.id), Part::Detail(x)));
        let views = d.views.iter().map(|v| (format!("v{}", v.id), Part::View(v)));
        let sets = d.sets.iter().map(|s| {
            let kind = match s.kind {
                Common::Even => "even",
                Common::Same => "same",
            };
            (format!("{kind}{}", s.members.first().copied().unwrap_or_default()), Part::Set(s))
        });
        pieces.chain(details).chain(views).chain(sets).collect::<BTreeMap<_, _>>().serialize(s)
    }

    /// One a merge took out arrives as null.
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Drawing, D::Error> {
        let mut out = Drawing::default();
        for (k, v) in BTreeMap::<String, Value>::deserialize(d)? {
            if v.is_null() {
                continue;
            }
            match k.chars().next() {
                Some('d') => out.details.push(serde_json::from_value(v).map_err(D::Error::custom)?),
                Some('v') => out.views.push(serde_json::from_value(v).map_err(D::Error::custom)?),
                Some('e' | 's') => out.sets.push(serde_json::from_value(v).map_err(D::Error::custom)?),
                _ => out.pieces.push(serde_json::from_value(v).map_err(D::Error::custom)?),
            }
        }
        out.pieces.sort_by_key(|p| p.id);
        out.details.sort_by_key(|d| d.id);
        out.views.sort_by_key(|v| v.id);
        out.sets.sort();
        Ok(out)
    }
}

// --- a model drawn from prototypes (ADR 0086) -------------------------------

/// A prototype in the library, as a drawing tool offers it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProtoDto {
    /// The project owns a copy; false: offered from the office library,
    /// copied in on first use (ADR 0101).
    #[serde(default)]
    pub own: bool,
    /// Where the project's copy came from.
    #[serde(default)]
    pub came_from: Option<String>,
    /// What it came from has changed since: an update is offered.
    #[serde(default)]
    pub office_changed: bool,
    pub id: String,
    pub name: String,
    pub kind: String,
    /// `path` or `polygon` for a system drawn by a gesture; empty for a
    /// connection or an inner prototype.
    pub draw_by: String,
    /// The prototype it varies, when it is a variation.
    pub from: Option<String>,
    pub connection: bool,
    pub checked: bool,
    /// Its values as typed, own first, then its parents'.
    pub values: Vec<ProtoValueDto>,
    pub ports: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProtoValueDto {
    pub name: String,
    pub text: String,
    /// The prototype that says it.
    pub from: String,
}

/// A project's drawn model: its levels and the things drawn on them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct DrawnDto {
    /// Send back with the next edit.
    pub revision: u64,
    /// The model's thing, once the project has one.
    pub model: Option<String>,
    /// Reference planes someone pinned (a named height to draw on or snap
    /// to). The drawing does not need them (ADR 0099).
    pub levels: Vec<LevelDto>,
    /// The levels read from the drawing: the heights where drawn things'
    /// tops line up, lowest first (ADR 0099).
    #[serde(default)]
    pub tops: Vec<TopDto>,
    pub things: Vec<DrawnThingDto>,
    /// The systems things can be in: the shipped ones, then the named (ADR
    /// 0188).
    #[serde(default)]
    pub systems: Vec<DrawnSystemDto>,
    /// The assemblies people made, by name.
    #[serde(default)]
    pub assemblies: Vec<DrawnAssemblyDto>,
    /// The named systems that take in what is alike by themselves.
    #[serde(default)]
    pub takes: Vec<SystemTakesDto>,
    /// What is pulled in the model, except what only stands for a thing.
    #[serde(default)]
    pub pieces: Vec<DrawnPieceDto>,
    /// What the window calls the levels below a system.
    #[serde(default)]
    pub words: LevelWordsDto,
    /// Where two drawn things' ports meet and the details that could
    /// join them there (ADR 0089).
    #[serde(default)]
    pub junctions: Vec<JunctionDto>,
    /// The makers' connectors in use, one entry a detail joined.
    #[serde(default)]
    pub hardware: Vec<HardwareDto>,
    /// Some of what is drawn or said comes from shear wall checks, so it can
    /// change when a sheet does.
    #[serde(default)]
    pub follows_checks: bool,
    /// How many of your edits can be undone and redone (ADR 0094).
    #[serde(default)]
    pub undo: usize,
    #[serde(default)]
    pub redo: usize,
    /// What the last edit has to say (a proposal's misses, ADR 0096).
    #[serde(default)]
    pub notes: Vec<String>,
}

/// Propose a drawing set into the drawn model (ADR 0096).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposeRequest {
    pub revision: u64,
    pub scan: ses_ports::NodeRef,
}

/// Say a proposed thing is right (`right`) or not there.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CheckProposedRequest {
    pub revision: u64,
    pub right: bool,
}

/// Two drawn things whose ports touch, the details in the library whose
/// two ends fit those ports, and the connection already made there.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct JunctionDto {
    pub a: String,
    pub a_port: String,
    pub b: String,
    pub b_port: String,
    /// The middle of where they touch, inches in the model's frame.
    pub at_in: [f64; 3],
    pub details: Vec<DetailOfferDto>,
    /// The connection joining them here, once made.
    pub connected: Option<ConnectionDto>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DetailOfferDto {
    pub proto: String,
    pub name: String,
}

/// A joined detail whose holdowns or straps come from a maker's table
/// (ADR 0135).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HardwareDto {
    /// The connection, and the detail it is made from.
    pub connection: String,
    pub proto: String,
    /// The wall it is on, by name.
    pub on: String,
    /// The value that names the product, and what it says.
    pub param: String,
    pub product: String,
    /// The product is this place's own, not the detail's.
    pub own: bool,
    /// Allowable tension there, pounds, and the fasteners.
    pub holds_lb: Option<f64>,
    pub fasteners: String,
    /// The floor's clear span there, inches, when it crosses one.
    pub clear_in: Option<f64>,
    /// The wall's stud depth, inches: how deep its end posts are.
    pub depth_in: f64,
    /// What does not fit or does not hold.
    pub wrong: Vec<String>,
    /// What the shear wall checks ask of it.
    #[serde(default)]
    pub uplift: UpliftDto,
}

/// The uplift at the bottom of a wall, from the shear wall checks of it and
/// of the walls standing on it (ADR 0143).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct UpliftDto {
    /// The most any place asks, pounds, allowable stress; `None` while any
    /// part is missing.
    pub checked_lb: Option<f64>,
    /// The detail or the place says its own, which is the one used.
    pub typed_lb: Option<f64>,
    /// The wall itself, then those above it.
    pub from: Vec<UpliftFromDto>,
    /// The method of the wall's own check, which says where it is held.
    #[serde(default)]
    pub method: String,
    /// Where one goes, along the wall (ADR 0162). Empty when the checks need
    /// none.
    #[serde(default)]
    pub places: Vec<UpliftPlaceDto>,
}

/// One place a wall is held down.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UpliftPlaceDto {
    /// Inches from the wall's start, and whether a length of wall ends there
    /// or begins.
    pub along_in: f64,
    pub ends: bool,
    /// "the wall's start", "6'-0\" from the wall's start".
    pub at: String,
    pub lb: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UpliftFromDto {
    /// The wall, and which it is: "This wall", "The wall above".
    pub wall: String,
    pub name: String,
    /// The sheet that gives its number, when it has one.
    pub sheet: Option<NodeRef>,
    pub title: String,
    /// Its part of the pull at the place that asks most.
    pub lb: Option<f64>,
    /// Why there is no number, or what to know about it.
    pub says: Vec<String>,
    /// A check would not settle it: it pulls where the wall below has no
    /// holdown.
    pub past: bool,
    /// The drawing has openings and the sheet has others: it can read the
    /// drawing's.
    #[serde(default)]
    pub follow: bool,
}

/// One of the project's shear wall sheets.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WallSheetDto {
    pub id: NodeRef,
    pub title: String,
}

/// Which sheet checks a wall: one of the project's, or a new one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WallCheckRequest {
    pub sheet: Option<NodeRef>,
    /// Take the sheet off the wall instead.
    #[serde(default)]
    pub off: bool,
    /// Have the sheet read the wall's openings from the drawing.
    #[serde(default)]
    pub follow: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ConnectionDto {
    pub id: String,
    pub proto: Option<String>,
}

/// A detail's section cut from the drawn model at a junction (ADR 0090).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SectionDto {
    pub title: String,
    /// The detail drawn: the connection's prototype, or the first that fits.
    pub detail: Option<String>,
    /// Members the plane cuts.
    pub cut: usize,
    pub notes: Vec<String>,
    pub svg: String,
}

/// A drawn thing's properties (ADR 0093): its values with where each
/// comes from, its prototype and the ones it could change to.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ThingPropsDto {
    pub revision: u64,
    /// Where it sits on its level (inches), its run length and quarter turns.
    #[serde(default)]
    pub at_in: [f64; 2],
    #[serde(default)]
    pub length_in: Option<f64>,
    #[serde(default)]
    pub turn: u8,
    /// How long its wall is, for a door or window (ADR 0177): `at_in` is
    /// then along the wall from its start, and the head's height.
    #[serde(default)]
    pub in_wall_in: Option<f64>,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub proto: String,
    pub proto_name: String,
    /// The prototype changed since this thing was pinned to it.
    pub out_of_date: bool,
    pub checked: bool,
    pub values: Vec<ThingValueDto>,
    /// What its values come to, in words (a sloped roof's room, ADR 0189).
    #[serde(default)]
    pub facts: Vec<String>,
    /// Prototypes of the same kind, drawn the same way.
    pub alternatives: Vec<DetailOfferDto>,
    /// Its prototype's family: the chain up, then variations of it.
    pub family: Vec<String>,
    /// What it carries, read from its links (ADR 0110); `None` for a
    /// thing nothing bears on and that bears on nothing.
    #[serde(default)]
    pub loads: Option<ThingLoadsDto>,
    /// What a calculator offers for it, and the options kept (ADR 0110).
    #[serde(default)]
    pub sizing: Option<SizingDto>,
}

/// A drafted thing's sizing: the calculator's offers from its loads, and
/// the options the engineer kept (one drawn, the rest builder alternates).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SizingDto {
    /// `wood.beam`, `wood.column`; empty when no calculator sizes it.
    pub method: String,
    pub offers: Vec<SizeOfferDto>,
    pub kept: Vec<SizeOfferDto>,
    /// Which kept option is drawn.
    pub drawn: Option<usize>,
    /// Its loads changed since the options were kept: check them again.
    pub recheck: bool,
    pub notes: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SizeOfferDto {
    pub family: String,
    pub label: String,
    pub width_in: f64,
    pub depth_in: f64,
    pub ratio: f64,
    pub governs: String,
}

/// Keep size options on a drafted thing; `drawn` is the one it takes.
/// An empty list clears them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KeepSizesRequest {
    pub revision: u64,
    pub keep: Vec<SizeOfferDto>,
    pub drawn: usize,
}

/// Loads on a drawn thing, read from what bears on it (ADR 0110).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ThingLoadsDto {
    pub span_in: f64,
    pub length_in: f64,
    /// Names of what it bears on.
    pub supports: Vec<String>,
    pub lines: Vec<LoadLineDto>,
    /// Totals by load type, pounds.
    pub totals: Vec<(String, f64)>,
    pub notes: Vec<String>,
}

/// One load on a thing: spread (`plf`) or at a place (`lb` at `at_in`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LoadLineDto {
    pub load: String,
    pub plf: Option<f64>,
    pub lb: Option<f64>,
    pub at_in: Option<f64>,
    pub from: String,
    pub why: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ThingValueDto {
    pub name: String,
    pub text: String,
    /// "here" when set on this thing, else the prototype that says it.
    pub from: String,
    /// What the prototype says, when this thing changes it.
    pub default: Option<String>,
    /// Worked out (a formula's result), or why it could not be.
    pub worth: String,
}

/// Set values on a drawn thing: `None` takes the prototype's back.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SetValuesRequest {
    pub revision: u64,
    pub set: Vec<(String, Option<String>)>,
}

/// Which drawn things are picked: things, or assemblies with all in them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Several {
    pub things: Vec<String>,
}

/// What several drawn things have in common (ADR 0205).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SeveralDto {
    pub revision: u64,
    /// The things, with what is in each assembly.
    pub things: Vec<String>,
    /// How many of them are plain shapes, which have no values.
    pub plain: usize,
    /// What they are made from: the prototype, its name and how many.
    pub made_from: Vec<(String, String, usize)>,
    /// The values every one of them has.
    pub values: Vec<SharedValueDto>,
    /// Prototypes that every one of them could be made from.
    pub alternatives: Vec<DetailOfferDto>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SharedValueDto {
    pub name: String,
    /// What they say, the most common first, and how many say it.
    pub texts: Vec<(String, usize)>,
    /// How many have it changed from their prototype's.
    pub here: usize,
    /// It is a length or a number in all of them, so it can go up or down
    /// by an amount.
    pub number: bool,
}

/// One change to several drawn things: all of them or, when one cannot, none.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EditSeveral {
    pub revision: u64,
    pub things: Vec<String>,
    pub change: SeveralChange,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SeveralChange {
    /// Set values. `None` takes each prototype's back, and a number that
    /// starts with + or - goes up or down from what each has.
    Values(Vec<(String, Option<String>)>),
    /// Make them from another prototype.
    Type(String),
    /// Verify them, or take that back.
    Verify(bool),
    /// What was proposed from a PDF is right, or is not there.
    Right(bool),
}

/// Make a drawn thing from another prototype.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChangeProtoRequest {
    pub revision: u64,
    pub proto: String,
}

/// A new variation of a library prototype (ADR 0093): only the values it
/// changes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewVariation {
    /// The prototype it varies.
    pub of: String,
    pub id: String,
    pub name: String,
    pub set: Vec<(String, String)>,
}

/// A step on one prototype of a project's library (ADR 0101): copy in,
/// take an update, save to the office.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ProtoAction {
    /// Its plain id.
    pub proto: String,
    /// Copy from this project instead of the office library.
    #[serde(default)]
    pub from_project: String,
}

/// A change to one prototype of the project's library, through its
/// graph (ADR 0102).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProtoEditRequest {
    pub proto: String,
    pub edit: ses_system::bigraph::Edit,
}

/// Split member `index` (from 0) of pattern `pattern` out of a drawn
/// thing with a size of its own; an empty size puts it back.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SplitRequest {
    pub revision: u64,
    pub pattern: String,
    pub index: usize,
    pub size: String,
}

/// A drawing set's sheet hung in the drawn model (ADR 0103): a plan on
/// its level, an elevation hinged on the plan edge it shows. Model
/// inches, worked out from how it relates; never stored.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SheetDto {
    /// `plan:<view>` or `elevation:<set>:<face>`.
    pub id: String,
    /// The level it hangs from.
    pub level: String,
    pub title: String,
    /// `plan` or `elevation`.
    pub kind: String,
    /// Its lower left corner and its across and up directions.
    pub corner_in: [f64; 3],
    /// Where a plan's own zero is (what its finds are measured from).
    #[serde(default)]
    pub zero_in: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
    pub size_in: [f64; 2],
    /// Its lines, `[ax, ay, az, bx, by, bz]`.
    pub lines: Vec<[f64; 6]>,
}

/// Move a hung sheet relative to where it hangs, by inches (a plan: x, y
/// on its level; an elevation: along its edge, up).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MoveSheetRequest {
    pub revision: u64,
    pub sheet: String,
    pub by_in: [f64; 2],
}

/// Another project a prototype can be copied from, with its own ids.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProtoSourceDto {
    pub project: String,
    pub code: String,
    pub name: String,
    pub protos: Vec<String>,
}

/// Save what was changed on a thing as a variation in the library.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VariationRequest {
    pub revision: u64,
    pub id: String,
    pub name: String,
}

/// Move or stretch a drawn thing on its level (ADR 0093): where its
/// corner sits, inches from the level's corner, its length along its run,
/// and its quarter turns. Any left out stays.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct PlaceRequest {
    pub revision: u64,
    #[serde(default)]
    pub at_in: Option<[f64; 2]>,
    #[serde(default)]
    pub length_in: Option<f64>,
    #[serde(default)]
    pub turn: Option<u8>,
}

/// Which junction to cut.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct JunctionQuery {
    pub a: String,
    pub a_port: String,
    pub b: String,
    pub b_port: String,
}

/// Join a junction's two things with a detail.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ConnectRequest {
    pub revision: u64,
    pub detail: String,
    pub a: String,
    pub a_port: String,
    pub b: String,
    pub b_port: String,
}

/// A level read from the drawing (ADR 0099): a height where the tops
/// of drawn things line up, within 1/16".
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TopDto {
    pub elevation_in: f64,
    /// "Top of Wall, 2x6 @ 16 (3)", what lines up there.
    pub name: String,
    /// The things whose tops are there.
    pub things: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LevelDto {
    pub id: String,
    pub name: String,
    pub elevation_in: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DrawnThingDto {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// The prototype it is made from, and the level it is drawn on.
    pub proto: Option<String>,
    pub on: Option<String>,
    /// Members its prototype lays out and what could not be drawn.
    pub members: usize,
    pub flags: Vec<String>,
    /// Points the window can drag (ADR 0095).
    #[serde(default)]
    pub handles: Vec<HandleDto>,
    /// Proposed from a drawing set and not checked yet (ADR 0096):
    /// `unchecked` or `checked`, with the set and the find's key.
    #[serde(default)]
    pub proposed: Option<String>,
    #[serde(default)]
    pub proposed_from: Option<String>,
    /// What it is linked to (ADR 0110): bears on, up to, and the rest,
    /// both what it says about others and what others say about it.
    #[serde(default)]
    pub links: Vec<LinkDto>,
    /// The systems it is in (ADR 0144), and whether it can be in one.
    #[serde(default)]
    pub systems: Vec<SystemFunction>,
    #[serde(default)]
    pub can_join: bool,
    /// The assembly a person put it in.
    #[serde(default)]
    pub part_of: Option<String>,
    /// What its library calls its kind.
    #[serde(default)]
    pub kind_name: String,
    /// What its prototype is called, and its values that some other thing of
    /// that prototype has different (ADR 0206): what says which are alike.
    #[serde(default)]
    pub type_name: String,
    #[serde(default)]
    pub differs: Vec<(String, String)>,
    /// Verified by an engineer (ADR 0180), with the sheets that size it.
    #[serde(default)]
    pub verified: Option<VerifiedDto>,
    /// The straps at its openings' corners, when its shear wall check is by
    /// force transfer (ADR 0165).
    #[serde(default)]
    pub corners: Option<CornersDto>,
    /// What its shear wall check says of it, when it is a wood wall.
    #[serde(default)]
    pub check: Option<UpliftFromDto>,
    /// The document that says what is in it, when it has its own (ADR 0196).
    #[serde(default)]
    pub built: Option<BuiltDto>,
}

/// A thing of the model with a document of its own.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct BuiltDto {
    /// The design, or the field assembly when it was `measured`.
    pub id: NodeRef,
    pub parts: usize,
    pub measured: bool,
    /// Quarter turns where it stands.
    #[serde(default)]
    pub turn: u8,
}

/// Bring a design, a loose drawing or a field assembly into the 3D model.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bring {
    pub revision: u64,
    pub id: NodeRef,
}

/// Start an assembly in the model that is built part by part. No name: it
/// is given one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewBuilt {
    pub revision: u64,
    #[serde(default)]
    pub name: String,
}

/// Which side of what was clicked an edit goes by.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    Near,
    Middle,
    Far,
}

/// What a mirror stands on.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Across {
    /// The middle of a thing.
    Thing(String),
    /// A line between two points, inches in the model's frame. It is taken
    /// square to the model, the way it mostly runs.
    Line([[f64; 2]; 2]),
}

/// Which way copies go, from the way the first of what is copied runs.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    Along,
    Across,
    Up,
}

/// One of the usual CAD edits, on what is drawn in the model (ADR 0202).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum Edit {
    /// `keep`: the first stays, and the image is a copy.
    Mirror { across: Across, keep: bool },
    /// `copies` more, each `spacing_in` past the one before (below zero: the
    /// other way).
    Array { copies: u32, spacing_in: f64, way: Way },
    /// Move it level until it lines up with `to`. `each`: every pick by
    /// itself, all to the same side (ADR 0212); or else all as one.
    Align {
        to: String,
        by: Stop,
        #[serde(default)]
        each: bool,
    },
    /// Cut a run back to `to`. No stop: past what it rests on, or else its
    /// near face. Of several the same side stays: the longer in all, or the
    /// shorter.
    Trim { to: String, stop: Option<Stop>, shorter: bool },
    /// Take a run's nearer end on to `to`.
    Extend { to: String, stop: Option<Stop> },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EditRequest {
    pub revision: u64,
    /// Things and assemblies.
    pub things: Vec<String>,
    pub edit: Edit,
}

/// An engineer verified a drawn thing in the 3D window (ADR 0180).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VerifiedDto {
    pub by: String,
    /// Why an engineer has to look again; its size is not drawn until then.
    pub again: Option<String>,
    /// The sheets that size it, and its openings' headers.
    pub sheets: Vec<SizedDto>,
}

/// What one sheet says a verified thing is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SizedDto {
    pub sheet: NodeRef,
    pub title: String,
    pub size: Option<String>,
    pub ratio: Option<f64>,
    pub passes: Option<bool>,
    pub stale: bool,
    pub not_ready: Option<String>,
    /// The opening whose header it sizes.
    #[serde(default)]
    pub opening: Option<String>,
    /// Inches: across and up; a footing's plan and thickness.
    #[serde(default)]
    pub section_in: Option<(f64, f64)>,
    #[serde(default)]
    pub plan_in: Option<(f64, Option<f64>)>,
    #[serde(default)]
    pub thick_in: Option<f64>,
}

/// Verify a drawn thing, or take that back.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VerifyRequest {
    pub revision: u64,
    pub on: bool,
}

/// Give a verified thing a size; `None` follows the lightest that works.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ResizeThing {
    pub size: Option<String>,
}

/// The corner straps of a force-transfer wall, as its sheet picked them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CornersDto {
    pub sheet: NodeRef,
    pub title: String,
    pub product: String,
    pub fasteners: String,
    pub holds_lb: f64,
    /// Inches along the wall and up it, for the window to know they moved.
    pub openings: Vec<CornerDto>,
    /// What to know, and what does not fit or does not hold.
    pub says: Vec<String>,
    pub wrong: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CornerDto {
    pub x_in: [f64; 2],
    pub z_in: [f64; 2],
    /// "4'-0\" to 8'-0\" from the wall's start".
    pub at: String,
    /// The pull at each corner on its start side and on its end side, pounds.
    pub start_lb: f64,
    pub end_lb: f64,
    /// How far those straps run past the corner into the wall, inches.
    #[serde(default)]
    pub start_in: f64,
    #[serde(default)]
    pub end_in: f64,
}

/// Put drawn things in a system, or take them out (ADR 0144).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SetSystemRequest {
    pub revision: u64,
    pub things: Vec<String>,
    pub function: SystemFunction,
    pub on: bool,
}

/// A system things can be in.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DrawnSystemDto {
    pub id: SystemFunction,
    pub name: String,
    pub about: String,
    /// The shipped system it works as: itself, unless a person named it.
    pub like: SystemFunction,
}

impl DrawnSystemDto {
    /// A person named it, so it can be renamed or taken away.
    pub fn named(&self) -> bool {
        self.id != self.like
    }
}

/// An assembly a person made.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DrawnAssemblyDto {
    pub id: String,
    pub name: String,
    /// The assembly it is itself part of.
    pub part_of: Option<String>,
}

/// A piece pulled in the model, as the lists see it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DrawnPieceDto {
    /// `piece-4`, as the scene calls it.
    pub id: String,
    pub name: String,
    pub systems: Vec<SystemFunction>,
    pub part_of: Option<String>,
    /// What it sits on: a thing or another piece.
    pub on: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LevelWordsDto {
    pub member: String,
    pub assembly: String,
}

impl Default for LevelWordsDto {
    fn default() -> Self {
        Self { member: "Members".into(), assembly: "Assemblies".into() }
    }
}

/// Name a system of the project's own (ADR 0188), with `things` in it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewSystem {
    pub revision: u64,
    pub name: String,
    /// The shipped system it works as.
    pub like: SystemFunction,
    pub things: Vec<String>,
    /// It takes in every other thing alike to these, now and later (ADR
    /// 0207).
    #[serde(default)]
    pub takes_alike: bool,
}

/// Have a named system take in all that is alike to what is in it, now and
/// later. `any_size`: the type is enough; none stops it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SystemTakes {
    pub revision: u64,
    pub any_size: Option<bool>,
}

/// What a named system takes in by itself: "Wall, 2x6 @ 16, height 10'".
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SystemTakesDto {
    pub system: SystemFunction,
    pub what: Vec<String>,
}

/// Make an assembly of things, pieces and assemblies. When they are all in
/// one assembly already, the new one is inside that.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewDrawnAssembly {
    pub revision: u64,
    pub name: String,
    pub things: Vec<String>,
}

/// Move things, pieces and assemblies into an assembly, or out of theirs.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MoveIntoAssembly {
    pub revision: u64,
    pub things: Vec<String>,
    /// None: into no assembly.
    pub into: Option<String>,
}

/// Rename a named system or an assembly, or take it away (no name). What was
/// in it stays; an assembly's things go to the one around it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChangeNamed {
    pub revision: u64,
    pub name: Option<String>,
}

/// Delete drawn things, and assemblies with every drawn thing in them. One
/// undo step. Pulled pieces are deleted in their own drawing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DeleteDrawn {
    pub revision: u64,
    pub things: Vec<String>,
}

/// A system in the order something passes through it (ADR 0188).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct FollowDto {
    pub name: String,
    /// Where it starts first. Things side by side are one step.
    pub steps: Vec<Vec<FollowedDto>>,
    /// They pass it round to each other, so none of them comes first.
    pub loops: Vec<FollowedDto>,
    /// In the system, and linked to nothing it passes through.
    pub loose: Vec<FollowedDto>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FollowedDto {
    pub id: String,
    pub name: String,
    /// It is in the system. One that is not is only on the way.
    pub inside: bool,
    /// What it hands on to, by name.
    pub to: Vec<String>,
}

/// One link of a drawn thing (ADR 0110), read from its side: `Bears on
/// Wall 2`, or `Carries Beam 1` when the other thing bears on it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LinkDto {
    /// The relationship's id (`rel.bears_on`), and whether it is the other
    /// thing's (`carries`: the other thing bears on this one).
    pub meaning: String,
    pub word: String,
    pub to: String,
    pub to_name: String,
    /// Kept on the thing itself (true) or on the other thing.
    pub own: bool,
    pub face: String,
}

/// A point on a drawn thing that can be dragged on its level (ADR 0095):
/// `start` / `end` stretch a run along `along_in` (a direction), `move`
/// moves the thing anywhere on its level. Inches in the model's frame.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HandleDto {
    pub name: String,
    pub at_in: [f64; 3],
    pub along: Option<[f64; 3]>,
}

/// A handle dragged to a point (inches in the model's frame).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DragRequest {
    pub revision: u64,
    pub handle: String,
    pub to_in: [f64; 3],
}

/// Add a level to the drawn model (making the model if the project has none).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewLevel {
    pub revision: u64,
    pub name: String,
    pub elevation_in: f64,
}

/// Draw with a prototype on a level: a path (one thing per straight run)
/// or an outline (one thing). Points are inches on the level, from its
/// corner; or, when `plane` is given (the window's tools, ADR 0088),
/// inches on that plane, which must be the level's top.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DrawRequest {
    pub revision: u64,
    pub proto: String,
    /// The drawn thing whose face it is drawn on (a level, a floor, a
    /// wall); empty when drawn on a free plane anywhere in the model
    /// (ADR 0099).
    #[serde(alias = "level", default)]
    pub on: String,
    pub outline: bool,
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub plane: Option<ses_view::DrawPlane>,
}
