//! CG0: the code graph's vocabulary.
//!
//! Storage reserves none of these (infinite-db payloads are opaque, kinds
//! are open strings). They belong to the readers that interpret them, so
//! they are listed here, once, with their owner. A reader that meets a kind
//! or tag it does not know ignores it.
//!
//! ## Three different "inside" relations (plan §2)
//!
//! People and tools confuse these. They are never interchangeable:
//!
//! | relation | meaning | reader |
//! |---|---|---|
//! | **contains** | where a provision is filed in the document | place |
//! | **encloses** | which concern a provision belongs to | higraph |
//! | **applies-within** | under which conditions it is in force | applicability |
//!
//! SES writes none of the three yet; [`Inside`] names them so code that
//! starts to cannot pick the wrong word.

/// Which reader interprets a kind or tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    Place,
    Higraph,
    Dataflow,
    Applicability,
    Check,
    Composition,
    /// SES's own value reader ([`crate::values`]).
    Values,
}

/// The three inside relations of plan §2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inside {
    Contains,
    Encloses,
    AppliesWithin,
}

impl Inside {
    pub fn reader(self) -> Reader {
        match self {
            Inside::Contains => Reader::Place,
            Inside::Encloses => Reader::Higraph,
            Inside::AppliesWithin => Reader::Applicability,
        }
    }
}

/// One registered kind or tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub id: &'static str,
    pub reader: Reader,
    /// What it means, in one line.
    pub means: &'static str,
    /// Written by SES today (`false`: reserved by the plan, not yet used).
    pub written: bool,
}

const fn e(id: &'static str, reader: Reader, means: &'static str, written: bool) -> Entry {
    Entry { id, reader, means, written }
}

/// Edge kinds (SES spells them `code.<plan kind>` so they never collide
/// with a suite's own kinds).
pub mod kinds {
    /// symbol or value (role `by`) → quantity concept (role `quantity`).
    pub const DENOTES: &str = "code.denotes";
    /// edition (role `edition`) → symbol (role `symbol`): the symbol's scope.
    pub const SCOPE: &str = "code.scope";
    /// owner, e.g. a project (role `owner`) → shared value (role `value`).
    pub const VALUE_OF: &str = "value.of";
    /// provision (role `item`) → parent provision or edition (role `in`):
    /// where it is filed (plan §2 **contains**, the place forest).
    pub const CONTAINS: &str = "code.contains";
    /// formula or lookup (role `interior`) → its provision (role `of`).
    pub const INTERIOR: &str = "code.interior";
    /// formula or lookup (role `by`) → edition symbol (role `symbol`);
    /// attrs `var`, `dir` (`in` / `out`): the interior's typed ports.
    pub const USES: &str = "code.uses";
    /// provision or edition (role `new`) → predecessor (role `old`); attrs
    /// `change`, and the port diff `added` / `removed` / `reshaped`.
    pub const SUPERSEDES: &str = "code.supersedes";
    /// predecessor provision (role `old`) → the edition that dropped it
    /// (role `by`); attr `note` says why when authored.
    pub const WITHDRAWS: &str = "code.withdraws";
    /// adoption bundle (role `bundle`) → an edition it adopts (role `edition`).
    pub const ADOPTS: &str = "code.adopts";
    /// One check against a printed copy: the check record (role `check`),
    /// the library item it covers (role `item`), the person (role `by`).
    pub const CHECKS: &str = "code.checks";
    /// shared value (role `value`) → the provision it comes from or is
    /// bounded by (role `provision`), in the owner's adopted frame.
    pub const CITES: &str = "value.cites";
    /// shared value (role `value`) → the evidence it was accepted from
    /// (role `evidence`): a site observation or terrain grid. Dropped when
    /// the number no longer equals what the evidence proposed.
    pub const FROM: &str = "value.from";
    /// shared value (role `value`) → every part it acts on (role `part`,
    /// many): one hyperedge per value. A wall pressure on the wall things,
    /// a roof uplift on the roof thing, so a member check can find the
    /// loads on the part it checks.
    pub const ON: &str = "value.on";
    /// project (role `project`) → the adoption bundle it is designed
    /// under (role `bundle`): the frame its criteria resolve in.
    pub const PROJECT_ADOPTS: &str = "project.adopts";
    /// criterion (role `criterion`) → one of its options (role `option`).
    pub const CRITERION_OPTION: &str = "criterion.option";
    /// pick (role `pick`) → its owner, a project (role `owner`).
    pub const PICK_OF: &str = "pick.of";
    /// pick (role `pick`) → the option chosen (role `option`).
    pub const PICK_IS: &str = "pick.is";
    /// One table cell (ADR 0106), a hyperedge: the cell (role `cell`), its
    /// table (role `table`) and one key per axis (roles `k0`, `k1`, ...).
    pub const CELL: &str = "code.cell";
}

