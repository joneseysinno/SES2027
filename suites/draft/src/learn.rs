//! Learning to read an office's drawings, and to write in a style
//! (ADR 0059).
//!
//! Every find a person ticks, retypes or rejects on the scan review is a
//! lesson: the reader's guess beside the person's answer. `ses_learn`
//! turns those lessons into a second opinion on the next set. This module
//! is the drafting side of it: what a find looks like to the learner
//! ([`case_of`]), the rules the relationships already give ([`rules`]),
//! what the screens get ([`LearnedDto`], [`ProfileDto`]), and how a
//! learnt style is put on the structural sheets ([`restyle`], [`pen_css`]).
//!
//! A reading profile is one office (or one source of drawings). A set is
//! linked to one; what a profile has learnt is rebuilt from its sets'
//! answers whenever it is asked for, so it never disagrees with them.

use serde::{Deserialize, Serialize};
use ses_learn::{Case, GroupStyle, Rule, Suggestion};
use ses_ports::NodeRef;

use crate::scan::{FindDto, FindShape, ScanViewDto, Status, is_layout, storey_of};
use crate::tree::sheet::Page;

/// The label a person's "Not there (reject)" teaches.
pub const NONE: &str = "reject";

/// A reading profile: an office whose drawings are read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileDto {
    pub id: NodeRef,
    pub name: String,
    /// This is the office's own style: structural sheets are drawn in it.
    pub ours: bool,
    /// Sets linked to it.
    pub sets: usize,
    /// Checked finds on those sets.
    pub lessons: usize,
    /// What its drawings usually look like, once measured.
    pub style: Option<GroupStyle>,
    /// (reader said, person said, times), most often first.
    pub answers: Vec<(String, String, usize)>,
    /// (word, answer it means, times with it, times seen): an office's own
    /// names, learnt.
    pub words: Vec<(String, String, usize, usize)>,
}

/// The learner's view of one find.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LearnedFind {
    pub id: NodeRef,
    pub key: String,
    /// The learner's label ([`NONE`] for "not there").
    pub label: String,
    pub sure: f64,
    pub agrees: bool,
    pub reasons: Vec<String>,
    /// How unsure, 0 to 1 (asked first when high).
    pub doubt: f64,
}

impl LearnedFind {
    pub fn of(id: NodeRef, key: &str, s: &Suggestion) -> Self {
        LearnedFind { id, key: key.to_string(), label: s.label.clone(), sure: s.sure, agrees: s.agrees, reasons: s.reasons.clone(), doubt: s.doubt().0 }
    }
}

/// What the learner says about one set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LearnedDto {
    /// The set's profile.
    pub profile: Option<NodeRef>,
    pub profile_name: String,
    /// Profiles this set looks like, most alike first: (id, name, 0 to 1).
    pub likely: Vec<(NodeRef, String, f64)>,
    /// Lessons learnt from, in all and in this profile.
    pub lessons: usize,
    pub profile_lessons: usize,
    pub finds: Vec<LearnedFind>,
    /// Finds still to check, least sure first.
    pub order: Vec<NodeRef>,
    /// What this set looks like, if it had line work to measure.
    pub style: Option<GroupStyle>,
    /// The profile whose style the structural sheets are drawn in.
    pub writes_as: Option<String>,
}

impl LearnedDto {
    pub fn find(&self, id: NodeRef) -> Option<&LearnedFind> {
        self.finds.iter().find(|f| f.id == id)
    }
}

/// Link a set to a profile: an existing one, a new one by name, or none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SetProfile {
    pub profile: Option<NodeRef>,
    #[serde(default)]
    pub new_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct EditProfile {
    pub name: Option<String>,
    pub ours: Option<bool>,
}

/// What the relationships already say. A broken rule lowers a find's
/// confidence; it never changes it on its own.
pub fn rules() -> Vec<Rule> {
    vec![
        Rule::needs("filler/", "in", &["wall", "support/stem-wall"], 0.35, "A door or window sits in a wall, and its wall is not there."),
        Rule::needs("void/opening", "in", &["wall", "support/stem-wall", "floor", "roof", "foundation"], 0.5, "An opening is in a wall or a floor, and its host is not there."),
        Rule::needs("support/stem-wall", "holds", &["support/footing"], 0.75, "A foundation wall stands on a footing, and none was read under it."),
        Rule::forbids("support/footing", "in", &[NONE], 0.4, "A footing is under a wall that was rejected."),
    ]
}

