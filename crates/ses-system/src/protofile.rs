//! Prototypes as text.
//!
//! One block per prototype, like a kind or type library. A line that is
//! empty or starts with `#` is skipped. Every prototype read from a file
//! starts unchecked; an engineer checks it.
//!
//! ```text
//! proto <id>
//!   name <words>
//!   kind <kind path>
//!   level <system | assembly | element | part>
//!   from <prototype id>            # derives from it; holds only changes
//!   draw-by <gesture>
//!   source <words>
//!   param <name> <value as typed>  # "= formula" for a formula
//!   port <name> <port kind> at <where>
//!     carries <quantity> ...
//!   gen <name> <$role> <kind>
//!     makes <rule>                 # once | repeat along <path> every <value>
//!     size <value>                 #   | run along <path> | at each <feature>
//!     runs <up | across | along>     # which way each member runs
//!     starts <axis> <formula>; ...   # a sloped member: its two ends
//!     ends <axis> <formula>; ...
//!     lies <above | below> [plumb] [one-way]
//!   use <$name> <prototype id>
//!     set <value name> <value>
//!     end <$join> <$other or $other.port>
//!   joins <$role> <port kind>
//!   role <$name> <kind>
//!     checked-by <method id>
//!     feed <input> <source words> [low]
//!   note <words>
//! ```
//!
//! Indented words belong to the port, generator, use or role above them.

use crate::kind::KindRef;
use crate::level::Level;
use crate::proto::{Generator, Join, Param, PortDef, ProtoRef, Prototype, Rule, Use};
use crate::spec::{Feed, Role, Worst};

