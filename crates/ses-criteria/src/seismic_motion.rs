//! The site's design ground motion in the adopted edition (ASCE 7 11.4 and
//! 11.6, ADR 0149).
//!
//! The criteria hold either a frozen USGS answer or what the engineer typed
//! ([`TypedMotion`]). [`DesignCriteria::motion`] is the one reader of both:
//!
//! * **Frozen** values are used as they came. When the project now adopts
//!   another edition, site class or risk category than the lookup asked for,
//!   the sheet says so; nothing is converted.
//! * **Typed** values are worked each time in the adopted edition, so a new
//!   site class moves SDS. ASCE 7-16 has Fa and Fv, so SS and S1 are enough.
//!   ASCE 7-22 withdrew both tables: there SDS and SD1 (or SMS and SM1) come
//!   from the ASCE Hazard Tool, and SS and S1 alone give nothing.

use serde::{Deserialize, Serialize};

use crate::frame::Frame;
use crate::site::{DesignCriteria, RiskCategory, SeismicSnapshot, SiteClass};
use crate::work::hand;

const F: &str = "ASCE 7";

/// Ground motion values typed from a map, a plan or the ASCE Hazard Tool.
/// Blank values are worked from the others where the edition can.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TypedMotion {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ss: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub s1: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sm1: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sd1: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tl: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pgam: Option<f64>,
}

impl TypedMotion {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Long-period transition used when none is typed, s. It only matters for a
/// building whose period is longer than it, which no house has.
pub const TL_WHEN_BLANK: f64 = 8.0;

/// The ground motion in use, and what the engineer should know about it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Motion {
    /// `None`: not enough is known; `notes` say what is missing.
    pub values: Option<SeismicSnapshot>,
    /// Site coefficients, when the edition works SMS and SM1 from them.
    pub fa: Option<f64>,
    pub fv: Option<f64>,
    /// `USGS`, or `entered`.
    pub source: &'static str,
    pub notes: Vec<String>,
}

impl SeismicSnapshot {
    /// A snapshot holding only typed values; [`DesignCriteria::motion`]
    /// works the rest.
    pub fn typed(t: TypedMotion) -> Self {
        Self {
            ss: 0.0,
            s1: 0.0,
            sds: 0.0,
            sd1: 0.0,
            sms: 0.0,
            sm1: 0.0,
            sdc: String::new(),
            pgam: 0.0,
            tl: 0.0,
            ts: 0.0,
            t0: 0.0,
            request_url: String::new(),
            response_date: String::new(),
            typed: Some(t),
        }
    }
}

impl DesignCriteria {
    /// The design ground motion in the adopted edition. Read this, never
    /// the `seismic` field: a typed entry holds only what was typed.
    pub fn motion(&self) -> Motion {
        self.motion_in(&self.frame())
    }

    pub fn motion_in(&self, frame: &Frame) -> Motion {
        let Some(s) = &self.seismic else {
            return Motion { source: "", notes: vec!["No seismic values yet: look them up, or type them, on Site criteria.".into()], ..Default::default() };
        };
        match s.typed.filter(|t| !t.is_empty()) {
            Some(t) => typed_motion(self, frame, s, t),
            None if s.typed.is_some() => Motion { source: "entered", notes: vec!["No seismic values yet: look them up, or type them, on Site criteria.".into()], ..Default::default() },
            None => Motion { values: Some(s.clone()), source: "USGS", notes: stale(self, frame, s), ..Default::default() },
        }
    }
}

/// True when the adopted edition works SMS and SM1 from Fa and Fv.
pub fn has_site_coefficients(frame: &Frame) -> bool {
    frame.table(F, "Table 11.4-1").is_some()
}

/// The value of `name=` in a request address.
fn param<'a>(url: &'a str, name: &str) -> Option<&'a str> {
    url.split(['?', '&']).find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
}

/// What changed on the project since the lookup was frozen.
fn stale(c: &DesignCriteria, frame: &Frame, s: &SeismicSnapshot) -> Vec<String> {
    let mut out = Vec::new();
    let asked_22 = s.request_url.contains("asce7-22");
    if asked_22 && has_site_coefficients(frame) {
        out.push(format!("These USGS values are from ASCE 7-22 and the project adopts {}. Look them up again.", frame.edition_id(F)));
    }
    if let Some(was) = param(&s.request_url, "siteClass").filter(|w| *w != c.site.site_class.id()) {
        out.push(format!("These USGS values are for Site Class {was}; the project now has {}. Look them up again.", c.site.site_class.id()));
    }
    if let Some(was) = param(&s.request_url, "riskCategory").filter(|w| *w != c.site.risk_category.id()) {
        out.push(format!("These USGS values are for Risk Category {was}; the project now has {}. Look them up again.", c.site.risk_category.id()));
    }
    out
}

