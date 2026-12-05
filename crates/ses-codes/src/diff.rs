//! Supersession between editions (plan §3.2, D-CG7).
//!
//! Each provision of an edition is matched to its predecessor: the
//! authored `was` locator, else the same locator in the predecessor
//! edition. A predecessor provision with no successor is **withdrawn**:
//! authored (`gone`, with a note) or found (nothing claims it). Formula
//! interiors are compared port by port, so "Is was removed from pf" is
//! computed from the two encodings, never typed by hand.

use std::collections::{BTreeSet, HashSet};

use crate::outline::{Catalog, EditionDoc, Provision, Was};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Same locator in the predecessor.
    SameNumber,
    /// Authored `was` naming another locator.
    Renumbered,
    /// No predecessor provision (authored `was none`, or nothing matches).
    New,
}

impl Change {
    pub fn id(self) -> &'static str {
        match self {
            Change::SameNumber => "same-number",
            Change::Renumbered => "renumbered",
            Change::New => "new",
        }
    }
}

/// Port-signature difference between two formula interiors (D-CG7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignatureDiff {
    /// Input variables the new edition reads that the old did not.
    pub added: BTreeSet<String>,
    /// Input variables the old edition read that the new does not.
    pub removed: BTreeSet<String>,
    /// Same output and ports, different expression (constants or shape).
    pub reshaped: BTreeSet<String>,
}

impl SignatureDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.reshaped.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct Supersession<'a> {
    pub new: &'a Provision,
    pub old: Option<&'a Provision>,
    pub change: Change,
    pub signature: SignatureDiff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Withdrawn {
    pub loc: String,
    pub title: String,
    /// The authored reason; `None` when found, not stated.
    pub note: Option<String>,
}

/// Compare two provisions' formulas, matched by output variable (the n-th
/// formula writing `x` in one edition pairs with the n-th in the other).
pub fn signature(old: &Provision, new: &Provision) -> SignatureDiff {
    let mut d = SignatureDiff::default();
    for (i, nf) in new.formulas.iter().enumerate() {
        let out = &nf.formula.output;
        let nth = new.formulas[..i]
            .iter()
            .filter(|f| &f.formula.output == out)
            .count();
        let Some(of) = old
            .formulas
            .iter()
            .filter(|f| &f.formula.output == out)
            .nth(nth)
        else {
            continue;
        };
        let (a, b) = (of.formula.inputs(), nf.formula.inputs());
        d.added.extend(b.difference(&a).cloned());
        d.removed.extend(a.difference(&b).cloned());
        if a == b && of.formula.expr != nf.formula.expr {
            d.reshaped.insert(nf.formula.output.clone());
        }
    }
    d
}

/// Every provision of `edition` with its predecessor (if the edition has one).
pub fn supersessions<'a>(cat: &'a Catalog, edition: &'a EditionDoc) -> Vec<Supersession<'a>> {
    let pred = edition.supersedes.as_deref().and_then(|p| cat.edition(p));
    edition
        .provisions
        .iter()
        .map(|p| {
            let (old, change) = match (&p.was, pred) {
                (_, None) | (Was::New, _) => (None, Change::New),
                (Was::Loc(l), Some(pred)) => (pred.provision(l), Change::Renumbered),
                (Was::SameNumber, Some(pred)) => match pred.provision(&p.loc) {
                    Some(o) if o.kind == p.kind => (Some(o), Change::SameNumber),
                    _ => (None, Change::New),
                },
            };
            let signature = old.map(|o| signature(o, p)).unwrap_or_default();
            Supersession {
                new: p,
                old,
                change,
                signature,
            }
        })
        .collect()
}

/// Predecessor provisions that nothing in `edition` succeeds.
pub fn withdrawn(cat: &Catalog, edition: &EditionDoc) -> Vec<Withdrawn> {
    let Some(pred) = edition.supersedes.as_deref().and_then(|p| cat.edition(p)) else {
        return Vec::new();
    };
    let claimed: HashSet<&str> = supersessions(cat, edition)
        .iter()
        .filter_map(|s| s.old.map(|o| o.loc.as_str()))
        .collect();
    pred.provisions
        .iter()
        .filter(|p| !claimed.contains(p.loc.as_str()))
        .map(|p| Withdrawn {
            loc: p.loc.clone(),
            title: p.title.clone(),
            note: edition
                .gone
                .iter()
                .find(|g| g.loc == p.loc)
                .map(|g| g.note.clone()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::catalog;

    fn sup<'a>(ed: &'a EditionDoc, loc: &str) -> Supersession<'a> {
        supersessions(catalog(), ed)
            .into_iter()
            .find(|s| s.new.loc == loc)
            .unwrap()
    }

    #[test]
    fn asce_7_22_drops_is_from_flat_roof_snow() {
        let ed = catalog().edition("ASCE 7-22").unwrap();
        let s = sup(ed, "Eq. 7.3-1");
        assert_eq!(s.change, Change::SameNumber);
        assert_eq!(s.signature.removed.iter().collect::<Vec<_>>(), ["Is"]);
        assert!(s.signature.added.is_empty());
    }

    #[test]
    fn asce_7_22_moves_kd_from_qz_into_pressure() {
        let ed = catalog().edition("ASCE 7-22").unwrap();
        assert_eq!(
            sup(ed, "Eq. 26.10-1")
                .signature
                .removed
                .iter()
                .collect::<Vec<_>>(),
            ["Kd"]
        );
        assert_eq!(
            sup(ed, "Eq. 27.3-1")
                .signature
                .added
                .iter()
                .collect::<Vec<_>>(),
            ["Kd"]
        );
        // Kz keeps its ports but its constant changed (2.01 -> 2.41).
        assert!(sup(ed, "Table 26.10-1").signature.reshaped.contains("Kz"));
    }

    #[test]
    fn minimum_snow_was_renumbered_and_importance_factor_withdrawn() {
        let cat = catalog();
        let ed = cat.edition("ASCE 7-22").unwrap();
        let s = sup(ed, "7.3.3");
        assert_eq!(s.change, Change::Renumbered);
        assert_eq!(s.old.unwrap().loc, "7.3.4");
        assert!(s.signature.added.contains("pmmax") && s.signature.removed.contains("Is"));
        let gone = withdrawn(cat, ed);
        let is = gone.iter().find(|w| w.loc == "7.3.3").unwrap();
        assert!(is.note.as_deref().unwrap().contains("risk-targeted"));
        assert!(gone.iter().any(|w| w.loc == "Table 11.4-1"));
    }

    #[test]
    fn tornado_chapter_is_new() {
        let ed = catalog().edition("ASCE 7-22").unwrap();
        assert_eq!(sup(ed, "32").change, Change::New);
    }

    #[test]
    fn every_withdrawal_in_the_library_is_explained() {
        // A predecessor provision that silently disappears is either a
        // data slip or a real change nobody wrote down.
        let cat = catalog();
        for ed in &cat.editions {
            for w in withdrawn(cat, ed) {
                assert!(
                    w.note.is_some(),
                    "{} drops {} ({}) without a `gone` line",
                    ed.id,
                    w.loc,
                    w.title
                );
            }
        }
    }
}
