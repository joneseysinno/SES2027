//! Expressions in the load lists, on every method that has one: the row's
//! numbers are worked into the input the method reads, and the method runs
//! on them.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use ses_calc::exprs::{Exprs, apply};
use ses_calc::loads::{LoadList, TypedLoad};

/// A row as this method stores it, with nothing entered in it yet.
fn blank_row(method: &str) -> Value {
    match method {
        "retaining_wall" => json!({ "title": "Test", "kind": "Dead", "place": "WallTop", "value": 0.0 }),
        "concrete.special_shearwall" => json!({ "name": "Test", "kind": "wind", "kips": 0.0 }),
        _ => json!({ "label": "Test", "source": "entered" }),
    }
}

/// An expression for every column the row types in.
fn expressions(list: &LoadList, row: &Value) -> Exprs {
    let load: TypedLoad = serde_json::from_value(row.clone()).unwrap();
    let magnitudes = list.columns.iter().map(|c| (c.id.as_str(), "60 + 40/2"));
    [("width", "1' 6\" * 2"), ("height", "2*4")]
        .into_iter()
        .chain(magnitudes)
        .filter(|(col, _)| list.uses(&load, col))
        .map(|(col, e)| (format!("{}/0/{col}", list.path), e.to_string()))
        .collect()
}

#[test]
fn every_load_list_keeps_expressions() {
    let registry = crate::registry();
    let mut lists = Vec::new();
    for info in registry.infos() {
        let m = registry.find(&info.id).unwrap();
        let Some(schema) = m.schema() else { continue };
        for list in &schema.loads {
            let at = format!("{} {}", info.id, list.path);
            let row = blank_row(&info.id);
            let mut empty = m.blank();
            // One row in this list and none in the others.
            for other in &schema.loads {
                m.edit(&mut empty, &other.path, json!([]));
            }
            m.edit(&mut empty, &list.path, json!([row]));
            let exprs = expressions(list, &row);

            let mut worked = empty.clone();
            let changed = apply(&schema, &mut worked, &exprs).unwrap_or_else(|p| panic!("{at}: {p:?}"));
            let load: TypedLoad =
                serde_json::from_value(worked.pointer(&format!("{}/0", list.path)).unwrap().clone()).unwrap();
            for c in &list.columns {
                let a = load.amount(&c.id).unwrap_or_else(|| panic!("{at}: no {}", c.id));
                assert_eq!(a.value, 80.0, "{at} {}", c.id);
                assert_eq!(a.unit, list.magnitude_unit(&load, c), "{at} {}", c.id);
            }

            // The page is handed each change and makes the same input.
            let mut page = empty.clone();
            for path in changed {
                m.edit(&mut page, &path, worked.pointer(&path).unwrap().clone());
            }
            let page: Value = page.pointer(&list.path).unwrap().clone();
            assert_eq!(&page, worked.pointer(&list.path).unwrap(), "{at}");

            // The method reads what was worked out.
            let run = |input: &Value| registry.evaluate(&info.id, input, &BTreeMap::new());
            let (before, after) = (run(&empty), run(&worked));
            let after = after.unwrap_or_else(|e| panic!("{at}: {e:?}"));
            if let Ok(before) = before {
                assert_ne!(before.result, after.result, "{at}: the loads reached nothing");
            }
            lists.push(at);
        }
    }
    assert_eq!(lists.len(), 15, "{lists:?}");
}