fn n(v: f64) -> String {
    ses_calc::page_sheet::fmt_num(v)
}

/// Fa or Fv at `x`, on a straight line between the table's columns, with the
/// arithmetic kept for the sheet's work.
fn coefficient(frame: &Frame, loc: &str, class: &str, output: &str, x: f64) -> Option<f64> {
    let v = crate::wind_building::interp(frame, loc, class, output, x)?;
    let (_, t) = frame.table(F, loc)?;
    let mut keys: Vec<(f64, f64)> = t
        .rows
        .iter()
        .filter(|r| r.keys.first().is_some_and(|k| k == class))
        .filter_map(|r| Some((r.keys.get(1)?.parse().ok()?, r.values.first().copied().flatten()?)))
        .collect();
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (formula, subst) = match keys.windows(2).find(|w| x > w[0].0 && x < w[1].0) {
        Some(w) => (
            format!("{output} = a + (b - a)*(S - Sa)/(Sb - Sa)"),
            format!("{output} = {} + ({} - {})*({} - {})/({} - {})", n(w[0].1), n(w[1].1), n(w[0].1), n(x), n(w[0].0), n(w[1].0), n(w[0].0)),
        ),
        None => (format!("{output} = Site Class {class} column"), format!("{output} = {}", n(v))),
    };
    hand(frame, loc, output, &formula, subst, v);
    Some(v)
}

/// SDC rank (A = 1) from a threshold table: the row with the largest lower
/// bound not above `x`.
fn rank(frame: &Frame, loc: &str, group: &str, x: f64) -> Option<u32> {
    let (_, t) = frame.table(F, loc)?;
    let key = t
        .rows
        .iter()
        .filter(|r| r.keys.first().is_some_and(|k| k == group))
        .filter_map(|r| Some((r.keys.get(1)?.parse::<f64>().ok()?, r.keys.get(1)?.as_str())))
        // SDS shown as 0.50 is 0.50: a rounding tail must not drop a category.
        .filter(|(from, _)| x + 1e-9 >= *from)
        .max_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    frame.lookup_at(F, loc, "SDCrank", &[group, key]).ok().map(|r| r.value as u32)
}

/// Seismic design category (11.6): the more severe of the two tables, E or F
/// where S1 is 0.75 g or more, A where both mapped values are very low.
pub fn design_category(frame: &Frame, risk: RiskCategory, ss: Option<f64>, s1: Option<f64>, sds: f64, sd1: f64) -> Option<String> {
    let iv = risk == RiskCategory::IV;
    if s1.is_some_and(|v| v >= 0.75) {
        return Some(if iv { "F" } else { "E" }.into());
    }
    if let (Some(ss), Some(s1)) = (ss, s1)
        && ss <= 0.15
        && s1 <= 0.04
    {
        return Some("A".into());
    }
    let group = if iv { "IV" } else { "I-II-III" };
    let r = rank(frame, "Table 11.6-1", group, sds)?.max(rank(frame, "Table 11.6-2", group, sd1)?);
    ["A", "B", "C", "D"].get(r.checked_sub(1)? as usize).map(|s| s.to_string())
}

