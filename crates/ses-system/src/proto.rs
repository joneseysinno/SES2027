//! Prototypes: reusable subgraphs, and the things made from them.
//!
//! A prototype is a small graph kept in a library: named values (params),
//! the places where other things may meet it (ports), rules that make its
//! members (generators), roles that name its checks, notes, and other
//! prototypes it holds (uses). A connection is a prototype that also
//! `joins` two or more port kinds: it is the physical edge between the
//! things it joins, with parts of its own.
//!
//! A prototype may derive from another (`from`). It then holds only what
//! it changes; everything else is read from its parent, and so on up.
//! A thing made from a prototype (an instance) holds only its own values
//! (overrides). Reading a value walks: the instance, the prototype, its
//! parent, up to the first prototype that names it.
//!
//! Nothing here touches storage. `ses-system-store` writes prototypes as
//! nodes and every link above as an edge. The app knows no domain: kinds,
//! port kinds and prototypes are library data.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_units::{Length, System};

use crate::formula;
use crate::kind::{KindRef, Library};
use crate::layout::{ALONG, HOST_SIZES, Lay, Side};
use crate::level::Level;
use crate::spec::Role;

/// Names a prototype by its path (`group/name`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProtoRef(String);

impl ProtoRef {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ProtoRef {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl std::fmt::Display for ProtoRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A named value as typed: a length (`9'-1 1/8"`), a number (`3`), a word
/// (`2x6`), or a formula over the other values (`= height - 4 1/2"`,
/// lengths in inches).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub text: String,
}

/// Where something may meet this prototype. `kind` is a port kind from a
/// kind library (port kinds have is-a like any kind). `at` says where on
/// the body it is (a face, a line, a feature), in the library's words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortDef {
    pub name: String,
    pub kind: KindRef,
    pub at: String,
    /// Quantities that pass through it (`force`, `shear`).
    pub carries: Vec<String>,
}

/// How a generator lays out what it makes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rule {
    /// One of it.
    Once,
    /// One every `every` (a value name or formula) along `along`.
    Repeat { along: String, every: String },
    /// One running the whole length of `along`.
    Run { along: String },
    /// One at each `feature` (each opening, each end).
    AtEach { feature: String },
}

impl Rule {
    /// Reads `once`, `repeat along <path> every <value>`, `run along
    /// <path>`, `at each <feature>`.
    pub fn parse(text: &str) -> Result<Rule, String> {
        let words: Vec<&str> = text.split_whitespace().collect();
        match words.as_slice() {
            ["once"] => Ok(Rule::Once),
            ["repeat", "along", along, "every", every @ ..] if !every.is_empty() => {
                Ok(Rule::Repeat {
                    along: (*along).to_string(),
                    every: every.join(" "),
                })
            }
            ["run", "along", along] => Ok(Rule::Run {
                along: (*along).to_string(),
            }),
            ["at", "each", feature] => Ok(Rule::AtEach {
                feature: (*feature).to_string(),
            }),
            _ => Err(format!(
                "\"{text}\" is not a rule (once | repeat along <path> every <value> | run along <path> | at each <feature>)"
            )),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Rule::Once => "once".into(),
            Rule::Repeat { along, every } => format!("repeat along {along} every {every}"),
            Rule::Run { along } => format!("run along {along}"),
            Rule::AtEach { feature } => format!("at each {feature}"),
        }
    }
}

