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
    /// Code tables printed in the info part, as the code prints them. A
    /// table the adopted edition lacks is skipped, so an edition that
    /// renumbers one (IBC 2021 Table 602 is IBC 2024 Table 705.5) lists both.
    pub show_tables: Vec<ShowTable>,
    /// (table output, column label): how a table's outputs read.
    pub columns: Vec<(String, String)>,
    /// What a `-` cell means in this criterion's tables.
    pub blank: Option<String>,
}

/// A code table to show with a criterion.
#[derive(Debug, Clone, PartialEq)]
pub struct ShowTable {
    pub table: Ref,
    /// Print the stored rows as columns (the code prints the other way).
    pub across: bool,
}

/// A code table laid out for reading: text cells, with the picked option's
/// column (printed across) or rows marked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShownTable {
    /// `IBC 2024 Table 601`.
    pub cite: String,
    pub title: String,
    /// The table or a row still carries aj's `?`.
    pub verify: bool,
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub mark_rows: Vec<usize>,
    pub mark_col: Option<usize>,
    /// The provision's note (footnotes).
    pub note: String,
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

    /// The label the file gives a table output, or the output's name.
    pub fn column_of(&self, var: &str) -> String {
        self.columns
            .iter()
            .find(|(k, _)| k == var)
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| var.replace('_', " "))
    }

    fn cell(&self, v: Option<f64>) -> String {
        match v {
            Some(x) => format_hours(x),
            None => self.blank.clone().unwrap_or_else(|| "-".into()),
        }
    }

    /// A row key as it reads: each part labelled.
    fn key_text(&self, keys: &[String]) -> Vec<String> {
        keys.iter()
            .map(|k| {
                self.labels
                    .iter()
                    .find(|(id, _)| id == k)
                    .map(|(_, l)| l.clone())
                    .unwrap_or_else(|| k.replace('_', " "))
            })
            .collect()
    }

    /// What picking `option` means, read from its table row: `Primary
    /// structural frame 3; Floors 2; ...`. Empty unless the options come
    /// from a table and the file names its columns.
    pub fn row_summary(&self, option: &str, frame: &Frame) -> String {
        let (Some(t), false) = (&self.from_table, self.columns.is_empty()) else {
            return String::new();
        };
        let Some((_, l)) = frame.table(&t.family, &t.loc) else {
            return String::new();
        };
        let Some(row) = l.rows.iter().find(|r| r.keys.join(" ") == option) else {
            return String::new();
        };
        l.outputs
            .iter()
            .zip(&row.values)
            .map(|(o, v)| format!("{} {}", self.column_of(o), self.cell(*v)))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// The criterion's tables in `frame`, with `chosen` marked.
    pub fn tables_in(&self, frame: &Frame, chosen: &str) -> Vec<ShownTable> {
        self.show_tables
            .iter()
            .filter_map(|s| {
                let ed = frame.edition(&s.table.family)?;
                let p = ed.provision(&s.table.loc)?;
                let l = p.lookups.first()?;
                let mut t = ShownTable {
                    cite: format!("{} {}", ed.id, p.loc),
                    title: p.title.clone(),
                    verify: p.verify || l.rows.iter().any(|r| r.verify),
                    note: p.note.clone().unwrap_or_default(),
                    ..Default::default()
                };
                if s.across {
                    // One column per stored row, one row per output.
                    t.head.push(String::new());
                    for r in &l.rows {
                        t.head.push(self.key_text(&r.keys).join(" "));
                    }
                    for (i, o) in l.outputs.iter().enumerate() {
                        let mut line = vec![self.column_of(o)];
                        line.extend(l.rows.iter().map(|r| self.cell(r.values[i])));
                        t.rows.push(line);
                    }
                    t.mark_col = l.rows.iter().position(|r| r.keys.join(" ") == chosen).map(|i| i + 1);
                } else {
                    t.head.extend(l.axes.iter().map(|a| self.column_of(a)));
                    t.head.extend(l.outputs.iter().map(|o| self.column_of(o)));
                    for r in &l.rows {
                        let mut line = self.key_text(&r.keys);
                        line.extend(r.values.iter().map(|v| self.cell(*v)));
                        t.rows.push(line);
                    }
                    // Rows naming the pick (`II-B_V-B` names `V-B`).
                    t.mark_rows = l
                        .rows
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.keys.iter().any(|k| k.split('_').any(|p| p == chosen)))
                        .map(|(i, _)| i)
                        .collect();
                }
                Some(t)
            })
            .collect()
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

/// `1.5` -> `1-1/2`, `2` -> `2`: hours as the code prints them.
fn format_hours(x: f64) -> String {
    let whole = x.trunc();
    let frac = x - whole;
    if frac.abs() < 1e-9 {
        format!("{whole}")
    } else if (frac - 0.5).abs() < 1e-9 {
        if whole == 0.0 { "1/2".into() } else { format!("{whole}-1/2") }
    } else {
        format!("{x}")
    }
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
                    show_tables: Vec::new(),
                    columns: Vec::new(),
                    blank: None,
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
            "show-table" => {
                let mut parts = rest.split('|').map(str::trim);
                let (Some(family), Some(loc)) = (parts.next(), parts.next()) else {
                    return Err(err(format!("`{rest}` needs `family | loc [| across]`")));
                };
                let across = match parts.next() {
                    None => false,
                    Some("across") => true,
                    Some(w) => return Err(err(format!("unknown table layout `{w}`"))),
                };
                c.show_tables.push(ShowTable {
                    table: Ref { family: family.into(), loc: loc.into() },
                    across,
                });
            }
            "column" => c.columns.push(pair(rest).map_err(err)?),
            "blank" => c.blank = Some(rest.into()),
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
