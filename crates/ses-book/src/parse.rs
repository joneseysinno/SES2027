//! The `.book` text format a release ships its textbooks in.
//!
//! ```text
//! # a comment
//! source breyer7 | Design of Wood Structures, ASD/LRFD, 7th ed. | Breyer, Cobeen, Fridley, Pollock
//!   An optional note, indented.
//!
//! book wood.beam | Wood beam and header (NDS, ASD)
//! intro
//!   Indented text. A blank line starts a new paragraph.
//!
//! from wood.beam : bending shear      topics of a book above, for a sheet on the same engine
//!
//! topic bending | Bending stress
//! steps Bending                      the sheet's steps this topic explains (title prefixes, `;` between)
//! views diagrams                     pictures of the method drawn with it (view ids)
//! eq fb = M / S                      an equation, as the sheets print them (repeat)
//! cite nds-2024 @ 3.3 | what this source supports
//! cite breyer7 @ Ch. 6 ? | `?` = the location is not confirmed: prints "verify"
//! idea
//!   ...
//! derivation
//!   ...
//! ```
//!
//! A cite names a code edition by its library key (`nds-2024`, checked
//! against the code library) or a textbook declared with `source`.
//! Parts: `idea`, `derivation`, `why`, `assumes`, `limits`, `hand`.

use serde::{Deserialize, Serialize};

/// A textbook the office owns.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Source {
    pub key: String,
    pub title: String,
    pub by: String,
    pub note: String,
}

/// One calculator's book.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Book {
    /// The method id (`wood.beam`).
    pub method: String,
    pub title: String,
    pub intro: String,
    pub topics: Vec<Topic>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Topic {
    pub key: String,
    pub title: String,
    /// Title prefixes of the sheet steps it explains.
    pub steps: Vec<String>,
    /// View ids of the method's pictures drawn with it.
    pub views: Vec<String>,
    pub eqs: Vec<String>,
    pub cites: Vec<Cite>,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Cite {
    /// A code edition key (`nds-2024`) or a textbook key (`breyer7`).
    pub source: String,
    /// Where in it (`Eq. 3.3-6`, `Ch. 6`).
    pub at: String,
    /// The location is not confirmed against the printed copy.
    pub verify: bool,
    /// What the source supports, in our words.
    pub claim: String,
}

/// One part of a topic's text.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Part {
    /// `idea`, `derivation`, `why`, `assumes`, `limits`, `hand`.
    pub kind: String,
    pub text: String,
}

/// Part kinds in print order, with their headings.
pub const PARTS: [(&str, &str); 6] = [
    ("idea", "The idea"),
    ("derivation", "Where the equations come from"),
    ("why", "Why SES does it this way"),
    ("assumes", "Assumptions"),
    ("limits", "Where it stops applying"),
    ("hand", "Checking it by hand"),
];

/// The heading of a part kind.
pub fn heading(kind: &str) -> &'static str {
    PARTS.iter().find(|(k, _)| *k == kind).map(|(_, h)| *h).unwrap_or("Notes")
}

impl Topic {
    /// Everything a reader verifies, as one string: a mark made against it
    /// goes stale when it changes.
    pub fn text_for_hash(&self) -> String {
        let mut s = format!("{}\n{}\n", self.title, self.eqs.join("\n"));
        for p in &self.parts {
            s.push_str(&p.kind);
            s.push('\n');
            s.push_str(&p.text);
            s.push('\n');
        }
        for c in &self.cites {
            s.push_str(&format!("{} @ {} | {}\n", c.source, c.at, c.claim));
        }
        s
    }
}

/// Everything in a set of `.book` files.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Library {
    pub sources: Vec<Source>,
    pub books: Vec<Book>,
}

impl Library {
    pub fn book(&self, method: &str) -> Option<&Book> {
        self.books.iter().find(|b| b.method == method)
    }

    pub fn source(&self, key: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.key == key)
    }
}

/// Parse several files into one library.
pub fn parse_all(files: &[(&str, &str)]) -> Result<Library, String> {
    let mut lib = Library::default();
    for (name, text) in files {
        parse_into(&mut lib, text).map_err(|e| format!("{name}: {e}"))?;
    }
    for b in &lib.books {
        for t in &b.topics {
            for c in &t.cites {
                if lib.source(&c.source).is_none() && !is_code_key(&c.source) {
                    return Err(format!("{}/{}: unknown source `{}`", b.method, t.key, c.source));
                }
            }
        }
    }
    Ok(lib)
}

/// Whether `key` names a code edition in the library.
pub fn is_code_key(key: &str) -> bool {
    ses_codes::outline::catalog().edition_by_key(key).is_some()
}