/// Every kind of plan §3.1 and the Appendix registry, plus SES's own.
pub const KINDS: &[Entry] = &[
    e("quantity", Reader::Dataflow, "edition-independent physical quantity with a dimension", true),
    e("symbol", Reader::Dataflow, "a code's local name for a quantity, within one edition", true),
    e(kinds::DENOTES, Reader::Dataflow, "symbol or value → the quantity it stands for", true),
    e(kinds::SCOPE, Reader::Dataflow, "edition → a symbol defined in it", true),
    e("edition", Reader::Place, "one published edition of a standard (a library scope)", true),
    e(kinds::VALUE_OF, Reader::Values, "owner (project) → a shared value calcs link to", true),
    e("interface", Reader::Dataflow, "a design function's port signature (concept)", false),
    e("provision", Reader::Place, "a citable chapter, section, table, equation or figure of one edition", true),
    e(kinds::CONTAINS, Reader::Place, "provision → the provision or edition it is filed in", true),
    e(kinds::INTERIOR, Reader::Dataflow, "formula or lookup → the provision it encodes", true),
    e(kinds::USES, Reader::Dataflow, "formula or lookup → an edition symbol it reads or writes (typed port)", true),
    e(kinds::SUPERSEDES, Reader::Dataflow, "provision or edition → its predecessor, with the port diff", true),
    e(kinds::WITHDRAWS, Reader::Dataflow, "predecessor provision → the edition that dropped it", true),
    e(kinds::ADOPTS, Reader::Composition, "adoption bundle → an edition it adopts", true),
    e("key", Reader::Dataflow, "one value of a table axis (species DF-L, property Fb), shared by every table keyed on it", true),
    e("cell", Reader::Dataflow, "one number of a code table", true),
    e(kinds::CELL, Reader::Dataflow, "cell → its table and its keys, one per axis: the table as a hypergraph", true),
    e(kinds::CHECKS, Reader::Check, "check record → the library item it verified, and who", true),
    e(kinds::CITES, Reader::Values, "shared value → the provision it comes from, in the owner's frame", true),
    e(kinds::FROM, Reader::Values, "shared value → the fetched evidence it was accepted from", true),
    e(kinds::ON, Reader::Values, "shared value → the parts it acts on (hyperedge)", true),
    e(kinds::PROJECT_ADOPTS, Reader::Composition, "project → the adoption bundle it is designed under", true),
    e(kinds::CRITERION_OPTION, Reader::Values, "criterion → an option an owner may pick (criteria library)", true),
    e(kinds::PICK_OF, Reader::Values, "a pick → its owner (project); one per criterion", true),
    e(kinds::PICK_IS, Reader::Values, "a pick → the option chosen; calcs link to the pick", true),
    e("bundle", Reader::Composition, "a model code's set of adopted editions", true),
    e("implements", Reader::Dataflow, "edition provision → the concept it realises", false),
    e("equation", Reader::Dataflow, "interior equation node of a provision", true),
    e("lookup", Reader::Dataflow, "interior table lookup of a provision", true),
    e("conditional", Reader::Dataflow, "interior branch of a provision", false),
    e("flow", Reader::Dataflow, "hyperedge wiring interior nodes", false),
    e("except", Reader::Applicability, "stratified exception", false),
    e("overrides", Reader::Applicability, "stratified override", false),
    e("correspond", Reader::Applicability, "authored mapping between two editions' axis cells", false),
    e("delegates", Reader::Check, "capacity provision → demand concept", false),
    e("check", Reader::Check, "demand, capacity, criterion hyperedge", false),
    e("method", Reader::Check, "LRFD / ASD exclusive decomposition", false),
    e("couples", Reader::Check, "method ↔ combination-set contract", false),
    e("template", Reader::Composition, "library bigraph with sites", false),
    e("site", Reader::Composition, "a hole a project fills", false),
    e("binds", Reader::Composition, "project node fills a site", false),
    e("instance_of", Reader::Composition, "project node → template", false),
    e("golden", Reader::Dataflow, "worked example that admits an encoding (held on the formula)", true),
];

