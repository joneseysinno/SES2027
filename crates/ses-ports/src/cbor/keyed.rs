//! Keyed CBOR: for large domain shapes that keep evolving (calc inputs and
//! results, design criteria, drafting geometry).
//!
//! Small, stable records use numbered fields ([`super::encode`]). The big
//! shapes owned by `ses-criteria`, `ses-calc` and the calculators are
//! deeply nested, change often, and rely on serde's defaults so that a new
//! field reads old data. Numbering every field of every one of them would
//! tie stored data to a field order that people reorder freely. So these
//! are written as CBOR in which each record carries its own key table:
//!
//! ```text
//! [ ["span", "loads", "dead", "live"],      key table, each name once
//!   {0: 12.5, 1: [{2: 15, 3: 40}, {2: 10, 3: 40}]} ]
//! ```
//!
//! Map keys are numbers into the table, so a load table with fifty rows
//! names `dead` once, not fifty times. Numbers are binary (integers stay
//! integers, floats are exact `f64`). Nothing here is JSON: `serde_json`'s
//! `Value` is only the in-memory tree serde hands us.
//!
//! Use [`Keyed`] as a field of a numbered-field record:
//!
//! ```ignore
//! #[derive(minicbor::Encode, minicbor::Decode)]
//! struct CalcBody {
//!     #[n(0)] method: String,
//!     #[n(1)] input: Keyed<serde_json::Value>,
//! }
//! ```

use std::collections::HashMap;

use minicbor::data::Type;
use minicbor::decode::{Decoder, Error as DecodeError};
use minicbor::encode::{Encoder, Error as EncodeError, Write};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Number, Value};

/// A serde value stored as keyed CBOR.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Keyed<T>(pub T);

impl<T> Keyed<T> {
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<C, T: Serialize> minicbor::Encode<C> for Keyed<T> {
    fn encode<W: Write>(&self, e: &mut Encoder<W>, _: &mut C) -> Result<(), EncodeError<W::Error>> {
        let value = serde_json::to_value(&self.0)
            .map_err(|err| EncodeError::message(format!("not serializable: {err}")))?;
        let mut keys: Vec<&str> = Vec::new();
        let mut index: HashMap<&str, u32> = HashMap::new();
        collect_keys(&value, &mut keys, &mut index);
        e.array(2)?;
        e.array(keys.len() as u64)?;
        for k in &keys {
            e.str(k)?;
        }
        write_value(&value, &index, e)
    }
}

impl<'b, C, T: DeserializeOwned> minicbor::Decode<'b, C> for Keyed<T> {
    fn decode(d: &mut Decoder<'b>, _: &mut C) -> Result<Self, DecodeError> {
        let Some(2) = d.array()? else {
            return Err(DecodeError::message("keyed value: expected [keys, value]"));
        };
        let n = d
            .array()?
            .ok_or_else(|| DecodeError::message("keyed value: indefinite key table"))?;
        let mut keys = Vec::with_capacity(n as usize);
        for _ in 0..n {
            keys.push(d.str()?.to_string());
        }
        let value = read_value(d, &keys)?;
        serde_json::from_value(value)
            .map(Keyed)
            .map_err(|err| DecodeError::message(format!("keyed value does not fit: {err}")))
    }
}

fn collect_keys<'a>(v: &'a Value, keys: &mut Vec<&'a str>, index: &mut HashMap<&'a str, u32>) {
    match v {
        Value::Array(items) => items.iter().for_each(|i| collect_keys(i, keys, index)),
        Value::Object(map) => {
            for (k, v) in map {
                if !index.contains_key(k.as_str()) {
                    index.insert(k.as_str(), keys.len() as u32);
                    keys.push(k.as_str());
                }
                collect_keys(v, keys, index);
            }
        }
        _ => {}
    }
}

fn write_value<W: Write>(
    v: &Value,
    index: &HashMap<&str, u32>,
    e: &mut Encoder<W>,
) -> Result<(), EncodeError<W::Error>> {
    match v {
        Value::Null => {
            e.null()?;
        }
        Value::Bool(b) => {
            e.bool(*b)?;
        }
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                e.u64(u)?;
            } else if let Some(i) = n.as_i64() {
                e.i64(i)?;
            } else {
                e.f64(n.as_f64().unwrap_or(f64::NAN))?;
            }
        }
        Value::String(s) => {
            e.str(s)?;
        }
        Value::Array(items) => {
            e.array(items.len() as u64)?;
            for i in items {
                write_value(i, index, e)?;
            }
        }
        Value::Object(map) => {
            e.map(map.len() as u64)?;
            for (k, v) in map {
                e.u32(index[k.as_str()])?;
                write_value(v, index, e)?;
            }
        }
    }
    Ok(())
}

