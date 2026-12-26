//! Criteria sheets as lines in pods, each line cited to the code library.
//!
//! The site sheet is one sheet of pods (location and code, snow, wind,
//! seismic, soil, rain and ice). A line with a `concept` is also
//! a shared value node (see [`crate::values`]): the sheet and the graph's
//! values are the same list, so they cannot drift apart.

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

use crate::frame::{Cite, Cited, Frame};
use crate::site::DesignCriteria;
use crate::soil::{SoilSource, soil_class_label};

/// One line of a sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetLine {
    /// Value key (`snow/pg`); stable, it names the value node.
    pub key: String,
    /// Symbol in the adopted edition (`pg`).
    pub symbol: String,
    pub label: String,
    #[serde(default)]
    pub value: Option<f64>,
    /// For non-numeric lines (exposure C, SDC D).
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub unit: String,
    /// entered, office default, USGS, the equation used...
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub cite: Option<Cite>,
    /// Quantity concept: set when the line is a shared value node.
    #[serde(default)]
    pub concept: Option<String>,
    /// Building parts (part ids) the value acts on: a wall's pressure on
    /// the wall parts, a roof uplift on the roof. Saved as one `value.on`
    /// hyperedge from the value node to those parts' things.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<String>,
    /// The same parts in words, for the sheet ("north and south walls").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub on_label: String,
}

impl SheetLine {
    pub(crate) fn num(key: &str, symbol: &str, label: &str, value: f64, unit: &str, source: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            symbol: symbol.into(),
            label: label.into(),
            value: Some(value),
            text: None,
            unit: unit.into(),
            source: source.into(),
            cite: None,
            concept: None,
            on: Vec::new(),
            on_label: String::new(),
        }
    }

    pub(crate) fn text(key: &str, label: &str, text: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            symbol: String::new(),
            label: label.into(),
            value: None,
            text: Some(text.into()),
            unit: String::new(),
            source: source.into(),
            cite: None,
            concept: None,
            on: Vec::new(),
            on_label: String::new(),
        }
    }

    pub(crate) fn cite(mut self, cite: Option<Cite>) -> Self {
        self.cite = cite;
        self
    }

    /// The value acts on building parts `parts` (ids), read as `label`.
    pub(crate) fn on(mut self, parts: Vec<String>, label: impl Into<String>) -> Self {
        if !parts.is_empty() {
            self.on = parts;
            self.on_label = label.into();
        }
        self
    }

    /// Mark as a shared value of `concept`.
    pub(crate) fn value_of(mut self, concept: &str) -> Self {
        self.concept = Some(concept.into());
        self
    }

    /// `21.0 psf`, `C`, or an em dash when missing.
    pub fn display(&self) -> String {
        match (&self.text, self.value) {
            (Some(t), _) => t.clone(),
            (None, Some(v)) => {
                let n = if v.abs() >= 100.0 || v.fract() == 0.0 {
                    format!("{v:.0}")
                } else if v.abs() >= 1.0 {
                    format!("{v:.2}")
                } else {
                    format!("{v:.3}")
                };
                if self.unit.is_empty() { n } else { format!("{n} {}", self.unit) }
            }
            (None, None) => "—".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetPod {
    pub id: String,
    pub title: String,
    pub lines: Vec<SheetLine>,
    #[serde(default)]
    pub notes: Vec<String>,
}

/// The site criteria sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteCriteriaSheet {
    /// `IBC 2024 (ASCE 7-22)`.
    pub adoption: String,
    pub pods: Vec<SheetPod>,
    pub assumptions: Vec<String>,
}

impl SiteCriteriaSheet {
    pub fn pod(&self, id: &str) -> Option<&SheetPod> {
        self.pods.iter().find(|p| p.id == id)
    }

    pub fn line(&self, key: &str) -> Option<&SheetLine> {
        self.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key)
    }
}

fn opt_num(key: &str, symbol: &str, label: &str, value: Option<f64>, unit: &str, source: &str) -> Option<SheetLine> {
    value.map(|v| SheetLine::num(key, symbol, label, v, unit, source))
}

/// Flat-roof snow in the adopted edition: pf by the edition's formula, the
/// low-slope minimum pm, and the governing value (the larger, unless the
/// engineer entered pf).
#[derive(Debug, Clone, PartialEq)]
pub struct FlatRoof {
    pub pf: Cited,
    pub pm: Option<Cited>,
    pub pm_max: Option<Cited>,
    /// Is, when the edition uses it.
    pub is: Option<f64>,
    pub governing: f64,
    pub entered: bool,
}

