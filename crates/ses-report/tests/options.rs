//! A sheet that lets the engineer pick a member prints every option picked,
//! with that member's own steps (ADR 0131). `SES_OPTIONS=dir` keeps the
//! printed pages.

use std::path::Path;

use serde_json::{Value, json};
use ses_calc::Method;
use ses_report::{Meta, OptionSheet, Report};

fn sheet(method: &dyn Method, input: &Value) -> OptionSheet {
    let out = method.run(input, &[]).unwrap();
    OptionSheet {
        label: method.chosen_label(input, &out).expect("a method with a choice names it"),
        passes: out.passes.unwrap_or(true),
        governing: out.governing.clone(),
        rows: vec![],
        work: method.work(input, &out),
        error: None,
    }
}

#[test]
fn every_picked_member_prints_its_own_steps() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens");
    let registry = ses_calcs::registry();
    for (id, golden, picks) in [
        ("wood.beam", "header_on_studs_and_hanger", vec![
            json!({ "member": "glulam", "glulam": "24F-V4", "width_in": 3.125, "depth_in": 7.5 }),
            json!({ "member": "sawn", "plies": 3.0, "nominal": "N2x10", "grade": "No2" }),
        ]),
        ("wood.column", "timber_post_eccentric_wind", vec![
            json!({ "kind": "glulam", "glulam": "24F-V4", "width_in": 5.125, "depth_in": 6.0 }),
        ]),
        ("concrete.column", "blank", vec![json!({ "b_in": 14.0, "h_in": 14.0, "bar": "N7" })]),
    ] {
        let text = std::fs::read_to_string(root.join(id).join(format!("{golden}.json"))).unwrap();
        let input = serde_json::from_str::<Value>(&text).unwrap()["input"].clone();
        let method = registry.get(id).unwrap();
        let own = sheet(method.as_ref(), &input);
        let options: Vec<OptionSheet> = picks.iter().map(|c| sheet(method.as_ref(), &method.with_choice(&input, c))).collect();
        let mut r = Report::new("Detailed results", &Meta { title: id.into(), ..Meta::default() });
        r.options_summary(&own, &options).options_detailed(&options);
        let html = r.finish();
        let mut last = 0;
        for (k, o) in options.iter().enumerate() {
            assert_ne!(o.label, own.label, "{id}: the option is another member");
            assert!(!o.work.steps.is_empty(), "{id}: {} has steps", o.label);
            let at = html.find(&format!("Option {}: {}", k + 1, ses_report::esc(&o.label))).unwrap_or_else(|| panic!("{id}: {} is not printed", o.label));
            assert!(at > last);
            last = at;
            for s in &o.work.steps {
                assert!(html[at..].contains(&ses_report::esc(ses_report::doc::own_title(s))), "{id}: {} is missing '{}'", o.label, s.title);
            }
        }
        if let Ok(dir) = std::env::var("SES_OPTIONS") {
            std::fs::write(Path::new(&dir).join(format!("{id}.html")), html).unwrap();
        }
    }
}
