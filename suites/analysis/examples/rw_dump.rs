//! Dumps a cantilever design with a slab and wind at the top: the sheet as
//! text, plus the drawings and the printable report, into the folder given.
//! `cargo run --release -p suite-analysis --example rw_dump -- <out dir> [W plf]`
use suite_analysis::retaining_wall::*;

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let mut i = Inputs::cantilever_example();
    i.cant.slab = true;
    i.cant.wind_top = std::env::args()
        .nth(2)
        .map(|s| s.parse().unwrap())
        .unwrap_or(400.0);
    i.cant.seismic_top = 250.0;
    let t = std::time::Instant::now();
    let s = solve(&i);
    println!("solve {:?}\n{} {}", t.elapsed(), s.ok, s.message);
    let r = analyze(&s.inputs);
    for st in &r.steps {
        println!(
            "\n## {} {}\nF: {}\nS: {}\nR: {}\nC: {:?}",
            st.n,
            st.title,
            st.formula,
            st.subst,
            st.result,
            st.check.as_ref().map(|c| (&c.text, c.ok))
        );
    }
    println!("{:?}", r.warnings);
    let p = std::path::Path::new(&out);
    std::fs::write(p.join("rw_detail.svg"), detail_svg(&s.inputs, &r)).unwrap();
    std::fs::write(p.join("rw_loads.svg"), loads_svg(&s.inputs, &r)).unwrap();
    std::fs::write(
        p.join("rw_report.html"),
        report_html(&s.inputs, &r, &s.message),
    )
    .unwrap();
}
