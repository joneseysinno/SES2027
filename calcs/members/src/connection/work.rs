//! The connection's detailed results: each step beside the joint, the yield
//! modes, or the free body of one fastener or connector.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{FreeBody, Role, num};
use ses_calc::sketch::Fill;
use ses_calc::work::Work;
use ses_wood::connection::{ConnCombo, ConnectionInput, ConnectionResult, Kind};

use super::describe::{joint, modes, used};

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    let (Ok(i), Ok(r)) = (
        serde_json::from_value::<ConnectionInput>(input.clone()),
        serde_json::from_value::<ConnectionResult>(outcome.result.clone()),
    ) else {
        return Work::from_result(&outcome.result);
    };
    work_of(&i, &r)
}

fn body(id: &str, title: &str, to: [f64; 2], forces: &[([f64; 2], &str)]) -> FreeBody {
    let mut b = FreeBody::new(id, title);
    b.node("F", [0.0, 0.0]);
    b.node("H", to);
    b.member("m", "F", "H", 0.0, Fill::Structure);
    for (f, what) in forces {
        // Applied and held on one line, so no moment is left over.
        b.force("F", *f, what.to_string(), Role::Applied);
        b.force("H", [-f[0], -f[1]], "Held by the other member", Role::Reaction);
    }
    b.balanced()
}

/// One fastener or connector under check `name` in combination `c`: its
/// share of the force, held by the other member.
fn share(i: &ConnectionInput, r: &ConnectionResult, name: &str, c: &ConnCombo) -> FreeBody {
    let n = r.fastener.as_ref().map(|f| f.n).or(r.hardware.as_ref().map(|h| h.n)).unwrap_or(1.0);
    let one = if r.fastener.is_some() { "one fastener" } else { "one connector" };
    let title = format!("Free body, {one}, {} (ASD)", c.name);
    let id = format!("fbd-{}-{}", name.to_lowercase().replace(' ', "-"), c.name);
    let d = c.demand.map(|v| v / n);
    match (i.kind, name) {
        (Kind::Fasteners, "Withdrawal" | "Head pull-through") => body(&id, &title, [0.5, 0.0], &[([-d[1], 0.0], "Its share of the pull")]),
        (Kind::Fasteners, "Lateral and withdrawal together") => {
            // Drawn along the resultant, which both members see.
            let (v, t) = (d[0], d[1]);
            let r = v.hypot(t).max(1e-9);
            body(&id, &title, [0.5 * t / r, 0.5 * v / r], &[([-t, -v], "Its share of both")])
        }
        (Kind::Fasteners | Kind::Angle | Kind::Strap, _) => body(&id, &title, [0.5, 0.0], &[([d[0], 0.0], "Its share of the force")]),
        (_, "Uplift") => body(&id, &title, [0.0, 0.5], &[([0.0, d[1]], "Its share of the uplift")]),
        (_, "Lateral force") => body(&id, &title, [0.5, 0.0], &[([d[2], 0.0], "Its share of the sideways force")]),
        _ => body(&id, &title, [0.0, -0.5], &[([0.0, -d[0]], "Its share of the download")]),
    }
}

pub fn work_of(i: &ConnectionInput, r: &ConnectionResult) -> Work {
    let mut w = Work::of_steps(&r.steps);
    for (n, t) in w.titles() {
        if let Some((name, combo)) = t.split_once(", ")
            && let Some(c) = r.combos.iter().find(|c| c.name == combo)
        {
            w.add_body(&n, share(i, r, name, c));
            continue;
        }
        match (t.as_str(), &r.fastener) {
            ("Forces on the connection", _) => {
                w.add_view(&n, used(r));
                w.add_view(&n, joint(i, Some(r)));
            }
            ("Dowel bearing and fastener bending strength" | "Reduction term" | "Yield modes" | "Adjusted lateral value", Some(f)) => w.add_view(&n, modes(f)),
            _ => w.add_view(&n, joint(i, Some(r))),
        }
    }
    let mut key = vec![("Connection".to_string(), r.label.clone())];
    if let Some(f) = &r.fastener {
        key.push(("One fastener".into(), format!("Z = {} lb (mode {}), {} lb with every factor but CD", num(f.z.round()), f.governs, num(f.z_all.round()))));
    }
    if let Some(h) = &r.hardware {
        key.push(("Fasteners".into(), h.fasteners.clone()));
        key.push(("Loads from".into(), h.source.clone()));
    }
    for x in &r.items {
        let text = if x.unit == "lb" { format!("{} / {} lb = {:.0}% ({})", num(x.demand.round()), num(x.capacity.round()), 100.0 * x.ratio, x.combo) } else { format!("{:.0}% ({})", 100.0 * x.ratio, x.combo) };
        key.push((x.name.clone(), text));
    }
    key.truncate(ses_calc::work::SUMMARY_KEY_ROWS);
    w.key = key;
    w
}