/// The library built into this release.
pub fn release() -> &'static Library {
    static L: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
    L.get_or_init(|| parse_all(crate::SOURCES).unwrap_or_else(|e| panic!("textbook: {e}")))
}

enum Block {
    None,
    SourceNote,
    Intro,
    Part,
}

fn parse_into(lib: &mut Library, text: &str) -> Result<(), String> {
    let mut block = Block::None;
    // Raw lines of the open text block (indent removed); joined at the end.
    let mut buf: Vec<String> = Vec::new();

    fn flush(lib: &mut Library, block: &Block, buf: &mut Vec<String>) {
        let text = paragraphs(buf);
        buf.clear();
        match block {
            Block::None => {}
            Block::SourceNote => {
                if let Some(s) = lib.sources.last_mut() {
                    s.note = text;
                }
            }
            Block::Intro => {
                if let Some(b) = lib.books.last_mut() {
                    b.intro = text;
                }
            }
            Block::Part => {
                if let Some(p) = lib.books.last_mut().and_then(|b| b.topics.last_mut()).and_then(|t| t.parts.last_mut()) {
                    p.text = text;
                }
            }
        }
    }

    for (no, raw) in text.lines().enumerate() {
        let at = |m: &str| format!("line {}: {m}", no + 1);
        if raw.trim_start().starts_with('#') && !raw.starts_with(' ') {
            continue;
        }
        if raw.starts_with(' ') || raw.starts_with('\t') || raw.trim().is_empty() {
            if matches!(block, Block::None) {
                if raw.trim().is_empty() {
                    continue;
                }
                return Err(at("indented text outside a block"));
            }
            buf.push(raw.strip_prefix("  ").unwrap_or(raw.trim_start()).trim_end().to_string());
            continue;
        }
        flush(lib, &block, &mut buf);
        block = Block::None;
        let (word, rest) = raw.split_once(' ').unwrap_or((raw, ""));
        let rest = rest.trim();
        fn topic<'a>(lib: &'a mut Library, err: String) -> Result<&'a mut Topic, String> {
            lib.books.last_mut().and_then(|b| b.topics.last_mut()).ok_or(err)
        }
        let outside = at(&format!("`{word}` outside a topic"));
        match word {
            "source" => {
                let f: Vec<&str> = rest.split('|').map(str::trim).collect();
                if f.len() < 2 || f[0].is_empty() {
                    return Err(at("source needs `key | title | authors`"));
                }
                lib.sources.push(Source {
                    key: f[0].into(),
                    title: f[1].into(),
                    by: f.get(2).copied().unwrap_or_default().into(),
                    note: String::new(),
                });
                block = Block::SourceNote;
            }
            "book" => {
                let (m, t) = rest.split_once('|').ok_or_else(|| at("book needs `method | title`"))?;
                lib.books.push(Book { method: m.trim().into(), title: t.trim().into(), ..Default::default() });
            }
            "intro" => {
                if lib.books.is_empty() {
                    return Err(at("intro outside a book"));
                }
                block = Block::Intro;
            }
            "topic" => {
                let (k, t) = rest.split_once('|').ok_or_else(|| at("topic needs `key | title`"))?;
                let b = lib.books.last_mut().ok_or_else(|| at("topic outside a book"))?;
                let key = k.trim().to_string();
                if b.topics.iter().any(|t| t.key == key) {
                    return Err(at(&format!("topic `{key}` twice")));
                }
                b.topics.push(Topic { key, title: t.trim().into(), ..Default::default() });
            }
            "from" => {
                let (m, keys) = rest.split_once(':').ok_or_else(|| at("from needs `method : topic topic`"))?;
                let theirs = lib.book(m.trim()).ok_or_else(|| at(&format!("no book `{}` above", m.trim())))?;
                let topics = keys
                    .split_whitespace()
                    .map(|k| theirs.topics.iter().find(|t| t.key == k).cloned().ok_or_else(|| at(&format!("`{}` has no topic `{k}`", m.trim()))))
                    .collect::<Result<Vec<_>, _>>()?;
                let b = lib.books.last_mut().ok_or_else(|| at("from outside a book"))?;
                for t in topics {
                    if b.topics.iter().any(|x| x.key == t.key) {
                        return Err(at(&format!("topic `{}` twice", t.key)));
                    }
                    b.topics.push(t);
                }
            }
            "steps" => {
                topic(lib, outside.clone())?.steps = rest.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
            }
            "views" => topic(lib, outside.clone())?.views = rest.split_whitespace().map(String::from).collect(),
            "eq" => topic(lib, outside.clone())?.eqs.push(rest.to_string()),
            "cite" => {
                let (src, more) = rest.split_once('@').ok_or_else(|| at("cite needs `source @ where | claim`"))?;
                let (where_, claim) = more.split_once('|').unwrap_or((more, ""));
                let where_ = where_.trim();
                let (where_, verify) = match where_.strip_suffix('?') {
                    Some(w) => (w.trim_end(), true),
                    None => (where_, false),
                };
                topic(lib, outside.clone())?.cites.push(Cite {
                    source: src.trim().into(),
                    at: where_.into(),
                    verify,
                    claim: claim.trim().into(),
                });
            }
            w if PARTS.iter().any(|(k, _)| *k == w) => {
                let t = topic(lib, outside.clone())?;
                t.parts.push(Part { kind: w.into(), text: String::new() });
                block = Block::Part;
            }
            other => return Err(at(&format!("unknown word `{other}`"))),
        }
    }
    flush(lib, &block, &mut buf);
    Ok(())
}