fn typed_motion(c: &DesignCriteria, frame: &Frame, frozen: &SeismicSnapshot, t: TypedMotion) -> Motion {
    let mut out = Motion { source: if frozen.request_url.is_empty() { "entered" } else { "USGS" }, ..Default::default() };
    let edition = frame.edition_id(F);
    let class = c.site.site_class;
    if class == SiteClass::F {
        out.notes.push("Site Class F needs a site response analysis (11.4.8).".into());
        return out;
    }
    let direct = |s: Option<f64>, m: Option<f64>| s.is_some() || m.is_some();
    let need = [direct(t.sds, t.sms), direct(t.sd1, t.sm1)];
    if need != [true, true] {
        if !has_site_coefficients(frame) {
            out.notes.push(format!("{edition} has no Fa and Fv tables, so SS and S1 do not give SDS and SD1. Read SDS and SD1 (or SMS and SM1) for this site class from the ASCE Hazard Tool, or look them up."));
            return out;
        }
        if matches!(class, SiteClass::BC | SiteClass::CD | SiteClass::DE) {
            out.notes.push(format!("Site Class {} is not in {edition}: choose A to E, or Default.", class.id()));
            return out;
        }
    }
    // No soils report: 7-16 takes class D, with Fa at least 1.2 (11.4.4).
    let unknown = class == SiteClass::Default;
    let row = if unknown { "D" } else { class.id() };
    if class == SiteClass::E && ((!need[0] && t.ss.is_some_and(|v| v >= 1.0)) || (!need[1] && t.s1.is_some_and(|v| v >= 0.2))) {
        out.notes.push("Site Class E this strong needs a ground motion hazard analysis (11.4.8): type SDS and SD1 from it.".into());
        return out;
    }
    if !need[0] && t.ss.is_none() {
        out.notes.push("Type SS (or SDS).".into());
    }
    if !need[1] && t.s1.is_none() {
        out.notes.push("Type S1 (or SD1).".into());
    }
    if !out.notes.is_empty() {
        return out;
    }
    // The spectrum's own steps are part of the ground motion.
    let two_thirds = |loc: &str, name: &str, sm: f64| frame.eval_at(F, loc, &[(name, sm)]).ok().map(|v| v.value);
    let sms = t.sms.or_else(|| {
        if t.sds.is_some() {
            return None;
        }
        let ss = t.ss?;
        let mut fa = coefficient(frame, "Table 11.4-1", row, "Fa", ss)?;
        if unknown && fa < 1.2 {
            hand(frame, "11.4.4", "Fa", "Fa = max(Fa, 1.2)", format!("Fa = max({}, 1.2)", n(fa)), 1.2);
            fa = 1.2;
        }
        out.fa = Some(fa);
        frame.eval_at(F, "Eq. 11.4-1", &[("Fa", fa), ("SS", ss)]).ok().map(|v| v.value)
    });
    let sm1 = t.sm1.or_else(|| {
        if t.sd1.is_some() {
            return None;
        }
        let s1 = t.s1?;
        let fv = coefficient(frame, "Table 11.4-2", row, "Fv", s1)?;
        out.fv = Some(fv);
        frame.eval_at(F, "Eq. 11.4-2", &[("Fv", fv), ("S1", s1)]).ok().map(|v| v.value)
    });
    let sds = t.sds.or_else(|| two_thirds("Eq. 11.4-3", "SMS", sms?));
    let sd1 = t.sd1.or_else(|| two_thirds("Eq. 11.4-4", "SM1", sm1?));
    let (Some(sds), Some(sd1)) = (sds, sd1) else {
        out.notes.push("SDS and SD1 could not be worked from the typed values.".into());
        return out;
    };
    if sds <= 0.0 || sd1 <= 0.0 {
        out.notes.push("SDS and SD1 must be greater than zero.".into());
        return out;
    }
    if t.s1.is_none() {
        out.notes.push("S1 is not typed, so the S1 rules (SDC E, and the Cs lower limit at 0.6 g) are not checked.".into());
    }
    // A typed SDS that the edition's own tables do not give from SS.
    if let (Some(typed), Some(ss), true) = (t.sds, t.ss, has_site_coefficients(frame))
        && let Some(fa) = crate::wind_building::interp(frame, "Table 11.4-1", row, "Fa", ss)
    {
        let own = 2.0 / 3.0 * fa.max(if unknown { 1.2 } else { 0.0 }) * ss;
        if (own - typed).abs() > 0.01 * typed {
            out.notes.push(format!("SDS {} is typed. SS {} on Site Class {} gives {} by {edition}.", n(typed), n(ss), class.id(), n(own)));
        }
    }
    let tl = t.tl.unwrap_or_else(|| {
        out.notes.push(format!("TL is not typed: {} s is used. It matters only for a period longer than it.", n(TL_WHEN_BLANK)));
        TL_WHEN_BLANK
    });
    let Some(sdc) = design_category(frame, c.site.risk_category, t.ss, t.s1, sds, sd1) else {
        out.notes.push("The seismic design category could not be read.".into());
        return out;
    };
    out.values = Some(SeismicSnapshot {
        ss: t.ss.unwrap_or(0.0),
        s1: t.s1.unwrap_or(0.0),
        sds,
        sd1,
        sms: sms.unwrap_or(1.5 * sds),
        sm1: sm1.unwrap_or(1.5 * sd1),
        sdc,
        pgam: t.pgam.unwrap_or(0.0),
        tl,
        ts: sd1 / sds,
        t0: 0.2 * sd1 / sds,
        request_url: frozen.request_url.clone(),
        response_date: frozen.response_date.clone(),
        typed: Some(t),
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;

    fn project(adoption: Adoption, class: SiteClass, t: TypedMotion) -> DesignCriteria {
        let mut c = DesignCriteria { adoption, seismic: Some(SeismicSnapshot::typed(t)), ..Default::default() };
        c.site.site_class = class;
        c
    }

    fn mapped(ss: f64, s1: f64) -> TypedMotion {
        TypedMotion { ss: Some(ss), s1: Some(s1), ..Default::default() }
    }

    #[test]
    fn ss_and_s1_give_the_design_values_in_7_16() {
        // Site Class D measured: Fa = 1.2 - 0.1 x 0.05/0.25 = 1.18, Fv = 2.2 - 0.2 x 0.6 = 2.08.
        let m = project(Adoption::Ibc2021, SiteClass::D, mapped(0.80, 0.26)).motion();
        let v = m.values.unwrap();
        assert!((m.fa.unwrap() - 1.18).abs() < 1e-9 && (m.fv.unwrap() - 2.08).abs() < 1e-9);
        assert!((v.sds - 2.0 / 3.0 * 1.18 * 0.80).abs() < 1e-9);
        assert!((v.sd1 - 2.0 / 3.0 * 2.08 * 0.26).abs() < 1e-9);
        assert_eq!(v.sdc, "D");
    }

    #[test]
    fn an_unknown_soil_takes_fa_of_at_least_1_2() {
        let v = project(Adoption::Ibc2021, SiteClass::Default, mapped(0.80, 0.26)).motion().values.unwrap();
        assert!((v.sds - 0.64).abs() < 1e-9, "{}", v.sds);
    }

    #[test]
    fn ss_and_s1_alone_give_nothing_in_7_22() {
        let mut c = project(Adoption::Ibc2024, SiteClass::Default, mapped(0.80, 0.26));
        let m = c.motion();
        assert!(m.values.is_none() && m.notes[0].contains("Hazard Tool"), "{:?}", m.notes);
        c.seismic = Some(SeismicSnapshot::typed(TypedMotion { sms: Some(0.9), sd1: Some(0.3), ..mapped(0.80, 0.26) }));
        let v = c.motion().values.unwrap();
        assert!((v.sds - 0.6).abs() < 1e-9 && (v.sd1 - 0.3).abs() < 1e-9);
        assert!((v.sm1 - 0.45).abs() < 1e-9);
    }

    #[test]
    fn a_typed_sds_that_the_tables_do_not_give_is_used_and_said() {
        let t = TypedMotion { sds: Some(0.667), ..mapped(0.80, 0.26) };
        let m = project(Adoption::Ibc2021, SiteClass::D, t).motion();
        assert_eq!(m.values.unwrap().sds, 0.667);
        assert!(m.notes.iter().any(|x| x.contains("gives 0.629")), "{:?}", m.notes);
    }

    #[test]
    fn categories_at_the_edges_of_the_tables() {
        for a in [Adoption::Ibc2021, Adoption::Ibc2024] {
            let c = DesignCriteria { adoption: a, ..Default::default() };
            let f = c.frame();
            let sdc = |rc, ss, s1, sds, sd1| design_category(&f, rc, Some(ss), Some(s1), sds, sd1).unwrap();
            assert_eq!(sdc(RiskCategory::II, 0.7, 0.2, 0.50, 0.10), "D");
            assert_eq!(sdc(RiskCategory::II, 0.7, 0.2, 0.499, 0.10), "C");
            assert_eq!(sdc(RiskCategory::II, 0.3, 0.1, 0.20, 0.20), "D", "the 1-second table governs");
            assert_eq!(sdc(RiskCategory::IV, 0.3, 0.1, 0.20, 0.05), "C");
            assert_eq!(sdc(RiskCategory::II, 2.0, 0.75, 1.0, 0.8), "E");
            assert_eq!(sdc(RiskCategory::IV, 2.0, 0.75, 1.0, 0.8), "F");
            assert_eq!(sdc(RiskCategory::II, 0.15, 0.04, 0.20, 0.10), "A");
        }
    }

    #[test]
    fn site_class_e_that_needs_a_hazard_analysis_is_refused() {
        let m = project(Adoption::Ibc2021, SiteClass::E, mapped(0.80, 0.26)).motion();
        assert!(m.values.is_none() && m.notes[0].contains("11.4.8"));
    }

    #[test]
    fn a_frozen_lookup_says_when_the_project_moved_on() {
        let mut c = project(Adoption::Ibc2021, SiteClass::D, TypedMotion::default());
        let s = c.seismic.as_mut().unwrap();
        s.typed = None;
        s.request_url = "https://earthquake.usgs.gov/ws/building-codes/asce7-22/calculate?latitude=1&longitude=2&siteClass=Default&riskCategory=II&title=x".into();
        assert_eq!(c.motion().notes.len(), 2, "{:?}", c.motion().notes);
    }
}
