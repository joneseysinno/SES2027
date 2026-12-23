//! Fields added to a record after some were stored.

use std::ops::{Deref, DerefMut};

use minicbor::data::Type;
use minicbor::decode::{Decode, Decoder, Error};
use minicbor::encode::{self, Encode, Encoder, Write};
use serde::{Deserialize, Serialize};

/// A field with a new number on a record that already exists in databases.
/// An older record reads it as the type's default, and a field at its
/// default is not written, so an untouched record keeps its old bytes.
/// In JSON and in code it is the value itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Later<T>(pub T);

impl<T> Deref for Later<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for Later<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T> From<T> for Later<T> {
    fn from(v: T) -> Self {
        Later(v)
    }
}

impl<C, T: Encode<C> + Default + PartialEq> Encode<C> for Later<T> {
    fn encode<W: Write>(&self, e: &mut Encoder<W>, ctx: &mut C) -> Result<(), encode::Error<W::Error>> {
        if self.is_nil() {
            e.null()?;
            return Ok(());
        }
        self.0.encode(e, ctx)
    }
    fn is_nil(&self) -> bool {
        self.0 == T::default()
    }
}

impl<'b, C, T: Decode<'b, C> + Default> Decode<'b, C> for Later<T> {
    fn decode(d: &mut Decoder<'b>, ctx: &mut C) -> Result<Self, Error> {
        if d.datatype()? == Type::Null {
            d.skip()?;
            return Ok(Self::default());
        }
        T::decode(d, ctx).map(Later)
    }
    fn nil() -> Option<Self> {
        Some(Self::default())
    }
}

#[cfg(test)]
mod tests {
    use super::Later;

    #[derive(Debug, Default, PartialEq, minicbor::Encode, minicbor::Decode)]
    struct Old {
        #[n(0)]
        name: String,
    }
    #[derive(Debug, Default, PartialEq, minicbor::Encode, minicbor::Decode)]
    struct New {
        #[n(0)]
        name: String,
        #[n(1)]
        tags: Later<Vec<String>>,
        #[n(2)]
        rounds: Later<u32>,
    }

    #[test]
    fn an_older_record_reads_and_an_untouched_one_keeps_its_bytes() {
        let old = crate::cbor::encode(&Old { name: "a".into() }).unwrap();
        let read: New = crate::cbor::decode(&old).unwrap();
        assert_eq!(read, New { name: "a".into(), ..Default::default() });
        assert_eq!(crate::cbor::encode(&read).unwrap(), old);
        // A default in the middle, a value after it.
        let v = New { name: "a".into(), tags: Vec::new().into(), rounds: 3.into() };
        let back: New = crate::cbor::decode(&crate::cbor::encode(&v).unwrap()).unwrap();
        assert_eq!(back, v);
    }
}