/// Makes the members that play `role` (a `$name`), of `kind`, by `rule`.
/// The members are not stored: they are worked out when drawn, checked or
/// split out (a split one becomes an override).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Generator {
    pub name: String,
    pub role: String,
    pub kind: KindRef,
    pub rule: Rule,
    /// What it is made of (`size`), a value's name or a size as typed.
    pub size: String,
    /// Which way each member runs in its host (`up`, `across`, `along`);
    /// empty for the rule's usual way (a repeat stands up, a run lies along).
    pub runs: String,
    /// The section lies on its wide face (`flat`): its width and depth
    /// swap, as a plate lies under studs.
    #[serde(default)]
    pub flat: bool,
    /// Where the first member starts, off the host's origin: an axis word
    /// and a value or formula (`at up plate`, `at up height - 2 * plate`),
    /// several joined by `;` (one per axis, ADR 0098). Empty: at the
    /// origin.
    #[serde(default)]
    pub at: String,
    /// Each member's length as a value or formula (`length stud_height`).
    /// Empty: the host's size the way it runs.
    #[serde(default)]
    pub length: String,
    /// The member's own cross-section as two values or formulas, width by
    /// depth (`section core by height`), for a member no catalog size
    /// names. Empty: from `size` (ADR 0098).
    #[serde(default)]
    pub section: String,
    /// A member that does not run square to its host goes from `starts` to
    /// `ends`, each an axis word and a formula, several joined by `;`
    /// (`across 0 - eave; up heel`, ADR 0188). An axis left out is where the
    /// row is. The formulas may use `here`, how far along its row it is.
    #[serde(default)]
    pub starts: String,
    #[serde(default)]
    pub ends: String,
    /// Which side of that line it lies.
    #[serde(default)]
    pub side: Side,
    /// Its ends are cut upright.
    #[serde(default)]
    pub plumb: bool,
    /// It is only made while its end is past its start, the way it runs.
    #[serde(default)]
    pub one_way: bool,
}

impl Generator {
    /// The words a file and a stored pattern say `side`, `plumb` and
    /// `one_way` with.
    pub fn lies(&self) -> String {
        let side = match self.side {
            Side::On => "",
            Side::Above => "above",
            Side::Below => "below",
        };
        [side, if self.plumb { "plumb" } else { "" }, if self.one_way { "one-way" } else { "" }]
            .into_iter()
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn set_lies(&mut self, text: &str) -> Result<(), String> {
        (self.side, self.plumb, self.one_way) = (Side::On, false, false);
        for w in text.split_whitespace() {
            match w {
                "on" => self.side = Side::On,
                "above" => self.side = Side::Above,
                "below" => self.side = Side::Below,
                "plumb" => self.plumb = true,
                "one-way" => self.one_way = true,
                _ => return Err(format!("lies takes on, above or below its line, plumb and one-way, not {w}")),
            }
        }
        Ok(())
    }

    /// Whether `text` names an end of a sloped member: axis words, each with
    /// a formula that reads.
    pub fn check_end(text: &str) -> Result<(), String> {
        crate::layout::end_of(text).map(|_| ())
    }
}

/// A prototype held inside another, under `name` (a `$name`), with values
/// of its own (`set`, keyed by the inner prototype's value names). An
/// inner connection names which outer ports or parts it joins in `ends`
/// (`$join` to `$other` or `$other.port`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Use {
    pub name: String,
    pub proto: ProtoRef,
    pub set: BTreeMap<String, String>,
    pub ends: BTreeMap<String, String>,
}

/// One end of a connection: a role (`$name`) and the port kind it takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Join {
    pub role: String,
    pub port: KindRef,
}

/// A prototype. Lists hold only what this prototype says itself; a
/// derived one holds only what it changes ([`Protos::resolve`] merges).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prototype {
    pub id: ProtoRef,
    pub name: String,
    /// Empty in a derived prototype that keeps its parent's kind.
    pub kind: Option<KindRef>,
    pub level: Option<Level>,
    /// The prototype this one derives from.
    pub from: Option<ProtoRef>,
    /// The gesture that draws one (`path`, `polygon`, `line`, `point`,
    /// `ports`). Read by the drawing tools, opaque here.
    pub draw_by: Option<String>,
    pub params: Vec<Param>,
    pub ports: Vec<PortDef>,
    pub gens: Vec<Generator>,
    pub uses: Vec<Use>,
    pub joins: Vec<Join>,
    pub roles: Vec<Role>,
    pub notes: Vec<String>,
    /// Where it came from (a code section, an office standard, a person).
    pub source: String,
    /// False until an engineer checks it.
    pub checked: bool,
}

impl Prototype {
    pub fn new(id: impl Into<ProtoRef>) -> Self {
        Self {
            id: id.into(),
            name: String::new(),
            kind: None,
            level: None,
            from: None,
            draw_by: None,
            params: Vec::new(),
            ports: Vec::new(),
            gens: Vec::new(),
            uses: Vec::new(),
            joins: Vec::new(),
            roles: Vec::new(),
            notes: Vec::new(),
            source: String::new(),
            checked: false,
        }
    }

