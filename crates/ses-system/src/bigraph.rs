//! A prototype as a bigraph (ADR 0102).
//!
//! The place graph is what is inside what: the prototype holds its
//! values, ports, patterns (generators: a row of alike members stays one
//! node until one is split out), roles, joins and the prototypes it
//! holds, each of those nested with its own insides. The link graph is
//! what joins what: a port or a pattern `is` its kind and a join `takes`
//! a port kind (open names `kind:<id>`: the outer interface a model binds),
//! a formula `reads` the values it names, a held prototype's set values
//! `set` its values. A connection prototype is also a reaction rule
//! ([`rule_of`]): where ports of its join kinds meet, it may go.

use std::collections::BTreeMap;

use ses_bigraph::{Bigraph, End, Link, Node, PATTERN, Rule};

use crate::formula::Expr;
use crate::{ProtoRef, Protos, Resolved};

/// Controls of a prototype's nodes.
pub mod controls {
    pub const PROTOTYPE: &str = "prototype";
    pub const VALUE: &str = "value";
    pub const PORT: &str = "port";
    pub const HOLDS: &str = "holds";
    pub const JOIN: &str = "join";
    pub const ROLE: &str = "role";
    pub const NOTE: &str = "note";
    pub const CONNECTION: &str = "connection";
}

/// Kinds of a prototype's links.
pub mod links {
    pub const IS: &str = "is";
    pub const TAKES: &str = "takes";
    pub const READS: &str = "reads";
    pub const SETS: &str = "sets";
    pub const MEETS: &str = "meets";
    pub const JOINS: &str = "joins";
}

/// The open name a kind is bound by.
pub fn kind_name(kind: &str) -> String {
    format!("kind:{kind}")
}

fn names_in(text: &str) -> Vec<String> {
    let t = text.trim().trim_start_matches('=');
    let mut out = Vec::new();
    if let Ok(e) = Expr::parse(t) {
        e.names_into(&mut out);
    } else if !t.is_empty()
        && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && t.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
    {
        // A bare name (`size piece`) reads that value.
        out.push(t.to_string());
    }
    out.sort();
    out.dedup();
    out
}

/// Prototype `id` of `protos` as a bigraph, its held prototypes nested
/// `depth` deep. Node ids: the prototype's id, then `<prefix>value:<name>`,
/// `<prefix>port:<name>`, `<prefix>pattern:<name>`, `<prefix>holds:<name>`,
/// `<prefix>join:<role>`, `<prefix>role:<name>`, where the prefix of a held
/// prototype's insides is the path of holds (`holds:<name>/`).
pub fn of_proto(protos: &Protos, id: &ProtoRef, depth: usize) -> Result<Bigraph, String> {
    let mut g = Bigraph::new();
    add_proto(&mut g, protos, id, None, "", depth, &BTreeMap::new())?;
    g.check()?;
    Ok(g)
}

