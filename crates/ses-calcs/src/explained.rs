//! Every input explains itself (aj, 2026-12-23: "need info button for every
//! input with code, example and other notes"; ADR 0138).

/// Calculators whose inputs do not all have their info yet. Take one off
/// when it does; a new calculator may not be added.
const NOT_YET: &[&str] = &[
    "concrete.beam",
    "concrete.column",
    "concrete.special_shearwall",
    "crane_pad_bearing",
    "retaining_wall",
    "wood_diaphragm",
    "wood_shearwall",
];

#[test]
fn every_input_says_what_it_is_with_a_code_and_an_example() {
    let mut problems = Vec::new();
    for m in crate::registry().iter() {
        let Some(s) = m.schema() else { continue };
        let lacks = s.unexplained();
        match (lacks.is_empty(), NOT_YET.contains(&m.id())) {
            (false, false) => problems.push(format!("{}:\n  {}", m.id(), lacks.join("\n  "))),
            (true, true) => problems.push(format!("{} is explained now: take it off NOT_YET", m.id())),
            _ => {}
        }
    }
    assert!(problems.is_empty(), "inputs with no info (help, example, code or basis):\n{}", problems.join("\n"));
}

/// A blank box may not be a mystery: where a calculator says what its blank
/// boxes mean, each box of the engineer's own values has an answer or has no
/// part in the sheet, and the names it offers can be typed.
#[test]
fn a_blank_box_of_the_engineers_has_an_answer() {
    for id in ["wood.beam", "wood.column"] {
        let m = crate::registry();
        let m = m.find(id).expect("registered");
        let (schema, blank) = (m.schema().expect("a schema"), m.blank());
        let in_use = m.in_use(&blank);
        assert!(in_use.len() > 20, "{id}: {}", in_use.len());
        for u in &in_use {
            assert!(schema.input(&u.path).is_some(), "{id}: {} has no box", u.path);
            assert!(u.value.is_finite() && !u.why.is_empty(), "{id}: {}", u.path);
        }
        for d in m.derived(&blank) {
            assert!(ses_formula::is_name(&d.name) && d.value.is_finite(), "{id}: {}", d.name);
        }
    }
}