    /// A variation of `parent` that holds only `values`: what a person
    /// tweaked on a project and saved to the library.
    pub fn variation(
        id: impl Into<ProtoRef>,
        name: impl Into<String>,
        parent: &ProtoRef,
        values: &BTreeMap<String, String>,
    ) -> Self {
        let mut p = Self::new(id);
        p.name = name.into();
        p.from = Some(parent.clone());
        p.params = values
            .iter()
            .map(|(name, text)| Param {
                name: name.clone(),
                text: text.clone(),
            })
            .collect();
        p
    }
}

/// An item of a resolved prototype, with the prototype that said it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said<T> {
    pub item: T,
    pub by: ProtoRef,
}

/// A prototype with everything it inherits, nearest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub id: ProtoRef,
    pub name: String,
    pub kind: KindRef,
    pub level: Option<Level>,
    pub draw_by: Option<String>,
    /// This prototype, then its parent, and so on.
    pub chain: Vec<ProtoRef>,
    pub params: Vec<Said<Param>>,
    pub ports: Vec<Said<PortDef>>,
    pub gens: Vec<Said<Generator>>,
    pub uses: Vec<Said<Use>>,
    pub joins: Vec<Said<Join>>,
    pub roles: Vec<Said<Role>>,
    pub notes: Vec<Said<String>>,
    /// Every prototype in the chain is checked.
    pub checked: bool,
}

impl Resolved {
    /// A connection joins two or more ports.
    pub fn is_connection(&self) -> bool {
        self.joins.len() >= 2
    }

    pub fn param(&self, name: &str) -> Option<&Said<Param>> {
        self.params.iter().find(|p| p.item.name == name)
    }

    pub fn port(&self, name: &str) -> Option<&PortDef> {
        self.ports
            .iter()
            .find(|p| p.item.name == name)
            .map(|p| &p.item)
    }

    pub fn join(&self, role: &str) -> Option<&Join> {
        self.joins
            .iter()
            .find(|j| j.item.role == role)
            .map(|j| &j.item)
    }
}

/// Where a value came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Set on this thing (an override).
    Here,
    /// Said by this prototype (the thing's own or one it derives from).
    Proto(ProtoRef),
}

/// What a value is worth once read.
#[derive(Clone, Debug, PartialEq)]
pub enum Worth {
    Length(Length),
    Number(f64),
    Word(String),
    /// A formula's result, in inches when it uses lengths.
    Formula(f64),
    /// A formula that could not be worked out, and why.
    Bad(String),
}

/// One value of a thing (or a prototype), as typed, where from, and worth.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueOf {
    pub name: String,
    pub text: String,
    pub source: Source,
    pub worth: Worth,
}

impl ValueOf {
    /// The value in inches (a length or formula) or as a number.
    pub fn number(&self) -> Option<f64> {
        match &self.worth {
            Worth::Length(l) => Some(l.to_in_f64()),
            Worth::Number(n) | Worth::Formula(n) => Some(*n),
            _ => None,
        }
    }
}

/// Reads typed text without its formula: a length, a number or a word.
pub fn read_text(text: &str) -> Worth {
    let t = text.trim();
    if let Ok(n) = t.parse::<f64>() {
        return Worth::Number(n);
    }
    let unit = t.contains(['\'', '"', '\u{2032}', '\u{2033}'])
        || [" ft", "ft", "in", "mm", "cm", "m"]
            .iter()
            .any(|u| t.ends_with(u) && t[..t.len() - u.len()].trim().parse::<f64>().is_ok());
    if unit && let Ok(l) = ses_units::parse(t, System::Imperial) {
        return Worth::Length(l);
    }
    Worth::Word(t.to_string())
}

/// Every prototype a library holds, by id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Protos {
    pub protos: BTreeMap<ProtoRef, Prototype>,
}

impl Protos {
    pub fn new(list: impl IntoIterator<Item = Prototype>) -> Result<Self, String> {
        let mut protos = BTreeMap::new();
        for p in list {
            if protos.contains_key(&p.id) {
                return Err(format!("prototype {} is defined twice", p.id));
            }
            protos.insert(p.id.clone(), p);
        }
        Ok(Self { protos })
    }

