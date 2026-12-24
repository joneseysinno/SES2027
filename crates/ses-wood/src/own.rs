//! What the wood calculators share for the engineer's own values
//! ([`ses_calc::own`], ADR 0138): the sustained temperature and its Ct.

pub use ses_calc::own::{Assumed, OWN_STEP, Replaced, Scope, left_out_notes, missing, own_note, own_step};
pub(crate) use ses_calc::own_values;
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
