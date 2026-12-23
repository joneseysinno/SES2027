//! The code library's source files (`crates/ses-codes/codes/*.code`).
//!
//! One file per edition, in a compact line format a person can check
//! against a licensed copy, line by line. Parsed once into a [`Catalog`];
//! [`crate::document`] writes the catalog into the graph.
//!
//! ```text
//! edition ASCE 7-22                 # header: id, key, title, predecessor
//! key asce-7-22
//! title Minimum design loads for buildings, 2022
//! supersedes ASCE 7-16
//!
//! sym pf pf snow.flat_roof          # var, printed symbol, quantity concept
//!
//! ch 7 | Snow loads                 # kind number | paraphrased title [?]
//! sec 7.3 | Flat roof snow loads
//! eq 7.3-1 | Flat roof snow load
//!   expr pf = 0.7*Ce*Ct*pg          # our encoding of the math
//!   golden Ce=1 Ct=1 pg=30 -> pf=21 # admission case (D-CG16)
//! tab 7.3-1 | Exposure factor
//!   lookup terrain exposure -> Ce   # key axes -> output vars
//!   row B fully | 0.9               # keys | values (`?` = verify, `-` = none)
//! sec 7.3.3 | Minimum snow load ?   # trailing ? = verify number/title
//!   was 7.3.4                       # predecessor's number (`was none`: new)
//!   change pm,max by risk category  # what changed vs the predecessor
//!   note office reading ...         # advisory note (ours, not code text)
//! gone 7.3.3 | Is withdrawn         # predecessor provision with no successor
//! ```
//!
//! Kinds: `ch` chapter, `app` appendix, `sec` section, `tab` table, `eq`
//! equation, `fig` figure. Licensing (plan §0): numbers, short paraphrased
//! titles and our own math only. Never code text.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use crate::expr::{self, Formula};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Chapter,
    Appendix,
    Section,
    Table,
    Equation,
    Figure,
}

impl Kind {
    fn from_word(w: &str) -> Option<Self> {
        Some(match w {
            "ch" => Kind::Chapter,
            "app" => Kind::Appendix,
            "sec" => Kind::Section,
            "tab" => Kind::Table,
            "eq" => Kind::Equation,
            "fig" => Kind::Figure,
            _ => return None,
        })
    }

    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(c: u8) -> Option<Self> {
        [
            Kind::Chapter,
            Kind::Appendix,
            Kind::Section,
            Kind::Table,
            Kind::Equation,
            Kind::Figure,
        ]
        .get(c as usize)
        .copied()
    }

    /// The canonical locator: `7.3`, `Table 7.3-1`, `Eq. 7.3-1`.
    pub fn loc(self, num: &str) -> String {
        match self {
            Kind::Chapter | Kind::Section => num.to_string(),
            Kind::Appendix => format!("Appendix {num}"),
            Kind::Table => format!("Table {num}"),
            Kind::Equation => format!("Eq. {num}"),
            Kind::Figure => format!("Fig. {num}"),
        }
    }

