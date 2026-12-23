fn main() {
    let reg = ses_calcs::registry();
    for m in reg.iter() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens").join(m.id());
        for f in std::fs::read_dir(dir).unwrap() {
            let f = f.unwrap().path();
            let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            let Ok(c) = serde_json::from_value::<ses_criteria::DesignCriteria>(g["input"].clone()) else { continue };
            let Some(Ok(w)) = ses_criteria::criteria_work(m.id(), &c) else { continue };
            let lines: usize = w.pods.iter().map(|p| p.lines.len()).sum();
            println!("== {} {} lines {lines} steps {}", m.id(), f.file_stem().unwrap().to_string_lossy(), w.work.steps.len());
            let mut bad = 0;
            for s in &w.work.steps {
                bad += ses_report::verify::recheck(&s.subst, &s.result).iter().filter(|r| !r.agrees).count();
                if std::env::args().nth(1).as_deref() == Some(m.id()) { println!("  {} [{}] {} | {} | {} | {} | {}", s.n, s.group, s.title, s.formula, s.subst, s.result, s.refs[0]); }
            }
            println!("   recheck differs {bad}");
        }
    }
}