fn words_of(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| w.len() >= 3 && w.chars().any(|c| c.is_ascii_alphabetic())).map(|w| w.to_ascii_uppercase())
}

/// A name for a number prop: `thickness_in` reads "thickness (in)".
fn pretty(key: &str) -> String {
    for (end, unit) in [("_in", "in"), ("_ft", "ft"), ("_deg", "deg")] {
        if let Some(stem) = key.strip_suffix(end) {
            return format!("{} ({unit})", stem.replace('_', " "));
        }
    }
    key.replace('_', " ")
}

/// A find as the learner sees it. `host` is its host's current label (a
/// rejected host is [`NONE`]); `holds` the current labels of the finds
/// hosted on it.
pub fn case_of(find: &FindDto, view: &ScanViewDto, host: Option<&str>, holds: &[String], group: Option<String>, set: &str) -> Case {
    let mut numbers: Vec<(String, f64)> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    for (k, v) in &find.props {
        match v.trim().parse::<f64>() {
            Ok(x) if x.is_finite() => numbers.push((pretty(k), x)),
            _ => words.push(format!("{} {}", k.replace('_', " "), v.to_ascii_lowercase())),
        }
    }
    let [w, h] = view.size;
    let (b, long, across) = match &find.shape {
        FindShape::Line { a, b, width } => {
            let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            let bb = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
            (bb, len, width * 12.0)
        }
        FindShape::Rect { x0, y0, x1, y1 } => {
            let (dx, dy) = ((x1 - x0).abs(), (y1 - y0).abs());
            ([x0.min(*x1), y0.min(*y1), x0.max(*x1), y0.max(*y1)], dx.max(dy), dx.min(dy) * 12.0)
        }
    };
    numbers.push(("drawn length (ft)".into(), long));
    numbers.push(("drawn width (in)".into(), across));
    if w > 0.0 && h > 0.0 {
        let edge = b[0].min(b[1]).min(w - b[2]).min(h - b[3]).max(0.0);
        numbers.push(("distance to the view's edge (ft)".into(), edge));
        numbers.push(("share of the view's size".into(), long / w.max(h)));
    }
    numbers.push(("reader's confidence".into(), find.confidence));

    words.push(format!("source {}", view.source));
    words.push(format!("reader said {}", find.proposed));
    let lead: String = find.key.rsplit('.').next().unwrap_or(&find.key).chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    words.push(format!("mark {lead}"));
    words.push(match storey_of(&view.title) {
        Some(s) => format!("storey {s}"),
        None => "storey unknown".into(),
    });
    if is_layout(&view.title) {
        words.push("proposed structure".into());
    }
    let sheet_lead: String = view.sheet.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    if !sheet_lead.is_empty() {
        words.push(format!("sheet {}", sheet_lead.to_ascii_uppercase()));
    }
    for t in words_of(&view.title) {
        words.push(format!("title {t}"));
    }
    let mut links = Vec::new();
    if let Some(h) = host {
        links.push(("in".to_string(), h.to_string()));
        words.push(format!("in {h}"));
    }
    for h in holds {
        links.push(("holds".to_string(), h.clone()));
    }
    Case {
        id: find.id.to_string(),
        name: format!("{} on {} ({set})", find.key, if view.title.is_empty() { view.sheet.clone() } else { format!("{} {}", view.sheet, view.title) }),
        group,
        numbers,
        words,
        guess: find.proposed.clone(),
        guess_sure: find.confidence,
        links,
    }
}

/// The label a person gave: the kind for a ticked find, [`NONE`] for a
/// rejected one, nothing while unchecked.
pub fn answer(status: Status, kind: &str) -> Option<String> {
    match status {
        Status::Confirmed => Some(kind.to_string()),
        Status::Rejected => Some(NONE.to_string()),
        Status::Unchecked => None,
    }
}

/// Text heights on the sheets snap to the style's nearest usual height,
/// when one is within 40 % (a note stays a note, a title a title).
pub fn restyle(page: &mut Page, style: &GroupStyle) {
    for (view, _) in &mut page.views {
        for g in &mut view.groups {
            for t in &mut g.texts {
                if let Some(s) = style.text_near(t.size).filter(|s| (s / t.size - 1.0).abs() <= 0.4) {
                    t.size = s;
                }
            }
        }
    }
}