pub fn flat_roof(c: &DesignCriteria, frame: &Frame) -> FlatRoof {
    let s = &c.snow;
    let uses_is = frame.defines("ASCE 7", "snow.is");
    let is = uses_is.then_some(s.snow_is);
    let pg = s.ground_snow_psf;
    let ce = if s.snow_ce > 0.0 { s.snow_ce } else { 1.0 };
    let ct = if s.snow_ct > 0.0 { s.snow_ct } else { 1.0 };
    let is_v = is.unwrap_or(1.0);
    let rc = c.site.risk_category.id();
    let pm_max = frame.lookup("ASCE 7", "pmmax", &[rc]).ok();
    let mut vars = vec![("Ce", ce), ("Ct", ct), ("Is", is_v), ("pg", pg)];
    if let Some(m) = &pm_max {
        vars.push(("pmmax", m.value));
    }
    let pf = frame.eval("ASCE 7", "pf", &vars).unwrap_or_else(|_| Cited {
        value: 0.7 * ce * ct * is_v * pg,
        cite: frame.cite("ASCE 7", "7.3").unwrap_or(Cite {
            edition: frame.edition_id("ASCE 7"),
            key: String::new(),
            loc: "7.3".into(),
            verify: true,
        }),
    });
    let pm = frame.eval("ASCE 7", "pm", &vars).ok();
    let computed = pm.as_ref().map_or(pf.value, |m| pf.value.max(m.value));
    let (governing, entered) = match s.flat_roof_snow_psf {
        Some(v) => (v, true),
        None => (computed, false),
    };
    FlatRoof { pf, pm, pm_max, is, governing, entered }
}

/// Lines of the roof snow sheet (building): factors, pf, pm, governing.
pub fn roof_snow_lines(c: &DesignCriteria, frame: &Frame) -> Vec<SheetLine> {
    let f = flat_roof(c, frame);
    let asce = frame.edition_id("ASCE 7");
    let s = &c.snow;
    let mut out = vec![
        SheetLine::num("snow/ce", "Ce", "Exposure factor", s.snow_ce, "", "entered")
            .cite(frame.cite("ASCE 7", "Table 7.3-1")),
        SheetLine::num("snow/ct", "Ct", "Thermal factor", s.snow_ct, "", "entered")
            .cite(frame.cite("ASCE 7", "Table 7.3-2")),
    ];
    if let Some(is) = f.is {
        out.push(
            SheetLine::num("snow/is", "Is", "Snow importance factor", is, "", format!("Risk Category {}", c.site.risk_category.id()))
                .cite(frame.cite("ASCE 7", "Table 1.5-2"))
                .value_of("snow.is"),
        );
    }
    let inputs = frame.inputs_of("ASCE 7", "pf").join(", ");
    out.push(
        SheetLine::num("snow/pf_formula", "pf", "Flat roof snow by formula", f.pf.value, "psf", format!("{asce} formula of {inputs}"))
            .cite(Some(f.pf.cite.clone())),
    );
    if let Some(m) = &f.pm_max {
        out.push(
            SheetLine::num("snow/pm_max", "pm,max", "Upper limit of minimum snow", m.value, "psf", format!("Risk Category {}", c.site.risk_category.id()))
                .cite(Some(m.cite.clone())),
        );
    }
    if let Some(m) = &f.pm {
        out.push(
            SheetLine::num("snow/pm", "pm", "Minimum snow, low-slope roofs", m.value, "psf", "minimum load case")
                .cite(Some(m.cite.clone()))
                .value_of("snow.minimum"),
        );
    }
    out.push(
        SheetLine::num(
            "snow/pf",
            "pf",
            "Flat roof snow used",
            f.governing,
            "psf",
            if f.entered { "entered" } else { "larger of pf and pm" },
        )
        .cite(Some(f.pf.cite))
        .value_of("snow.flat_roof"),
    );
    out
}

