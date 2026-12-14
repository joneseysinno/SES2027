use super::*;

fn case(id: &str, group: Option<&str>, thk: f64, len: f64, words: &[&str], guess: &str, sure: f64) -> Case {
    Case {
        id: id.into(),
        name: id.to_string(),
        group: group.map(str::to_string),
        numbers: vec![("thickness".into(), thk), ("length".into(), len)],
        words: words.iter().map(|w| w.to_string()).collect(),
        guess: guess.into(),
        guess_sure: sure,
        links: vec![],
    }
}

fn settings() -> Settings {
    Settings { none_label: Some("none".into()), ..Settings::default() }
}

/// Office A: the reader calls thin pairs "a" (right) and 12-thick pairs
/// "a" too, but those are schedule rows the person rejects. Office B draws
/// real 12-thick ones, and the person keeps them.
fn lessons() -> Vec<Example> {
    let mut v = Vec::new();
    for i in 0..20 {
        let j = f64::from(i);
        v.push(Example::new(case(&format!("a-thin-{i:02}"), Some("A"), 5.5 + 0.05 * (j % 3.0), 10.0 + j, &["source cad", "outline"], "a", 0.85), "a"));
    }
    for i in 0..12 {
        let j = f64::from(i);
        v.push(Example::new(case(&format!("a-thick-{i:02}"), Some("A"), 12.0 + 0.1 * (j % 2.0), 3.0 + 0.2 * j, &["source scan"], "a", 0.65), "none"));
    }
    for i in 0..14 {
        let j = f64::from(i);
        v.push(Example::new(case(&format!("b-thick-{i:02}"), Some("B"), 12.0 + 0.1 * (j % 2.0), 20.0 + j, &["source cad", "outline"], "a", 0.75), "a"));
    }
    v
}

#[test]
fn with_no_lessons_the_reader_decides() {
    let m = Model::train(vec![], vec![], settings());
    let s = m.suggest(&case("x", None, 12.0, 3.0, &["source scan"], "a", 0.65));
    assert_eq!(s.label, "a");
    assert!(s.agrees);
    assert!((s.sure - 0.65).abs() < 1e-9, "{}", s.sure);
    assert!(s.reasons.iter().any(|r| r.starts_with("Still learning")));
}

#[test]
fn it_learns_an_office_habit() {
    let m = Model::train(lessons(), vec![], settings());
    // A short 12-thick pair on a scan from office A: rejected before.
    let s = m.suggest(&case("new-1", Some("A"), 12.05, 3.5, &["source scan"], "a", 0.65));
    assert_eq!(s.label, "none", "{s:#?}");
    assert!(!s.agrees);
    assert!(s.like.as_ref().is_some_and(|n| n.answer == "none"));
    // A thin one: still right.
    let s = m.suggest(&case("new-2", Some("A"), 5.5, 14.0, &["source cad", "outline"], "a", 0.85));
    assert_eq!(s.label, "a");
    assert!(s.sure > 0.85, "{}", s.sure);
}

#[test]
fn groups_keep_their_own_habits() {
    let m = Model::train(lessons(), vec![], settings());
    // Office B's long 12-thick pairs are kept.
    let s = m.suggest(&case("new-3", Some("B"), 12.0, 25.0, &["source cad", "outline"], "a", 0.75));
    assert_eq!(s.label, "a", "{s:#?}");
}

#[test]
fn a_broken_rule_costs_confidence_before_any_lesson() {
    let rules = vec![Rule::needs("c/", "in", &["a", "b*"], 0.3, "It has to sit in an a or a b.")];
    let m = Model::train(vec![], rules, settings());
    let mut c = case("o", None, 3.0, 3.0, &[], "c/x", 0.8);
    c.links = vec![("in".into(), "none".into())];
    let s = m.suggest(&c);
    assert!(s.reasons[0].starts_with("Breaks a rule as c/x"), "{:?}", s.reasons);
    // 80 % x 0.3 against 20 %: a near tie, so it is asked about early.
    assert!(s.sure < 0.6, "{s:#?}");
    assert!(s.doubt().0 > 0.9);
    c.links = vec![("in".into(), "b2".into())];
    let s = m.suggest(&c);
    assert_eq!(s.label, "c/x");
    assert!((s.sure - 0.8).abs() < 1e-9);
}

#[test]
fn training_does_not_depend_on_order() {
    let mut l = lessons();
    let a = Model::train(l.clone(), vec![], settings());
    l.reverse();
    let b = Model::train(l, vec![], settings());
    let c = case("q", Some("A"), 11.0, 6.0, &["source scan", "outline"], "a", 0.6);
    assert_eq!(a.suggest(&c), b.suggest(&c));
}

