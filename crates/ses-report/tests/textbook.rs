//! Every worked step a calculator with a book prints is explained by one of
//! its topics: the textbook leaves no step without commentary. Checked over
//! every recorded golden case of that method, so a new step title (or a
//! renamed one) fails here until the book covers it.

use std::path::Path;

use serde_json::Value;
use ses_calc::work::WorkStep;
use ses_report::textbook::step_matches;

fn titles(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            if let (Some(Value::String(t)), Some(Value::String(_))) = (m.get("title"), m.get("subst")) {
                out.push(t.clone());
            }
            m.values().for_each(|x| titles(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| titles(x, out)),
        _ => {}
    }
}

#[test]
fn every_golden_step_of_a_book_is_covered_by_a_topic() {
    let lib = ses_book::parse::release();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens");
    let mut missing = Vec::new();
    let mut seen = 0;
    for book in &lib.books {
        let dir = root.join(&book.method);
        let files = std::fs::read_dir(&dir).unwrap_or_else(|_| panic!("no goldens for {}", book.method));
        for f in files {
            let text = std::fs::read_to_string(f.unwrap().path()).unwrap();
            let mut ts = Vec::new();
            titles(&serde_json::from_str(&text).unwrap(), &mut ts);
            for t in ts {
                seen += 1;
                let step = WorkStep { title: t.clone(), ..Default::default() };
                if !book.topics.iter().any(|tp| step_matches(&step, &tp.steps)) {
                    missing.push(format!("{}: {t}", book.method));
                }
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(seen > 20, "found only {seen} steps");
    assert!(missing.is_empty(), "steps no topic explains:\n{}", missing.join("\n"));
}

/// `SES_TEXTBOOK=<file.html>` writes the wood beam's audit textbook for one
/// golden case (no marks), for reading the layout and the text.
#[test]
fn write_a_sample_textbook_when_asked() {
    let Ok(out) = std::env::var("SES_TEXTBOOK") else { return };
    use ses_calc::Method;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens/wood.beam/lvl_girder_with_post.json");
    let g: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let input = g["input"].clone();
    let result = &g["outcome"]["result"];
    let steps: Vec<WorkStep> = result["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| WorkStep {
            title: s["title"].as_str().unwrap_or("").into(),
            formula: s["formula"].as_str().unwrap_or("").into(),
            subst: s["subst"].as_str().unwrap_or("").into(),
            result: s["result"].as_str().unwrap_or("").into(),
            refs: s["cites"]
                .as_array()
                .map(|c| c.iter().map(|c| format!("NDS 2024 {} — {}", c["loc"].as_str().unwrap_or(""), c["title"].as_str().unwrap_or(""))).collect())
                .unwrap_or_default(),
            ..Default::default()
        })
        .collect();
    let governing: Vec<ses_calc::Governing> = serde_json::from_value(g["outcome"]["governing"].clone()).unwrap();
    let m = calc_members::wood_beam::WoodBeamCalc;
    let views = m.views(&input);
    let book = ses_book::preview("wood.beam").unwrap();
    let schema = m.schema();
    let meta = ses_report::Meta { title: "LVL girder with post (golden case)".into(), method: m.name().into(), method_id: format!("{} {}", m.id(), m.version()), ..Default::default() };
    let html = ses_report::textbook_html(&ses_report::Textbook {
        meta: &meta,
        book: Some(&book),
        schema: schema.as_ref(),
        value: &input,
        views: &views,
        steps: &steps,
        work: None,
        governing: &governing,
        passes: g["outcome"]["passes"].as_bool(),
        warnings: &[],
    });
    std::fs::write(out, html).unwrap();
}

/// The wood beam sheet is drawn from its page graph (ADR 0107): each
/// step's printed substitution, read back by the independent reader, gives
/// the printed result, and every step a topic of the book explains is still
/// explained.
#[test]
fn the_wood_beam_sheet_from_its_page_reads_back_true() {
    use ses_calc::Method;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens/wood.beam");
    let book = ses_book::parse::release();
    let book = book.book("wood.beam").expect("wood beam book");
    let m = calc_members::wood_beam::WoodBeamCalc;
    let mut read = 0;
    let mut wrong = Vec::new();
    let mut unexplained = std::collections::BTreeSet::new();
    for f in std::fs::read_dir(&dir).unwrap() {
        let g: Value = serde_json::from_str(&std::fs::read_to_string(f.unwrap().path()).unwrap()).unwrap();
        let input = g["input"].clone();
        let Ok(out) = m.run(&input, &[]) else { continue };
        let i: calc_members::wood_beam::WoodBeamInput = serde_json::from_value(input).unwrap();
        let r: calc_members::wood_beam::WoodBeamResult = serde_json::from_value(out.result.clone()).unwrap();
        for s in calc_members::wood_beam::page_steps(&i, &r) {
            if !s.n.contains('.') || s.n.matches('.').count() > 1 {
                continue; // a sealed node's inside: the method's own steps
            }
            for c in ses_report::verify::recheck(&s.subst, &s.result) {
                read += 1;
                if !c.agrees {
                    wrong.push(format!("{} {}: {} = {} printed {}", s.n, s.title, c.expr, c.computed, c.printed));
                }
            }
            if !s.group.eq("Result") && !book.topics.iter().any(|tp| step_matches(&s, &tp.steps)) {
                unexplained.insert(s.title.clone());
            }
        }
    }
    assert!(read > 100, "only {read} lines read back");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(unexplained.is_empty(), "steps no topic explains: {unexplained:?}");
}