    /// Can hold other provisions by number (a chapter or section).
    fn is_container(self) -> bool {
        matches!(self, Kind::Chapter | Kind::Appendix | Kind::Section)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Golden {
    pub inputs: Vec<(String, f64)>,
    pub output: f64,
    /// Relative tolerance.
    pub tol: f64,
}

#[derive(Debug, Clone)]
pub struct FormulaDef {
    pub src: String,
    pub formula: Formula,
    pub goldens: Vec<Golden>,
    /// `!ip`: constants assume inch-pound inputs (D-CG5).
    pub unit_system: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub keys: Vec<String>,
    pub values: Vec<Option<f64>>,
    pub verify: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LookupDef {
    pub axes: Vec<String>,
    pub outputs: Vec<String>,
    pub rows: Vec<Row>,
}

impl LookupDef {
    /// The row whose keys equal `keys` (case-insensitive).
    pub fn row(&self, keys: &[&str]) -> Option<&Row> {
        self.rows.iter().find(|r| {
            r.keys.len() == keys.len()
                && r.keys
                    .iter()
                    .zip(keys)
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
    }

    pub fn value(&self, keys: &[&str], output: &str) -> Option<f64> {
        let i = self.outputs.iter().position(|o| o == output)?;
        self.row(keys)?.values.get(i).copied().flatten()
    }
}

/// How a provision relates to its predecessor edition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Was {
    /// Not stated: the same number in the predecessor, if it has one.
    SameNumber,
    /// Renumbered from this canonical locator.
    Loc(String),
    /// New in this edition.
    New,
}

#[derive(Debug, Clone)]
pub struct Provision {
    pub kind: Kind,
    pub num: String,
    pub loc: String,
    pub title: String,
    pub verify: bool,
    /// Canonical locator of the parent; `None` is the edition root.
    pub parent: Option<String>,
    pub was: Was,
    pub change: Option<String>,
    pub note: Option<String>,
    pub formulas: Vec<FormulaDef>,
    pub lookups: Vec<LookupDef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolDef {
    pub var: String,
    pub text: String,
    pub quantity: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gone {
    pub loc: String,
    pub note: String,
}

#[derive(Debug, Clone)]
pub struct EditionDoc {
    pub id: String,
    pub key: String,
    pub title: String,
    pub supersedes: Option<String>,
    pub units: String,
    /// Says which part of the standard is modelled (`partial: ...`).
    pub scope: Option<String>,
    pub symbols: Vec<SymbolDef>,
    pub provisions: Vec<Provision>,
    pub gone: Vec<Gone>,
}

impl EditionDoc {
    pub fn provision(&self, loc: &str) -> Option<&Provision> {
        self.provisions.iter().find(|p| p.loc == loc)
    }

    pub fn symbol(&self, var: &str) -> Option<&SymbolDef> {
        self.symbols.iter().find(|s| s.var == var)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuantityDef {
    pub id: String,
    pub unit: String,
    pub name: String,
}

/// A jurisdiction's model code and the standard editions it adopts (D-CG14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    pub id: String,
    pub editions: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub editions: Vec<EditionDoc>,
    pub quantities: Vec<QuantityDef>,
    pub bundles: Vec<Bundle>,
}

/// The source files, in load order (predecessors first).
pub const SOURCES: &[(&str, &str)] = &[
    ("quantities.code", include_str!("../codes/quantities.code")),
    ("asce-7-16.code", include_str!("../codes/asce-7-16.code")),
    ("asce-7-22.code", include_str!("../codes/asce-7-22.code")),
    ("aci-318-19.code", include_str!("../codes/aci-318-19.code")),
    (
        "aisc-360-16.code",
        include_str!("../codes/aisc-360-16.code"),
    ),
    (
        "aisc-360-22.code",
        include_str!("../codes/aisc-360-22.code"),
    ),
    ("nds-2018.code", include_str!("../codes/nds-2018.code")),
    ("nds-2024.code", include_str!("../codes/nds-2024.code")),
    ("sdpws-2021.code", include_str!("../codes/sdpws-2021.code")),
    ("ibc-2021.code", include_str!("../codes/ibc-2021.code")),
    ("ibc-2024.code", include_str!("../codes/ibc-2024.code")),
    ("utah-ibc-2021.code", include_str!("../codes/utah-ibc-2021.code")),
    ("utah-ibc-2024.code", include_str!("../codes/utah-ibc-2024.code")),
    ("utah-irc-2024.code", include_str!("../codes/utah-irc-2024.code")),
    (
        "weyerhaeuser-tj-9020.code",
        include_str!("../codes/weyerhaeuser-tj-9020.code"),
    ),
    (
        "weyerhaeuser-esr-1153.code",
        include_str!("../codes/weyerhaeuser-esr-1153.code"),
    ),
    ("boise-esr-1040.code", include_str!("../codes/boise-esr-1040.code")),
    ("adoptions.code", include_str!("../codes/adoptions.code")),
];

/// The parsed library. Panics on a syntax error: the files ship with the
/// binary and `catalog_parses` keeps them valid.
pub fn catalog() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    C.get_or_init(|| parse_all(SOURCES).unwrap_or_else(|e| panic!("code library: {e}")))
}

pub fn parse_all(sources: &[(&str, &str)]) -> Result<Catalog, String> {
    let mut cat = Catalog::default();
    for (name, text) in sources {
        parse_file(&mut cat, text).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(cat)
}

/// Shorter numbers that could contain `num`: `22.5.5.1.b` → `22.5.5.1`,
/// `22.5.5`, `22.5`, `22`; `E3-2` → `E3`, `E`; `4.3A` → `4.3`, `4`.
pub fn ancestors(num: &str) -> Vec<String> {
    let is_sep = |c: char| !c.is_ascii_alphanumeric();
    let mut out = Vec::new();
    let mut s = num.trim_end_matches(is_sep).to_string();
    loop {
        let Some(last) = s.chars().last() else { break };
        let digit = last.is_ascii_digit();
        let cut = s
            .char_indices()
            .rev()
            .find(|(_, c)| is_sep(*c) || c.is_ascii_digit() != digit)
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        s = s[..cut].trim_end_matches(is_sep).to_string();
        if s.is_empty() {
            break;
        }
        out.push(s.clone());
    }
    out
}

fn parse_file(cat: &mut Catalog, text: &str) -> Result<(), String> {
    let mut ed: Option<EditionDoc> = None;
    // number → kind, for containers defined so far in this edition.
    let mut containers: HashMap<String, Kind> = HashMap::new();
    let mut chapter: Option<String> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split(" # ").next().unwrap_or("");
        let line = if line.trim_start().starts_with('#') {
            ""
        } else {
            line
        };
        if line.trim().is_empty() {
            continue;
        }
        let at = |m: String| format!("line {}: {m}", n + 1);
        let indented = line.starts_with(' ') || line.starts_with('\t');
        let line = line.trim();
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();

        if indented {
            let d = ed
                .as_mut()
                .ok_or_else(|| at("attribute outside an edition".into()))?;
            let p = d
                .provisions
                .last_mut()
                .ok_or_else(|| at("attribute before any provision".into()))?;
            attribute(p, word, rest).map_err(at)?;
            continue;
        }
        match word {
            "q" => {
                let parts: Vec<_> = rest.split('|').map(str::trim).collect();
                let [id, unit, name] = parts[..] else {
                    return Err(at("q id | unit | name".into()));
                };
                cat.quantities.push(QuantityDef {
                    id: id.into(),
                    unit: unit.into(),
                    name: name.into(),
                });
            }
            "adopt" => {
                let (id, eds) = rest
                    .split_once('=')
                    .ok_or_else(|| at("adopt BUNDLE = ED, ED".into()))?;
                cat.bundles.push(Bundle {
                    id: id.trim().into(),
                    editions: eds.split(',').map(|e| e.trim().to_string()).collect(),
                });
            }
            "edition" => {
                if let Some(d) = ed.take() {
                    cat.editions.push(d);
                }
                containers.clear();
                chapter = None;
                ed = Some(EditionDoc {
                    id: rest.into(),
                    key: String::new(),
                    title: String::new(),
                    supersedes: None,
                    units: "in-lb".into(),
                    scope: None,
                    symbols: Vec::new(),
                    provisions: Vec::new(),
                    gone: Vec::new(),
                });
            }
            "key" | "title" | "supersedes" | "units" | "scope" | "sym" | "gone" => {
                let d = ed
                    .as_mut()
                    .ok_or_else(|| at(format!("`{word}` outside an edition")))?;
                match word {
                    "key" => d.key = rest.into(),
                    "title" => d.title = rest.into(),
                    "supersedes" => d.supersedes = Some(rest.into()),
                    "units" => d.units = rest.into(),
                    "scope" => d.scope = Some(rest.into()),
                    "sym" => {
                        let parts: Vec<_> = rest.split_whitespace().collect();
                        let [var, text, quantity] = parts[..] else {
                            return Err(at("sym var printed quantity".into()));
                        };
                        if !expr::is_name(var) {
                            return Err(at(format!("`{var}` is not a variable name")));
                        }
                        d.symbols.push(SymbolDef {
                            var: var.into(),
                            text: text.into(),
                            quantity: quantity.into(),
                        });
                    }
                    _ => {
                        let (head, note) = rest.split_once('|').unwrap_or((rest, ""));
                        let (k, num) = head
                            .trim()
                            .split_once(' ')
                            .ok_or_else(|| at("gone KIND NUM | note".into()))?;
                        let kind =
                            Kind::from_word(k).ok_or_else(|| at(format!("unknown kind `{k}`")))?;
                        d.gone.push(Gone {
                            loc: kind.loc(num.trim()),
                            note: note.trim().into(),
                        });
                    }
                }
            }
            w => {
                let kind = Kind::from_word(w).ok_or_else(|| at(format!("unknown line `{w}`")))?;
                let d = ed
                    .as_mut()
                    .ok_or_else(|| at("provision outside an edition".into()))?;
                let (num, title) = rest
                    .split_once('|')
                    .ok_or_else(|| at("KIND NUM | title".into()))?;
                let num = num.trim().to_string();
                let mut title = title.trim().to_string();
                let verify = title.ends_with('?');
                if verify {
                    title = title.trim_end_matches('?').trim().to_string();
                }
                let parent = match kind {
                    Kind::Chapter | Kind::Appendix => None,
                    _ => {
                        let mut cands = if kind.is_container() {
                            Vec::new()
                        } else {
                            vec![num.clone()]
                        };
                        cands.extend(ancestors(&num));
                        cands
                            .into_iter()
                            .find_map(|c| containers.get(&c).map(|k| k.loc(&c)))
                            .or_else(|| chapter.clone())
                    }
                };
                if kind.is_container() {
                    containers.insert(num.clone(), kind);
                }
                if matches!(kind, Kind::Chapter | Kind::Appendix) {
                    chapter = Some(kind.loc(&num));
                }
                d.provisions.push(Provision {
                    kind,
                    loc: kind.loc(&num),
                    num,
                    title,
                    verify,
                    parent,
                    was: Was::SameNumber,
                    change: None,
                    note: None,
                    formulas: Vec::new(),
                    lookups: Vec::new(),
                });
            }
        }
    }
    if let Some(d) = ed.take() {
        cat.editions.push(d);
    }
    Ok(())
}

/// Parse `kind num` or a bare canonical locator.
fn parse_loc(s: &str) -> String {
    let s = s.trim();
    if let Some((k, n)) = s.split_once(' ')
        && let Some(kind) = Kind::from_word(k)
    {
        return kind.loc(n.trim());
    }
    s.to_string()
}

fn number(s: &str) -> Result<(Option<f64>, bool), String> {
    if s == "-" {
        return Ok((None, false));
    }
    let verify = s.ends_with('?');
    let t = s.trim_end_matches('?');
    t.parse::<f64>()
        .map(|v| (Some(v), verify))
        .map_err(|_| format!("bad number `{s}`"))
}

fn attribute(p: &mut Provision, word: &str, rest: &str) -> Result<(), String> {
    match word {
        "expr" => {
            let (src, flag) = match rest.strip_suffix("!ip") {
                Some(s) => (s.trim(), Some("in-lb".to_string())),
                None => (rest, None),
            };
            let formula = Formula::parse(src)?;
            p.formulas.push(FormulaDef {
                src: src.into(),
                formula,
                goldens: Vec::new(),
                unit_system: flag,
            });
        }
        "golden" => {
            let f = p.formulas.last_mut().ok_or("golden before expr")?;
            let (ins, out) = rest
                .split_once("->")
                .ok_or("golden a=1 b=2 -> out=3 [~tol]")?;
            let mut inputs = Vec::new();
            for kv in ins.split_whitespace() {
                let (k, v) = kv
                    .split_once('=')
                    .ok_or_else(|| format!("bad golden input `{kv}`"))?;
                inputs.push((
                    k.to_string(),
                    v.parse::<f64>().map_err(|_| format!("bad number `{v}`"))?,
                ));
            }
            let mut out = out.split_whitespace();
            let o = out.next().ok_or("golden output missing")?;
            let (name, v) = o.split_once('=').ok_or("golden output out=value")?;
            if name != f.formula.output {
                return Err(format!(
                    "golden output `{name}` is not `{}`",
                    f.formula.output
                ));
            }
            let tol = match out.next() {
                Some(t) => t
                    .trim_start_matches('~')
                    .parse()
                    .map_err(|_| format!("bad tolerance `{t}`"))?,
                None => 1e-3,
            };
            f.goldens.push(Golden {
                inputs,
                output: v.parse().map_err(|_| format!("bad number `{v}`"))?,
                tol,
            });
        }
        "lookup" => {
            let (axes, outs) = rest.split_once("->").ok_or("lookup axis.. -> out..")?;
            p.lookups.push(LookupDef {
                axes: axes.split_whitespace().map(String::from).collect(),
                outputs: outs.split_whitespace().map(String::from).collect(),
                rows: Vec::new(),
            });
        }
        "row" => {
            let l = p.lookups.last_mut().ok_or("row before lookup")?;
            let (keys, vals) = rest.split_once('|').ok_or("row keys | values")?;
            let keys: Vec<String> = keys.split_whitespace().map(String::from).collect();
            if keys.len() != l.axes.len() {
                return Err(format!(
                    "row `{rest}` has {} keys, lookup has {} axes",
                    keys.len(),
                    l.axes.len()
                ));
            }
            let mut values = Vec::new();
            let mut verify = false;
            for v in vals.split_whitespace() {
                let (x, q) = number(v)?;
                values.push(x);
                verify |= q;
            }
            if values.len() != l.outputs.len() {
                return Err(format!(
                    "row `{rest}` has {} values, lookup has {} outputs",
                    values.len(),
                    l.outputs.len()
                ));
            }
            l.rows.push(Row {
                keys,
                values,
                verify,
            });
        }
        "was" => {
            p.was = if rest == "none" {
                Was::New
            } else {
                Was::Loc(parse_loc(rest))
            };
        }
        "change" => p.change = Some(rest.into()),
        "note" => p.note = Some(rest.into()),
        w => return Err(format!("unknown attribute `{w}`")),
    }
    Ok(())
}

/// What [`Catalog::report`] found. Empty means consistent.
#[derive(Debug, Default, PartialEq)]
pub struct CatalogReport {
    pub duplicate_provisions: Vec<String>,
    pub duplicate_symbols: Vec<String>,
    pub unknown_quantity: Vec<String>,
    /// Formula or lookup variables with no `sym` in their edition.
    pub undeclared_vars: Vec<String>,
    pub failed_goldens: Vec<String>,
    /// `was` naming a predecessor locator that is not in the predecessor.
    pub dangling_was: Vec<String>,
    pub unknown_editions: Vec<String>,
    pub missing_key: Vec<String>,
}

impl CatalogReport {
    pub fn is_clean(&self) -> bool {
        *self == CatalogReport::default()
    }
}

impl Catalog {
    pub fn edition(&self, id: &str) -> Option<&EditionDoc> {
        self.editions.iter().find(|e| e.id == id)
    }

    pub fn edition_by_key(&self, key: &str) -> Option<&EditionDoc> {
        self.editions
            .iter()
            .find(|e| e.key.eq_ignore_ascii_case(key))
    }

    pub fn bundle(&self, id: &str) -> Option<&Bundle> {
        self.bundles.iter().find(|b| b.id == id)
    }

    /// Every quantity id known: the Rust seed library plus `quantities.code`.
    pub fn quantity_ids(&self) -> HashSet<String> {
        crate::LIBRARY
            .quantities
            .iter()
            .map(|q| q.id.to_string())
            .chain(self.quantities.iter().map(|q| q.id.clone()))
            .collect()
    }

    pub fn report(&self) -> CatalogReport {
        let mut r = CatalogReport::default();
        let quantities = self.quantity_ids();
        let mut seen_q = HashSet::new();
        for q in crate::LIBRARY
            .quantities
            .iter()
            .map(|q| q.id)
            .chain(self.quantities.iter().map(|q| q.id.as_str()))
        {
            if !seen_q.insert(q) {
                r.duplicate_symbols.push(format!("quantity {q}"));
            }
            if let Some(def) = self.quantities.iter().find(|d| d.id == q)
                && ses_calc::units::dim_of(&def.unit).is_none()
            {
                r.unknown_quantity
                    .push(format!("{q}: unit `{}` has no dimension", def.unit));
            }
        }
        let ids: HashSet<&str> = self.editions.iter().map(|e| e.id.as_str()).collect();
        for e in &self.editions {
            if e.key.is_empty() {
                r.missing_key.push(e.id.clone());
            }
            if let Some(p) = &e.supersedes
                && !ids.contains(p.as_str())
            {
                r.unknown_editions.push(format!("{} supersedes {p}", e.id));
            }
            let mut locs = HashSet::new();
            for p in &e.provisions {
                if !locs.insert(&p.loc) {
                    r.duplicate_provisions.push(format!("{}/{}", e.id, p.loc));
                }
            }
            let mut vars = HashSet::new();
            // Printed symbols are unique per edition (the Rust seed's too);
            // a file symbol may alias a seed symbol of the same quantity.
            let mut printed: HashMap<&str, &str> = crate::LIBRARY
                .symbols
                .iter()
                .filter(|s| s.edition == e.id)
                .map(|s| (s.text, s.denotes))
                .collect();
            let seeded: HashSet<&str> = printed.keys().copied().collect();
            let mut file_printed = HashSet::new();
            for s in &e.symbols {
                if !vars.insert(&s.var) {
                    r.duplicate_symbols.push(format!("{}/{}", e.id, s.var));
                }
                let clash = match printed.get(s.text.as_str()) {
                    Some(q) => *q != s.quantity || !seeded.contains(s.text.as_str()),
                    None => false,
                };
                if clash || !file_printed.insert(s.text.as_str()) {
                    r.duplicate_symbols
                        .push(format!("{}/{} printed {}", e.id, s.var, s.text));
                }
                printed
                    .entry(s.text.as_str())
                    .or_insert(s.quantity.as_str());
                if !quantities.contains(&s.quantity) {
                    r.unknown_quantity
                        .push(format!("{}/{} -> {}", e.id, s.var, s.quantity));
                }
            }
            let pred = e.supersedes.as_deref().and_then(|p| self.edition(p));
            for p in &e.provisions {
                let at = format!("{}/{}", e.id, p.loc);
                for f in &p.formulas {
                    let mut used: BTreeSet<String> = f.formula.inputs();
                    used.insert(f.formula.output.clone());
                    for v in used {
                        if e.symbol(&v).is_none() {
                            r.undeclared_vars.push(format!("{at}: {v}"));
                        }
                    }
                    for g in &f.goldens {
                        let vars: HashMap<String, f64> = g.inputs.iter().cloned().collect();
                        match f.formula.expr.eval(&vars) {
                            Ok(v) if close(v, g.output, g.tol) => {}
                            Ok(v) => r
                                .failed_goldens
                                .push(format!("{at}: {} gave {v}, golden {}", f.src, g.output)),
                            Err(m) => r.failed_goldens.push(format!("{at}: {m}")),
                        }
                    }
                }
                for l in &p.lookups {
                    for v in &l.outputs {
                        if e.symbol(v).is_none() {
                            r.undeclared_vars.push(format!("{at}: {v}"));
                        }
                    }
                }
                if let (Was::Loc(old), Some(pred)) = (&p.was, pred)
                    && pred.provision(old).is_none()
                {
                    r.dangling_was.push(format!("{at} was {old}"));
                }
            }
            if let Some(pred) = pred {
                for g in &e.gone {
                    if pred.provision(&g.loc).is_none() {
                        r.dangling_was.push(format!("{} gone {}", e.id, g.loc));
                    }
                }
            }
        }
        for b in &self.bundles {
            for ed in &b.editions {
                if !ids.contains(ed.as_str()) {
                    r.unknown_editions.push(format!("{} adopts {ed}", b.id));
                }
            }
        }
        r
    }
}

pub fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1e-9)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancestors_trim_one_part_at_a_time() {
        assert_eq!(
            ancestors("22.5.5.1.b"),
            ["22.5.5.1", "22.5.5", "22.5", "22"]
        );
        assert_eq!(ancestors("E3-2"), ["E3", "E"]);
        assert_eq!(ancestors("4.3A"), ["4.3", "4"]);
        assert_eq!(ancestors("B4.1a"), ["B4.1", "B4", "B"]);
        assert_eq!(
            ancestors("11.8.1.1(b)"),
            ["11.8.1.1", "11.8.1", "11.8", "11"]
        );
        assert_eq!(ancestors("1806.2"), ["1806"]);
    }

    #[test]
    fn a_small_file_parses_with_parents_and_goldens() {
        let src = "\
edition X 1
key x-1
sym a a concrete.fc
sym b b concrete.fc
ch 7 | Chapter
sec 7.3 | Section
eq 7.3-1 | Equation ?
  expr b = 2*a
  golden a=2 -> b=4
tab 7.3-1 | Table
  lookup k -> a
  row K1 | 1.5?
sec 7.3.4 | Deep
  was 7.3.3
";
        let cat = parse_all(&[("x", src)]).unwrap();
        let e = &cat.editions[0];
        assert_eq!(
            e.provision("Eq. 7.3-1").unwrap().parent.as_deref(),
            Some("7.3")
        );
        assert!(e.provision("Eq. 7.3-1").unwrap().verify);
        assert_eq!(e.provision("7.3.4").unwrap().parent.as_deref(), Some("7.3"));
        assert_eq!(e.provision("7.3.4").unwrap().was, Was::Loc("7.3.3".into()));
        let l = &e.provision("Table 7.3-1").unwrap().lookups[0];
        assert_eq!(l.value(&["k1"], "a"), Some(1.5));
        assert!(l.rows[0].verify);
        assert!(cat.report().failed_goldens.is_empty());
    }

    #[test]
    fn catalog_parses() {
        let _ = catalog();
    }

    #[test]
    fn catalog_is_consistent() {
        let r = catalog().report();
        assert!(r.is_clean(), "{r:#?}");
    }
}