fn location_pod(c: &DesignCriteria, frame: &Frame) -> SheetPod {
    let site = &c.site;
    let mut lines = vec![
        SheetLine::text("code/adoption", "Adopted code", c.adoption.label(), "project"),
        SheetLine::text("site/risk_category", "Risk Category", site.risk_category.id(), "entered")
            .cite(frame.cite("IBC", "1604.5").or_else(|| frame.cite("ASCE 7", "Table 1.5-1"))),
        SheetLine::text("site/address", "Address", site.address.clone(), "entered"),
    ];
    if !site.matched_address.is_empty() {
        lines.push(SheetLine::text("site/matched", "Matched address", site.matched_address.clone(), "geocoder"));
    }
    // A degree is 60 miles: four decimals, not a sheet's usual rounding.
    let place = |key: &str, label: &str, v: Option<f64>| {
        opt_num(key, "", label, v, "°", "entered").map(|l| SheetLine { text: v.map(|v| format!("{v:.4}°")), ..l })
    };
    lines.extend(place("site/latitude", "Latitude", site.latitude));
    lines.extend(place("site/longitude", "Longitude", site.longitude));
    lines.extend(
        opt_num("site/elevation", "zg", "Ground elevation", site.elevation_ft, "ft", "entered")
            .map(|l| l.cite(frame.cite("ASCE 7", "26.9")).value_of("wind.ground_elevation")),
    );
    SheetPod { id: "location".into(), title: "Location and code".into(), lines, notes: vec![] }
}

fn snow_pod(c: &DesignCriteria, frame: &Frame) -> SheetPod {
    let s = &c.snow;
    let asce = frame.edition_id("ASCE 7");
    let mut lines = vec![SheetLine::num("snow/pg", "pg", "Ground snow load", s.ground_snow_psf, "psf", "entered")
        .cite(frame.cite("ASCE 7", "7.2"))
        .value_of("snow.ground")];
    let mut notes = Vec::new();
    if frame.defines("ASCE 7", "snow.is") {
        notes.push(format!("{asce}: pg is the mapped value; the importance factor Is applies on the roof snow sheet."));
    } else {
        notes.push(format!("{asce}: pg is risk-targeted. Read it for Risk Category {} from the ASCE Hazard Tool.", c.site.risk_category.id()));
        lines.extend(
            opt_num("snow/w2", "W2", "Winter wind parameter", s.winter_wind_w2, "", "entered")
                .map(|l| l.cite(frame.cite("ASCE 7", "7.6")).value_of("snow.w2")),
        );
        if s.winter_wind_w2.is_none() {
            notes.push("W2 is needed for drift heights (roof snow sheet).".into());
        }
    }
    SheetPod { id: "snow".into(), title: "Snow".into(), lines, notes }
}

fn wind_pod(c: &DesignCriteria, frame: &Frame) -> SheetPod {
    let w = &c.wind_site;
    let mut lines = Vec::new();
    if w.wind_speed_mph > 0.0 {
        lines.push(
            SheetLine::num("wind/v", "V", "Basic wind speed", w.wind_speed_mph, "mph", format!("Risk Category {} map", c.site.risk_category.id()))
                .cite(frame.cite("ASCE 7", "26.5"))
                .value_of("wind.basic_speed"),
        );
    }
    lines.push(SheetLine::text("wind/exposure", "Exposure category", w.wind_exposure.id(), "entered").cite(frame.cite("ASCE 7", "26.7")));
    lines.push(
        SheetLine::num("wind/kzt", "Kzt", "Topographic factor", w.kzt, "", if (w.kzt - 1.0).abs() < 1e-12 { "flat site" } else { "entered" })
            .cite(frame.cite("ASCE 7", "Eq. 26.8-1"))
            .value_of("wind.kzt"),
    );
    let zg = c.site.elevation_ft.unwrap_or(0.0);
    if let Ok(ke) = frame.eval("ASCE 7", "Ke", &[("zgr", zg)]) {
        let src = if c.site.elevation_ft.is_some() { format!("ground elevation {zg:.0} ft") } else { "sea level (no elevation entered)".into() };
        lines.push(SheetLine::num("wind/ke", "Ke", "Ground elevation factor", ke.value, "", src).cite(Some(ke.cite)).value_of("wind.ke"));
    }
    SheetPod { id: "wind".into(), title: "Wind".into(), lines, notes: vec![] }
}

