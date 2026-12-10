//! A kind library as text.
//!
//! One block per kind. A line that is empty or starts with `#` is skipped.
//! Parents may name a kind this file does not define; [`Library::join`]
//! checks that after several files are combined. The same path twice in
//! one file is an error.

use crate::kind::{Kind, KindRef, Library};
use crate::level::Level;

/// Read one library file. Does not require parents to be present.
pub fn parse(text: &str) -> Result<Library, String> {
    let mut kinds = Vec::new();
    let mut cur: Option<Kind> = None;
    for (n, raw) in text.lines().enumerate() {
        let line_no = n + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, rest) = split_key(line);
        match key {
            "kind" => {
                if let Some(done) = cur.take() {
                    finish(&mut kinds, done)?;
                }
                if !valid_path(rest) {
                    return Err(format!("line {line_no}: kind needs a path"));
                }
                cur = Some(Kind::of(rest));
            }
            "name" => {
                let kind = open(&mut cur, line_no)?;
                if !kind.name.is_empty() {
                    return Err(format!("line {line_no}: name is already set"));
                }
                if rest.is_empty() {
                    return Err(format!("line {line_no}: name needs words"));
                }
                kind.name = rest.to_string();
            }
            "level" => {
                let kind = open(&mut cur, line_no)?;
                if kind.level.is_some() {
                    return Err(format!("line {line_no}: level is already set"));
                }
                let word = one_token(line_no, "level", rest)?;
                kind.level = Some(
                    Level::from_name(word)
                        .ok_or_else(|| format!("line {line_no}: unknown level {word}"))?,
                );
            }
            "is" => {
                let kind = open(&mut cur, line_no)?;
                let path = one_token(line_no, "is", rest)?;
                if !valid_path(path) {
                    return Err(format!("line {line_no}: is needs a path"));
                }
                let parent = KindRef::new(path);
                if kind.parents.contains(&parent) {
                    return Err(format!("line {line_no}: {path} is already a parent"));
                }
                kind.parents.push(parent);
            }
            "face" | "port" => {
                let kind = open(&mut cur, line_no)?;
                let name = one_token(line_no, key, rest)?;
                if !valid_name(name) {
                    return Err(format!("line {line_no}: {key} needs a name"));
                }
                let list = if key == "face" {
                    &mut kind.faces
                } else {
                    &mut kind.ports
                };
                if list.iter().any(|e| e == name) {
                    return Err(format!("line {line_no}: {name} is already a {key}"));
                }
                list.push(name.to_string());
            }
            "prop" => {
                let kind = open(&mut cur, line_no)?;
                let (prop, value) = rest
                    .split_once(char::is_whitespace)
                    .map(|(k, v)| (k.trim(), v.trim()))
                    .filter(|(k, v)| !k.is_empty() && !v.is_empty())
                    .ok_or_else(|| format!("line {line_no}: prop needs a key and a value"))?;
                if !valid_name(prop) {
                    return Err(format!("line {line_no}: prop needs a name"));
                }
                if kind.props.contains_key(prop) {
                    return Err(format!("line {line_no}: {prop} is already a prop"));
                }
                kind.props.insert(prop.to_string(), value.to_string());
            }
            other => return Err(format!("line {line_no}: unknown field {other}")),
        }
    }
    if let Some(done) = cur {
        finish(&mut kinds, done)?;
    }
    Ok(Library::new(kinds))
}

fn open(cur: &mut Option<Kind>, line_no: usize) -> Result<&mut Kind, String> {
    cur.as_mut()
        .ok_or_else(|| format!("line {line_no}: a field needs a kind"))
}

fn finish(kinds: &mut Vec<Kind>, kind: Kind) -> Result<(), String> {
    if kind.name.is_empty() {
        return Err(format!("kind {} needs a name", kind.id));
    }
    if kind.level.is_none() {
        return Err(format!("kind {} needs a level", kind.id));
    }
    if kinds.iter().any(|k| k.id == kind.id) {
        return Err(format!("kind {} is listed twice", kind.id));
    }
    kinds.push(kind);
    Ok(())
}

fn split_key(line: &str) -> (&str, &str) {
    let key = line.split_whitespace().next().unwrap_or("");
    (key, line[key.len()..].trim())
}

fn one_token<'a>(line_no: usize, key: &str, rest: &'a str) -> Result<&'a str, String> {
    if rest.is_empty() || rest.split_whitespace().nth(1).is_some() {
        return Err(format!("line {line_no}: {key} needs one value"));
    }
    Ok(rest)
}

fn valid_path(path: &str) -> bool {
    !path.is_empty() && path.split('/').all(valid_name)
}

fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && !name.ends_with('-')
        && !name.contains("--")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
# a comment
kind alpha
  name Alpha
  level element
  face top

kind alpha/beta
  name Beta piece
  level part
  is alpha
  prop form a|b
"#;

    #[test]
    fn a_file_reads_a_child_and_a_property() {
        let lib = parse(SAMPLE).unwrap();
        let beta = lib.get(&KindRef::new("alpha/beta")).unwrap();
        assert_eq!(beta.name, "Beta piece");
        assert_eq!(beta.level, Some(Level::Part));
        assert_eq!(beta.parents, vec![KindRef::new("alpha")]);
        assert_eq!(beta.props.get("form").map(String::as_str), Some("a|b"));
        assert!(lib.accepts(&KindRef::new("alpha"), &KindRef::new("alpha/beta")));
    }

    #[test]
    fn an_unknown_field_is_refused() {
        let err = parse("kind alpha\n  name Alpha\n  level element\n  colour red\n").unwrap_err();
        assert!(err.contains("colour"), "{err}");
    }

    #[test]
    fn a_path_listed_twice_is_refused() {
        let text = "kind alpha\n  name Alpha\n  level element\n\nkind alpha\n  name Alpha\n  level element\n";
        let err = parse(text).unwrap_err();
        assert!(err.contains("listed twice"), "{err}");
    }

    #[test]
    fn a_missing_parent_fails_the_join_and_an_added_file_needs_no_new_type() {
        let lone = parse("kind alpha\n  name Alpha\n  level element\n  is missing\n").unwrap();
        assert!(lone.check().is_err());
        let extra = parse("kind alpha/extra\n  name Extra\n  level element\n  is alpha\n").unwrap();
        let base = parse(SAMPLE).unwrap();
        let joined = Library::join([base, extra]).unwrap();
        assert!(joined.accepts(&KindRef::new("alpha"), &KindRef::new("alpha/extra")));
    }
}
