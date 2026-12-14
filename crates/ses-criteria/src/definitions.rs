//! Project-wide criteria as data (ADR 0047).
//!
//! A criteria library is a text file of decisions the engineer makes once
//! per project: each a pick among options, a count, or a number. The
//! screen, the stored picks and the values calculators link to are all
//! made from it, so this module knows no building words: a new decision
//! (a turbine's duty class, a crane mat's soil test) is a new paragraph in
//! a file, not new code. Options may be listed in the file or be the rows
//! of a code-library table, so the code library stays the one copy of
//! tabulated numbers.

use crate::frame::{Cite, Frame};

/// The library shipped with SES.
pub const BUILDING: &str = include_str!("../criteria/building.criteria");

/// What kind of answer a criterion takes.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// One of the options.
    Pick,
    /// A whole number (stories).
    Count,
    /// A number in `unit`.
    Number { unit: String },
}

/// A provision named by family and locator (`ASCE 7`, `12.3.1`).
#[derive(Debug, Clone, PartialEq)]
pub struct Ref {
    pub family: String,
    pub loc: String,
}

impl Ref {
    /// The provision in the adopted edition, if the library has it.
    pub fn cite(&self, frame: &Frame) -> Option<Cite> {
        frame.cite(&self.family, &self.loc)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionDef {
    pub id: String,
    pub label: String,
    pub cite: Option<Ref>,
    /// The heading the option is listed under (table rows).
    pub heading: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CriterionDef {
    pub id: String,
    pub name: String,
    pub group: String,
    pub answer: Answer,
    /// Quantity concept: a count or number is also a shared value node.
    pub concept: Option<String>,
    pub cite: Option<Ref>,
    pub help: String,
    pub default: Option<String>,
    /// Options written in the file.
    pub options: Vec<OptionDef>,
    /// Options are the rows of this table.
    pub from_table: Option<Ref>,
    /// (key prefix, heading) for table rows.
    pub headings: Vec<(String, String)>,
    /// (row key, label) for table rows.
    pub labels: Vec<(String, String)>,
}

impl CriterionDef {
    /// The options in `frame`: the file's, or the table's rows labelled
    /// and grouped by the file. A table row the file has no label for
    /// reads as its key.
    pub fn options_in(&self, frame: &Frame) -> Vec<OptionDef> {
        let Some(t) = &self.from_table else {
            return self.options.clone();
        };
        let Some((_, table)) = frame.table(&t.family, &t.loc) else {
            return Vec::new();
        };
        let mut out: Vec<OptionDef> = table
            .rows
            .iter()
            .map(|r| {
                let id = r.keys.join(" ");
                OptionDef {
                    label: self.label_of(&id),
                    heading: self.heading_of(&id),
                    cite: Some(t.clone()),
                    id,
                }
            })
            .collect();
        // Under its heading, in printed order: an edition that adds rows
        // at the end of the file (A.19 after H.1) still lists them in place.
        out.sort_by_key(|o| (self.heading_rank(&o.id), printed_order(&o.id)));
        out
    }

    fn heading_rank(&self, id: &str) -> usize {
        self.headings
            .iter()
            .position(|(p, _)| id.starts_with(p.as_str()))
            .unwrap_or(usize::MAX)
    }

    /// The label the file gives `id`, or `id` with spaces.
    pub fn label_of(&self, id: &str) -> String {
        self.options
            .iter()
            .find(|o| o.id == id)
            .map(|o| o.label.clone())
            .or_else(|| self.labels.iter().find(|(k, _)| k == id).map(|(_, l)| l.clone()))
            .unwrap_or_else(|| id.replace('_', " "))
    }

    fn heading_of(&self, id: &str) -> Option<String> {
        self.headings
            .iter()
            .find(|(p, _)| id.starts_with(p.as_str()))
            .map(|(_, h)| h.clone())
    }

    /// The option's own cite, else the criterion's.
    pub fn cite_of(&self, option: &str) -> Option<&Ref> {
        self.options
            .iter()
            .find(|o| o.id == option)
            .and_then(|o| o.cite.as_ref())
            .or(self.from_table.as_ref())
            .or(self.cite.as_ref())
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Library {
    /// (id, title) in file order.
    pub groups: Vec<(String, String)>,
    pub criteria: Vec<CriterionDef>,
}

impl Library {
    pub fn criterion(&self, id: &str) -> Option<&CriterionDef> {
        self.criteria.iter().find(|c| c.id == id)
    }

    pub fn in_group<'a>(&'a self, group: &'a str) -> impl Iterator<Item = &'a CriterionDef> + 'a {
        self.criteria.iter().filter(move |c| c.group == group)
    }
}

/// The shipped library, parsed once.
pub fn library() -> &'static Library {
    static LIB: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
    LIB.get_or_init(|| parse(BUILDING).expect("criteria/building.criteria parses"))
}

/// `A.19_x` -> ("A", 19): a row key's printed position.
fn printed_order(id: &str) -> (String, u32) {
    let head = id.split(['_', ' ']).next().unwrap_or(id);
    match head.split_once('.') {
        Some((a, n)) => (a.to_string(), n.parse().unwrap_or(u32::MAX)),
        None => (head.to_string(), u32::MAX),
    }
}

fn pair(rest: &str) -> Result<(String, String), String> {
    let (a, b) = rest.split_once('|').ok_or_else(|| format!("`{rest}` needs `a | b`"))?;
    Ok((a.trim().to_string(), b.trim().to_string()))
}

fn reference(rest: &str) -> Result<Ref, String> {
    let (family, loc) = pair(rest)?;
    Ok(Ref { family, loc })
}

/// Parse a criteria library. Errors name the line.
pub fn parse(src: &str) -> Result<Library, String> {
    let mut lib = Library::default();
    for (n, raw) in src.lines().enumerate() {
        let line = raw.trim_end();
        let body = line.trim_start();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        let indent = line.len() - body.len();
        let (word, rest) = body.split_once(' ').unwrap_or((body, ""));
        let rest = rest.trim();
        let err = |e: String| format!("line {}: {e}", n + 1);
        if indent == 0 {
            match word {
                "group" => lib.groups.push(pair(rest).map_err(err)?),
                "criterion" => lib.criteria.push(CriterionDef {
                    id: rest.to_string(),
                    name: rest.to_string(),
                    group: String::new(),
                    answer: Answer::Pick,
                    concept: None,
                    cite: None,
                    help: String::new(),
                    default: None,
                    options: Vec::new(),
                    from_table: None,
                    headings: Vec::new(),
                    labels: Vec::new(),
                }),
                w => return Err(err(format!("unknown `{w}`"))),
            }
            continue;
        }
        let c = lib.criteria.last_mut().ok_or_else(|| err("attribute before a criterion".into()))?;
        // Deeper lines belong to the last option.
        if indent > 2 {
            let o = c.options.last_mut().ok_or_else(|| err("option attribute before an option".into()))?;
            match word {
                "cite" => o.cite = Some(reference(rest).map_err(err)?),
                w => return Err(err(format!("unknown option attribute `{w}`"))),
            }
            continue;
        }
        match word {
            "name" => c.name = rest.into(),
            "group" => c.group = rest.into(),
            "pick" => c.answer = Answer::Pick,
            "count" => c.answer = Answer::Count,
            "number" => c.answer = Answer::Number { unit: rest.into() },
            "concept" => c.concept = Some(rest.into()),
            "cite" => c.cite = Some(reference(rest).map_err(err)?),
            "help" => c.help = rest.into(),
            "default" => c.default = Some(rest.into()),
            "option" => {
                let (id, label) = pair(rest).map_err(err)?;
                c.options.push(OptionDef { id, label, cite: None, heading: None });
            }
            "from-table" => c.from_table = Some(reference(rest).map_err(err)?),
            "heading" => c.headings.push(pair(rest).map_err(err)?),
            "label" => c.labels.push(pair(rest).map_err(err)?),
            w => return Err(err(format!("unknown attribute `{w}`"))),
        }
    }
    for c in &lib.criteria {
        if !lib.groups.iter().any(|(g, _)| *g == c.group) {
            return Err(format!("criterion {} is in unknown group `{}`", c.id, c.group));
        }
        if c.answer == Answer::Pick && c.options.is_empty() && c.from_table.is_none() {
            return Err(format!("criterion {} is a pick with no options", c.id));
        }
        if c.answer != Answer::Pick && c.concept.is_none() {
            return Err(format!("criterion {} is a number with no concept", c.id));
        }
    }
    Ok(lib)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_library_parses_and_every_pick_has_a_known_default() {
        let lib = library();
        assert!(lib.criteria.len() >= 8);
        let frame = crate::site::DesignCriteria::default().frame();
        for c in &lib.criteria {
            if c.answer != Answer::Pick {
                continue;
            }
            let options = c.options_in(&frame);
            assert!(!options.is_empty(), "{} has options in the default frame", c.id);
            if let Some(d) = &c.default {
                assert!(options.iter().any(|o| &o.id == d), "{} default {d} is an option", c.id);
            }
        }
    }

    #[test]
    fn table_options_are_every_row_labelled_and_grouped() {
        let lib = library();
        let frame = crate::site::DesignCriteria::default().frame();
        let sys = lib.criterion("seismic_system").unwrap();
        let options = sys.options_in(&frame);
        assert!(options.len() >= 80, "the whole of Table 12.2-1");
        for o in &options {
            assert!(o.heading.is_some(), "{} has a heading", o.id);
            assert_ne!(o.label, o.id.replace('_', " "), "{} has a label", o.id);
        }
    }

    #[test]
    fn errors_name_the_line() {
        let e = parse("group g | G\ncriterion x\n  group g\n  pick\n  wobble 1\n").unwrap_err();
        assert!(e.starts_with("line 5"), "{e}");
        assert!(parse("group g | G\ncriterion x\n  group g\n  pick\n").is_err(), "no options");
        assert!(parse("criterion x\n  group nope\n  option a | A\n").is_err(), "unknown group");
    }
}
