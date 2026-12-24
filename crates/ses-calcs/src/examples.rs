//! A new sheet is marked as an example until it is edited (ADR 0165).

use ses_calc::example::untouched;

#[test]
fn a_new_sheet_is_an_example_and_a_job_is_not() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("goldens");
    let mut jobs = 0;
    for m in crate::registry().iter() {
        assert!(untouched(m.as_ref(), &m.blank()), "{}: its own blank", m.id());
        for f in std::fs::read_dir(root.join(m.id())).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            // The joist sheet's example is the Bailey loft itself.
            let same = (m.id(), name.as_str()) == ("floor_joist", "bailey_loft.json");
            if !name.starts_with("bailey") || same {
                continue;
            }
            let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.path()).unwrap()).unwrap();
            assert!(!untouched(m.as_ref(), &g["input"]), "{}", f.path().display());
            jobs += 1;
        }
    }
    assert!(jobs > 10, "{jobs} Bailey cases");
}
