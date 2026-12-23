//! Writes the one-page, detailed and audit views of every method's golden
//! cases as HTML, to look at or to count pages:
//! `cargo run -p ses-report --example slices -- /tmp/out [method]`.
//! A calculator's own result tables live with its screen, so they are not
//! here; a criteria sheet's are.

use ses_report::{Meta, Sheet, Slice};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("output folder"));
    let only = args.next();
    std::fs::create_dir_all(&out).expect("output folder");
    let reg = ses_calcs::registry();
    for m in reg.iter().filter(|m| only.as_deref().is_none_or(|o| o == m.id())) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens").join(m.id());
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.path()).expect("golden")).expect("json");
            let (input, bound) = (g["input"].clone(), serde_json::from_value(g["bound"].clone()).unwrap_or_default());
            let Ok(o) = m.evaluate(ses_calc::Inputs::new(&input, &bound)) else { continue };
            let criteria = serde_json::from_value(input.clone()).ok().and_then(|c| ses_criteria::criteria_work(m.id(), &c)).and_then(Result::ok);
            let own = criteria.as_ref().map(|c| ses_report::Report::parts(|r| ses_report::criteria::tables(r, c))).unwrap_or_default();
            let (work, views, schema) = (m.work(&input, &o), m.views(&input), m.schema().unwrap_or_default());
            let case = f.path().file_stem().expect("name").to_string_lossy().to_string();
            let meta = Meta { title: case.replace('_', " "), method: m.name().into(), method_id: format!("{} {}", m.id(), m.version()), ..Default::default() };
            let book = ses_book::preview(m.id());
            let sheet = Sheet {
                meta: &meta,
                governing: &o.governing,
                passes: o.passes,
                own: &own,
                schedules: &[],
                options: None,
                schema: criteria.is_none().then_some(&schema),
                input: &input,
                exprs: &Default::default(),
                in_use: &m.in_use(&input),
                views: &views,
                work: &work,
                warnings: criteria.as_ref().map(|c| c.notes.as_slice()).unwrap_or(&o.warnings),
                book: book.as_ref(),
            };
            for s in Slice::built_in() {
                let name = format!("{}--{case}--{}.html", m.id(), s.name.to_lowercase().replace(' ', "-"));
                std::fs::write(out.join(name), ses_report::slice::page(&sheet, &s)).expect("write");
            }
        }
    }
}
