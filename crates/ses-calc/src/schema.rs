//! What a method's inputs *are*: the description a screen, a report, a QC
//! check or another platform builds itself from.
//!
//! A method describes each engineer input once ([`InputSpec`]): where it
//! lives in the input JSON, its unit and dimension, limits, label and code
//! symbol, which group it belongs to, when it applies, which code clause
//! governs it, which part of the sketch shows it, and which governing checks
//! it drives. Everything here is plain data (serde), so a desktop, web or
//! phone client renders the same form from `GET /api/calc/methods/{id}/schema`.
//!
//! Clause references carry a stable address ([`ClauseRef::address`]) so they
//! can become edges to code nodes once the codes live in the graph.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::loads::LoadList;

use crate::units::Dim;

/// The full description of a method's inputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Schema {
    pub groups: Vec<Group>,
    pub inputs: Vec<InputSpec>,
    /// The method can draw a parametric sketch of its inputs
    /// (`Method::sketch`).
    #[serde(default)]
    pub sketch: bool,
    /// Optional hand-tuning. Without it, groups stack in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    /// The view that stands for the whole sheet where a result page has room
    /// for one picture: the member with its loads and reactions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub one_picture: Option<String>,
    /// The lists of loads in the input, which the load table edits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads: Vec<LoadList>,
    /// Table cells an expression may name. A cell whose row is not there
    /// has no name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_cells: Vec<NamedCell>,
}

/// A table cell that goes by a name in expressions (`x2`, the position of
/// the second support).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedCell {
    pub name: String,
    pub path: String,
    pub label: String,
    pub unit: String,
}

impl NamedCell {
    pub fn new(name: &str, path: &str, label: &str, unit: &str) -> Self {
        NamedCell { name: name.into(), path: path.into(), label: label.into(), unit: unit.into() }
    }
}

impl Schema {
    /// The load list at `path`.
    pub fn load_list(&self, path: &str) -> Option<&LoadList> {
        self.loads.iter().find(|l| l.path == path)
    }

    pub fn input(&self, path: &str) -> Option<&InputSpec> {
        self.inputs.iter().find(|i| i.path == path)
    }

    pub fn in_group<'a>(&'a self, group: &'a str) -> impl Iterator<Item = &'a InputSpec> + 'a {
        self.inputs.iter().filter(move |i| i.group == group)
    }

    /// Groups nested directly under `group`, in schema order.
    pub fn children_of<'a>(&'a self, group: &'a str) -> impl Iterator<Item = &'a Group> + 'a {
        self.groups
            .iter()
            .filter(move |g| g.parent.as_deref() == Some(group))
    }

    /// Governing labels any input of `group` or of a group nested under it
    /// drives, in first-seen order.
    pub fn drives_of_group(&self, group: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut add = |g: &str| {
            for i in self.in_group(g) {
                for d in &i.drives {
                    if !out.contains(d) {
                        out.push(d.clone());
                    }
                }
            }
        };
        add(group);
        for c in self.children_of(group) {
            add(&c.id);
        }
        out
    }

    /// What the info part of an input lacks, for the test that keeps every
    /// input explained: what it is, an example, and the code provision or
    /// where else the value comes from.
    pub fn unexplained(&self) -> Vec<String> {
        fn lacks(at: &str, i: &InputSpec, out: &mut Vec<String>) {
            let mut miss = Vec::new();
            if i.help.is_none() {
                miss.push("help");
            }
            if i.example.is_none() {
                miss.push("example");
            }
            if i.code.is_empty() && i.basis.is_none() {
                miss.push("code or basis");
            }
            if !miss.is_empty() {
                out.push(format!("{at}{}: {}", i.path, miss.join(", ")));
            }
            if let Kind::Table { columns, .. } = &i.kind {
                for c in columns {
                    lacks(&format!("{at}{}/*", i.path), c, out);
                }
            }
        }
        let mut out = Vec::new();
        for i in &self.inputs {
            lacks("", i, &mut out);
        }
        out
    }

    /// Check every input of `value` against its limits and choices.
    /// Inputs that do not apply (`when`) are skipped.
    pub fn validate(&self, value: &Value) -> Vec<Problem> {
        let mut out = Vec::new();
        for spec in &self.inputs {
            if !spec.applies(value) {
                continue;
            }
            let Some(v) = value.pointer(&spec.path) else {
                continue;
            };
            if let Some(message) = spec.kind.problem(v) {
                out.push(Problem {
                    path: spec.path.clone(),
                    message: format!("{}: {message}", spec.label),
                });
            }
        }
        out
    }
}

