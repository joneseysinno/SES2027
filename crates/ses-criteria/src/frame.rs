//! The code frame a project's criteria are evaluated in.
//!
//! A project adopts one model building code edition ([`Adoption`]); the
//! code library's adoption bundle for it names the standard editions that
//! apply (IBC 2024 adopts ASCE 7-22, IBC 2021 adopts ASCE 7-16). When the
//! site is in Utah, the frame appends the Utah Chapter 16 amendment edition
//! so state provisions override the model standard for the same output
//! (snow in W). Utah is a location flag, not a separate code choice.
//!
//! Criteria sheets never hard-code which edition they follow: they ask the
//! frame for "the formula that gives pf" or "the table that gives Ie" and
//! the frame answers from the adopted editions, with a [`Cite`] for the
//! sheet line.
//!
//! Asking by output symbol, not by clause number, is deliberate: ASCE 7-16
//! puts the low-slope minimum at §7.3.4 and 7-22 at §7.3.3, and the 7-22
//! flat-roof formula has no `Is`. The sheet code is the same for both.
//!
//! The frame reads a [`Catalog`]. Screens use the shipped release
//! ([`Frame::release`] / [`Frame::for_site`]); the server may pass the
//! database master copy so a row aj corrected on the verify screen is the
//! row that is used.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ses_check::CalcError;
use ses_codes::outline::{Bundle, Catalog, EditionDoc, LookupDef, Provision, catalog};

use crate::site::SiteCriteria;

/// The model building code edition a project is designed under.
///
/// Only the IBC year is stored and shown in the picker. Utah amendments
/// attach from the site address when the frame is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Adoption {
    Ibc2021,
    /// Criteria saved before adoption was a choice were labelled ASCE 7-22.
    #[default]
    Ibc2024,
    /// Legacy: saved when Utah was a separate adoption. Read as [`Self::Ibc2021`].
    #[serde(alias = "utah_ibc_2021")]
    #[doc(hidden)]
    UtahIbc2021,
    /// Legacy: saved when Utah was a separate adoption. Read as [`Self::Ibc2024`].
    #[serde(alias = "utah_ibc_2024")]
    #[doc(hidden)]
    UtahIbc2024,
}

impl Adoption {
    /// Choices shown in the Adopted code picker.
    pub const ALL: [Adoption; 2] = [Adoption::Ibc2024, Adoption::Ibc2021];

    pub fn id(self) -> &'static str {
        match self.base() {
            Self::Ibc2021 => "ibc_2021",
            Self::Ibc2024 => "ibc_2024",
            Self::UtahIbc2021 | Self::UtahIbc2024 => unreachable!(),
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim() {
            "ibc_2021" | "utah_ibc_2021" => Self::Ibc2021,
            "utah_ibc_2024" => Self::Ibc2024,
            _ => Self::Ibc2024,
        }
    }

    /// Strip a legacy Utah adoption id to the IBC year.
    pub fn base(self) -> Self {
        match self {
            Self::Ibc2021 | Self::UtahIbc2021 => Self::Ibc2021,
            Self::Ibc2024 | Self::UtahIbc2024 => Self::Ibc2024,
        }
    }

    /// The code library's adoption bundle id (plain IBC, never a Utah bundle).
    pub fn bundle(self) -> &'static str {
        match self.base() {
            Self::Ibc2021 => "IBC 2021 adoption",
            Self::Ibc2024 => "IBC 2024 adoption",
            Self::UtahIbc2021 | Self::UtahIbc2024 => unreachable!(),
        }
    }

    pub fn label(self) -> &'static str {
        match self.base() {
            Self::Ibc2021 => "IBC 2021 (ASCE 7-16)",
            Self::Ibc2024 => "IBC 2024 (ASCE 7-22)",
            Self::UtahIbc2021 | Self::UtahIbc2024 => unreachable!(),
        }
    }

    /// Utah amendment edition id for this IBC year (`Utah IBC 2024`).
    pub fn utah_amendment(self) -> &'static str {
        match self.base() {
            Self::Ibc2021 => "Utah IBC 2021",
            Self::Ibc2024 => "Utah IBC 2024",
            Self::UtahIbc2021 | Self::UtahIbc2024 => unreachable!(),
        }
    }
}