fn seismic_pod(c: &DesignCriteria, frame: &Frame) -> SheetPod {
    let rc = c.site.risk_category.id();
    let mut lines = vec![SheetLine::text("seismic/site_class", "Site class", c.site.site_class.id(), "entered")
        .cite(frame.cite("ASCE 7", "11.4.3"))];
    match frame.lookup("ASCE 7", "Ie", &[rc]) {
        Ok(ie) => lines.push(
            SheetLine::num("seismic/ie", "Ie", "Seismic importance factor", ie.value, "", format!("Risk Category {rc}"))
                .cite(Some(ie.cite))
                .value_of("seismic.ie"),
        ),
        Err(_) => lines.push(
            SheetLine::num("seismic/ie", "Ie", "Seismic importance factor", c.site.risk_category.seismic_importance(), "", format!("Risk Category {rc}"))
                .value_of("seismic.ie"),
        ),
    }
    frame.at("Seismic");
    let motion = c.motion_in(frame);
    let mut notes = motion.notes;
    match &motion.values {
        None if c.seismic.is_none() => notes = vec!["Look up the USGS design values to fill this pod.".into()],
        None => {}
        Some(s) => {
            let src = motion.source;
            let mapped = frame.cite("ASCE 7", "11.4.2");
            let mce = frame.cite("ASCE 7", "11.4.4");
            let design = frame.cite("ASCE 7", "11.4.5");
            let spectrum = frame.cite("ASCE 7", "11.4.6");
            let n = |key: &str, sym: &str, label: &str, v: f64, unit: &str, cite: &Option<Cite>, concept: &str| {
                SheetLine::num(key, sym, label, v, unit, src).cite(cite.clone()).value_of(concept)
            };
            // Zero is "not typed" for the values nothing else is worked from.
            if s.ss > 0.0 {
                lines.push(n("seismic/ss", "SS", "Mapped short-period acceleration", s.ss, "g", &mapped, "seismic.ss"));
            }
            if s.s1 > 0.0 {
                lines.push(n("seismic/s1", "S1", "Mapped 1-second acceleration", s.s1, "g", &mapped, "seismic.s1"));
            }
            for (key, sym, label, v, table, concept) in [
                ("seismic/fa", "Fa", "Short-period site coefficient", motion.fa, "Table 11.4-1", "seismic.fa"),
                ("seismic/fv", "Fv", "1-second site coefficient", motion.fv, "Table 11.4-2", "seismic.fv"),
            ] {
                if let Some(v) = v {
                    lines.push(SheetLine::num(key, sym, label, v, "", format!("Site Class {}", c.site.site_class.id())).cite(frame.cite("ASCE 7", table)).value_of(concept));
                }
            }
            lines.push(n("seismic/sms", "SMS", "MCER short-period acceleration", s.sms, "g", &mce, "seismic.sms"));
            lines.push(n("seismic/sm1", "SM1", "MCER 1-second acceleration", s.sm1, "g", &mce, "seismic.sm1"));
            lines.push(n("seismic/sds", "SDS", "Design short-period acceleration", s.sds, "g", &design, "seismic.sds"));
            lines.push(n("seismic/sd1", "SD1", "Design 1-second acceleration", s.sd1, "g", &design, "seismic.sd1"));
            lines.push(n("seismic/tl", "TL", "Long-period transition period", s.tl, "s", &spectrum, "seismic.tl"));
            if s.pgam > 0.0 {
                lines.push(n("seismic/pgam", "PGAM", "MCEG peak ground acceleration", s.pgam, "g", &frame.cite("ASCE 7", "Eq. 11.8-1"), "seismic.pgam"));
            }
            for (loc, from, mapped, name, given) in [("Eq. 11.4-3", "SMS", s.sms, "SDS", s.sds), ("Eq. 11.4-4", "SM1", s.sm1, "SD1", s.sd1)] {
                if let Ok(v) = frame.eval_at("ASCE 7", loc, &[(from, mapped)])
                    && (v.value - given).abs() > 0.01 * v.value.abs().max(given.abs())
                {
                    notes.push(format!("{name} {given:.3} g is not 2/3 of {from}: {loc} gives {:.3} g. Check where the values came from.", v.value));
                }
            }
            // A mapped value left blank is not a very low one.
            let known = |v: f64| (v > 0.0).then_some(v);
            if let Some(sdc) = crate::seismic_motion::design_category(frame, c.site.risk_category, known(s.ss), known(s.s1), s.sds, s.sd1)
                && !s.sdc.trim().is_empty()
                && sdc != s.sdc.trim()
            {
                notes.push(format!("Tables 11.6-1 and 11.6-2 give Seismic Design Category {sdc}, not {}.", s.sdc.trim()));
            }
            lines.push(SheetLine::text("seismic/sdc", "Seismic design category", s.sdc.clone(), src).cite(frame.cite("ASCE 7", "11.6")));
            if !s.response_date.is_empty() {
                notes.push(format!("USGS values frozen {}.", s.response_date));
            }
        }
    }
    SheetPod { id: "seismic".into(), title: "Seismic".into(), lines, notes }
}