fn split(line: &str) -> (&str, &str) {
    match line.split_once(char::is_whitespace) {
        Some((k, rest)) => (k, rest.trim()),
        None => (line, ""),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    None,
    Port,
    Gen,
    Use,
    Role,
}

fn one_word(at: usize, key: &str, rest: &str) -> Result<String, String> {
    if rest.is_empty() || rest.contains(char::is_whitespace) {
        return Err(format!("line {at}: {key} needs one word"));
    }
    Ok(rest.to_string())
}

fn dollar(at: usize, name: &str) -> Result<String, String> {
    if !name.starts_with('$') || name.len() < 2 {
        return Err(format!("line {at}: {name} must start with $"));
    }
    Ok(name.to_string())
}

/// Read one prototype file.
pub fn parse_protos(text: &str) -> Result<Vec<Prototype>, String> {
    let mut out: Vec<Prototype> = Vec::new();
    let mut last = Last::None;
    for (n, raw) in text.lines().enumerate() {
        let at = n + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, rest) = split(line);
        if key == "proto" {
            let id = one_word(at, key, rest)?;
            if out.iter().any(|p| p.id.as_str() == id) {
                return Err(format!("line {at}: prototype {id} is defined twice"));
            }
            out.push(Prototype::new(ProtoRef::new(id)));
            last = Last::None;
            continue;
        }
        let p = out
            .last_mut()
            .ok_or_else(|| format!("line {at}: {key} comes before any proto"))?;
        match key {
            "name" => p.name = rest.to_string(),
            "kind" => p.kind = Some(KindRef::new(one_word(at, key, rest)?)),
            "level" => {
                p.level = Some(
                    Level::from_name(rest).ok_or_else(|| format!("line {at}: no level {rest}"))?,
                )
            }
            "from" => p.from = Some(ProtoRef::new(one_word(at, key, rest)?)),
            "draw-by" => p.draw_by = Some(one_word(at, key, rest)?),
            "source" => p.source = rest.to_string(),
            "note" => p.notes.push(rest.to_string()),
            "param" => {
                let (name, value) = split(rest);
                if name.is_empty() || value.is_empty() {
                    return Err(format!("line {at}: param needs a name and a value"));
                }
                if p.params.iter().any(|x| x.name == name) {
                    return Err(format!("line {at}: param {name} is already in {}", p.id));
                }
                p.params.push(Param {
                    name: name.to_string(),
                    text: value.to_string(),
                });
                last = Last::None;
            }
            "port" => {
                let (name, rest) = split(rest);
                let (kind, rest) = split(rest);
                let place = rest.strip_prefix("at").map(str::trim).unwrap_or("");
                if name.is_empty() || kind.is_empty() || place.is_empty() {
                    return Err(format!(
                        "line {at}: port needs a name, a port kind and `at <where>`"
                    ));
                }
                if p.ports.iter().any(|x| x.name == name) {
                    return Err(format!("line {at}: port {name} is already in {}", p.id));
                }
                p.ports.push(PortDef {
                    name: name.to_string(),
                    kind: KindRef::new(kind),
                    at: place.to_string(),
                    carries: Vec::new(),
                });
                last = Last::Port;
            }
            "carries" => {
                if last != Last::Port {
                    return Err(format!("line {at}: carries belongs under a port"));
                }
                let port = p.ports.last_mut().expect("a port");
                port.carries
                    .extend(rest.split_whitespace().map(str::to_string));
            }
            "gen" => {
                let (name, rest) = split(rest);
                let (role, kind) = split(rest);
                if name.is_empty() || kind.is_empty() || kind.contains(char::is_whitespace) {
                    return Err(format!("line {at}: gen needs a name, a $role and a kind"));
                }
                p.gens.push(Generator {
                    name: name.to_string(),
                    role: dollar(at, role)?,
                    kind: KindRef::new(kind),
                    rule: Rule::Once,
                    size: String::new(),
                    runs: String::new(),
                    flat: false,
                    at: String::new(),
                    length: String::new(),
                    section: String::new(),
                    starts: String::new(),
                    ends: String::new(),
                    side: Default::default(),
                    plumb: false,
                    one_way: false,
                });
                last = Last::Gen;
            }
            "flat" if last == Last::Gen => {
                p.gens.last_mut().expect("a generator").flat = true;
            }
            "at" | "length" if last == Last::Gen => {
                let g = p.gens.last_mut().expect("a generator");
                if rest.is_empty() {
                    return Err(format!("line {at}: {key} needs a value"));
                }
                if key == "at" {
                    let (axis, how) = split(rest);
                    if crate::layout::axis_of(axis).is_none() || how.is_empty() {
                        return Err(format!(
                            "line {at}: at takes up, across or along and a value"
                        ));
                    }
                    if g.at.is_empty() {
                        g.at = rest.to_string();
                    } else {
                        g.at = format!("{}; {rest}", g.at);
                    }
                } else {
                    g.length = rest.to_string();
                }
            }
            "starts" | "ends" if last == Last::Gen => {
                Generator::check_end(rest).map_err(|e| format!("line {at}: {key}: {e}"))?;
                let g = p.gens.last_mut().expect("a generator");
                let end = if key == "starts" { &mut g.starts } else { &mut g.ends };
                if !end.is_empty() {
                    end.push_str("; ");
                }
                end.push_str(rest);
            }
            "lies" if last == Last::Gen => {
                p.gens.last_mut().expect("a generator").set_lies(rest).map_err(|e| format!("line {at}: {e}"))?;
            }
            "section" if last == Last::Gen => {
                let g = p.gens.last_mut().expect("a generator");
                if rest
                    .split_once(" by ")
                    .is_none_or(|(a, b)| a.trim().is_empty() || b.trim().is_empty())
                {
                    return Err(format!("line {at}: section takes <width> by <depth>"));
                }
                g.section = rest.to_string();
            }
            "makes" | "size" | "runs" if last == Last::Gen => {
                let g = p.gens.last_mut().expect("a generator");
                match key {
                    "makes" => g.rule = Rule::parse(rest).map_err(|e| format!("line {at}: {e}"))?,
                    "size" => g.size = rest.to_string(),
                    _ => {
                        if crate::layout::axis_of(rest).is_none() {
                            return Err(format!("line {at}: runs takes up, across or along"));
                        }
                        g.runs = rest.to_string();
                    }
                }
            }
            "use" => {
                let (name, proto) = split(rest);
                p.uses.push(Use {
                    name: dollar(at, name)?,
                    proto: ProtoRef::new(one_word(at, key, proto)?),
                    set: Default::default(),
                    ends: Default::default(),
                });
                last = Last::Use;
            }
            "set" | "end" => {
                if last != Last::Use {
                    return Err(format!("line {at}: {key} belongs under a use"));
                }
                let u = p.uses.last_mut().expect("a use");
                let (name, value) = split(rest);
                if name.is_empty() || value.is_empty() {
                    return Err(format!("line {at}: {key} needs two words"));
                }
                if key == "set" {
                    u.set.insert(name.to_string(), value.to_string());
                } else {
                    u.ends.insert(dollar(at, name)?, value.to_string());
                }
            }
            "joins" => {
                let (role, port) = split(rest);
                if p.joins.iter().any(|j| j.role == role) {
                    return Err(format!("line {at}: join {role} is already in {}", p.id));
                }
                p.joins.push(Join {
                    role: dollar(at, role)?,
                    port: KindRef::new(one_word(at, key, port)?),
                });
                last = Last::None;
            }
            "role" => {
                let (name, kind) = split(rest);
                if kind.is_empty() || kind.contains(char::is_whitespace) {
                    return Err(format!("line {at}: role needs a $name and a kind"));
                }
                p.roles.push(Role {
                    name: dollar(at, name)?,
                    kind: KindRef::new(kind),
                    makes: String::new(),
                    checked_by: None,
                    feeds: Vec::new(),
                });
                last = Last::Role;
            }
            "checked-by" | "feed" => {
                if last != Last::Role {
                    return Err(format!("line {at}: {key} belongs under a role"));
                }
                let role = p.roles.last_mut().expect("a role");
                if key == "checked-by" {
                    role.checked_by = Some(rest.to_string());
                } else {
                    let (input, source) = split(rest);
                    let (source, worst) = match source.rsplit_once(char::is_whitespace) {
                        Some((s, "low")) => (s.trim(), Worst::Low),
                        Some((s, "high")) => (s.trim(), Worst::High),
                        _ => (source, Worst::High),
                    };
                    if source.is_empty() {
                        return Err(format!("line {at}: feed needs an input and a source"));
                    }
                    role.feeds.push(Feed {
                        input: input.to_string(),
                        source: source.to_string(),
                        worst,
                    });
                }
            }
            other => return Err(format!("line {at}: unknown word {other}")),
        }
    }
    // A role's maker is the generator that plays it.
    for p in &mut out {
        for role in &mut p.roles {
            if let Some(g) = p.gens.iter().find(|g| g.role == role.name) {
                role.makes = g.name.clone();
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"
# a panel with a stiffener every so often
proto panel/basic
  name Basic panel
  kind thing
  level system
  draw-by path
  param height 8'
  param gap 2'
  param inner = height - 3"
  port upper port/edge at top
    carries force
  gen ribs $rib thing
    makes repeat along path every gap
    size 2x4
  role $rib thing
    checked-by rib_check
    feed /h_ft size.z
  note keep it dry

proto panel/tall
  from panel/basic
  param height 10'
"#;

    #[test]
    fn reads_a_prototype_and_a_variation() {
        let ps = parse_protos(TEXT).unwrap();
        assert_eq!(ps.len(), 2);
        let a = &ps[0];
        assert_eq!(a.name, "Basic panel");
        assert_eq!(a.level, Some(Level::System));
        assert_eq!(a.params.len(), 3);
        assert_eq!(a.ports[0].at, "top");
        assert_eq!(a.ports[0].carries, vec!["force"]);
        assert_eq!(
            a.gens[0].rule,
            Rule::Repeat {
                along: "path".into(),
                every: "gap".into()
            }
        );
        assert_eq!(a.roles[0].makes, "ribs");
        assert_eq!(a.roles[0].checked_by.as_deref(), Some("rib_check"));
        assert!(!a.checked);
        assert_eq!(ps[1].from, Some(ProtoRef::new("panel/basic")));
        assert_eq!(ps[1].params.len(), 1);
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        assert!(parse_protos("param a 1").is_err());
        assert!(parse_protos("proto a\n  gen g rib thing").is_err());
        assert!(parse_protos("proto a\n  carries force").is_err());
        assert!(parse_protos("proto a\n  gen g $r thing\n    makes sometimes").is_err());
        assert!(parse_protos("proto a\nproto a").is_err());
        assert!(parse_protos("proto a\n  port p port/x").is_err());
    }
}