/// A heading on the form and in the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    /// Id of a picture (`Method::views`) drawn at the top of this group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// Id of the picture the printed report shows here instead. A pod's
    /// picture shows only what that pod is responsible for; the report has
    /// room for the whole free body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,
    /// Id of the group this one is nested in. A screen draws it as a pod
    /// inside the parent's pod, so a long sheet gets sub-headings it can
    /// collapse and jump to. One level only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Its card starts closed: a category seldom changed. It opens itself
    /// when it holds a value of the engineer's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
}

impl Group {
    pub fn new(id: &str, label: &str) -> Self {
        Group {
            id: id.into(),
            label: label.into(),
            note: None,
            when: None,
            view: None,
            report: None,
            parent: None,
            folded: false,
        }
    }

    pub fn folded(mut self) -> Self {
        self.folded = true;
        self
    }

    pub fn under(mut self, parent: &str) -> Self {
        self.parent = Some(parent.into());
        self
    }

    pub fn view(mut self, id: &str) -> Self {
        self.view = Some(id.into());
        self
    }

    /// Print this picture in the report in place of the pod's own.
    pub fn report(mut self, id: &str) -> Self {
        self.report = Some(id.into());
        self
    }

    pub fn note(mut self, note: &str) -> Self {
        self.note = Some(note.into());
        self
    }

    pub fn when(mut self, when: When) -> Self {
        self.when = Some(when);
        self
    }

    pub fn applies(&self, value: &Value) -> bool {
        self.when.as_ref().is_none_or(|w| w.holds(value))
    }
}

/// One engineer input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputSpec {
    /// JSON pointer into the method's input, e.g. `/wall/height`.
    pub path: String,
    pub label: String,
    /// The symbol the code and the report use, e.g. `H`, `f'c`, `φ`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    pub kind: Kind,
    pub group: String,
    /// Shown only when "more" is open.
    #[serde(default)]
    pub advanced: bool,
    /// Relevant only when this holds (e.g. cantilever-only options).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    /// Provisions that govern the value.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<ClauseRef>,
    /// Id of the sketch item that shows this input (a dimension, an arrow).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<String>,
    /// Governing check labels (`Governing::label`) this input moves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drives: Vec<String>,
    /// A table whose rows are the same rows another table adds and removes
    /// (it shows other columns of one array). It offers no add or remove.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed_rows: bool,
    /// A table's number column that is one type of a nested amount, such as
    /// the dead load of a point load. The columns with the same heading here
    /// are drawn as one cell holding a small table: a line for each type
    /// that is not 0. How a row is stored does not change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nested: Option<String>,
    /// A worked example, for the info part: "2x10 joists at 16 in brace the
    /// top edge: enter 0".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// Other things to know before changing it, for the info part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Where the value comes from when no code provision sets it ("The
    /// drawings", "Engineer's judgement"). An input has this or `code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    /// Usual entries, one click each: expressions the box takes (`L/2`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picks: Vec<Pick>,
}

/// A usual entry of a number input: what the button says and the expression
/// it types (`L/2`, `0`; empty clears the box, so the calculator's own value
/// is used).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub label: String,
    pub expr: String,
}

/// The value the method works with where the engineer left an optional input
/// blank ([`crate::Method::in_use`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InUse {
    pub path: String,
    /// In the input's stored unit.
    pub value: f64,
    /// Where it comes from: "NDS Table 2.3.2, snow".
    pub why: String,
    /// The box holds a value the method leaves out now, and why ("typed for
    /// DF-L No.2"). Empty: a typed value is used.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub set_aside: String,
}

impl InUse {
    pub fn new(path: &str, value: f64, why: impl Into<String>) -> Self {
        InUse { path: path.into(), value, why: why.into(), set_aside: String::new() }
    }

    /// The typed value is not the one in use, because `why`.
    pub fn set_aside(mut self, why: &str) -> Self {
        self.set_aside = why.into();
        self
    }
}