fn soil_pod(c: &DesignCriteria, frame: &Frame) -> SheetPod {
    let soil = &c.soil;
    let mut lines = Vec::new();
    let mut notes = Vec::new();
    let presumptive = soil.presumptive(frame);
    let (source, cite_of) = match soil.source {
        SoilSource::Presumptive => (
            format!("presumptive: {}", soil_class_label(&soil.presumptive_class)),
            frame.cite("IBC", "Table 1806.2"),
        ),
        SoilSource::Geotech => (
            if soil.report.trim().is_empty() { "geotech report".to_string() } else { format!("geotech report: {}", soil.report.trim()) },
            None,
        ),
    };
    lines.push(SheetLine::text("soil/source", "Soil values from", source.clone(), "entered").cite(cite_of.clone()));
    let pick = |cited: Option<&Cited>, entered: Option<f64>| -> Option<(f64, Option<Cite>, String)> {
        match (cited, entered) {
            (_, Some(v)) => Some((v, None, "entered".into())),
            (Some(c), None) => Some((c.value, Some(c.cite.clone()), "presumptive".into())),
            _ => None,
        }
    };
    let qa_line = match presumptive.as_ref().and_then(|p| p.qa.clone()) {
        Some(qa) if (qa.value - c.materials.soil_bearing_psf).abs() < 1e-9 => {
            SheetLine::num("material/q_allow", "qa", "Allowable bearing", qa.value, "psf", "presumptive").cite(Some(qa.cite))
        }
        _ => SheetLine::num("material/q_allow", "qa", "Allowable bearing", c.materials.soil_bearing_psf, "psf", if soil.source == SoilSource::Geotech { "geotech report" } else { "entered" }),
    };
    lines.push(qa_line.value_of("soil.bearing_allowable"));
    if let Some((v, cite, src)) = pick(presumptive.as_ref().and_then(|p| p.qlat.as_ref()), soil.lateral_bearing_pcf) {
        lines.push(SheetLine::num("soil/qlat", "qlat", "Lateral bearing per foot of depth", v, "pcf", src).cite(cite).value_of("soil.lateral_bearing"));
    }
    if let Some((v, cite, src)) = pick(presumptive.as_ref().and_then(|p| p.mu.as_ref()), soil.friction) {
        lines.push(SheetLine::num("soil/mu", "μ", "Sliding friction coefficient", v, "", src).cite(cite).value_of("soil.friction"));
    } else if soil.source == SoilSource::Presumptive {
        notes.push("Table 1806.2 gives clay and silt a lateral sliding cohesion, not a friction coefficient; enter μ if a report gives one.".into());
    }
    let mut efp = |key: &str, sym: &str, label: &str, v: Option<f64>, concept: &str| {
        if let Some(v) = v {
            lines.push(SheetLine::num(key, sym, label, v, "pcf", "entered").value_of(concept));
        }
    };
    efp("soil/efp_active", "Ka·γ", "Active equivalent fluid pressure", soil.active_efp_pcf, "soil.efp_active");
    efp("soil/efp_at_rest", "Ko·γ", "At-rest equivalent fluid pressure", soil.at_rest_efp_pcf, "soil.efp_at_rest");
    efp("soil/efp_passive", "Kp·γ", "Passive equivalent fluid pressure", soil.passive_efp_pcf, "soil.efp_passive");
    efp("soil/unit_weight", "γ", "Soil unit weight", soil.unit_weight_pcf, "soil.unit_weight");
    if let Some(d) = soil.frost_depth_in {
        lines.push(SheetLine::num("soil/frost_depth", "", "Frost depth", d, "in", "entered").value_of("soil.frost_depth"));
    }
    lines.push(SheetLine::text("soil/expansive", "Expansive soil", if soil.expansive { "yes" } else { "no" }, "entered").cite(frame.cite("IBC", "1803")));
    if soil.active_efp_pcf.is_none() {
        notes.push("Lateral earth pressures come from the geotech report (IBC 1610 table values are not in the library yet).".into());
    }
    SheetPod { id: "soil".into(), title: "Soil".into(), lines, notes }
}