/// Lines into paragraphs: a blank line splits. A `- ` line starts a list
/// item (more-indented lines after it run on in the item); any other
/// indented line (an equation) keeps its own line.
fn paragraphs(lines: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let mut in_item = false;
    for l in lines {
        if l.trim().is_empty() {
            if !cur.is_empty() {
                out.push(cur.join("\n"));
                cur.clear();
            }
            in_item = false;
            continue;
        }
        if l.starts_with("- ") {
            cur.push(l.clone());
            in_item = true;
        } else if l.starts_with(' ') {
            match cur.last_mut() {
                Some(last) if in_item => {
                    last.push(' ');
                    last.push_str(l.trim());
                }
                _ => cur.push(l.clone()),
            }
        } else {
            in_item = false;
            match cur.last_mut() {
                Some(last) if !last.starts_with(' ') && !last.starts_with("- ") => {
                    last.push(' ');
                    last.push_str(l);
                }
                _ => cur.push(l.clone()),
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur.join("\n"));
    }
    out.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_takes_topics_from_one_above_it() {
        let a = "book a | A\ntopic x | X\nidea\n  Why.\n";
        let lib = parse_all(&[("a", a), ("b", "book b | B\nfrom a : x\n")]).unwrap();
        assert_eq!(lib.book("a").unwrap().topics, lib.book("b").unwrap().topics);
        assert!(parse_all(&[("a", a), ("b", "book b | B\nfrom a : y\n")]).is_err());
        assert!(parse_all(&[("b", "book b | B\nfrom a : x\n")]).is_err());
    }

    const SAMPLE: &str = "# c
source roark8 | Roark's Formulas | Young
  A note.
book m.x | Test book
intro
  First line
  continues.

  Second paragraph.
topic a | Topic A
steps Bending; Shear
views diagrams
eq fb = M / S
cite nds-2024 @ 3.3 | flexure
cite roark8 @ Ch. 8 ? | table
idea
  Idea text.
  - one
  - two
    runs on
derivation
    y = x
";

    #[test]
    fn parses_blocks_cites_and_paragraphs() {
        let lib = parse_all(&[("t", SAMPLE)]).unwrap();
        assert_eq!(lib.sources[0].note, "A note.");
        let b = lib.book("m.x").unwrap();
        assert_eq!(b.intro, "First line continues.\n\nSecond paragraph.");
        let t = &b.topics[0];
        assert_eq!(t.steps, ["Bending", "Shear"]);
        assert_eq!(t.cites[1].at, "Ch. 8");
        assert!(t.cites[1].verify && !t.cites[0].verify);
        assert_eq!(t.parts[0].text, "Idea text.\n- one\n- two runs on");
        assert_eq!(t.parts[1].text, "  y = x");
    }

    #[test]
    fn unknown_source_is_refused() {
        let bad = "book m | B\ntopic a | A\ncite nobody @ 1 | x\n";
        assert!(parse_all(&[("t", bad)]).is_err());
    }

    #[test]
    fn release_parses_and_every_code_cite_is_in_the_library() {
        let lib = release();
        let cat = ses_codes::outline::catalog();
        let mut missing = Vec::new();
        for b in &lib.books {
            for t in &b.topics {
                for c in &t.cites {
                    if let Some(ed) = cat.edition_by_key(&c.source)
                        && ed.provision(&c.at).is_none()
                    {
                        missing.push(format!("{}/{}: {} {}", b.method, t.key, c.source, c.at));
                    }
                }
                assert!(!t.parts.is_empty(), "{}/{} has no text", b.method, t.key);
            }
        }
        assert!(missing.is_empty(), "cites not in the code library:\n{}", missing.join("\n"));
    }
}
