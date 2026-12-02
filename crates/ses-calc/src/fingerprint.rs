//! A stable hash of everything a result depends on.
//!
//! Same fingerprint means the stored outcome is still valid and need not be
//! recomputed. It also proves the desktop's live preview and the server's
//! saved result came from identical inputs.

use std::collections::BTreeMap;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::version::MethodVersion;

/// JSON with object keys sorted at every level, so that key order (which
/// depends on how a value was built) never changes the hash.
pub fn canonical(value: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(map) => {
                let ordered: BTreeMap<&String, Value> =
                    map.iter().map(|(k, v)| (k, sorted(v))).collect();
                let mut out = serde_json::Map::new();
                for (k, v) in ordered {
                    out.insert(k.clone(), v);
                }
                Value::Object(out)
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    // serde_json may keep insertion order (feature `preserve_order`), so
    // write the sorted tree out by hand rather than trusting Map's order.
    fn write(v: &Value, out: &mut String) {
        match v {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                out.push('{');
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&serde_json::to_string(k).unwrap_or_default());
                    out.push(':');
                    write(&map[k.as_str()], out);
                }
                out.push('}');
            }
            Value::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(item, out);
                }
                out.push(']');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut out = String::new();
    write(&sorted(value), &mut out);
    out
}

/// `sha256(id, version, inputs, bound ports)` as lowercase hex.
pub fn fingerprint(
    id: &str,
    version: MethodVersion,
    input: &Value,
    bound: &BTreeMap<String, Value>,
) -> String {
    let mut h = Sha256::new();
    h.update(id.as_bytes());
    h.update([0]);
    h.update(version.to_string().as_bytes());
    h.update([0]);
    h.update(canonical(input).as_bytes());
    for (port, value) in bound {
        h.update([0]);
        h.update(port.as_bytes());
        h.update([0]);
        h.update(canonical(value).as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn key_order_does_not_matter_but_values_do() {
        let v = MethodVersion::new(1, 0, 0);
        let b = BTreeMap::new();
        let a = fingerprint("m", v, &json!({"a": 1, "b": {"c": 2, "d": 3}}), &b);
        let c = fingerprint("m", v, &json!({"b": {"d": 3, "c": 2}, "a": 1}), &b);
        assert_eq!(a, c);
        assert_ne!(a, fingerprint("m", v, &json!({"a": 2, "b": {"c": 2, "d": 3}}), &b));
        assert_ne!(a, fingerprint("m", MethodVersion::new(1, 0, 1), &json!({"a": 1, "b": {"c": 2, "d": 3}}), &b));
        assert_eq!(a.len(), 64);
    }
}
