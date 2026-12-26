//! Whether a sheet still holds the example it opened with.
//!
//! A new sheet starts from [`Method::blank`]: complete numbers, so that it
//! runs and draws at once. Until an engineer types the job's own values its
//! result belongs to no job, and the sheet says so (ADR 0166).

use serde_json::Value;

use crate::Method;

/// What the sheet and its prints say while [`untouched`].
pub const EXAMPLE_NOTE: &str = "These are the example values every new sheet opens with, not this job's. Type the real sizes and loads; the result is for the example until then.";

/// Whether nobody has typed on this input yet. Left out of the comparison:
/// what fills by itself (project links, the project's code edition and wood)
/// and the pick a sizing table makes (`choice_fields`).
pub fn untouched(method: &dyn Method, input: &Value) -> bool {
    matches_blank(method, input, &[])
}

/// [`untouched`] for a sheet made in a project, which may have started it
/// with its own limits, spacings and dead loads ([`Method::start_fields`]).
/// Those cannot say whether an engineer typed them, so the store does: a
/// change to one makes the sheet's values its own.
pub fn untouched_in_project(method: &dyn Method, input: &Value) -> bool {
    matches_blank(method, input, method.start_fields())
}

fn matches_blank(method: &dyn Method, input: &Value, more: &[&str]) -> bool {
    let bare = |v: &Value| {
        let mut v = v.clone();
        let own = method.links().iter().map(|l| l.path);
        for path in own.chain(method.choice_fields().iter().copied()).chain(more.iter().copied()).chain(["/asce7", "/wood_from", "/ridge_stock"]) {
            drop_path(&mut v, path);
        }
        v
    };
    same(&bare(&method.blank()), &bare(input))
}

/// Whether an engineer typed over one of the [`Method::start_fields`]
/// between `was` and `now`. One a sizing table picks (a stud's spacing) or a
/// link fills may differ with nobody typing.
pub fn start_changed(method: &dyn Method, was: &Value, now: &Value) -> bool {
    let fills = |p: &str| method.choice_fields().contains(&p) || method.links().iter().any(|l| l.path == p);
    method.start_fields().iter().filter(|p| !fills(p)).any(|p| match (was.pointer(p), now.pointer(p)) {
        (Some(a), Some(b)) => !same(a, b),
        _ => false,
    })
}

fn drop_path(v: &mut Value, path: &str) {
    if let Some((at, key)) = path.rsplit_once('/')
        && let Some(Value::Object(m)) = v.pointer_mut(at)
    {
        m.remove(key);
    }
}

/// Equal as inputs: 12 is 12.0, and a missing field is an empty one.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => x
            .keys()
            .chain(y.keys())
            .all(|k| same(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null))),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_and_missing_fields_compare_as_inputs() {
        assert!(same(&json!({ "span": 12, "note": null }), &json!({ "span": 12.0 })));
        assert!(!same(&json!({ "span": 12 }), &json!({ "span": 13 })));
        assert!(!same(&json!([1]), &json!([1, 2])));
    }
}
