//! Programs as data: what is wrong with them, and what they give.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use ses_calc::{Inputs, Method, MethodVersion, Outcome, page::ValueRole};

use crate::*;

#[cfg(feature = "server")]
mod store;

fn input(id: &str, label: &str, unit: &str, start: f64) -> InputDef {
    InputDef {
        id: id.into(),
        symbol: String::new(),
        label: label.into(),
        unit: unit.into(),
        group: "beam".into(),
        start,
        min: Some(0.0),
        max: None,
        help: String::new(),
    }
}

fn step(id: &str, label: &str, unit: &str, formula: Formula) -> Step {
    Step {
        id: id.into(),
        symbol: String::new(),
        label: label.into(),
        unit: unit.into(),
        group: "beam".into(),
        formula,
        role: Role::Worked,
        cites: Vec::new(),
    }
}

/// A simple beam in bending. `M = wL²/8 = 150·12²/8 = 2700 lb-ft`, and
/// `fb = 2700·12/21.39 = 1514.7 psi` by hand.
pub(crate) fn beam() -> Program {
    let mut ratio = step("r", "Bending", "", Formula::units("fb/Fb"));
    ratio.role = Role::Check;
    let mut stress = step("fb", "Bending stress", "psi", Formula::units("M/S"));
    stress.cites = vec![Cited { edition: "NDS 2024".into(), loc: "Eq. 3.3-2".into() }];
    Program {
        name: "Simple beam".into(),
        about: "Bending of a simple span.".into(),
        groups: vec![Group { id: "beam".into(), title: "Beam".into() }],
        inputs: vec![
            input("w", "Load", "plf", 150.0),
            input("L", "Span", "ft", 12.0),
            input("S", "Section modulus", "in³", 21.39),
            input("Fb", "Allowed stress", "psi", 1600.0),
        ],
        // Not in the order they run.
        steps: vec![ratio, stress, step("M", "Moment", "lb-ft", Formula::units("w*L^2/8"))],
    }
}

fn wrongs(p: &Program) -> String {
    p.problems().iter().map(|p| format!("[{}] {}\n", p.at, p.text)).collect()
}

fn starts(p: &Program) -> BTreeMap<String, f64> {
    p.inputs.iter().map(|i| (i.id.clone(), i.start)).collect()
}

fn method(versions: Vec<Program>) -> ProgramMethod {
    ProgramMethod::new("program.t".into(), versions.into_iter().map(std::sync::Arc::new).collect()).unwrap()
}

fn evaluate(m: &ProgramMethod, input: &Value) -> Result<Outcome, String> {
    m.evaluate(Inputs::new(input, &BTreeMap::new())).map_err(|e| e.to_string())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-4 * b.abs()
}

#[test]
fn a_program_works_out_as_by_hand() {
    let p = beam();
    assert_eq!(wrongs(&p), "");
    let page = p.run("t", &starts(&p)).unwrap();
    let v = |id: &str| page.get(id).unwrap().value;
    assert!(near(v("M"), 2700.0) && near(v("fb"), 1514.726) && near(v("r"), 0.946_704), "{:?}", page.numbers());
    assert!(page.problems().is_empty(), "{:?}", page.problems());
}

#[test]
fn a_conversion_left_in_is_pointed_out_and_a_wrong_unit_stops_it() {
    let mut p = beam();
    // Units alone cannot see this one: the answer is a stress, twelve times
    // too high.
    p.steps[1].formula = Formula::units("M*12/S");
    let found = p.problems();
    assert_eq!((found.len(), found[0].level, found[0].at.as_str()), (1, Level::Look, "fb"));
    assert!(found[0].text.contains("12") && found[0].text.contains("counted twice"), "{}", found[0].text);
    let page = p.run("t", &starts(&p)).unwrap();
    assert!(near(page.get("fb").unwrap().value, 12.0 * 1514.726));

    for (formula, why) in [
        ("M*S", "is a pressure"),
        ("M + S", "cannot add a moment and a volume"),
        ("12*Fb/Fb", "Give a number its unit"),
        ("M/Sx", "nothing on the sheet is called that"),
        ("M/(S", "does not read"),
        ("7.5*sqrt(Fb)", "square root of a pressure"),
    ] {
        p.steps[1].formula = Formula::units(formula);
        assert!(!p.runs(), "{formula}");
        assert!(wrongs(&p).contains(why), "{formula}: {}", wrongs(&p));
    }
    // A 12 that belongs to the equation is not a conversion.
    p.steps[1].formula = Formula::units("M/S");
    p.steps[2].formula = Formula::units("w*L^2/12");
    assert_eq!(wrongs(&p), "");
}