/// True when the project state or the site address places the building in Utah.
pub fn site_is_utah(address: &str, matched_address: &str, project_state: Option<&str>) -> bool {
    state_is_utah(project_state.unwrap_or("")) || address_looks_utah(address) || address_looks_utah(matched_address)
}

/// True when this site's address / matched address is in Utah.
pub fn criteria_site_is_utah(site: &SiteCriteria) -> bool {
    site_is_utah(&site.address, &site.matched_address, None)
}

fn state_is_utah(state: &str) -> bool {
    matches!(state.trim().to_ascii_uppercase().as_str(), "UT" | "UTAH")
}

fn address_looks_utah(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return false;
    }
    let upper = t.to_ascii_uppercase();
    if upper.ends_with(", UT") || upper.ends_with(", UTAH") {
        return true;
    }
    upper
        .rsplit(',')
        .next()
        .map(|p| matches!(p.trim(), "UT" | "UTAH"))
        .unwrap_or(false)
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

/// One number the frame worked from the code library, as it was worked: a
/// compute node of the sheet, in the order the sheet ran it (ADR 0132).
#[derive(Debug, Clone, PartialEq)]
pub struct Worked {
    pub cite: Cite,
    /// The provision's title ("Flat roof snow load").
    pub title: String,
    /// The symbol it makes (`pf`).
    pub symbol: String,
    /// `pf = 0.7*Ce*Ct*Is*pg`, or `Ie ← Table 1.5-2`.
    pub formula: String,
    /// The same with the numbers in, or the row read.
    pub subst: String,
    pub value: f64,
    /// The pod it was worked for ([`Frame::at`]), by title.
    pub pod: String,
}

/// What a traced frame has kept so far.
#[derive(Debug, Clone, Default)]
struct Trace {
    pod: String,
    worked: Vec<Worked>,
}

/// A symbol as an engineer writes it: `R[12]` is the library's R of Chapter
/// 12, kept apart from other R's there, and prints as `R`. A zone (`GCpf[1]`)
/// or a subscript (`p[sE]`) stays.
fn printed(symbol: &str) -> &str {
    match symbol.split_once('[') {
        Some((s, chapter)) if chapter.trim_end_matches(']').parse::<f64>().is_ok_and(|n| n >= 7.0) => s,
        _ => symbol,
    }
}

impl Worked {
    /// The library's formula with the numbers it was evaluated at.
    fn of_formula(ed: &EditionDoc, p: &Provision, f: &ses_codes::expr::Formula, vars: &HashMap<String, f64>, value: f64) -> Worked {
        let sym = |v: &str| ed.symbols.iter().find(|s| s.var == v).map(|s| printed(&s.text).to_string()).unwrap_or_else(|| v.to_string());
        let (formula, subst) = ses_calc::page_sheet::printed_formula(&f.expr, &sym, &|n| vars.get(n).copied());
        let lhs = sym(&f.output);
        Worked {
            cite: Frame::cite_of(ed, p, false),
            title: p.title.clone(),
            formula: format!("{lhs} = {formula}"),
            subst: format!("{lhs} = {subst}"),
            symbol: lhs,
            value,
            pod: String::new(),
        }
    }

    fn of_row(ed: &EditionDoc, p: &Provision, output: &str, keys: &[&str], value: f64) -> Worked {
        let lhs = ed.symbols.iter().find(|s| s.var == output).map(|s| printed(&s.text)).unwrap_or(output);
        Worked {
            cite: Frame::cite_of(ed, p, false),
            title: p.title.clone(),
            formula: format!("{lhs} ← {} {}", ed.id, p.loc),
            subst: format!("row {}", keys.join(", ").replace('_', " ")),
            symbol: lhs.to_string(),
            value,
            pod: String::new(),
        }
    }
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

/// An adopted code frame over a catalog. Owns its bundle so a Utah
/// amendment can be appended without changing the stored adoption.
#[derive(Clone)]
pub struct Frame<'a> {
    cat: &'a Catalog,
    bundle: Bundle,
    pub adoption: Adoption,
    /// True when the Utah Chapter 16 amendment is on this frame.
    pub utah: bool,
    /// Set by [`Frame::traced`]: what the frame worked, for the sheet's steps.
    trace: Option<std::cell::RefCell<Trace>>,
}

