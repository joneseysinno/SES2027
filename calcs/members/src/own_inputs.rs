//! Form inputs the wood sheets share for the engineer's own values
//! (`ses_wood::own`, ADR 0138): a blank box shows the calculator's value,
//! and typing in it replaces that value.

pub use ses_calc::own_form::{in_use, own, why};
use ses_calc::schema::{ClauseRef, InputSpec, Kind};
use ses_calc::units::Dim;

pub const STOCK: &str = "It goes with the species and grade (or product) on the sheet when you type it. The sizing table and options of another material keep the calculator's value.";
pub const SECTION: &str = "It goes with the section on the sheet when you type it. Another section, in the sizing table or after Use, keeps the calculator's value.";

pub fn nds(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("nds-2024", loc, title)
}

/// The load duration card's boxes for gravity loads.
pub fn duration(group: &str) -> Vec<InputSpec> {
    let cd = |field: &str, symbol: &str, label: &str, about: &str, example: &str| {
        own(field, symbol, label, group, "", Dim::Ratio)
            .help(about)
            .example(example)
            .code(nds("2.3.2", "Load duration factor"))
            .code(nds("Table 2.3.2", "Frequently used load duration factors"))
            .note("Each combination uses the CD of its shortest load. CD does not apply to E, Emin or Fc⊥.")
    };
    vec![
        cd("cd_dead", "CDd", "CD, dead load only", "For the combination D alone.", "0.9 for permanent load."),
        cd("cd_live", "CDl", "CD, floor live load", "For D + L.", "0.9 for storage that stays for more than ten years. 1.0 for occupancy."),
        cd("cd_snow", "CDs", "CD, snow", "For every combination with snow.", "1.0 where snow stays all winter at high elevation. 1.15 for two months."),
        cd("cd_roof_live", "CDr", "CD, roof live load", "For every combination with roof live load.", "1.25 for seven days: roofers and materials."),
    ]
}

/// The sustained temperature, which sets Ct.
pub fn temperature(group: &str) -> InputSpec {
    InputSpec::new(
        "/temperature",
        "Sustained temperature",
        group,
        Kind::choice(&[("to100", "Up to 100 °F"), ("to125", "Over 100 to 125 °F"), ("to150", "Over 125 to 150 °F")]),
    )
    .help("The temperature the wood stays at for long periods. Sets Ct.")
    .example("Up to 100 °F for almost every building. Hotter for a dry kiln or a boiler room.")
    .note("A roof that is hot on summer afternoons and cools at night is not sustained heat.")
    .code(nds("Table 2.3.3", "Temperature factor"))
}

/// Ct on strength (`on`: "Fb, Fv and Fc⊥") and on stiffness.
pub fn ct(group: &str, on: &str, stiffness: &str) -> [InputSpec; 2] {
    let f = |field, symbol, label: &str| own(field, symbol, label, group, "", Dim::Ratio).code(nds("Table 2.3.3", "Temperature factor"));
    [
        f("ct", "Ct", "Temperature Ct, strength").help(&format!("On {on}. Blank: from the sustained temperature.")).example("0.8 dry at 100 to 125 °F."),
        f("ct_e", "CtE", &format!("Temperature Ct, {stiffness}")).help(&format!("On {stiffness}. Blank: from the sustained temperature.")).example("0.9 at 100 to 150 °F."),
    ]
}