fn rain_ice_pod(c: &DesignCriteria, frame: &Frame) -> SheetPod {
    let r = &c.rain_ice;
    let mut lines = Vec::new();
    lines.extend(opt_num("rain/i15", "i", "15-minute rainfall intensity", r.rain_intensity_in_hr, "in/h", "entered").map(|l| l.cite(frame.cite("ASCE 7", "8")).value_of("rain.intensity")));
    lines.extend(opt_num("ice/t", "t", "Nominal ice thickness", r.ice_thickness_in, "in", "entered").map(|l| l.cite(frame.cite("ASCE 7", "10")).value_of("ice.thickness")));
    lines.extend(opt_num("ice/vc", "Vc", "Concurrent wind with ice", r.ice_wind_mph, "mph", "entered").map(|l| l.cite(frame.cite("ASCE 7", "10")).value_of("ice.wind_speed")));
    let notes = if lines.is_empty() { vec!["Enter rain and ice from the ASCE Hazard Tool where they apply.".into()] } else { vec![] };
    SheetPod { id: "rain_ice".into(), title: "Rain and ice".into(), lines, notes }
}

/// The strengths every calculator links to: a pod of the building sheet.
pub(crate) fn materials_pod(c: &DesignCriteria) -> SheetPod {
    let m = &c.materials;
    let o = &c.office;
    let from = |same: bool| if same { "office default" } else { "entered" };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let product = |p: Option<&ses_wood::beam::products::Product>, key: &str| p.map_or_else(|| key.to_string(), |p| p.label.clone());
    use ses_wood::beam::products::{glulam, scl};
    let lines = vec![
        SheetLine::num("material/fc", "f′c", "Concrete strength", m.concrete_fc_psi, "psi", from(near(m.concrete_fc_psi, o.concrete_fc_psi)))
            .value_of("concrete.fc"),
        SheetLine::num("material/fy", "fy", "Reinforcement yield strength", m.rebar_fy_psi, "psi", from(near(m.rebar_fy_psi, o.rebar_fy_psi)))
            .value_of("rebar.fy"),
        SheetLine::text(
            "material/lumber",
            "Sawn lumber and timber",
            format!("{} {}", m.wood.species.label(), m.wood.grade.label()),
            from((m.wood.species, m.wood.grade) == (o.wood.species, o.wood.grade)),
        ),
        SheetLine::text("material/glulam", "Glulam beams", product(glulam(&m.wood.glulam), &m.wood.glulam), from(m.wood.glulam == o.wood.glulam)),
        SheetLine::text("material/lvl", "LVL beams", product(scl(&m.wood.lvl), &m.wood.lvl), from(m.wood.lvl == o.wood.lvl)),
    ];
    SheetPod { id: "materials".into(), title: "Materials".into(), lines, notes: vec![] }
}

/// The site sheet in `frame`.
pub fn evaluate_site_sheet_in(c: &DesignCriteria, frame: &Frame) -> Result<SiteCriteriaSheet, CalcError> {
    crate::site::validate_site(&c.site)?;
    crate::site::validate_seismic(&c.site, &c.seismic)?;
    let asce = frame.edition_id("ASCE 7");
    let at = |title: &str, pod: fn(&DesignCriteria, &Frame) -> SheetPod| {
        frame.at(title);
        pod(c, frame)
    };
    Ok(SiteCriteriaSheet {
        adoption: c.adoption.label().into(),
        pods: vec![
            location_pod(c, frame),
            snow_pod(c, frame),
            at("Wind", wind_pod),
            at("Seismic", seismic_pod),
            at("Soil", soil_pod),
            rain_ice_pod(c, frame),
        ],
        assumptions: vec![
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
            format!("Equations and tables are read from the code library under {} ({asce}); a line marked verify cites an item still to be checked against the printed code.", c.adoption.label()),
            "Site Class Default is the envelope of C, CD, and D, not class D.".into(),
        ],
    })
}

/// The site sheet in the project's adopted frame over the shipped library.
pub fn evaluate_site_sheet(c: &DesignCriteria) -> Result<SiteCriteriaSheet, CalcError> {
    evaluate_site_sheet_in(c, &c.frame())
}