#[test]
fn a_case_is_never_its_own_nearest() {
    let l = lessons();
    let m = Model::train(l.clone(), vec![], settings());
    let n = m.nearest(&l[0].case, 1);
    assert_ne!(n[0].id, l[0].case.id);
}

#[test]
fn least_sure_first() {
    let m = Model::train(lessons(), vec![], settings());
    let cases = [
        case("sure", Some("A"), 5.5, 14.0, &["source cad", "outline"], "a", 0.85),
        case("odd", Some("A"), 12.0, 3.2, &["source scan"], "a", 0.65),
        case("mid", None, 9.0, 8.0, &["source scan", "outline"], "a", 0.6),
    ];
    let s: Vec<Suggestion> = cases.iter().map(|c| m.suggest(c)).collect();
    let order = review_order(&s);
    assert_eq!(*order.last().unwrap(), 0, "{s:#?}");
}

#[test]
fn answers_and_telling_words() {
    let m = Model::train(lessons(), vec![], settings());
    let a = m.answers(Some("A"));
    assert_eq!(a[0], ("a".into(), "a".into(), 20));
    assert_eq!(a[1], ("a".into(), "none".into(), 12));
    let w = m.telling_words(Some("A"), 3);
    assert!(w.iter().any(|(word, label, _, _)| word == "source scan" && label == "none"), "{w:?}");
}

#[test]
fn group_style_and_likeness() {
    let mut a = StyleTally { sets: 1, ..Default::default() };
    a.add_sheet(36.0, 24.0);
    for _ in 0..50 {
        a.add_text(3.0 / 32.0);
    }
    for _ in 0..12 {
        a.add_text(1.0 / 8.0);
    }
    for _ in 0..3 {
        a.add_text(0.25);
    }
    a.add_line("A-FLOR-X", 0.014, 300.0);
    a.add_line("A-ANNO-DIMS", 0.004, 200.0);
    a.add_line("A-ANNO-TEXT", 0.007, 100.0);
    let h = a.usual();
    assert_eq!(h.sheet_in, Some([36.0, 24.0]));
    assert_eq!(h.text_in.len(), 3);
    assert!((h.text_in[0] - 3.0 / 32.0).abs() < 0.005);
    assert_eq!(h.pens_in, [0.004, 0.014, 0.014]);
    assert_eq!(h.layers[0].0, "A-FLOR-X");
    assert!((h.text_near(0.1).unwrap() - 3.0 / 32.0).abs() < 0.005);

    let mut b = a.clone();
    assert!((likeness(&a, &b).unwrap() - 1.0).abs() < 1e-9);
    b.merge(&a);
    assert_eq!(b.sets, 2);
    let mut c = StyleTally::default();
    c.add_line("S-OTHER", 0.01, 100.0);
    c.add_text(0.2);
    assert!(likeness(&a, &c).unwrap() < 0.2);
    assert_eq!(likeness(&a, &StyleTally::default()), None);
}

/// The suggestions for a fixed set of lessons, written out: a change in
/// the learner's numbers shows up here and has to be recorded on purpose
/// (`SES_GOLDEN_UPDATE=1 cargo test -p ses-learn`).
#[test]
fn golden_suggestions() {
    let rules = vec![Rule::needs("c/", "in", &["a"], 0.4, "It has to sit in an a.")];
    let m = Model::train(lessons(), rules, settings());
    let mut cases = [
        case("g1", Some("A"), 12.0, 3.0, &["source scan"], "a", 0.65),
        case("g2", Some("A"), 5.6, 12.0, &["source cad", "outline"], "a", 0.85),
        case("g3", Some("B"), 12.1, 22.0, &["source cad", "outline"], "a", 0.75),
        case("g4", None, 8.0, 8.0, &["source scan", "outline"], "a", 0.6),
        case("g5", Some("C"), 12.0, 4.0, &["source scan"], "a", 0.65),
        case("g6", Some("A"), 3.0, 3.0, &[], "c/x", 0.85),
    ];
    cases[5].links = vec![("in".into(), "none".into())];
    let out: Vec<Suggestion> = cases.iter().map(|c| m.suggest(c)).collect();
    let text = serde_json::to_string_pretty(&out).unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/goldens/suggestions.json");
    if std::env::var("SES_GOLDEN_UPDATE").is_ok() || !path.exists() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, want, "the learner's suggestions changed; record with SES_GOLDEN_UPDATE=1 if meant");
}