/// Pen weights for the sheets' line classes (paper inches), from the
/// style's light, medium and heavy pens; empty when it has none.
pub fn pen_css(style: &GroupStyle) -> String {
    let [light, medium, heavy] = style.pens_in;
    if light <= 0.0 || heavy <= 0.0 {
        return String::new();
    }
    let medium = if medium > 0.0 { medium } else { (light + heavy) / 2.0 };
    let sel = |classes: &[&str]| classes.iter().map(|c| format!(".ses-page .{c}")).collect::<Vec<_>>().join(", ");
    format!(
        ".ses-page path {{ stroke-width: {light:.4}; }} {} {{ stroke-width: {heavy:.4}; }} {} {{ stroke-width: {medium:.4}; }} {} {{ stroke-width: {light:.4}; }}",
        sel(&["wall", "cut", "cutwall", "bearing", "grade", "frame"]),
        sel(&["beam", "roof", "elev", "post", "edge", "truss-line", "rafter-line", "cutthin", "box"]),
        sel(&["dim", "thin", "hidden", "open", "leader", "callout", "joist", "truss", "rafter", "finish", "beyond", "datum", "pitch", "tag", "rim"]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> ScanViewDto {
        ScanViewDto { id: NodeRef::new(53, 1), sheet: "A-101".into(), page: 2, title: "MAIN FLOOR PLAN".into(), scale_text: "1/4\" = 1'-0\"".into(), source: "cad".into(), size: [40.0, 30.0], notes: vec![], lines: vec![], finds: vec![], offset: [0.0, 0.0], file: String::new() }
    }

    fn wall() -> FindDto {
        FindDto {
            id: NodeRef::new(54, 7),
            key: "W3".into(),
            proposed: "wall".into(),
            confidence: 0.85,
            why: String::new(),
            shape: FindShape::Line { a: [0.0, 10.0], b: [20.0, 10.0], width: 0.5 },
            host: None,
            props: vec![("thickness_in".into(), "6".into()), ("exterior".into(), "false".into()), ("stud".into(), "2x6".into())],
            made: None,
        }
    }

    #[test]
    fn a_wall_as_a_case() {
        let c = case_of(&wall(), &view(), None, &[], Some("61.1".into()), "Anderson");
        assert_eq!(c.number("thickness (in)"), Some(6.0));
        assert_eq!(c.number("drawn length (ft)"), Some(20.0));
        assert_eq!(c.number("drawn width (in)"), Some(6.0));
        assert_eq!(c.number("distance to the view's edge (ft)"), Some(0.0));
        assert!(c.has("source cad") && c.has("exterior false") && c.has("stud 2x6") && c.has("mark W") && c.has("storey 1") && c.has("sheet A") && c.has("title MAIN"));
        assert_eq!(c.name, "W3 on A-101 MAIN FLOOR PLAN (Anderson)");
    }

    #[test]
    fn an_opening_in_a_rejected_wall_loses_confidence() {
        let mut o = wall();
        o.key = "W3.O1".into();
        o.proposed = "filler/window".into();
        o.props.clear();
        let m = ses_learn::Model::train(vec![], rules(), ses_learn::Settings { none_label: Some(NONE.into()), ..Default::default() });
        let c = case_of(&o, &view(), Some(NONE), &[], None, "x");
        assert!(c.has("mark O"));
        let s = m.suggest(&c);
        assert!(s.sure < 0.85 * 0.9, "{s:?}");
        assert!(s.reasons[0].contains("sits in a wall"));
        let c = case_of(&o, &view(), Some("wall"), &[], None, "x");
        assert!((m.suggest(&c).sure - 0.85).abs() < 1e-9);
    }

    #[test]
    fn pens_and_text_follow_a_style() {
        let style = GroupStyle { text_in: vec![0.094, 0.125], pens_in: [0.004, 0.009, 0.016], ..Default::default() };
        let css = pen_css(&style);
        assert!(css.contains(".ses-page .wall") && css.contains("0.0160"));
        assert!(pen_css(&GroupStyle::default()).is_empty());
        let mut page = Page::default();
        let mut v = crate::tree::sheet::View::default();
        let mut g = crate::tree::sheet::Group::default();
        g.texts.push(crate::tree::sheet::Text { at: [0.0, 0.0], text: "x".into(), size: 0.09, rotate: 0.0, anchor: "start", class: "note".into() });
        g.texts.push(crate::tree::sheet::Text { at: [0.0, 0.0], text: "T".into(), size: 0.5, rotate: 0.0, anchor: "start", class: "note".into() });
        v.groups.push(g);
        page.views.push((v, [0.0; 4]));
        restyle(&mut page, &style);
        assert_eq!(page.views[0].0.groups[0].texts[0].size, 0.094);
        assert_eq!(page.views[0].0.groups[0].texts[1].size, 0.5);
    }
}