/// Tags (small values on claims).
pub const TAGS: &[Entry] = &[
    e("edition", Reader::Place, "edition id a claim belongs to", true),
    e("dim", Reader::Dataflow, "dimension signature of a quantity", true),
    e("unit", Reader::Values, "unit a value or quantity is written in", true),
    e("provision_level", Reader::Place, "chapter / appendix / section / table / equation / figure", true),
    e("attach", Reader::Higraph, "boundary or distributive attachment", false),
    e("region", Reader::Higraph, "orthogonal region", false),
    e("unit_system", Reader::Dataflow, "inch-pound or SI validity of an equation (D-CG5)", true),
    e("port_dir", Reader::Dataflow, "in / out (the `dir` attr of code.uses)", true),
    e("optional", Reader::Dataflow, "optional interface port", false),
    e("axis_type", Reader::Applicability, "condition-chart axis", false),
    e("axis_edition", Reader::Applicability, "edition of a chart axis", false),
    e("stratum", Reader::Applicability, "exception stratum", false),
    e("criterion", Reader::Check, "LRFD / ASD / service", false),
    e("combo_set", Reader::Check, "load combination set", false),
    e("ceiling", Reader::Composition, "library revision ceiling", false),
    e("site_role", Reader::Composition, "what a template site needs", false),
    e("source_ref", Reader::Dataflow, "where a golden case comes from", false),
    e("tolerance", Reader::Dataflow, "golden tolerance", false),
];

/// Look up a kind or tag. Unknown ids answer `None`: readers ignore them.
pub fn lookup(id: &str) -> Option<&'static Entry> {
    KINDS.iter().chain(TAGS).find(|e| e.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_within_kinds_and_within_tags() {
        for list in [KINDS, TAGS] {
            let mut seen = HashSet::new();
            for e in list {
                assert!(seen.insert(e.id), "{} twice", e.id);
            }
        }
    }

    #[test]
    fn every_written_edge_kind_is_registered() {
        for k in [
            kinds::DENOTES,
            kinds::SCOPE,
            kinds::VALUE_OF,
            kinds::CONTAINS,
            kinds::INTERIOR,
            kinds::USES,
            kinds::SUPERSEDES,
            kinds::WITHDRAWS,
            kinds::ADOPTS,
            kinds::CHECKS,
            kinds::CITES,
            kinds::PROJECT_ADOPTS,
            kinds::CRITERION_OPTION,
            kinds::PICK_OF,
            kinds::PICK_IS,
        ] {
            assert!(lookup(k).is_some_and(|e| e.written), "{k}");
        }
    }

    #[test]
    fn unknown_ids_are_ignored_not_errors() {
        assert!(lookup("frobnicate").is_none());
    }

    #[test]
    fn the_three_inside_relations_have_three_readers() {
        let readers: HashSet<_> = [Inside::Contains, Inside::Encloses, Inside::AppliesWithin]
            .iter()
            .map(|i| format!("{:?}", i.reader()))
            .collect();
        assert_eq!(readers.len(), 3);
    }
}
