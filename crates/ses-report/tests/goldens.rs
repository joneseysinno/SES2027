//! The printed arithmetic of every recorded golden case re-evaluates to its
//! printed result. A step that prints numbers which do not follow is a bug
//! in the method (or in how it prints), found here before a reviewer.

use std::path::Path;

use serde_json::Value;
use ses_report::verify::recheck;

fn walk(v: &Value, out: &mut Vec<(String, String, String)>) {
    match v {
        Value::Object(m) => {
            if let (Some(Value::String(s)), Some(Value::String(r))) = (m.get("subst"), m.get("result")) {
                let t = m.get("title").and_then(Value::as_str).unwrap_or("").to_string();
                out.push((t, s.clone(), r.clone()));
            }
            for x in m.values() {
                walk(x, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
        _ => {}
    }
}

#[test]
fn golden_steps_print_arithmetic_that_follows() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens");
    let mut bad = Vec::new();
    let (mut steps, mut checked) = (0, 0);
    for dir in std::fs::read_dir(&root).unwrap() {
        let dir = dir.unwrap().path();
        for f in std::fs::read_dir(&dir).unwrap() {
            let f = f.unwrap().path();
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            let mut found = Vec::new();
            walk(&v, &mut found);
            for (title, s, r) in found {
                steps += 1;
                for x in recheck(&s, &r) {
                    checked += 1;
                    if !x.agrees {
                        bad.push(format!(
                            "{}/{}: {title}: {} = {} → {} (printed {})",
                            dir.file_name().unwrap().to_string_lossy(),
                            f.file_name().unwrap().to_string_lossy(),
                            x.lhs, x.expr, x.computed, x.printed
                        ));
                    }
                }
            }
        }
    }
    bad.sort();
    bad.dedup();
    println!("{steps} steps, {checked} equations re-evaluated, {} differ", bad.len());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
