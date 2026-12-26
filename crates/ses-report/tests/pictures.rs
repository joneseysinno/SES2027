//! Every picture of every method draws from every recorded golden input:
//! no NaN in the SVG, and each input pod that names a picture finds it.
//! `SES_PICTURES=<file.html>` also writes them all to one page to look at.

use std::fmt::Write;
use std::path::Path;

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::sketch::View;
use ses_figure::check::{Faults, faults};
use ses_figure::{Page, layout, layout_print};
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
                    for id in grp.view.iter().chain(&grp.report) {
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

/// Every picture of every golden input, the inputs' and the steps'.
fn all_pictures() -> Vec<(String, View)> {
    let reg = ses_calcs::registry();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens");
    let mut out: Vec<(String, View)> = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .flat_map(|d| std::fs::read_dir(d.unwrap().path()).unwrap().map(|f| f.unwrap().path()))
        .collect();
    files.sort();
    for f in files {
        let g: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let Some(m) = g["method"].as_str().and_then(|id| reg.get(id)) else { continue };
        let name = format!("{}/{}", m.id(), f.file_stem().unwrap().to_string_lossy());
        out.extend(m.views(&g["input"]).into_iter().map(|v| (name.clone(), v)));
        // The wind pages' own pictures, beside their boxes.
        if m.id().starts_with("wind_")
            && let Ok(c) = serde_json::from_value::<ses_criteria::DesignCriteria>(g["input"].clone())
        {
            out.extend(ses_criteria::wind_input_views::input_pictures(&c, m.id(), "").all().into_iter().map(|v| (name.clone(), v)));
        }
        // The seismic page's, and the ground motion's on Site criteria.
        if ["seismic_building", "site_criteria"].contains(&m.id())
            && let Ok(c) = serde_json::from_value::<ses_criteria::DesignCriteria>(g["input"].clone())
        {
            use ses_criteria::seismic_input_views::{ground_pictures, input_pictures};
            let views = if m.id() == "site_criteria" { ground_pictures(&c) } else { input_pictures(&c).all() };
            out.extend(views.into_iter().map(|v| (name.clone(), v)));
        }
        // Roof snow's and building criteria's too.
        if [ses_criteria::SNOW_ID, ses_criteria::BUILDING_CRITERIA_ID].contains(&m.id())
            && let Ok(c) = serde_json::from_value::<ses_criteria::DesignCriteria>(g["input"].clone())
        {
            let views = if m.id() == ses_criteria::SNOW_ID { every_step(&c) } else { ses_criteria::building_input_views::all(&c) };
            out.extend(views.into_iter().map(|v| (name.clone(), v)));
        }
        if let Ok(o) = serde_json::from_value::<Outcome>(g["outcome"].clone()) {
            out.extend(m.work(&g["input"], &o).figures.into_iter().map(|s| (name.clone(), s.view)));
        }
    }
    out
}

/// The snow page's pictures with each roof step shown in turn.
fn every_step(c: &ses_criteria::DesignCriteria) -> Vec<View> {
    let first = ses_criteria::snow_input_views::snow_pictures(c, "");
    let steps = first.steps.clone();
    let mut out = first.all();
    out.extend(steps.iter().flat_map(|(id, _)| ses_criteria::snow_input_views::snow_pictures(c, id).step));
    out
}

/// What a drafter would mark up, at a narrow pod, a pod and a printed page.
/// The limits only go down: lower one when a change does better, and fix the
/// picture rather than raise it. `SES_FAULTS=1` lists what is left.
#[test]
fn pictures_read_at_every_width() {
    const LIMITS: [(&str, Page, Faults); 3] = [
        ("narrow", screen(360.0), Faults { smallest: 11.0, overlaps: 0, crossed: 5, cut_off: 0 }),
        ("pod", screen(560.0), Faults { smallest: 11.0, overlaps: 0, crossed: 2, cut_off: 0 }),
        ("print", PRINT, Faults { smallest: 11.0, overlaps: 0, crossed: 5, cut_off: 0 }),
    ];
    /// `layout_print` picks the height.
    const PRINT: Page = Page { width: 690.0, height: 335.0, hold: None, to_scale: true };
    const fn screen(width: f64) -> Page {
        Page { width, height: 400.0, hold: None, to_scale: false }
    }
    let list = std::env::var("SES_FAULTS").is_ok();
    let pictures = all_pictures();
    assert!(pictures.len() > 600, "{}", pictures.len());
    let mut bad = Vec::new();
    for (name, page, limit) in LIMITS {
        let mut sum = Faults { smallest: f64::INFINITY, ..Default::default() };
        for (from, v) in &pictures {
            let drawn = if page == PRINT { layout_print(&v.sketch) } else { layout(&v.sketch, &page) };
            let Some(d) = drawn else { continue };
            let f = faults(&d, page.width);
            if list && f.overlaps + f.crossed + f.cut_off > 0 {
                eprintln!("{name}: {from} {}: {f:?}", v.id);
            }
            sum.smallest = sum.smallest.min(f.smallest);
            sum.overlaps += f.overlaps;
            sum.crossed += f.crossed;
            sum.cut_off += f.cut_off;
        }
        eprintln!("{name}: {sum:?}");
        if sum.smallest < limit.smallest || sum.overlaps > limit.overlaps || sum.crossed > limit.crossed || sum.cut_off > limit.cut_off {
            bad.push(format!("{name}: {sum:?}, limit {limit:?}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
