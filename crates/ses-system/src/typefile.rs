//! Types as text (system-core plan, step 6).
//!
//! One block per type, like a kind library. A line that is empty or starts
//! with `#` is skipped. Every type read from a file starts unchecked; an
//! engineer checks it.
//!
//! ```text
//! type <id>
//!   name <words>
//!   stand-in <$name>
//!   role <$name> <kind path>
//!     checked-by <method id>
//!     makes <rule>
//!     feed <input> <source words> [low]
//! ```
//!
//! A feed that ends in the word `low` is harder on the check when its number
//! is smaller; every other feed is harder when it is bigger. A sheet that
//! covers several things is fed the worst number of them all.
//!
//! `checked-by`, `makes` and `feed` belong to the role above them.

use crate::kind::KindRef;
use crate::spec::{Feed, Role, Type, Worst};

fn split(line: &str) -> (&str, &str) {
    match line.split_once(char::is_whitespace) {
        Some((k, rest)) => (k, rest.trim()),
        None => (line, ""),
    }
}

/// Read one type file.
pub fn parse_types(text: &str) -> Result<Vec<Type>, String> {
    let mut out: Vec<Type> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let at = n + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, rest) = split(line);
        if key == "type" {
            if rest.is_empty() || rest.contains(char::is_whitespace) {
                return Err(format!("line {at}: type needs one id"));
            }
            if out.iter().any(|t| t.id == rest) {
                return Err(format!("line {at}: type {rest} is defined twice"));
            }
            out.push(Type {
                id: rest.to_string(),
                name: String::new(),
                stand_ins: Vec::new(),
                roles: Vec::new(),
                checked: false,
            });
            continue;
        }
        let t = out
            .last_mut()
            .ok_or_else(|| format!("line {at}: {key} comes before any type"))?;
        match key {
            "name" => t.name = rest.to_string(),
            "stand-in" => {
                if !rest.starts_with('$') {
                    return Err(format!("line {at}: a stand-in starts with $"));
                }
                t.stand_ins.push(rest.to_string());
            }
            "role" => {
                let (name, kind) = split(rest);
                if !name.starts_with('$') || kind.is_empty() || kind.contains(char::is_whitespace) {
                    return Err(format!("line {at}: role needs a $name and a kind"));
                }
                if t.roles.iter().any(|r| r.name == name) {
                    return Err(format!("line {at}: role {name} is already in {}", t.id));
                }
                t.roles.push(Role {
                    name: name.to_string(),
                    kind: KindRef::new(kind),
                    makes: String::new(),
                    checked_by: None,
                    feeds: Vec::new(),
                });
            }
            "checked-by" | "makes" | "feed" => {
                let id = t.id.clone();
                let role = t
                    .roles
                    .last_mut()
                    .ok_or_else(|| format!("line {at}: {key} comes before any role in {id}"))?;
                match key {
                    "checked-by" => role.checked_by = Some(rest.to_string()),
                    "makes" => role.makes = rest.to_string(),
                    _ => {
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
            }
            other => return Err(format!("line {at}: unknown word {other}")),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_reads_with_its_roles_and_starts_unchecked() {
        let text = "\
# a sample
type box/pair
  name Two boxes
  stand-in $host
  role $a box
    checked-by test.span
    feed /span_ft span
    feed /length_ft size.x low
  role $b box
";
        let t = &parse_types(text).unwrap()[0];
        assert_eq!(
            (t.id.as_str(), t.name.as_str(), t.checked),
            ("box/pair", "Two boxes", false)
        );
        assert_eq!(t.roles.len(), 2);
        assert_eq!(t.roles[0].checked_by.as_deref(), Some("test.span"));
        assert_eq!(t.roles[0].feeds[0].source, "span");
        assert_eq!(t.roles[0].feeds[0].worst, Worst::High);
        assert_eq!(t.roles[0].feeds[1].source, "size.x");
        assert_eq!(t.roles[0].feeds[1].worst, Worst::Low);
        assert!(parse_types("role $a box").is_err());
        assert!(parse_types("type a\n  role a box").is_err());
    }
}
