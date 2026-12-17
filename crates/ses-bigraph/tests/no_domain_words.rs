//! Domain words stay out of the core. Kinds are data in a library.

use std::fs;
use std::path::Path;

/// Words the core must not contain. A kind such as a header is library
/// data, written outside this crate. Match whole words so a longer word
/// that happens to contain one of these is left alone.
const DOMAIN: &[&str] = &[
    "wall",
    "beam",
    "header",
    "mat",
    "turbine",
    "crane",
    "stud",
    "joist",
    "roof",
    "footing",
    "lintel",
    "rafter",
    "spring",
    "diaphragm",
    "sheathing",
    "truss",
    "house",
    "suspension",
];

fn word_at(text: &str, word: &str) -> Vec<usize> {
    let lower = text.to_ascii_lowercase();
    let needle = word.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut hits = Vec::new();
    let mut from = 0;
    while let Some(pos) = lower[from..].find(&needle) {
        let at = from + pos;
        let end = at + needle.len();
        let before = at == 0 || !is_word(bytes[at - 1]);
        let after = end >= bytes.len() || !is_word(bytes[end]);
        if before && after {
            let line = text[..at].bytes().filter(|b| *b == b'\n').count() + 1;
            hits.push(line);
        }
        from = at + 1;
    }
    hits
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn scan(dir: &Path, hits: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            scan(&path, hits);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        for word in DOMAIN {
            for line in word_at(&text, word) {
                hits.push(format!("{}:{line} contains \"{word}\"", path.display()));
            }
        }
    }
}

#[test]
fn the_bigraph_crate_has_no_domain_words() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut hits = Vec::new();
    scan(&root, &mut hits);
    assert!(
        hits.is_empty(),
        "domain words in the core:\n{}",
        hits.join("\n")
    );
}
