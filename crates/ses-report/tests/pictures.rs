//! Every picture of every method draws from every recorded golden input:
//! no NaN in the SVG, and each input pod that names a picture finds it.
//! `SES_PICTURES=<file.html>` also writes them all to one page to look at.

use std::fmt::Write;
use std::path::Path;

use serde_json::Value;
use ses_report::svg::view_html;

#[test]
fn every_golden_input_draws_its_pictures() {
    let reg = ses_calcs::registry();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens");
    let mut page = String::from("<!doctype html><meta charset=utf-8><style>");
    page.push_str(ses_report::style::REPORT_CSS);
    page.push_str("</style><body><div class=page>");
    let mut bad = Vec::new();
    let mut drawn = 0;
    let mut dirs: Vec<_> = std::fs::read_dir(&root).unwrap().map(|d| d.unwrap().path()).collect();
    dirs.sort();
    for dir in dirs {
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
        files.sort();
        for f in files {
            let g: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            let Some(m) = g["method"].as_str().and_then(|id| reg.get(id)) else { continue };
            let input = &g["input"];
            let views = m.views(input);
            if let Some(schema) = m.schema() {
                for grp in schema.groups.iter().filter(|x| x.applies(input)) {
                    if let Some(id) = &grp.view {
                        if !views.iter().any(|v| &v.id == id) {
                            bad.push(format!("{}: pod {} names picture {id}, not drawn", f.display(), grp.id));
                        }
                    }
                }
            }
            if views.is_empty() {
                continue;
            }
            let _ = write!(page, "<h2>{} — {}</h2>", m.name(), f.file_stem().unwrap().to_string_lossy());
            for v in &views {
                let html = view_html(v);
                drawn += 1;
                if html.contains("NaN") || html.contains("\"inf") || html.contains("\"-inf") {
                    bad.push(format!("{}: picture {} has NaN or inf", f.display(), v.id));
                }
                page.push_str(&html);
            }
        }
    }
    page.push_str("</div>");
    if let Ok(out) = std::env::var("SES_PICTURES") {
        std::fs::write(out, &page).unwrap();
    }
    eprintln!("{drawn} pictures drawn");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
