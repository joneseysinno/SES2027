//! Turn crane-pad form text into a [`CranePadInput`].
//!
//! Field labels in the errors are part of the contract any screen can show.
//! The calculator itself stays in `ses-calc` and does not know about forms.

use ses_calc::crane_pad::CranePadInput;

pub fn parse_crane_pad(
    reaction: &str,
    length: &str,
    width: &str,
    allowable: &str,
    self_weight: &str,
) -> Result<CranePadInput, String> {
    let num = |text: &str, what: &str| -> Result<f64, String> {
        text.trim()
            .parse::<f64>()
            .map_err(|_| format!("{what} is not a number"))
    };
    Ok(CranePadInput {
        outrigger_reaction_kips: num(reaction, "Outrigger reaction")?,
        pad_length_ft: num(length, "Pad length")?,
        pad_width_ft: num(width, "Pad width")?,
        allowable_pressure_psf: num(allowable, "Allowable pressure")?,
        pad_self_weight_kips: if self_weight.trim().is_empty() {
            0.0
        } else {
            num(self_weight, "Pad self weight")?
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_reports_which_field_is_wrong() {
        let ok = parse_crane_pad("60", "6", "6", "2500", "").unwrap();
        assert_eq!(ok.pad_self_weight_kips, 0.0);
        assert_eq!(
            parse_crane_pad("x", "6", "6", "2500", "0").unwrap_err(),
            "Outrigger reaction is not a number"
        );
        assert!(
            parse_crane_pad("60", "6", "", "2500", "0")
                .unwrap_err()
                .starts_with("Pad width")
        );
    }
}
