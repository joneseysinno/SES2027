//! The code frame a project's criteria are evaluated in.
//!
//! A project adopts one model building code edition ([`Adoption`]); the
//! code library's adoption bundle for it names the standard editions that
//! apply (IBC 2024 adopts ASCE 7-22, IBC 2021 adopts ASCE 7-16). Criteria
//! sheets never hard-code which edition they follow: they ask the frame for
//! "the formula that gives pf" or "the table that gives Ie" and the frame
//! answers from the adopted edition, with a [`Cite`] for the sheet line.
//!
//! Asking by output symbol, not by clause number, is deliberate: ASCE 7-16
//! puts the low-slope minimum at §7.3.4 and 7-22 at §7.3.3, and the 7-22
//! flat-roof formula has no `Is`. The sheet code is the same for both.
//!
//! The frame reads a [`Catalog`]. Screens use the shipped release
//! ([`Frame::release`]); the server may pass the database master copy so a
//! row aj corrected on the verify screen is the row that is used.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ses_check::CalcError;
use ses_codes::outline::{Bundle, Catalog, EditionDoc, LookupDef, Provision, catalog};

/// The model building code edition a project is designed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Adoption {
    Ibc2021,
    /// Criteria saved before adoption was a choice were labelled ASCE 7-22.
    #[default]
    Ibc2024,
}

impl Adoption {
    pub const ALL: [Adoption; 2] = [Adoption::Ibc2024, Adoption::Ibc2021];

    pub fn id(self) -> &'static str {
        match self {
            Self::Ibc2021 => "ibc_2021",
            Self::Ibc2024 => "ibc_2024",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim() {
            "ibc_2021" => Self::Ibc2021,
            _ => Self::Ibc2024,
        }
    }

    /// The code library's adoption bundle id.
    pub fn bundle(self) -> &'static str {
        match self {
            Self::Ibc2021 => "IBC 2021 adoption",
            Self::Ibc2024 => "IBC 2024 adoption",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ibc2021 => "IBC 2021 (ASCE 7-16)",
            Self::Ibc2024 => "IBC 2024 (ASCE 7-22)",
        }
    }
}

/// Where a sheet line comes from in the code library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cite {
    /// Edition id, `ASCE 7-22`.
    pub edition: String,
    /// Edition key, `asce-7-22`.
    pub key: String,
    /// Canonical locator, `Eq. 7.3-1`.
    pub loc: String,
    /// The provision (or the row used) still carries aj's `?`.
    #[serde(default)]
    pub verify: bool,
}

impl Cite {
    /// `ASCE 7-22 Eq. 7.3-1`.
    pub fn label(&self) -> String {
        format!("{} {}", self.edition, self.loc)
    }

    /// `code:asce-7-22/Eq. 7.3-1`, the provision's address in the graph.
    pub fn address(&self) -> String {
        format!("code:{}/{}", self.key, self.loc)
    }
}

/// A number the frame produced, with its citation.
#[derive(Debug, Clone, PartialEq)]
pub struct Cited {
    pub value: f64,
    pub cite: Cite,
}

/// An adopted code frame over a catalog.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    cat: &'a Catalog,
    bundle: &'a Bundle,
    pub adoption: Adoption,
}

impl std::fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame").field("adoption", &self.adoption).finish()
    }
}

impl Frame<'static> {
    /// The frame over the code library shipped with this build.
    pub fn release(adoption: Adoption) -> Self {
        Frame::new(catalog(), adoption).expect("the shipped library has every adoption bundle")
    }
}

impl<'a> Frame<'a> {
    pub fn new(cat: &'a Catalog, adoption: Adoption) -> Result<Self, CalcError> {
        let bundle = cat.bundle(adoption.bundle()).ok_or_else(|| {
            CalcError::Invalid(format!("code library has no '{}'", adoption.bundle()))
        })?;
        Ok(Self { cat, bundle, adoption })
    }