    pub fn get(&self, id: &ProtoRef) -> Option<&Prototype> {
        self.protos.get(id)
    }

    /// `id`, its parent, and so on. Refuses a missing parent or a circle.
    pub fn chain(&self, id: &ProtoRef) -> Result<Vec<&Prototype>, String> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut at = Some(id.clone());
        while let Some(cur) = at {
            if !seen.insert(cur.clone()) {
                return Err(format!("{id} derives from itself through {cur}"));
            }
            let p = self
                .get(&cur)
                .ok_or_else(|| format!("no prototype {cur} (in the chain of {id})"))?;
            out.push(p);
            at = p.from.clone();
        }
        Ok(out)
    }

    /// Merge `id` with what it inherits. By name, the nearest wins: a
    /// derived prototype's value, port, generator, use, join or role
    /// replaces its parent's of the same name. Notes add up.
    pub fn resolve(&self, id: &ProtoRef) -> Result<Resolved, String> {
        let chain = self.chain(id)?;
        let kind = chain
            .iter()
            .find_map(|p| p.kind.clone())
            .ok_or_else(|| format!("{id} has no kind in its chain"))?;
        fn merge<T: Clone>(
            chain: &[&Prototype],
            list: impl Fn(&Prototype) -> &Vec<T>,
            key: impl Fn(&T) -> String,
        ) -> Vec<Said<T>> {
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            for p in chain {
                for item in list(p) {
                    if seen.insert(key(item)) {
                        out.push(Said {
                            item: item.clone(),
                            by: p.id.clone(),
                        });
                    }
                }
            }
            out
        }
        let mut notes = Vec::new();
        for p in chain.iter().rev() {
            for n in &p.notes {
                notes.push(Said {
                    item: n.clone(),
                    by: p.id.clone(),
                });
            }
        }
        Ok(Resolved {
            id: id.clone(),
            name: chain
                .iter()
                .map(|p| p.name.as_str())
                .find(|n| !n.is_empty())
                .unwrap_or(id.as_str())
                .to_string(),
            kind,
            level: chain.iter().find_map(|p| p.level),
            draw_by: chain.iter().find_map(|p| p.draw_by.clone()),
            chain: chain.iter().map(|p| p.id.clone()).collect(),
            params: merge(&chain, |p| &p.params, |x| x.name.clone()),
            ports: merge(&chain, |p| &p.ports, |x| x.name.clone()),
            gens: merge(&chain, |p| &p.gens, |x| x.name.clone()),
            uses: merge(&chain, |p| &p.uses, |x| x.name.clone()),
            joins: merge(&chain, |p| &p.joins, |x| x.role.clone()),
            roles: merge(&chain, |p| &p.roles, |x| x.name.clone()),
            notes,
            checked: chain.iter().all(|p| p.checked),
        })
    }

    /// Prototypes that derive from `id` directly.
    pub fn variants_of(&self, id: &ProtoRef) -> Vec<&Prototype> {
        self.protos
            .values()
            .filter(|p| p.from.as_ref() == Some(id))
            .collect()
    }

    /// Connections that can join a port of kind `a` to one of kind `b`,
    /// either way round. A join takes a port whose kind is (or descends
    /// from) the join's port kind. Answers the connection and which of its
    /// roles takes `a` and which `b`.
    pub fn connections_for(
        &self,
        kinds: &Library,
        a: &KindRef,
        b: &KindRef,
    ) -> Vec<(ProtoRef, String, String)> {
        // Each two-ended connection is a reaction rule (ADR 0102); the two
        // ports are a tiny bigraph joined by a `meets` link, a first.
        use crate::bigraph::{controls, links, rule_of};
        let mut g = ses_bigraph::Bigraph::new();
        let pa = g.add(ses_bigraph::Node::new("a", controls::PORT, "a").sort(a.as_str()), None);
        let pb = g.add(ses_bigraph::Node::new("b", controls::PORT, "b").sort(b.as_str()), None);
        g.link(ses_bigraph::Link::new(links::MEETS).at(pa, "").at(pb, ""));
        let is_a = |x: &str, y: &str| kinds.is_a(&KindRef::new(x), &KindRef::new(y));
        let mut out = Vec::new();
        for id in self.protos.keys() {
            let Ok(r) = self.resolve(id) else { continue };
            let Some(rule) = rule_of(&r) else { continue };
            if let Some(m) = rule.matches(&g, &is_a).first() {
                let (ra, rb) = if m.ends[0] == pa {
                    (rule.ends[0].role.clone(), rule.ends[1].role.clone())
                } else {
                    (rule.ends[1].role.clone(), rule.ends[0].role.clone())
                };
                out.push((id.clone(), ra, rb));
            }
        }
        out
    }

    /// Check every prototype against `kinds`: parents exist, no circles,
    /// kinds and port kinds are known, uses name known prototypes, roles
    /// and generators name known kinds, rules read, a used prototype does
    /// not hold the one using it.
    pub fn check(&self, kinds: &Library) -> Result<(), String> {
        let known = |k: &KindRef| kinds.get(k).is_some();
        for id in self.protos.keys() {
            let r = self.resolve(id)?;
            if !known(&r.kind) {
                return Err(format!("{id}: unknown kind {}", r.kind));
            }
            for p in &r.ports {
                if !known(&p.item.kind) {
                    return Err(format!(
                        "{id}: port {} has unknown kind {}",
                        p.item.name, p.item.kind
                    ));
                }
            }
            for j in &r.joins {
                if !known(&j.item.port) {
                    return Err(format!(
                        "{id}: join {} has unknown port kind {}",
                        j.item.role, j.item.port
                    ));
                }
            }
            for g in &r.gens {
                if !known(&g.item.kind) {
                    return Err(format!(
                        "{id}: generator {} has unknown kind {}",
                        g.item.name, g.item.kind
                    ));
                }
            }
            for role in &r.roles {
                if !known(&role.item.kind) {
                    return Err(format!(
                        "{id}: role {} has unknown kind {}",
                        role.item.name, role.item.kind
                    ));
                }
            }
            for u in &r.uses {
                let inner = self
                    .resolve(&u.item.proto)
                    .map_err(|e| format!("{id}: use {}: {e}", u.item.name))?;
                for (name, text) in &u.item.set {
                    if let Some(outer) = text.strip_prefix("from ")
                        && r.param(outer.trim()).is_none()
                    {
                        return Err(format!(
                            "{id}: use {} takes {name} from {outer}, which {id} does not have",
                            u.item.name
                        ));
                    }
                    if inner.param(name).is_none() {
                        return Err(format!(
                            "{id}: use {} sets {name}, which {} does not have",
                            u.item.name, u.item.proto
                        ));
                    }
                }
                for role in u.item.ends.keys() {
                    if inner.join(role).is_none() {
                        return Err(format!(
                            "{id}: use {} joins {role}, which {} does not have",
                            u.item.name, u.item.proto
                        ));
                    }
                }
            }
            self.holds_itself(id, id, &mut BTreeSet::new())?;
        }
        Ok(())
    }

    fn holds_itself(
        &self,
        root: &ProtoRef,
        at: &ProtoRef,
        seen: &mut BTreeSet<ProtoRef>,
    ) -> Result<(), String> {
        if !seen.insert(at.clone()) {
            return Ok(());
        }
        let r = self.resolve(at)?;
        for u in &r.uses {
            if &u.item.proto == root || self.chain(&u.item.proto)?.iter().any(|p| &p.id == root) {
                return Err(format!("{root} holds itself through {at}"));
            }
            self.holds_itself(root, &u.item.proto, seen)?;
        }
        Ok(())
    }

    /// The values of a thing made from `id` with `overrides`, in the
    /// prototype's order, each with where it came from and what it is
    /// worth. Formulas see every other value (lengths in inches); a
    /// circle among formulas is reported on each value in it. An override
    /// with no value of that name in the prototype is refused.
    pub fn values(
        &self,
        id: &ProtoRef,
        overrides: &BTreeMap<String, String>,
    ) -> Result<Vec<ValueOf>, String> {
        let r = self.resolve(id)?;
        for name in overrides.keys() {
            if r.param(name).is_none() {
                return Err(format!("{id} has no value {name}"));
            }
        }
        Ok(values_of(&r, overrides))
    }
}

