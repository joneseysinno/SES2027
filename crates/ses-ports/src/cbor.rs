//! Compact node payloads.
//!
//! aj's rule (2026-12-04): what is not a relationship or a small tag is
//! stored as numbered-field CBOR, not JSON. Field names are not written,
//! so a value node is a few bytes instead of a JSON object, and renaming a
//! Rust field never touches stored data. Numbers (`#[n(0)]`) are forever:
//! add new fields with new numbers and `#[cbor(default)]`-style optional
//! types, never reuse one.
//!
//! Every payload starts with [`MARK`], a byte JSON never starts with, then
//! a codec version, so a reader can tell the two encodings apart while
//! suites move over one at a time.

use crate::graph::{GraphError, GraphResult};

pub mod keyed;
pub use keyed::Keyed;

/// First byte of every CBOR payload (JSON starts with `{`, `[`, `"`, a
/// digit, `t`, `f` or `n`).
pub const MARK: u8 = 0xC5;
/// Second byte: the envelope version.
pub const VERSION: u8 = 1;

pub fn encode<T: minicbor::Encode<()>>(value: &T) -> GraphResult<Vec<u8>> {
    let mut out = vec![MARK, VERSION];
    minicbor::encode(value, &mut out).map_err(|e| GraphError::Codec(e.to_string()))?;
    Ok(out)
}

pub fn decode<T>(bytes: &[u8]) -> GraphResult<T>
where
    T: for<'b> minicbor::Decode<'b, ()>,
{
    match bytes {
        [MARK, VERSION, rest @ ..] => {
            minicbor::decode(rest).map_err(|e| GraphError::Codec(e.to_string()))
        }
        [MARK, v, ..] => Err(GraphError::Codec(format!(
            "unknown CBOR envelope version {v}"
        ))),
        _ => Err(GraphError::Codec("not a CBOR payload".into())),
    }
}

/// True when `bytes` were written by [`encode`].
pub fn is_cbor(bytes: &[u8]) -> bool {
    bytes.first() == Some(&MARK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
    struct V1 {
        #[n(0)]
        key: String,
        #[n(1)]
        value: f64,
    }

    #[derive(Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
    struct V2 {
        #[n(0)]
        key: String,
        #[n(1)]
        value: f64,
        #[n(2)]
        note: Option<String>,
    }

    #[test]
    fn round_trips_and_is_small() {
        let v = V1 {
            key: "material/fc".into(),
            value: 2500.0,
        };
        let bytes = encode(&v).unwrap();
        assert!(is_cbor(&bytes));
        assert_eq!(decode::<V1>(&bytes).unwrap(), v);
        let json = serde_json::to_vec(&serde_json::json!({"key": "material/fc", "value": 2500.0}))
            .unwrap();
        assert!(
            bytes.len() < json.len(),
            "{} vs {}",
            bytes.len(),
            json.len()
        );
    }

    #[test]
    fn a_new_optional_field_reads_old_payloads() {
        let old = encode(&V1 {
            key: "k".into(),
            value: 1.0,
        })
        .unwrap();
        let new: V2 = decode(&old).unwrap();
        assert_eq!(new.note, None);
    }

    #[test]
    fn json_is_not_mistaken_for_cbor() {
        assert!(decode::<V1>(br#"{"key":"k"}"#).is_err());
    }
}
