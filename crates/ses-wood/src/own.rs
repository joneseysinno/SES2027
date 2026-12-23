//! Values the engineer sets in place of a wood calculator's own (aj,
//! 2026-12-23: "the calculator has it in the calc but the engineer has no
//! way to modify the assumption"; ADR 0135).
//!
//! Each calculator lists every reference value and adjustment factor it
//! uses with [`own_values!`]. `None` (a blank box) means the calculator's
//! value, which its `assumed` lists with where each comes from, so the
//! engineer sees an assumption before changing it. A value that is set is
//! used as typed, and the result says so ([`own_step`], [`own_note`]).
//!
//! Some values belong to one material (Fb, CM) or to one section (CF, CV,
//! CL). They carry the material and section they were typed for (`stock`,
//! `section`) and are left out for any other, so an Fb typed for DF-L No.2
//! never reaches the glulam rows of a sizing table.

use serde::{Deserialize, Serialize};

fn look(keys: &[&str]) -> Result<f64, String> {
    ses_codes::catalog()
        .edition(crate::joist::NDS)
        .and_then(|e| e.provision("Table 2.3.3"))
        .and_then(|p| p.lookups.iter().find_map(|l| l.value(keys, "Ct")))
        .ok_or_else(|| format!("Table 2.3.3 has no Ct for {}", keys.join(" ")))
}

/// Sustained temperature of the wood in service (NDS Table 2.3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Temperature {
    #[default]
    To100,
    To125,
    To150,
}

impl Temperature {
    pub fn label(self) -> &'static str {
        match self {
            Self::To100 => "up to 100 °F",
            Self::To125 => "over 100 to 125 °F",
            Self::To150 => "over 125 to 150 °F",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::To100 => "to_100",
            Self::To125 => "to_125",
            Self::To150 => "to_150",
        }
    }

    /// Ct on strength (Fb, Fv, Fc, Fc⊥) and on E and Emin.
    pub fn ct(self, wet: bool) -> Result<(f64, f64), String> {
        let moisture = if wet { "wet" } else { "dry" };
        Ok((look(&["Fb", moisture, self.key()])?, look(&["E", moisture, self.key()])?))
    }
}

/// Which sections a value goes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Any section.
    Any,
    /// Sections of the same species and grade, or product.
    Stock,
    /// This section only.
    Section,
}