/// The values a held prototype (`use_`) gets inside its holder: what the
/// use sets, where `from <name>` takes the holder's value of that name
/// (so a variation that changes the holder's value changes the inner one).
pub fn inner_overrides(outer: &[ValueOf], use_: &Use) -> BTreeMap<String, String> {
    use_.set
        .iter()
        .map(|(name, text)| {
            let text = match text.strip_prefix("from ") {
                Some(from) => outer
                    .iter()
                    .find(|v| v.name == from.trim())
                    .map(|v| v.text.clone())
                    .unwrap_or_else(|| text.clone()),
                None => text.clone(),
            };
            (name.clone(), text)
        })
        .collect()
}

/// [`Protos::values`] for an already resolved prototype.
pub fn values_of(r: &Resolved, overrides: &BTreeMap<String, String>) -> Vec<ValueOf> {
    values_in(r, overrides, None)
}

/// [`values_of`] inside a host this big: a value may then be a formula over
/// `host_length` and `host_width` (a height that follows from a span,
/// ADR 0188). `host_height` is left out, because a height is what such a
/// value sets.
pub fn values_in(
    r: &Resolved,
    overrides: &BTreeMap<String, String>,
    host: Option<[Length; 3]>,
) -> Vec<ValueOf> {
    let typed: Vec<(String, String, Source)> = r
        .params
        .iter()
        .map(|p| match overrides.get(&p.item.name) {
            Some(t) => (p.item.name.clone(), t.clone(), Source::Here),
            None => (
                p.item.name.clone(),
                p.item.text.clone(),
                Source::Proto(p.by.clone()),
            ),
        })
        .collect();
    let mut env = formula::Env::new();
    if let Some(host) = host {
        let along = typed.iter().find(|t| t.0 == ALONG).map(|t| t.1.as_str());
        let own = Lay::read(along, host).sizes(host);
        for (name, size) in HOST_SIZES.iter().zip(own).take(2) {
            env.insert((*name).to_string(), size.to_in_f64());
        }
    }
    let mut worth: BTreeMap<String, Worth> = BTreeMap::new();
    for (name, text, _) in &typed {
        if !text.trim_start().starts_with('=') {
            let w = read_text(text);
            match &w {
                Worth::Length(l) => {
                    env.insert(name.clone(), l.to_in_f64());
                }
                Worth::Number(n) => {
                    env.insert(name.clone(), *n);
                }
                _ => {}
            }
            worth.insert(name.clone(), w);
        }
    }
    // Formulas in passes: each pass works out those whose names are known.
    let mut left: Vec<&(String, String, Source)> = typed
        .iter()
        .filter(|(_, t, _)| t.trim_start().starts_with('='))
        .collect();
    loop {
        let before = left.len();
        left.retain(|(name, text, _)| {
            let src = text.trim_start()[1..].trim();
            match formula::Expr::parse(src) {
                Err(e) => {
                    worth.insert(name.clone(), Worth::Bad(e));
                    false
                }
                Ok(expr) => {
                    let mut names = Vec::new();
                    expr.names_into(&mut names);
                    let waiting = names.iter().any(|n| {
                        !env.contains_key(n)
                            && typed
                                .iter()
                                .any(|(m, t, _)| m == n && t.trim_start().starts_with('='))
                    });
                    if waiting {
                        return true;
                    }
                    match expr.eval(&env) {
                        Ok(v) if v.is_finite() => {
                            env.insert(name.clone(), v);
                            worth.insert(name.clone(), Worth::Formula(v));
                        }
                        Ok(_) => {
                            worth.insert(
                                name.clone(),
                                Worth::Bad(format!("{src} is not a finite number")),
                            );
                        }
                        Err(e) => {
                            worth.insert(name.clone(), Worth::Bad(e));
                        }
                    }
                    false
                }
            }
        });
        if left.is_empty() || left.len() == before {
            break;
        }
    }
    for (name, _, _) in left {
        worth.insert(
            name.clone(),
            Worth::Bad("its formula goes round in a circle".into()),
        );
    }
    typed
        .into_iter()
        .map(|(name, text, source)| ValueOf {
            worth: worth.remove(&name).unwrap_or(Worth::Word(String::new())),
            name,
            text,
            source,
        })
        .collect()
}