#[test]
fn a_code_equation_says_its_units() {
    let mut p = beam();
    p.inputs.push(input("fc", "Concrete strength", "ksi", 4.0));
    p.steps.push(step("fr", "Modulus of rupture", "psi", Formula::stated("7.5*sqrt(fc)", &[("fc", "psi")], "psi")));
    assert_eq!(wrongs(&p), "");
    let page = p.run("t", &starts(&p)).unwrap();
    assert!(near(page.get("fr").unwrap().value, 474.342), "ksi is converted to the psi the equation takes");

    for (formula, why) in [
        (Formula::stated("7.5*sqrt(fc)", &[], "psi"), "Say which unit the formula takes `fc` in"),
        (Formula::stated("7.5*sqrt(fc)", &[("fc", "in")], "psi"), "`fc` is a pressure"),
        (Formula::stated("7.5*sqrt(fc)", &[("fc", "psi")], "lb"), "is said to give a force"),
        (Formula::stated("7.5*sqrt(fc)", &[("fc", "psi"), ("L", "ft")], "psi"), "does not use"),
        (Formula::stated("7.5*sqrt(fc)", &[("fc", "stone")], "psi"), "does not know the unit `stone`"),
    ] {
        p.steps[3].formula = formula;
        assert!(wrongs(&p).contains(why), "{}", wrongs(&p));
    }
}

#[test]
fn what_is_wrong_is_said_where_it_is() {
    let change = |f: &dyn Fn(&mut Program)| {
        let mut p = beam();
        f(&mut p);
        wrongs(&p)
    };
    for (said, why) in [
        (change(&|p| p.name.clear()), "needs a name"),
        (change(&|p| p.steps.clear()), "works nothing out"),
        (change(&|p| p.inputs[0].id = "M".into()), "[M] Two values"),
        (change(&|p| p.inputs[0].id = "2w".into()), "cannot be a name"),
        (change(&|p| p.inputs[0].id = "sqrt".into()), "already means something"),
        (change(&|p| p.inputs[0].id = "psi".into()), "is a unit"),
        (change(&|p| p.inputs[0].unit = "furlong".into()), "[w] SES does not know the unit"),
        (change(&|p| p.inputs[0].group = "nowhere".into()), "not in any part"),
        (change(&|p| p.inputs[0].start = -1.0), "outside its own limits"),
        (change(&|p| p.inputs[0].start = f64::NAN), "must be numbers"),
        (change(&|p| p.steps[1].role = Role::Check), "has no unit"),
    ] {
        assert!(said.contains(why), "{why}: {said}");
    }
    // Round in a circle: only the steps in it are named, not `r` after them.
    let said = change(&|p| p.steps[2].formula = Formula::units("fb*S"));
    assert!(said.contains("[M] These steps wait on each other: M, fb.") && !said.contains("[r]"), "{said}");
    // Too much is refused before it is read.
    let deep = change(&|p| p.steps[1].formula = Formula::units(&format!("{}M{}", "(".repeat(400), ")".repeat(400))));
    assert!(deep.contains("too many brackets"), "{deep}");
}

#[test]
fn a_sheet_that_cannot_be_worked_out_says_which_step() {
    let mut p = beam();
    p.inputs[2].start = 0.0;
    let why = p.run("t", &starts(&p)).unwrap_err();
    assert!(why.starts_with("Bending stress: division by zero") && !why.contains("Bending:"), "{why}");
}

#[test]
fn it_is_a_calculator_like_any_other() {
    let m = method(vec![beam()]);
    let out = evaluate(&m, &m.blank()).unwrap();
    assert_eq!(out.passes, Some(true));
    assert_eq!(out.governing[0].label, "Bending");
    let schema = m.schema().unwrap();
    assert!(schema.validate(&m.blank()).is_empty());
    assert_eq!(schema.input("/L").unwrap().label, "Span");

    let heavy = evaluate(&m, &json!({"w": 300, "L": 12, "S": 21.39, "Fb": 1600})).unwrap();
    assert_eq!(heavy.passes, Some(false));
    let why = evaluate(&m, &json!({"w": -1, "L": 12, "S": 21.39, "Fb": 1600})).unwrap_err();
    assert!(why.contains("Load must be at least 0 plf"), "{why}");
    assert!(evaluate(&m, &json!({"w": 1})).unwrap_err().contains("Span: enter a number"));

    // The printed steps are the run, with units.
    let work = m.work(&m.blank(), &out);
    let stress = work.steps.iter().find(|s| s.title.contains("Bending stress")).unwrap();
    assert_eq!(stress.subst, "fb = 2700 lb-ft/21.39 in³");
    assert_eq!(stress.refs, ["NDS 2024 Eq. 3.3-2"]);
    assert!(m.not_for_issue().is_some());
}