impl InputSpec {
    pub fn new(path: &str, label: &str, group: &str, kind: Kind) -> Self {
        InputSpec {
            path: path.into(),
            label: label.into(),
            symbol: None,
            help: None,
            kind,
            group: group.into(),
            advanced: false,
            when: None,
            code: Vec::new(),
            sketch: None,
            drives: Vec::new(),
            fixed_rows: false,
            nested: None,
            example: None,
            notes: Vec::new(),
            basis: None,
            picks: Vec::new(),
        }
    }

    pub fn example(mut self, s: &str) -> Self {
        self.example = Some(s.into());
        self
    }

    /// Add a note to the info part.
    pub fn note(mut self, s: &str) -> Self {
        self.notes.push(s.into());
        self
    }

    /// Say where the value comes from when no code provision sets it.
    pub fn basis(mut self, s: &str) -> Self {
        self.basis = Some(s.into());
        self
    }

    /// Offer usual entries: `(button, expression)`.
    pub fn picks(mut self, list: &[(&str, &str)]) -> Self {
        self.picks = list.iter().map(|(l, e)| Pick { label: l.to_string(), expr: e.to_string() }).collect();
        self
    }

    /// Draw this column as a type in the cell headed `heading`.
    pub fn nested(mut self, heading: &str) -> Self {
        self.nested = Some(heading.into());
        self
    }

    pub fn fixed_rows(mut self) -> Self {
        self.fixed_rows = true;
        self
    }

    pub fn symbol(mut self, s: &str) -> Self {
        self.symbol = Some(s.into());
        self
    }
    pub fn help(mut self, s: &str) -> Self {
        self.help = Some(s.into());
        self
    }
    pub fn advanced(mut self) -> Self {
        self.advanced = true;
        self
    }
    pub fn when(mut self, w: When) -> Self {
        self.when = Some(w);
        self
    }
    pub fn code(mut self, c: ClauseRef) -> Self {
        self.code.push(c);
        self
    }
    pub fn sketch(mut self, id: &str) -> Self {
        self.sketch = Some(id.into());
        self
    }
    pub fn drives(mut self, labels: &[&str]) -> Self {
        self.drives = labels.iter().map(|s| s.to_string()).collect();
        self
    }

    pub fn applies(&self, value: &Value) -> bool {
        self.when.as_ref().is_none_or(|w| w.holds(value))
    }
}

/// What kind of value, which picks the widget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    Number {
        dim: Dim,
        /// The unit the value is stored in (`ft`, `in`, `psf`, ...).
        unit: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
        /// `null` is allowed and means "use the method's default".
        #[serde(default)]
        optional: bool,
    },
    Choice {
        options: Vec<Choice>,
    },
    Toggle,
    Text {
        #[serde(default)]
        multiline: bool,
    },
    /// A list of rows (load lines, supports). `columns` paths are relative
    /// to a row, and so is a column's `when`: a cell that does not apply to
    /// its row is not offered.
    Table {
        columns: Vec<InputSpec>,
        /// A new row's value.
        blank: Value,
    },
}

impl Kind {
    pub fn number(dim: Dim, unit: &str) -> Kind {
        Kind::Number {
            dim,
            unit: unit.into(),
            min: None,
            max: None,
            optional: false,
        }
    }

    /// A number that may be left blank, so that the method uses its own
    /// value (say which with [`crate::Method::in_use`]).
    pub fn optional(dim: Dim, unit: &str) -> Kind {
        Kind::Number { dim, unit: unit.into(), min: Some(0.0), max: None, optional: true }
    }

    /// `number(..)` with limits; either may be omitted.
    pub fn range(dim: Dim, unit: &str, min: Option<f64>, max: Option<f64>) -> Kind {
        Kind::Number {
            dim,
            unit: unit.into(),
            min,
            max,
            optional: false,
        }
    }

    pub fn choice(options: &[(&str, &str)]) -> Kind {
        Kind::Choice {
            options: options
                .iter()
                .map(|(v, l)| Choice {
                    value: Value::String(v.to_string()),
                    label: l.to_string(),
                    about: String::new(),
                })
                .collect(),
        }
    }