impl std::fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("adoption", &self.adoption)
            .field("utah", &self.utah)
            .finish()
    }
}

impl Frame<'static> {
    /// The frame over the code library shipped with this build (no Utah overlay).
    pub fn release(adoption: Adoption) -> Self {
        Frame::new(catalog(), adoption).expect("the shipped library has every adoption bundle")
    }

    /// Frame for this adoption and site: Utah address appends the Utah amendment.
    pub fn for_site(adoption: Adoption, site: &SiteCriteria) -> Self {
        Frame::new_for_site(catalog(), adoption, site).expect("the shipped library has every adoption bundle")
    }
}

impl<'a> Frame<'a> {
    /// Base IBC bundle only (no Utah overlay).
    pub fn new(cat: &'a Catalog, adoption: Adoption) -> Result<Self, CalcError> {
        Self::build(cat, adoption.base(), false)
    }

    /// Base IBC bundle, with the Utah amendment when the site is in Utah.
    pub fn new_for_site(cat: &'a Catalog, adoption: Adoption, site: &SiteCriteria) -> Result<Self, CalcError> {
        Self::build(cat, adoption.base(), criteria_site_is_utah(site))
    }

    fn build(cat: &'a Catalog, adoption: Adoption, utah: bool) -> Result<Self, CalcError> {
        let adoption = adoption.base();
        let mut bundle = cat.bundle(adoption.bundle()).ok_or_else(|| {
            CalcError::Invalid(format!("code library has no '{}'", adoption.bundle()))
        })?.clone();
        if utah {
            let amend = adoption.utah_amendment();
            if cat.edition(amend).is_none() {
                return Err(CalcError::Invalid(format!("code library has no '{amend}'")));
            }
            if !bundle.editions.iter().any(|e| e == amend) {
                bundle.editions.push(amend.into());
            }
        }
        Ok(Self { cat, bundle, adoption, utah, trace: None })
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

    /// Formula `i` of `p` at `vars`, with its work.
    fn work_formula(&self, ed: &EditionDoc, p: &Provision, i: usize, vars: &[(&str, f64)]) -> Result<Cited, CalcError> {
        let map: HashMap<String, f64> = vars.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        let f = &p.formulas[i].formula;
        let value = f.expr.eval(&map).map_err(|e| CalcError::Invalid(format!("{} {}: {e}", ed.id, p.loc)))?;
        self.note(|| Worked::of_formula(ed, p, f, &map, value));
        Ok(Cited { value, cite: Self::cite_of(ed, p, false) })
    }

    /// This frame, keeping every formula and table row it works from here
    /// on, for a sheet that shows its work. The plain frame keeps nothing,
    /// so a live preview pays nothing for it.
    pub fn traced(mut self) -> Self {
        self.trace = Some(Default::default());
        self
    }

    /// What a [`Frame::traced`] frame worked, in order, each once.
    pub fn worked(&self) -> Vec<Worked> {
        let mut out: Vec<Worked> = Vec::new();
        for w in self.trace.iter().flat_map(|t| t.borrow().worked.clone()) {
            if !out.contains(&w) {
                out.push(w);
            }
        }
        out
    }

    pub(crate) fn note(&self, w: impl FnOnce() -> Worked) {
        if let Some(t) = &self.trace {
            let w = w();
            let mut t = t.borrow_mut();
            let pod = t.pod.clone();
            t.worked.push(Worked { pod, ..w });
        }
    }

    /// What is worked from here on is for the pod titled `pod`.
    pub(crate) fn at(&self, pod: &str) {
        if let Some(t) = &self.trace {
            t.borrow_mut().pod = pod.to_string();
        }
    }

    /// A provision of a named edition (`Utah IRC 2024`), whether or not the
    /// adoption bundle holds it. For state amendments that apply by the
    /// kind of building, not by the IBC year.
    pub fn cite_in(&self, edition: &str, loc: &str) -> Option<Cite> {
        let ed = self.cat.edition(edition)?;
        let p = ed.provision(loc)?;
        Some(Self::cite_of(ed, p, false))
    }

    /// The first table of a named edition that gives `output`, with its cite.
    pub fn table_in(&self, edition: &str, output: &str) -> Option<(Cite, &'a LookupDef)> {
        let ed = self.cat.edition(edition)?;
        ed.provisions.iter().find_map(|p| {
            p.lookups
                .iter()
                .find(|l| l.outputs.iter().any(|o| o == output))
                .map(|l| (Self::cite_of(ed, p, false), l))
        })
    }

    /// A citation to a provision by locator (`Sec. 26.7` is `26.7`).
    pub fn cite(&self, family: &str, loc: &str) -> Option<Cite> {
        let ed = self.edition(family)?;
        let p = ed.provision(loc)?;
        Some(Self::cite_of(ed, p, false))
    }

    /// The first formula in the adopted edition of `family` whose output is
    /// `output`.
    fn formula(&self, family: &str, output: &str) -> Option<(&'a EditionDoc, &'a Provision, usize)> {
        let ed = self.edition(family)?;
        ed.provisions.iter().find_map(|p| {
            p.formulas
                .iter()
                .position(|f| f.formula.output == output)
                .map(|i| (ed, p, i))
        })
    }

    /// Like [`Self::formula`], but every edition in the adoption bundle is
    /// searched and the **last** definition wins. Used for outputs a state
    /// amendment may override (Utah `pws` after ASCE). Unrelated companions
    /// (ACI, AISC, …) that reuse a short name like `a` must not go through
    /// this path — use [`Self::eval`] with a family instead.
    fn formula_in_bundle(&self, output: &str) -> Option<(&'a EditionDoc, &'a Provision, usize)> {
        let mut found = None;
        for id in &self.bundle.editions {
            let Some(ed) = self.cat.edition(id) else { continue };
            if let Some((p, i)) = ed.provisions.iter().find_map(|p| {
                p.formulas
                    .iter()
                    .position(|f| f.formula.output == output)
                    .map(|i| (p, i))
            }) {
                found = Some((ed, p, i));
            }
        }
        found
    }

    /// The input variables of the formula for `output`, if the edition has
    /// one (`Is` is an input of pf under 7-16 only).
    pub fn inputs_of(&self, family: &str, output: &str) -> Vec<String> {
        self.formula(family, output)
            .map(|(_, p, i)| p.formulas[i].formula.inputs().into_iter().collect())
            .unwrap_or_default()
    }

    fn eval_formula(
        &self,
        found: Option<(&'a EditionDoc, &'a Provision, usize)>,
        vars: &[(&str, f64)],
        missing: impl FnOnce() -> String,
    ) -> Result<Cited, CalcError> {
        let (ed, p, i) = found.ok_or_else(|| CalcError::Invalid(missing()))?;
        self.work_formula(ed, p, i, vars)
    }

    /// Evaluate the adopted edition's formula for `output`. Extra variables
    /// are ignored, so a sheet may pass `Is` to an edition that dropped it.
    pub fn eval(&self, family: &str, output: &str, vars: &[(&str, f64)]) -> Result<Cited, CalcError> {
        let label = self.edition_id(family);
        self.eval_formula(self.formula(family, output), vars, || {
            format!("{label} has no formula for {output} in the code library")
        })
    }

    /// Evaluate `output` across the whole adoption bundle; the last edition
    /// that defines it wins (state amendments over the model standard).
    pub fn eval_output(&self, output: &str, vars: &[(&str, f64)]) -> Result<Cited, CalcError> {
        self.eval_formula(self.formula_in_bundle(output), vars, || {
            format!("{} has no formula for {output} in the code library", self.adoption.label())
        })
    }

    /// Evaluate the formula at provision `loc` (`12.8-3`, `12.14.8.1`),
    /// for outputs several provisions share (Cs limits, V).
    pub fn eval_at(&self, family: &str, loc: &str, vars: &[(&str, f64)]) -> Result<Cited, CalcError> {
        let ed = self.edition(family).ok_or_else(|| CalcError::Invalid(format!("no {family} in the adoption")))?;
        let p = ed
            .provision(loc)
            .filter(|p| !p.formulas.is_empty())
            .ok_or_else(|| CalcError::Invalid(format!("{} {loc} has no formula in the code library", ed.id)))?;
        self.work_formula(ed, p, 0, vars)
    }

    /// Evaluate `output` at provision `loc`, where the provision has more
    /// than one formula (the wall and roof minimums of 27.1.5).
    pub fn eval_at_output(&self, family: &str, loc: &str, output: &str, vars: &[(&str, f64)]) -> Result<Cited, CalcError> {
        let ed = self.edition(family).ok_or_else(|| CalcError::Invalid(format!("no {family} in the adoption")))?;
        let (p, i) = ed
            .provision(loc)
            .and_then(|p| Some((p, p.formulas.iter().position(|f| f.formula.output == output)?)))
            .ok_or_else(|| CalcError::Invalid(format!("{} {loc} has no formula for {output} in the code library", ed.id)))?;
        self.work_formula(ed, p, i, vars)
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
        if let Some((ed, p)) = self.edition(family).and_then(|ed| Some((ed, ed.provision(loc)?))) {
            self.note(|| Worked::of_row(ed, p, output, keys, value));
        }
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
        self.note(|| Worked::of_row(ed, p, output, keys, value));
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

    fn utah_site() -> SiteCriteria {
        SiteCriteria {
            address: "1 Main, Logan, UT".into(),
            ..Default::default()
        }
    }

    fn idaho_site() -> SiteCriteria {
        SiteCriteria {
            address: "1 Main, Boise, ID".into(),
            ..Default::default()
        }
    }

    #[test]
    fn each_adoption_picks_its_asce_edition() {
        assert_eq!(Frame::release(Adoption::Ibc2024).edition_id("ASCE 7"), "ASCE 7-22");
        assert_eq!(Frame::release(Adoption::Ibc2021).edition_id("ASCE 7"), "ASCE 7-16");
        assert_eq!(Frame::release(Adoption::Ibc2024).edition_id("IBC"), "IBC 2024");
    }

    #[test]
    fn utah_site_overlays_amendment_on_ibc_adoption() {
        let plain = Frame::for_site(Adoption::Ibc2024, &idaho_site())
            .eval_output("pws", &[("pf", 60.0), ("A", 7.0)])
            .unwrap();
        assert!((plain.value - 9.0).abs() < 1e-9);
        assert_eq!(plain.cite.loc, "12.7.2");
        assert!(!Frame::for_site(Adoption::Ibc2024, &idaho_site()).utah);

        let utah = Frame::for_site(Adoption::Ibc2024, &utah_site())
            .eval_output("pws", &[("pf", 60.0), ("A", 7.0)])
            .unwrap();
        assert!(Frame::for_site(Adoption::Ibc2024, &utah_site()).utah);
        assert!((utah.value - 10.92).abs() < 1e-9);
        assert_eq!(utah.cite.edition, "Utah IBC 2024");
        assert_eq!(utah.cite.loc, "1613.1.1");
        let at5 = Frame::for_site(Adoption::Ibc2024, &utah_site())
            .eval_output("pws", &[("pf", 60.0), ("A", 5.0)])
            .unwrap();
        assert!((at5.value - 9.0).abs() < 1e-9);
    }

    #[test]
    fn utah_2021_site_uses_the_prior_snow_in_w_rule() {
        let u = Frame::for_site(Adoption::Ibc2021, &utah_site())
            .eval_output("pws", &[("pf", 40.0), ("A", 7.0)])
            .unwrap();
        assert!((u.value - 10.0).abs() < 1e-9);
        assert_eq!(u.cite.edition, "Utah IBC 2021");
    }

    #[test]
    fn site_in_utah_is_detected_from_address_or_state() {
        assert!(site_is_utah("1 Main, Logan, UT", "", None));
        assert!(site_is_utah("", "", Some("UT")));
        assert!(!site_is_utah("1 Main, Boise, ID", "", None));
        assert_eq!(Adoption::from_id("utah_ibc_2024"), Adoption::Ibc2024);
        assert_eq!(Adoption::from_id("utah_ibc_2021"), Adoption::Ibc2021);
        assert_eq!(Adoption::UtahIbc2024.base(), Adoption::Ibc2024);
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
