//! Drafting records as they were stored before ADR 0036 (the JSON form of
//! the record views), kept only so `ses-server migrate` can convert them.
//! Each becomes a keyed CBOR body without its reference fields; the
//! references that had no edge yet (who made or last saved something, a
//! region's, detail's or view's tree) get one. Delete this module once
//! every database has migrated.

use ses_ports::migrate::Converter;

use super::store::{Stored, convert};

fn conv<T: Stored + Clone>() -> Converter {
    Converter { space: T::SPACE, convert: convert::<T> }
}

pub fn converters() -> Vec<Converter> {
    // Retired with ADR 0018 and read by nothing: kept whole, as CBOR.
    let mut out = vec![
        Converter { space: ses_ports::spaces::DRAWING, convert: ses_ports::migrate::keep_keyed },
        Converter { space: ses_ports::spaces::DRAWING_ITEM, convert: ses_ports::migrate::keep_keyed },
    ];
    out.extend(super::service::legacy_converters());
    out.extend(super::building::legacy_converters());
    out.extend(super::design::legacy_converters());
    out
}

pub(super) fn of<T: Stored + Clone>() -> Converter {
    conv::<T>()
}