    fn problem(&self, v: &Value) -> Option<String> {
        match self {
            Kind::Number {
                min, max, optional, ..
            } => {
                if v.is_null() {
                    return (!optional).then(|| "a value is required".into());
                }
                let x = v.as_f64()?;
                if !x.is_finite() {
                    return Some("not a number".into());
                }
                if let Some(m) = min
                    && x < *m
                {
                    return Some(format!("at least {m}"));
                }
                if let Some(m) = max
                    && x > *m
                {
                    return Some(format!("at most {m}"));
                }
                None
            }
            Kind::Choice { options } => (!options.iter().any(|o| &o.value == v))
                .then(|| "not one of the choices".into()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub value: Value,
    pub label: String,
    /// What choosing it means; the form shows it in the input's info part.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
}

impl Choice {
    /// Say what choosing this option means (shown in the info part).
    pub fn about(mut self, about: impl Into<String>) -> Self {
        self.about = about.into();
        self
    }
}

/// "Only relevant when the value at `path` is one of `any_of`"
/// (or is not, with `negate`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct When {
    pub path: String,
    pub any_of: Vec<Value>,
    #[serde(default)]
    pub negate: bool,
    /// A second condition that must also hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub and: Option<Box<When>>,
}

impl When {
    pub fn is(path: &str, values: &[Value]) -> When {
        When {
            path: path.into(),
            any_of: values.to_vec(),
            negate: false,
            and: None,
        }
    }

    /// This condition and `other`.
    pub fn and(mut self, other: When) -> When {
        self.and = Some(Box::new(match self.and.take() {
            Some(prev) => prev.and(other),
            None => other,
        }));
        self
    }

    pub fn is_not(path: &str, values: &[Value]) -> When {
        When {
            negate: true,
            ..When::is(path, values)
        }
    }

    pub fn holds(&self, value: &Value) -> bool {
        let v = value.pointer(&self.path).unwrap_or(&Value::Null);
        (self.any_of.contains(v) != self.negate) && self.and.as_ref().is_none_or(|w| w.holds(value))
    }
}

/// A provision that governs an input. `code` is the edition key
/// (`aci-318-19`), `loc` the section, table or equation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClauseRef {
    pub code: String,
    pub loc: String,
    pub title: String,
}

impl ClauseRef {
    pub fn new(code: &str, loc: &str, title: &str) -> Self {
        ClauseRef {
            code: code.into(),
            loc: loc.into(),
            title: title.into(),
        }
    }

    /// Stable address, e.g. `code:aci-318-19/22.2.2.4.1`. Today it is a
    /// label; when design codes become graph nodes it is the node key, and a
    /// calc can draw a `calc.cites` edge to it.
    pub fn address(&self) -> String {
        format!("code:{}/{}", self.code, self.loc)
    }

    /// The code's printed name: "ACI 318-19".
    pub fn name(&self) -> &str {
        match self.code.as_str() {
            "aci-318-19" => "ACI 318-19",
            "asce-7-22" => "ASCE 7-22",
            "asce-7-16" => "ASCE 7-16",
            "aisc-360-16" => "AISC 360-16",
            "aisc-360-22" => "AISC 360-22",
            "nds-2018" => "NDS 2018",
            "nds-2024" => "NDS 2024",
            "sdpws-2021" => "SDPWS 2021",
            "ibc-2021" => "IBC 2021",
            "ibc-2024" => "IBC 2024",
            "aashto-lrfd-9" => "AASHTO LRFD 9th",
            "bowles-5" => "Bowles 5th ed.",
            other => other,
        }
    }