fn add_proto(
    g: &mut Bigraph,
    protos: &Protos,
    id: &ProtoRef,
    parent: Option<usize>,
    prefix: &str,
    depth: usize,
    set: &BTreeMap<String, String>,
) -> Result<usize, String> {
    let r = protos.resolve(id)?;
    let root_id = if prefix.is_empty() {
        id.as_str().to_string()
    } else {
        format!("{prefix}{}", id.as_str())
    };
    let root = g.add(
        Node::new(root_id, controls::PROTOTYPE, r.name.clone())
            .sort(r.kind.as_str())
            .field("draw_by", r.draw_by.clone().unwrap_or_default())
            .field("checked", r.checked.to_string())
            .field(
                "chain",
                r.chain
                    .iter()
                    .map(|c| c.as_str())
                    .collect::<Vec<_>>()
                    .join(" < "),
            ),
        parent,
    );
    g.link(
        Link::new(links::IS)
            .open(kind_name(r.kind.as_str()))
            .at(root, "kind"),
    );
    // Values, then what reads what.
    let mut value_at: BTreeMap<String, usize> = BTreeMap::new();
    for v in &r.params {
        let text = set
            .get(&v.item.name)
            .cloned()
            .unwrap_or_else(|| v.item.text.clone());
        let by = if set.contains_key(&v.item.name) {
            "held".to_string()
        } else {
            v.by.as_str().to_string()
        };
        let i = g.add(
            Node::new(
                format!("{prefix}value:{}", v.item.name),
                controls::VALUE,
                v.item.name.clone(),
            )
            .field("text", text)
            .field("by", by),
            Some(root),
        );
        value_at.insert(v.item.name.clone(), i);
    }
    let reads = |g: &mut Bigraph, from: usize, text: &str, value_at: &BTreeMap<String, usize>| {
        let read: Vec<usize> = names_in(text)
            .iter()
            .filter_map(|n| value_at.get(n).copied())
            .filter(|i| *i != from)
            .collect();
        if !read.is_empty() {
            let mut l = Link::new(links::READS).at(from, "reader");
            for i in read {
                l = l.at(i, "read");
            }
            g.link(l);
        }
    };
    for v in &r.params {
        let i = value_at[&v.item.name];
        let text = g.nodes[i].fields["text"].clone();
        reads(g, i, &text, &value_at);
    }
    for p in &r.ports {
        let i = g.add(
            Node::new(
                format!("{prefix}port:{}", p.item.name),
                controls::PORT,
                p.item.name.clone(),
            )
            .sort(p.item.kind.as_str())
            .field("at", p.item.at.clone())
            .field("carries", p.item.carries.join(", ")),
            Some(root),
        );
        g.link(
            Link::new(links::IS)
                .open(kind_name(p.item.kind.as_str()))
                .at(i, "kind"),
        );
    }
    for g_item in &r.gens {
        let x = &g_item.item;
        let mut n = Node::new(
            format!("{prefix}pattern:{}", x.name),
            PATTERN,
            x.name.clone(),
        )
        .sort(x.kind.as_str())
        .field("role", x.role.clone())
        .field("rule", x.rule.text())
        .field("size", x.size.clone());
        for (k, v) in [
            ("runs", &x.runs),
            ("at", &x.at),
            ("length", &x.length),
            ("section", &x.section),
            ("starts", &x.starts),
            ("ends", &x.ends),
            ("lies", &x.lies()),
        ] {
            if !v.is_empty() {
                n = n.field(k, v.clone());
            }
        }
        if x.flat {
            n = n.field("flat", "flat");
        }
        let text = [
            x.rule.text(),
            x.size.clone(),
            x.at.replace(';', " "),
            x.length.clone(),
            x.section.replace(" by ", " "),
            x.starts.clone(),
            x.ends.clone(),
        ]
        .join(" ");
        let i = g.add(n, Some(root));
        g.link(
            Link::new(links::IS)
                .open(kind_name(x.kind.as_str()))
                .at(i, "kind"),
        );
        // Every word of the rule that names a value reads it.
        let read: Vec<usize> = text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter_map(|w| value_at.get(w).copied())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if !read.is_empty() {
            let mut l = Link::new(links::READS).at(i, "reader");
            for v in read {
                l = l.at(v, "read");
            }
            g.link(l);
        }
    }
    for j in &r.joins {
        let i = g.add(
            Node::new(
                format!("{prefix}join:{}", j.item.role),
                controls::JOIN,
                j.item.role.clone(),
            )
            .sort(j.item.port.as_str()),
            Some(root),
        );
        g.link(
            Link::new(links::TAKES)
                .open(kind_name(j.item.port.as_str()))
                .at(i, "port"),
        );
    }
    for role in &r.roles {
        g.add(
            Node::new(
                format!("{prefix}role:{}", role.item.name),
                controls::ROLE,
                role.item.name.clone(),
            )
            .sort(role.item.kind.as_str())
            .field(
                "checked_by",
                role.item.checked_by.clone().unwrap_or_default(),
            ),
            Some(root),
        );
    }
    for u in &r.uses {
        let here = format!("{prefix}holds:{}/", u.item.name);
        let i = g.add(
            Node::new(
                format!("{prefix}holds:{}", u.item.name),
                controls::HOLDS,
                u.item.name.clone(),
            )
            .field("proto", u.item.proto.as_str())
            .field(
                "set",
                u.item
                    .set
                    .iter()
                    .map(|(k, v)| format!("{k} = {v}"))
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            Some(root),
        );
        if depth > 0 {
            let inner = add_proto(
                g,
                protos,
                &u.item.proto,
                Some(i),
                &here,
                depth - 1,
                &u.item.set,
            )?;
            // The values the holder sets on what it holds.
            for name in u.item.set.keys() {
                if let Some(v) = g.find(&format!("{here}value:{name}")) {
                    g.link(Link::new(links::SETS).at(i, "holder").at(v, "set"));
                }
            }
            let _ = inner;
        }
    }
    Ok(root)
}

/// A connection prototype as a reaction rule: where ports whose kinds are
/// (or descend from) its two joins' port kinds meet, it may go. `None`
/// for a prototype that does not join exactly two ends.
pub fn rule_of(r: &Resolved) -> Option<Rule> {
    if r.joins.len() != 2 {
        return None;
    }
    let end = |k: usize| End {
        role: r.joins[k].item.role.clone(),
        control: controls::PORT.into(),
        sort: r.joins[k].item.port.as_str().to_string(),
    };
    Some(Rule {
        id: r.id.as_str().to_string(),
        link: links::MEETS.into(),
        ends: vec![end(0), end(1)],
        adds: Node::new(r.id.as_str(), controls::CONNECTION, r.name.clone()),
        holds: links::JOINS.into(),
    })
}

/// One change to a prototype's graph (ADR 0102), made on the project's
/// own copy.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Edit {
    /// Set a value (an inherited one becomes the copy's own).
    SetValue { name: String, text: String },
    /// Add a value the prototype did not have.
    AddValue { name: String, text: String },
    /// Take out a value the copy itself says.
    RemoveValue { name: String },
    /// Set one field of a pattern (`rule`, `size`, `runs`, `at`,
    /// `length`, `section`, `role`, `flat`); an inherited pattern becomes
    /// the copy's own.
    SetPattern {
        name: String,
        field: String,
        text: String,
    },
    /// A second pattern like `name`, called `new_name`.
    CopyPattern { name: String, new_name: String },
    /// Take out a pattern the copy itself says.
    RemovePattern { name: String },
    /// Give a port another kind.
    SetPortKind { name: String, kind: String },
}