#[test]
fn a_new_version_keeps_the_numbers_and_converts_them() {
    let mut two = beam();
    two.inputs[1].unit = "in".into();
    two.inputs[1].start = 100.0;
    two.inputs.remove(0);
    two.inputs.push(input("wt", "Total load", "plf", 99.0));
    two.steps[2].formula = Formula::units("wt*L^2/8");
    let m = method(vec![beam(), two]);
    assert_eq!(m.version(), MethodVersion::new(2, 0, 0));

    let old = json!({"w": 150, "L": 10, "S": 30, "Fb": 1600});
    let made_by_one = evaluate(&method(vec![beam()]), &old).unwrap();
    let now = m.migrate(MethodVersion::new(1, 0, 0), old.clone()).unwrap();
    assert_eq!(now["L"].as_f64().map(f64::round), Some(120.0), "10 ft is 120 in, not 10 in");
    assert_eq!((&now["S"], &now["wt"], now.get("w")), (&json!(30.0), &json!(99.0), None));
    let exprs = [("/L", "2*5"), ("/S", "15*2"), ("/w", "1")].map(|(a, b)| (a.to_string(), b.to_string())).into();
    let kept = m.migrate_exprs(MethodVersion::new(1, 0, 0), &old, exprs);
    assert_eq!(kept.keys().collect::<Vec<_>>(), ["/S"]);

    // A sheet made with version 1 still opens as version 1.
    let page = m.page(&old, &made_by_one).unwrap();
    assert!(page.get("w").is_some() && page.get("wt").is_none());
    assert!(page.differs(&page.run(&m.kernels(&old, &made_by_one).unwrap(), &BTreeMap::new())).is_empty());
}

/// The shipped concrete beam, its formulas as data. Each takes its numbers
/// in the units its page shows them in, as the Rust does; what its one sealed
/// node makes (the factored loads) is typed in.
fn concrete_beam(page: &ses_calc::page::Page) -> Program {
    let sealed: Vec<&String> = page.computes.iter().filter(|c| c.expr.is_none()).flat_map(|c| &c.makes).collect();
    let unit = |id: &str| page.get(id).unwrap().unit.clone();
    let mut p = Program {
        name: "Concrete beam".into(),
        groups: page.pods.iter().map(|g| Group { id: g.id.clone(), title: g.title.clone() }).collect(),
        ..Default::default()
    };
    for v in page.values.iter().filter(|v| v.role == ValueRole::Input || sealed.contains(&&v.id)) {
        p.inputs.push(InputDef {
            symbol: v.symbol.clone(),
            group: v.pod.clone(),
            min: None,
            ..input(&v.id, &format!("{} ({})", v.label, v.id), &v.unit, v.value)
        });
    }
    for c in page.computes.iter() {
        let Some(text) = &c.expr else { continue };
        let made = page.get(&c.makes[0]).unwrap();
        let reads: Vec<(&str, String)> = c.reads.iter().map(|r| (r.as_str(), unit(r))).filter(|(_, u)| !u.is_empty()).collect();
        let reads: Vec<(&str, &str)> = reads.iter().map(|(n, u)| (*n, u.as_str())).collect();
        p.steps.push(Step {
            symbol: made.symbol.clone(),
            group: c.pod.clone(),
            role: if made.role == ValueRole::Result { Role::Check } else { Role::Worked },
            cites: c.cites.iter().map(|c| Cited { edition: c.edition.clone(), loc: c.loc.clone() }).collect(),
            ..step(&made.id, &format!("{} ({})", c.name, made.id), &made.unit, Formula::stated(text, &reads, &made.unit))
        });
    }
    p
}

#[test]
fn the_concrete_beam_rebuilt_as_data_gives_its_recorded_answers() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens/concrete.beam");
    let mut cases = 0;
    let mut formulas = std::collections::BTreeSet::new();
    for file in std::fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        let case: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let recorded: Outcome = serde_json::from_value(case["outcome"].clone()).unwrap();
        let page = calc_members::ConcreteBeamCalc.page(&case["input"], &recorded).unwrap();
        let p = concrete_beam(&page);
        // Through the ledger's encoding, as a saved program is.
        let p: Program = ses_ports::cbor::decode(&ses_ports::cbor::encode(&p).unwrap()).unwrap();
        assert_eq!(p.problems().iter().filter(|p| p.level == Level::Wrong).collect::<Vec<_>>(), Vec::<&Problem>::new(), "{path:?}");
        let ran = p.run("t", &starts(&p)).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        for s in &p.steps {
            let (was, is) = (page.get(&s.id).unwrap().value, ran.get(&s.id).unwrap().value);
            assert!(ses_calc::evaluate::close(was, is), "{path:?} {}: recorded {was}, worked out {is}", s.id);
            formulas.insert((s.id.clone(), s.formula.text().to_string()));
        }
        cases += 1;
    }
    assert_eq!(cases, 5);
    println!("{} formulas ran", formulas.len());
    assert!(formulas.len() >= 50, "{} formulas ran", formulas.len());
}
