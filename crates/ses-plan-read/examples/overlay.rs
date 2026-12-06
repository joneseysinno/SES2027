//! An SVG of what was read, in page points, to lay over the page:
//! `cargo run -p ses-plan-read --example overlay -- set.pdf 1 > read.svg`
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let s = ses_plan_read::read_page(&std::fs::read(&a[1]).unwrap(), a[2].parse().unwrap()).unwrap();
    let mut out = format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {w} {h}'><g transform='translate(0,{h}) scale(1,-1)'>", w = s.width, h = s.height);
    for v in ses_plan_read::plans(&s, &Default::default()) {
        let k = v.ft_per_pt;
        let p = |q: [f64; 2]| [v.origin_pt[0] + q[0] / k, v.origin_pt[1] + q[1] / k];
        let o = &v.outline;
        let (a0, a1) = (p([o.x0, o.y0]), p([o.x1, o.y1]));
        out += &format!("<rect x='{}' y='{}' width='{}' height='{}' fill='none' stroke='#36c' stroke-width='1.5' stroke-dasharray='6 4'/>", a0[0], a0[1], a1[0] - a0[0], a1[1] - a0[1]);
        for st in &v.stairs {
            let (b0, b1) = (p([st.x0, st.y0]), p([st.x1, st.y1]));
            out += &format!("<rect x='{}' y='{}' width='{}' height='{}' fill='rgba(255,170,0,0.35)' stroke='#e80'/>", b0[0], b0[1], b1[0] - b0[0], b1[1] - b0[1]);
        }
        for w in &v.walls {
            let (pa, pb) = (p(w.a), p(w.b));
            let col = if w.exterior { "rgba(220,30,30,0.55)" } else { "rgba(0,150,60,0.6)" };
            out += &format!("<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='{col}' stroke-width='{}' stroke-linecap='butt'/>", pa[0], pa[1], pb[0], pb[1], w.thickness_in / 12.0 / k);
            for op in &w.openings {
                let l = w.length();
                let t0 = op.at_ft / l;
                let t1 = (op.at_ft + op.width_ft) / l;
                let q0 = [pa[0] + (pb[0] - pa[0]) * t0, pa[1] + (pb[1] - pa[1]) * t0];
                let q1 = [pa[0] + (pb[0] - pa[0]) * t1, pa[1] + (pb[1] - pa[1]) * t1];
                out += &format!("<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='#fff' stroke-width='{}' stroke-opacity='0.85'/>", q0[0], q0[1], q1[0], q1[1], w.thickness_in / 12.0 / k + 0.5);
            }
            let m = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
            out += &format!("<g transform='translate({},{}) scale(1,-1)'><text font-size='9' font-family='sans-serif' fill='#060' x='3' y='-3'>{}</text></g>", m[0], m[1], w.id);
        }
    }
    out += "</g></svg>";
    println!("{out}");
}
