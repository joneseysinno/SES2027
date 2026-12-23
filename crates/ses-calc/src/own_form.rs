//! The form side of the engineer's own values ([`crate::own`], ADR 0138):
//! a blank box shows the calculator's value, and typing in it replaces it.

use crate::own::Assumed;
use crate::schema::{InUse, InputSpec, Kind};
use crate::units::Dim;

/// The box for field `field` of a sheet's `own` list.
pub fn own(field: &str, symbol: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(&format!("/own/{field}"), label, group, Kind::optional(dim, unit)).symbol(symbol)
}

pub fn why(group: &str) -> InputSpec {
    InputSpec::new("/own/why", "Reason for your values", group, Kind::Text { multiline: false })
        .help("Printed beside every value you set, so a reviewer sees why.")
        .example("Mill certificate of 12/1, or: snow at 7,000 ft stays all winter.")
        .basis("The engineer's judgement.")
}

/// The form's answer for every blank box: the calculator's own value, and
/// for a value typed for another member that it is set aside.
pub fn in_use(assumed: Vec<Assumed>, left_out: &[(&'static str, &'static str, String)]) -> Vec<InUse> {
    assumed
        .into_iter()
        .map(|a| {
            let u = InUse::new(&format!("/own/{}", a.name), a.value, a.why);
            match left_out.iter().find(|(name, ..)| *name == a.name) {
                Some((_, _, typed_for)) => u.set_aside(&format!("typed for {typed_for}")),
                None => u,
            }
        })
        .collect()
}