/// A calculator's list of values: field, scope, symbol, label, unit.
macro_rules! own_values {
    ($($(#[$doc:meta])* $name:ident: $scope:ident, $symbol:literal, $label:literal, $unit:literal;)*) => {
        /// The engineer's own values, by field. `None`: the calculator's.
        #[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
        #[serde(default)]
        pub struct OwnValues {
            $($(#[$doc])* #[serde(skip_serializing_if = "Option::is_none")] pub $name: Option<f64>,)*
            /// The material the [`crate::own::Scope::Stock`] values were typed for.
            #[serde(skip_serializing_if = "String::is_empty")]
            pub stock: String,
            /// The section the [`crate::own::Scope::Section`] values were typed for.
            #[serde(skip_serializing_if = "String::is_empty")]
            pub section: String,
            /// Why, in the engineer's words. Printed with the values.
            #[serde(skip_serializing_if = "String::is_empty")]
            pub why: String,
        }

        impl OwnValues {
            /// Every field: name, scope, symbol, label, unit.
            pub const FIELDS: &'static [(&'static str, $crate::own::Scope, &'static str, &'static str, &'static str)] =
                &[$((stringify!($name), $crate::own::Scope::$scope, $symbol, $label, $unit),)*];

            pub fn get(&self, name: &str) -> Option<f64> {
                match name {
                    $(stringify!($name) => self.$name,)*
                    _ => None,
                }
            }

            pub(crate) fn slot(&mut self, name: &str) -> Option<&mut Option<f64>> {
                match name {
                    $(stringify!($name) => Some(&mut self.$name),)*
                    _ => None,
                }
            }

            /// Nothing set, so nothing stored.
            pub fn is_blank(&self) -> bool {
                *self == Self::default()
            }

            /// Whether a value of `scope` was typed for this member.
            fn goes_with(&self, scope: $crate::own::Scope, stock: &str, section: &str) -> bool {
                match scope {
                    $crate::own::Scope::Any => true,
                    $crate::own::Scope::Stock => self.stock.is_empty() || self.stock == stock,
                    $crate::own::Scope::Section => self.section.is_empty() || self.section == section,
                }
            }

            /// The values that go with the member of this stock and section.
            pub(crate) fn live(&self, stock: &str, section: &str) -> Self {
                let mut o = self.clone();
                for (name, scope, ..) in Self::FIELDS {
                    if !self.goes_with(*scope, stock, section) && let Some(v) = o.slot(name) {
                        *v = None;
                    }
                }
                o
            }

            /// `name` was just typed: it goes with this member now. Values
            /// left from another member go, so they cannot come back to
            /// life on this one.
            pub(crate) fn claim(&mut self, name: &str, stock: &str, section: &str) {
                let Some((_, scope, ..)) = Self::FIELDS.iter().find(|f| f.0 == name) else { return };
                if *scope == $crate::own::Scope::Any || self.get(name).is_none() {
                    return;
                }
                if !self.goes_with(*scope, stock, section) {
                    for (other, s, ..) in Self::FIELDS {
                        if s == scope && *other != name && let Some(v) = self.slot(other) {
                            *v = None;
                        }
                    }
                }
                match scope {
                    $crate::own::Scope::Stock => self.stock = stock.into(),
                    _ => self.section = section.into(),
                }
            }

            /// Values typed for another member: name, label, and the member
            /// they were typed for.
            pub(crate) fn left_out(&self, stock: &str, section: &str) -> Vec<(&'static str, &'static str, String)> {
                Self::FIELDS
                    .iter()
                    .filter(|(name, scope, ..)| self.get(name).is_some() && !self.goes_with(*scope, stock, section))
                    .map(|(name, scope, _, label, _)| {
                        (*name, *label, if *scope == $crate::own::Scope::Stock { self.stock.clone() } else { self.section.clone() })
                    })
                    .collect()
            }

            /// Every value set, beside what the calculator would have used.
            pub(crate) fn replaced(&self, assumed: &[$crate::own::Assumed]) -> Vec<$crate::own::Replaced> {
                Self::FIELDS
                    .iter()
                    .filter_map(|(name, _, symbol, label, unit)| {
                        let used = self.get(name)?;
                        let was = assumed.iter().find(|a| a.name == *name);
                        Some($crate::own::Replaced {
                            symbol,
                            label,
                            unit,
                            used,
                            was: was.map(|a| (a.value, a.why.clone())),
                        })
                    })
                    .collect()
            }
        }
    };
}

pub(crate) use own_values;

/// A value the check works with: the calculator's, and where it is from.
#[derive(Debug, Clone, PartialEq)]
pub struct Assumed {
    /// The field of the calculator's list.
    pub name: &'static str,
    pub value: f64,
    pub why: String,
}

/// A value of the engineer's that the check used in place of its own.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Replaced {
    pub symbol: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub used: f64,
    /// What the calculator would have used and where from; `None` when it
    /// uses none.
    pub was: Option<(f64, String)>,
}

/// The step's title.
pub const OWN_STEP: &str = "Values set by the engineer";

/// "0.9", "1,500 psi".
fn own_number(v: f64, unit: &str) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let (whole, part) = s.split_once('.').map_or((s, None), |(w, p)| (w, Some(p)));
    let mut n = String::new();
    for (k, ch) in whole.chars().enumerate() {
        if k > 0 && (whole.len() - k) % 3 == 0 && !n.ends_with('-') {
            n.push(',');
        }
        n.push(ch);
    }
    if let Some(p) = part {
        n = format!("{n}.{p}");
    }
    if unit.is_empty() { n } else { format!("{n} {unit}") }
}

/// The engineer's values beside the calculator's, so a checker sees each
/// assumption that was changed: a step's title, formula, numbers and result.
pub(crate) fn own_step(own: &[Replaced], why: &str) -> (String, String, String, String) {
    let was: Vec<String> = own
        .iter()
        .map(|o| match &o.was {
            Some((w, from)) => format!("{}: {} ({from})", o.label, own_number(*w, o.unit)),
            None => format!("{}: none", o.label),
        })
        .collect();
    let mut now: Vec<String> = own.iter().map(|o| format!("{}: {} = {}", o.label, o.symbol, own_number(o.used, o.unit))).collect();
    if !why.trim().is_empty() {
        now.push(format!("reason: {}", why.trim()));
    }
    (OWN_STEP.into(), "each replaces the value the calculator would use".into(), was.join(";  "), now.join(";  "))
}

/// The same as a note on the result.
pub(crate) fn own_note(own: &[Replaced], why: &str) -> String {
    let list: Vec<String> = own.iter().map(|o| format!("{} ({}) = {}", o.symbol, o.label, own_number(o.used, o.unit))).collect();
    let why = if why.trim().is_empty() { "No reason is given.".to_string() } else { format!("Reason: {}", why.trim()) };
    format!("Set by the engineer in place of the calculator's value: {}. {why}", list.join("; "))
}

/// A note for each value that was typed for another member.
pub(crate) fn left_out_notes(left: &[(&'static str, &'static str, String)], section: &str) -> Vec<String> {
    left.iter().map(|(_, label, typed_for)| format!("{label}: the value you entered is for {typed_for}, so it is not used for {section}.")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        assert_eq!(own_number(1_600_000.0, "psi"), "1,600,000 psi");
        assert_eq!(own_number(0.85, ""), "0.85");
        assert_eq!(own_number(1234.5, "ft"), "1,234.5 ft");
    }
}