    /// The adopted edition of a family (`ASCE 7`, `IBC`).
    pub fn edition(&self, family: &str) -> Option<&'a EditionDoc> {
        // `ASCE 7` matches `ASCE 7-22`, `IBC` matches `IBC 2024`, but
        // `ASCE 7` never matches a hypothetical `ASCE 71`.
        let of_family = |id: &str| {
            id.strip_prefix(family)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '-']))
        };
        self.bundle
            .editions
            .iter()
            .filter(|id| of_family(id))
            .find_map(|id| self.cat.edition(id))
    }

    /// Edition id of a family, for labels (`ASCE 7-22`).
    pub fn edition_id(&self, family: &str) -> String {
        self.edition(family).map(|e| e.id.clone()).unwrap_or_else(|| family.to_string())
    }

    /// Does the adopted edition define a symbol for `quantity`? ASCE 7-22
    /// has none for `snow.is`.
    pub fn defines(&self, family: &str, quantity: &str) -> bool {
        self.edition(family)
            .is_some_and(|e| e.symbols.iter().any(|s| s.quantity == quantity))
    }

    fn cite_of(ed: &EditionDoc, p: &Provision, row_verify: bool) -> Cite {
        Cite {
            edition: ed.id.clone(),
            key: ed.key.clone(),
            loc: p.loc.clone(),
            verify: p.verify || row_verify,
        }
    }

    /// A citation to a provision by locator (`Sec. 26.7` is `26.7`).
    pub fn cite(&self, family: &str, loc: &str) -> Option<Cite> {
        let ed = self.edition(family)?;
        let p = ed.provision(loc)?;
        Some(Self::cite_of(ed, p, false))
    }

    /// The first formula in the adopted edition whose output is `output`.
    fn formula(&self, family: &str, output: &str) -> Option<(&'a EditionDoc, &'a Provision, usize)> {
        let ed = self.edition(family)?;
        ed.provisions.iter().find_map(|p| {
            p.formulas
                .iter()
                .position(|f| f.formula.output == output)
                .map(|i| (ed, p, i))
        })
    }

    /// The input variables of the formula for `output`, if the edition has
    /// one (`Is` is an input of pf under 7-16 only).
    pub fn inputs_of(&self, family: &str, output: &str) -> Vec<String> {
        self.formula(family, output)
            .map(|(_, p, i)| p.formulas[i].formula.inputs().into_iter().collect())
            .unwrap_or_default()
    }

    /// Evaluate the adopted edition's formula for `output`. Extra variables
    /// are ignored, so a sheet may pass `Is` to an edition that dropped it.
    pub fn eval(&self, family: &str, output: &str, vars: &[(&str, f64)]) -> Result<Cited, CalcError> {
        let (ed, p, i) = self.formula(family, output).ok_or_else(|| {
            CalcError::Invalid(format!(
                "{} has no formula for {output} in the code library",
                self.edition_id(family)
            ))
        })?;
        let map: HashMap<String, f64> = vars.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        let value = p.formulas[i]
            .formula
            .expr
            .eval(&map)
            .map_err(|e| CalcError::Invalid(format!("{} {}: {e}", ed.id, p.loc)))?;
        Ok(Cited { value, cite: Self::cite_of(ed, p, false) })
    }

    /// Evaluate the formula at provision `loc` (`12.8-3`, `12.14.8.1`),
    /// for outputs several provisions share (Cs limits, V).
    pub fn eval_at(&self, family: &str, loc: &str, vars: &[(&str, f64)]) -> Result<Cited, CalcError> {
        let ed = self.edition(family).ok_or_else(|| CalcError::Invalid(format!("no {family} in the adoption")))?;
        let p = ed
            .provision(loc)
            .filter(|p| !p.formulas.is_empty())
            .ok_or_else(|| CalcError::Invalid(format!("{} {loc} has no formula in the code library", ed.id)))?;
        let map: HashMap<String, f64> = vars.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        let value = p.formulas[0]
            .formula
            .expr
            .eval(&map)
            .map_err(|e| CalcError::Invalid(format!("{} {}: {e}", ed.id, p.loc)))?;
        Ok(Cited { value, cite: Self::cite_of(ed, p, false) })
    }

    /// Read `output` from the table at provision `loc` at `keys`.
    pub fn lookup_at(&self, family: &str, loc: &str, output: &str, keys: &[&str]) -> Result<Cited, CalcError> {
        let (cite, l) = self
            .table(family, loc)
            .ok_or_else(|| CalcError::Invalid(format!("{} {loc} has no table", self.edition_id(family))))?;
        let verify = l.row(keys).is_some_and(|r| r.verify);
        let value = l
            .value(keys, output)
            .ok_or_else(|| CalcError::Invalid(format!("{} {} has no {output} for {}", cite.edition, cite.loc, keys.join(" "))))?;
        Ok(Cited { value, cite: Cite { verify: cite.verify || verify, ..cite } })
    }

    /// The first lookup in the adopted edition that gives `output`.
    fn lookup_def(&self, family: &str, output: &str) -> Option<(&'a EditionDoc, &'a Provision, &'a LookupDef)> {
        let ed = self.edition(family)?;
        ed.provisions.iter().find_map(|p| {
            p.lookups
                .iter()
                .find(|l| l.outputs.iter().any(|o| o == output))
                .map(|l| (ed, p, l))
        })
    }

    /// The table at provision `loc` of the adopted edition, with its cite.
    /// Use when several provisions tabulate the same outputs (strength and
    /// ASD combinations both give `fD`).
    pub fn table(&self, family: &str, loc: &str) -> Option<(Cite, &'a ses_codes::outline::LookupDef)> {
        let ed = self.edition(family)?;
        let p = ed.provision(loc)?;
        let l = p.lookups.first()?;
        Some((Self::cite_of(ed, p, false), l))
    }

    /// Read `output` from the adopted edition's table for it, at `keys`.
    pub fn lookup(&self, family: &str, output: &str, keys: &[&str]) -> Result<Cited, CalcError> {
        let (ed, p, l) = self.lookup_def(family, output).ok_or_else(|| {
            CalcError::Invalid(format!(
                "{} has no table for {output} in the code library",
                self.edition_id(family)
            ))
        })?;
        let row = l.row(keys);
        let value = l.value(keys, output).ok_or_else(|| {
            CalcError::Invalid(format!("{} {} has no {output} for {}", ed.id, p.loc, keys.join(" ")))
        })?;
        Ok(Cited {
            value,
            cite: Self::cite_of(ed, p, row.is_some_and(|r| r.verify)),
        })
    }

    /// The row keys of the table that gives `output` (for pickers).
    pub fn lookup_rows(&self, family: &str, output: &str) -> Vec<String> {
        self.lookup_def(family, output)
            .map(|(_, _, l)| l.rows.iter().map(|r| r.keys.join(" ")).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_adoption_picks_its_asce_edition() {
        assert_eq!(Frame::release(Adoption::Ibc2024).edition_id("ASCE 7"), "ASCE 7-22");
        assert_eq!(Frame::release(Adoption::Ibc2021).edition_id("ASCE 7"), "ASCE 7-16");
        assert_eq!(Frame::release(Adoption::Ibc2024).edition_id("IBC"), "IBC 2024");
    }

    #[test]
    fn flat_roof_formula_follows_the_edition() {
        let vars = [("Ce", 1.0), ("Ct", 1.0), ("Is", 1.2), ("pg", 30.0)];
        let f22 = Frame::release(Adoption::Ibc2024).eval("ASCE 7", "pf", &vars).unwrap();
        let f16 = Frame::release(Adoption::Ibc2021).eval("ASCE 7", "pf", &vars).unwrap();
        assert!((f22.value - 21.0).abs() < 1e-9);
        assert!((f16.value - 25.2).abs() < 1e-9);
        assert_eq!(f22.cite.label(), "ASCE 7-22 Eq. 7.3-1");
        assert!(!Frame::release(Adoption::Ibc2024).defines("ASCE 7", "snow.is"));
        assert!(Frame::release(Adoption::Ibc2021).defines("ASCE 7", "snow.is"));
    }

    #[test]
    fn minimum_snow_moved_between_editions() {
        let f22 = Frame::release(Adoption::Ibc2024).eval("ASCE 7", "pm", &[("pg", 50.0), ("pmmax", 30.0)]).unwrap();
        assert_eq!(f22.cite.loc, "7.3.3");
        let f16 = Frame::release(Adoption::Ibc2021).eval("ASCE 7", "pm", &[("pg", 50.0), ("Is", 1.0)]).unwrap();
        assert_eq!(f16.cite.loc, "7.3.4");
        assert!((f16.value - 20.0).abs() < 1e-9);
    }

    #[test]
    fn lookups_carry_the_verify_mark() {
        let f = Frame::release(Adoption::Ibc2024);
        let pm = f.lookup("ASCE 7", "pmmax", &["II"]).unwrap();
        assert!(pm.cite.verify, "pm,max rows are still '?'");
        let ie = f.lookup("ASCE 7", "Ie", &["IV"]).unwrap();
        assert_eq!(ie.value, 1.5);
        let qa = f.lookup("IBC", "qa", &["clay_silt_CL_ML_MH_CH"]).unwrap();
        assert_eq!(qa.value, 1500.0);
        assert_eq!(qa.cite.label(), "IBC 2024 Table 1806.2");
    }
}
