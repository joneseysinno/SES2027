//! Every code citation a shipped calculator makes resolves to a provision in
//! the code library (`ses-codes`), in the IBC 2024 adoption frame. A
//! citation the library cannot find is either a typo in the calculator or a
//! provision the library still lacks; both should be fixed, not ignored.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::Value;
use ses_codes::resolve::{Resolution, resolve};

/// (source or code key, locator) pairs found anywhere in `v`.
fn walk(v: &Value, out: &mut BTreeSet<(String, String)>) {
    match v {
        Value::Object(m) => {
            let loc = m.get("loc").and_then(Value::as_str);
            let src = m
                .get("source")
                .or_else(|| m.get("code"))
                .and_then(Value::as_str);
            if let (Some(s), Some(l)) = (src, loc) {
                out.insert((s.to_string(), l.to_string()));
            }
            m.values().for_each(|x| walk(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
        _ => {}
    }
}

fn citations() -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for m in crate::registry().iter() {
        if let Some(s) = m.schema() {
            walk(&serde_json::to_value(s).unwrap(), &mut out);
        }
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("goldens");
    for d in std::fs::read_dir(dir).unwrap() {
        for f in std::fs::read_dir(d.unwrap().path()).unwrap() {
            let text = std::fs::read_to_string(f.unwrap().path()).unwrap();
            walk(&serde_json::from_str(&text).unwrap(), &mut out);
        }
    }
    out
}

#[test]
fn every_calculator_citation_resolves_in_the_code_library() {
    // Resolve against the library as the database holds it.
    let dir = tempfile::tempdir().unwrap();
    let g = ses_graph::GraphDb::open(dir.path()).unwrap();
    ses_ports::Graph::declare(&g, &[ses_codes::CODE_LIBRARY]).unwrap();
    ses_codes::seed_document(&g).unwrap();
    let stored = ses_codes::master::load_catalog(&g).unwrap();
    let cat = &stored;
    let frame = cat.bundle("IBC 2024 adoption").unwrap();
    let all = citations();
    assert!(all.len() > 100, "found only {} citations", all.len());
    let mut problems = Vec::new();
    let mut resolved = 0;
    for (src, loc) in &all {
        for r in resolve(cat, frame, src, loc) {
            match r {
                Resolution::Found { exact: true, .. } => resolved += 1,
                Resolution::OutOfLibrary { .. } => {}
                other => problems.push(format!("{src} {loc:?}: {other:?}")),
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} unresolved:\n{}",
        problems.len(),
        problems.join("\n")
    );
    assert!(resolved > 80, "{resolved}");
}