fn float(f: f64) -> Value {
    Number::from_f64(f)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

fn read_value(d: &mut Decoder<'_>, keys: &[String]) -> Result<Value, DecodeError> {
    Ok(match d.datatype()? {
        Type::Null | Type::Undefined => {
            d.skip()?;
            Value::Null
        }
        Type::Bool => Value::Bool(d.bool()?),
        Type::U8 | Type::U16 | Type::U32 | Type::U64 => Value::from(d.u64()?),
        Type::I8 | Type::I16 | Type::I32 | Type::I64 => Value::from(d.i64()?),
        Type::Int => {
            let i: i128 = d.int()?.into();
            match i64::try_from(i) {
                Ok(i) => Value::from(i),
                Err(_) => float(i as f64),
            }
        }
        Type::F16 | Type::F32 => float(d.f32()? as f64),
        Type::F64 => float(d.f64()?),
        Type::String => Value::String(d.str()?.to_string()),
        Type::Array => {
            let n = d.array()?.unwrap_or(0);
            let mut items = Vec::with_capacity(n as usize);
            for _ in 0..n {
                items.push(read_value(d, keys)?);
            }
            Value::Array(items)
        }
        Type::Map => {
            let n = d.map()?.unwrap_or(0);
            let mut map = Map::new();
            for _ in 0..n {
                let k = d.u32()? as usize;
                let key = keys
                    .get(k)
                    .ok_or_else(|| DecodeError::message("keyed value: key out of range"))?;
                map.insert(key.clone(), read_value(d, keys)?);
            }
            Value::Object(map)
        }
        other => {
            return Err(DecodeError::message(format!(
                "keyed value: unexpected {other}"
            )));
        }
    })
}

/// A whole payload holding one keyed value (envelope included).
pub fn encode<T: Serialize>(value: &T) -> crate::graph::GraphResult<Vec<u8>> {
    super::encode(&Keyed(value))
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> crate::graph::GraphResult<T> {
    super::decode::<Keyed<T>>(bytes).map(Keyed::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
    struct Body {
        #[n(0)]
        name: String,
        #[n(1)]
        input: Keyed<Value>,
    }

    #[test]
    fn round_trips_every_kind_of_value_exactly() {
        let v = json!({
            "span": 12.5, "count": 3, "neg": -7, "big": u64::MAX, "flag": true,
            "none": null, "text": "f′c", "zero": 0.0, "tiny": 1e-300,
            "rows": [{"dead": 15, "live": 40.0}, {"dead": 10.25, "live": 40.0}],
            "nested": {"rows": [], "span": {"a": [1, [2, {"span": 3}]]}}
        });
        let b = Body {
            name: "beam".into(),
            input: Keyed(v.clone()),
        };
        let bytes = super::super::encode(&b).unwrap();
        let back: Body = super::super::decode(&bytes).unwrap();
        assert_eq!(back.input.0, v);
        // Integers stay integers, floats stay floats.
        assert!(back.input.0["count"].is_u64());
        assert!(back.input.0["zero"].is_f64());
    }

    #[test]
    fn repeated_keys_are_written_once_and_smaller_than_json() {
        let rows: Vec<Value> = (0..50)
            .map(|i| json!({"dead": i, "live": 40, "note": ""}))
            .collect();
        let v = json!({ "rows": rows });
        let bytes = encode(&v).unwrap();
        let json_len = serde_json::to_vec(&v).unwrap().len();
        assert_eq!(bytes.windows(4).filter(|w| w == b"dead").count(), 1);
        assert!(bytes.len() * 2 < json_len, "{} vs {json_len}", bytes.len());
        assert_eq!(decode::<Value>(&bytes).unwrap(), v);
    }

    #[test]
    fn serde_defaults_still_read_older_shapes() {
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Old {
            a: f64,
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct New {
            a: f64,
            #[serde(default)]
            b: Vec<String>,
        }
        let bytes = encode(&Old { a: 2.0 }).unwrap();
        assert_eq!(decode::<New>(&bytes).unwrap(), New { a: 2.0, b: vec![] });
    }
}
