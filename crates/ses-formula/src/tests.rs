use super::*;

fn ev(src: &str, vars: &[(&str, f64)]) -> f64 {
    let m: HashMap<String, f64> = vars.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    parse(src).unwrap().eval(&m).unwrap()
}

#[test]
fn precedence_and_power() {
    assert_eq!(ev("1 + 2*3", &[]), 7.0);
    assert_eq!(ev("2^3^2", &[]), 512.0);
    assert_eq!(ev("-2^2", &[]), -4.0);
    assert_eq!(ev("+2 - -3", &[]), 5.0);
    assert_eq!(ev("(1+2)*3", &[]), 9.0);
    assert_eq!(ev("-2 * (1 + 2)", &[]), -6.0);
    assert!((ev("2*pi", &[]) - std::f64::consts::TAU).abs() < 1e-12);
}

#[test]
fn both_old_languages_parse() {
    // Code library: comparisons, if, exp/ln.
    assert_eq!(ev("if(x <= 2, 10, 20)", &[("x", 2.0)]), 10.0);
    assert_eq!(ev("if(x <= 2, 10, 20)", &[("x", 2.5)]), 20.0);
    assert!((ev("exp(ln(5))", &[]) - 5.0).abs() < 1e-12);
    assert_eq!(ev("1.5e3", &[]), 1500.0);
    // Prototype sizes: rounding, angles, dotted names.
    assert_eq!(ev("ceil((L - b) / s)", &[("L", 100.0), ("b", 3.0), ("s", 16.0)]), 7.0);
    assert!((ev("deg(atan(12 / 12))", &[]) - 45.0).abs() < 1e-9);
    assert_eq!(ev("level1.cover.d + 1", &[("level1.cover.d", 2.0)]), 3.0);
    assert_eq!(ev("max(1, 4, 2) - min(3, 2)", &[]), 2.0);
}

#[test]
fn if_reads_only_the_branch_taken() {
    assert_eq!(ev("if(x > 0, 1/x, y)", &[("x", 4.0)]), 0.25);
    assert_eq!(ev("if(x > 0, missing, 7)", &[("x", 0.0)]), 7.0);
}

#[test]
fn names_sorted_and_in_order() {
    let e = parse("b*a + c.d - b + pi").unwrap();
    assert_eq!(e.names().into_iter().collect::<Vec<_>>(), ["a", "b", "c.d"]);
    let mut v = vec!["z".to_string()];
    e.names_into(&mut v);
    assert_eq!(v, ["z", "b", "a", "c.d"]);
    assert_eq!(parse("0.7*Ce*2").unwrap().constants(), [0.7, 2.0]);
}

#[test]
fn values_from_any_map_or_closure() {
    let e = parse("a + 1").unwrap();
    let mut b = BTreeMap::new();
    b.insert("a".to_string(), 2.0);
    assert_eq!(e.eval(&b).unwrap(), 3.0);
    assert_eq!(e.eval(&|n: &str| (n == "a").then_some(5.0)).unwrap(), 6.0);
}

#[test]
fn errors_name_the_problem() {
    assert!(parse("1 +").unwrap_err().contains("ends too soon"));
    assert!(parse("foo(1)").unwrap_err().contains("unknown function"));
    assert!(parse("").is_err());
    assert!(parse("2 3").unwrap_err().contains("after the formula"));
    assert!(parse("a $ b").is_err());
    let e = parse("a*nope").unwrap().eval(&HashMap::new()).unwrap_err();
    assert!(e.contains("`a`"));
    assert!(parse("sqrt(1, 2)").unwrap().eval(&HashMap::new()).is_err());
    assert!(parse("if(1, 2)").unwrap().eval(&HashMap::new()).is_err());
    // IEEE arithmetic; eval_finite refuses what is not a number.
    assert_eq!(ev("1/0", &[]), f64::INFINITY);
    assert!(eval_finite("1/0", &HashMap::new()).is_err());
}

#[test]
fn printing_round_trips() {
    for s in [
        "a + b*c",
        "(a + b)*c",
        "a - (b - c)",
        "a/(b*c)",
        "2^3^2",
        "(2^3)^2",
        "-2^2",
        "(-2)^2",
        "-(a + b)",
        "if(x <= 2, 10, min(a, b))",
        "M*12/S",
        "a - b + c",
        "x < y + 1",
        "level1.cover.d*2",
        "b*d^3/12",
    ] {
        let e = parse(s).unwrap();
        let printed = e.to_string();
        assert_eq!(parse(&printed).unwrap(), e, "{s} printed as {printed}");
    }
    assert_eq!(parse("(a+b)*c").unwrap().to_string(), "(a + b)*c");
    assert_eq!(parse("b*d^3/12").unwrap().to_string(), "b*d^3/12");
}

/// One formula language (ADR 0104): a new hand-written expression parser
/// anywhere in the workspace fails here. The three listed read numbers
/// *with units* (an input field, printed sheet lines, unit text), a job the
/// formula language does not do yet; they are the only exceptions.
#[test]
fn no_second_formula_parser() {
    const UNIT_READERS: [&str; 3] = [
        "crates/ses-ui/src/expr.rs",
        "crates/ses-report/src/verify.rs",
        "crates/ses-units/src/parse.rs",
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for top in ["crates", "calcs", "suites"] {
        walk(&root.join(top), &mut |p, text| {
            if text.contains("struct Parser") || text.contains("fn lex(") {
                let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                if !rel.starts_with("crates/ses-formula/") && !UNIT_READERS.contains(&rel.as_str()) {
                    found.push(rel);
                }
            }
        });
    }
    assert!(found.is_empty(), "use ses_formula instead of a new parser in {found:?}");
}

fn walk(dir: &std::path::Path, f: &mut dyn FnMut(&std::path::Path, &str)) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if !matches!(p.file_name().and_then(|n| n.to_str()), Some("target" | "pkg" | "node_modules")) {
                walk(&p, f);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            if let Ok(t) = std::fs::read_to_string(&p) {
                f(&p, &t);
            }
        }
    }
}
