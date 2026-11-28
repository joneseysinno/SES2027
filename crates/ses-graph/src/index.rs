//! Turn a JSON node payload into indexed scalar properties for `Graph::find`.

use ruvector_graph::types::PropertyValue;
use serde_json::Value;

const PAYLOAD_KEY: &str = "_ses_payload";

pub(crate) fn payload_property(bytes: &[u8]) -> PropertyValue {
    PropertyValue::String(base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        bytes,
    ))
}

pub(crate) fn payload_from_property(value: &PropertyValue) -> Option<Vec<u8>> {
    match value {
        PropertyValue::String(s) => {
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, s).ok()
        }
        _ => None,
    }
}

pub(crate) fn payload_key() -> &'static str {
    PAYLOAD_KEY
}

/// Top-level scalars and one nested object level, under dotted names.
pub(crate) fn index_fields(payload: &[u8]) -> Vec<(String, PropertyValue)> {
    let Ok(value) = serde_json::from_slice::<Value>(payload) else {
        return Vec::new();
    };
    let Value::Object(map) = value else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, val) in map {
        push_scalar(&mut out, key.clone(), val);
    }
    out
}

fn push_scalar(out: &mut Vec<(String, PropertyValue)>, key: String, val: Value) {
    match val {
        Value::Null => {}
        Value::Bool(b) => out.push((key, PropertyValue::Boolean(b))),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push((key, PropertyValue::Integer(i)));
            } else if let Some(f) = n.as_f64() {
                out.push((key, PropertyValue::Float(f)));
            }
        }
        Value::String(s) => out.push((key, PropertyValue::String(s))),
        Value::Object(map) => {
            for (inner, v) in map {
                push_scalar(out, format!("{key}.{inner}"), v);
            }
        }
        Value::Array(_) => {}
    }
}
