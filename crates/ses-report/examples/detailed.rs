//! Prints the detailed results of a method's golden cases as HTML, to look
//! at the step pictures: `cargo run -p ses-report --example detailed --
//! wood.column /tmp/out.html`.

fn main() {
    let mut args = std::env::args().skip(1);
    let id = args.next().expect("method id");
    let out = args.next().unwrap_or_else(|| "/tmp/detailed.html".into());
    let reg = ses_calcs::registry();
    if id == "all" {
        for m in reg.iter() {
            let input = m.blank();
            match m.evaluate(ses_calc::Inputs::new(&input, &Default::default())) {
                Ok(o) => {
                    let w = m.work(&input, &o);
                    println!("{:24} steps {:3} figures {:3} bare {:3} no-body {:3} open {}", m.id(), w.steps.len(), w.figures.len(), w.bare_steps().len(), w.steps_without_body().len(), w.open_bodies().len());
                }
                Err(e) => println!("{:24} blank fails: {e}", m.id()),
            }
        }
        return;
    }
    let m = reg.iter().find(|m| m.id() == id).expect("no such method");
    let meta = ses_report::Meta { title: m.name().into(), method: m.name().into(), method_id: m.id().into(), ..Default::default() };
    let mut r = ses_report::Report::new("Detailed results", &meta);
    let mut input = m.blank();
    // Optional third argument: JSON whose top-level keys replace the blank's.
    if let Some(patch) = args.next() {
        let p: serde_json::Value = serde_json::from_str(&patch).expect("patch is JSON");
        if let (Some(o), Some(p)) = (input.as_object_mut(), p.as_object()) {
            for (k, v) in p {
                o.insert(k.clone(), v.clone());
            }
        }
    }
    let outcome = m.evaluate(ses_calc::Inputs::new(&input, &Default::default())).expect("evaluates");
    let work = m.work(&input, &outcome);
    r.ratios(&outcome.governing).key_results(&work.key).detailed_steps(&work);
    std::fs::write(&out, r.finish()).expect("write");
    println!("{out}: {} steps, {} figures", work.steps.len(), work.figures.len());
}