    /// Short form for a chip: "ACI 318-19 §22.2.2.4.1".
    pub fn short(&self) -> String {
        format!("{} §{}", self.name(), self.loc)
    }
}

/// Hand-tuned arrangement. Groups not named still appear, after the named
/// ones, so a layout never hides an input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Layout {
    /// Columns of group ids, left to right.
    pub columns: Vec<Vec<String>>,
    /// Put the sketch above the columns (`top`) or as the first item of the
    /// last column (`side`).
    #[serde(default)]
    pub sketch: SketchPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SketchPlace {
    #[default]
    Top,
    Side,
}

/// For a migration to a version where a blank input at one of `paths` is
/// missing (`LinkField::needed`): the zero that stood for blank before goes.
/// A zero typed on purpose cannot be told from it, so it is asked for again.
pub fn zero_is_blank(mut input: Value, paths: &[&str]) -> Value {
    for path in paths {
        if let Some(v) = input.pointer_mut(path).filter(|v| v.as_f64() == Some(0.0)) {
            *v = Value::Null;
        }
    }
    input
}

/// Write `new` at JSON pointer `path` in `value`, creating objects on the
/// way. Array indices must already exist. Returns false if the path could
/// not be reached.
pub fn set(value: &mut Value, path: &str, new: Value) -> bool {
    if path.is_empty() {
        *value = new;
        return true;
    }
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    let mut cur = value;
    let parts: Vec<String> = rest
        .split('/')
        .map(|p| p.replace("~1", "/").replace("~0", "~"))
        .collect();
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        if cur.is_null() {
            *cur = Value::Object(Default::default());
        }
        cur = match cur {
            Value::Object(map) => {
                if last {
                    map.insert(part.clone(), new);
                    return true;
                }
                map.entry(part.clone()).or_insert(Value::Null)
            }
            Value::Array(items) => {
                let Ok(ix) = part.parse::<usize>() else { return false };
                let Some(slot) = items.get_mut(ix) else { return false };
                if last {
                    *slot = new;
                    return true;
                }
                slot
            }
            _ => return false,
        };
    }
    false
}

/// One input that is out of its limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub path: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Schema {
        Schema {
            groups: vec![Group::new("g", "Geometry")],
            inputs: vec![
                InputSpec::new(
                    "/h",
                    "Height",
                    "g",
                    Kind::range(Dim::Length, "ft", Some(1.0), Some(30.0)),
                )
                .drives(&["Moment", "Shear"]),
                InputSpec::new("/kind", "Type", "g", Kind::choice(&[("a", "A"), ("b", "B")])),
                InputSpec::new("/slope", "Slope", "g", Kind::number(Dim::Angle, "deg"))
                    .when(When::is("/kind", &[json!("b")]))
                    .drives(&["Sliding", "Moment"]),
            ],
            ..Schema::default()
        }
    }

    #[test]
    fn limits_and_choices_are_checked_only_where_they_apply() {
        let s = schema();
        assert!(s.validate(&json!({ "h": 10.0, "kind": "a", "slope": -99 })).is_empty());
        let p = s.validate(&json!({ "h": 40.0, "kind": "c" }));
        assert_eq!(p.len(), 2);
        assert!(p[0].message.contains("at most 30"));
        assert!(p[1].message.contains("choices"));
    }

    #[test]
    fn group_drives_are_the_union_in_order() {
        assert_eq!(schema().drives_of_group("g"), vec!["Moment", "Shear", "Sliding"]);
    }

    #[test]
    fn a_nested_group_adds_its_drives_to_its_parent() {
        let s = Schema {
            groups: vec![Group::new("a", "A"), Group::new("b", "B").under("a")],
            inputs: vec![
                InputSpec::new("/x", "X", "a", Kind::Toggle).drives(&["One"]),
                InputSpec::new("/y", "Y", "b", Kind::Toggle).drives(&["Two", "One"]),
            ],
            ..Schema::default()
        };
        assert_eq!(s.drives_of_group("a"), vec!["One", "Two"]);
        assert_eq!(s.drives_of_group("b"), vec!["Two", "One"]);
        assert_eq!(s.children_of("a").count(), 1);
    }

    #[test]
    fn set_writes_through_objects_and_arrays() {
        let mut v = json!({ "a": { "b": 1 }, "rows": [ { "x": 1 } ] });
        assert!(set(&mut v, "/a/b", json!(2)));
        assert!(set(&mut v, "/a/c/d", json!(3)));
        assert!(set(&mut v, "/rows/0/x", json!(4)));
        assert!(!set(&mut v, "/rows/5/x", json!(4)));
        assert_eq!(v, json!({ "a": { "b": 2, "c": { "d": 3 } }, "rows": [ { "x": 4 } ] }));
    }

    #[test]
    fn clause_addresses_are_stable() {
        let c = ClauseRef::new("aci-318-19", "22.2.2.4.1", "Whitney stress block");
        assert_eq!(c.address(), "code:aci-318-19/22.2.2.4.1");
        assert_eq!(c.short(), "ACI 318-19 §22.2.2.4.1");
    }

    #[test]
    fn the_schema_round_trips_as_json() {
        let s = schema();
        let back: Schema = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }
}