/// Set allowable bearing (stored as `materials.soil_bearing_psf`) from the
/// chosen Table 1806.2 row. Screens call it when the engineer picks a row;
/// the server never does, so a bearing entered before the Soil pod existed
/// is kept (the sheet then marks it entered).
pub fn apply_presumptive_soil(c: &mut DesignCriteria, frame: &Frame) {
    if let Some(p) = c.soil.presumptive(frame) {
        if let Some(qa) = p.qa {
            c.materials.soil_bearing_psf = qa.value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;
    use crate::site::RiskCategory;

    fn site(adoption: Adoption, rc: RiskCategory, pg: f64) -> DesignCriteria {
        let mut c = DesignCriteria::default();
        c.adoption = adoption;
        c.site.risk_category = rc;
        c.snow.ground_snow_psf = pg;
        c.snow.snow_is = c.frame().lookup("ASCE 7", "Is", &[rc.id()]).map(|v| v.value).unwrap_or(1.0);
        c
    }

    #[test]
    fn snow_under_7_22_has_no_importance_factor() {
        // Finding F1: the old sheet multiplied by Is under a 7-22 label.
        let c = site(Adoption::Ibc2024, RiskCategory::IV, 40.0);
        let f = flat_roof(&c, &c.frame());
        assert!(f.is.is_none());
        assert!((f.pf.value - 28.0).abs() < 1e-9, "0.7 x 40");
        let c16 = site(Adoption::Ibc2021, RiskCategory::IV, 40.0);
        let f16 = flat_roof(&c16, &c16.frame());
        assert_eq!(f16.is, Some(1.2));
        assert!((f16.pf.value - 33.6).abs() < 1e-9, "0.7 x 1.2 x 40");
        assert_eq!(f16.pf.cite.label(), "ASCE 7-16 Eq. 7.3-1");
    }

    #[test]
    fn site_sheet_has_every_pod_and_cites_the_frame() {
        let c = site(Adoption::Ibc2024, RiskCategory::II, 30.0);
        let s = evaluate_site_sheet(&c).unwrap();
        let ids: Vec<_> = s.pods.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["location", "snow", "wind", "seismic", "soil", "rain_ice"]);
        assert_eq!(s.line("snow/pg").unwrap().cite.as_ref().unwrap().label(), "ASCE 7-22 7.2");
        assert_eq!(s.line("material/q_allow").unwrap().cite.as_ref().unwrap().label(), "IBC 2024 Table 1806.2");
        assert_eq!(s.line("seismic/ie").unwrap().value, Some(1.0));
        assert!((s.line("wind/ke").unwrap().value.unwrap() - 1.0).abs() < 1e-12);
        let c16 = site(Adoption::Ibc2021, RiskCategory::II, 30.0);
        let s16 = evaluate_site_sheet(&c16).unwrap();
        assert!(s16.line("snow/w2").is_none());
        assert_eq!(s16.line("snow/pg").unwrap().cite.as_ref().unwrap().label(), "ASCE 7-16 7.2");
    }

    #[test]
    fn seismic_values_that_do_not_agree_are_said() {
        let notes = |c: &DesignCriteria| evaluate_site_sheet(c).unwrap().pod("seismic").unwrap().notes.join(" ");
        let mut c = crate::examples::bailey();
        assert_eq!(notes(&c), "", "the USGS values agree with 11.4.5 and 11.6");
        c.seismic.as_mut().unwrap().sds = 0.40;
        let n = notes(&c);
        assert!(n.contains("Eq. 11.4-3 gives 0.520"), "{n}");
        assert!(!n.contains("11.6-1"), "SD1 0.30 still gives D: {n}");
        c.seismic.as_mut().unwrap().sd1 = 0.10;
        assert!(notes(&c).contains("Design Category C, not D"));
    }

    #[test]
    fn presumptive_soil_sets_bearing_from_the_table() {
        let mut c = DesignCriteria::default();
        c.soil.presumptive_class = "sandy_gravel_GW_GP".into();
        apply_presumptive_soil(&mut c, &Frame::release(Adoption::Ibc2024));
        assert_eq!(c.materials.soil_bearing_psf, 3000.0);
        let s = evaluate_site_sheet(&c).unwrap();
        assert_eq!(s.line("soil/mu").unwrap().value, Some(0.35));
    }
}
