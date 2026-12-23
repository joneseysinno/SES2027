//! The options an engineer ticked on a sheet's sizing table, in print
//! (ADR 0130). Each is the sheet's whole check run for another member, so a
//! calculation package holds the numbers for every member the contractor may
//! build, not only the one on the sheet.

use ses_calc::Governing;
use ses_calc::work::Work;

use crate::doc::{Report, worst_each};
use crate::pct;

/// One member checked with a sheet's inputs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OptionSheet {
    pub label: String,
    pub passes: bool,
    pub governing: Vec<Governing>,
    /// The sheet's summary rows for this member.
    pub rows: Vec<(String, String)>,
    /// Its worked steps and their pictures.
    pub work: Work,
    /// Why it could not be checked (the rest is then empty).
    pub error: Option<String>,
}

impl OptionSheet {
    pub fn ratio(&self) -> f64 {
        self.governing.iter().map(|g| g.ratio).fold(f64::NAN, f64::max)
    }

    fn status(&self) -> &'static str {
        match (&self.error, self.passes) {
            (Some(_), _) => "cannot be checked",
            (_, true) => "works",
            _ => "DOES NOT WORK",
        }
    }
}

/// The sheet's own member and every option, a row each with the worst ratio
/// of every check: head and rows, the sheet's own first.
pub fn options_table(own: &OptionSheet, options: &[OptionSheet]) -> (Vec<String>, Vec<Vec<String>>) {
    let all = || std::iter::once(own).chain(options);
    let mut checks: Vec<String> = Vec::new();
    for g in all().flat_map(|o| worst_each(&o.governing)) {
        if !checks.contains(&g.label) {
            checks.push(g.label);
        }
    }
    let head = std::iter::once("Member".to_string()).chain(checks.iter().cloned()).chain([String::new()]).collect();
    let rows = all()
        .enumerate()
        .map(|(k, o)| {
            let worst = worst_each(&o.governing);
            let name = if k == 0 { format!("{} (on the sheet)", o.label) } else { format!("or {}", o.label) };
            std::iter::once(name)
                .chain(checks.iter().map(|c| worst.iter().find(|g| &g.label == c).map_or("—".into(), |g| pct(g.ratio))))
                .chain([o.status().to_string()])
                .collect()
        })
        .collect();
    (head, rows)
}

const ABOUT: &str = "The contractor may use any of these in place of the member on the sheet. Each was checked in full with the same supports, loads and conditions.";

impl Report {
    /// Every option in one table (the summary level).
    pub fn options_summary(&mut self, own: &OptionSheet, options: &[OptionSheet]) -> &mut Self {
        if options.is_empty() {
            return self;
        }
        self.h2("Options");
        let (head, rows) = options_table(own, options);
        let head: Vec<&str> = head.iter().map(String::as_str).collect();
        self.table(&head, &rows, Some(0)).para(ABOUT)
    }

    /// The table, then the results of each option (the report level).
    pub fn options_report(&mut self, own: &OptionSheet, options: &[OptionSheet]) -> &mut Self {
        self.options_summary(own, options);
        for (k, o) in options.iter().enumerate() {
            self.option_head(k, o);
            self.kv(&o.rows);
        }
        self
    }

    /// Each option worked step by step, on its own pages (the detailed level).
    pub fn options_detailed(&mut self, options: &[OptionSheet]) -> &mut Self {
        for (k, o) in options.iter().enumerate() {
            self.page_break();
            self.option_head(k, o);
            self.ratios(&o.governing);
            self.detailed_steps(&o.work);
        }
        self
    }

    fn option_head(&mut self, k: usize, o: &OptionSheet) {
        self.h2(&format!("Option {}: {}", k + 1, o.label));
        match &o.error {
            Some(e) => self.banner("bad", e),
            None => self.verdict(Some(o.passes), ""),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Meta;
    use ses_calc::work::WorkStep;

    fn option(label: &str, ratio: f64) -> OptionSheet {
        OptionSheet {
            label: label.into(),
            passes: ratio <= 1.0,
            governing: vec![Governing::new("Bending", ratio, ratio <= 1.0), Governing::new("Shear", 0.4, true)],
            rows: vec![("Section".into(), label.into())],
            work: Work { steps: vec![WorkStep { title: format!("Bending of {label}"), ..WorkStep::default() }], ..Work::default() },
            error: None,
        }
    }

    #[test]
    fn every_ticked_option_prints_at_every_level() {
        let own = option("(3) 2x10", 0.8);
        let opts = [option("3-1/2 x 9-1/2 LVL", 0.71), option("5-1/2 x 9 glulam", 1.2)];
        let print = |f: &dyn Fn(&mut Report)| {
            let mut r = Report::new("Calculation", &Meta::default());
            f(&mut r);
            r.finish()
        };
        let summary = print(&|r| { r.options_summary(&own, &opts); });
        for text in ["(3) 2x10 (on the sheet)", "or 3-1/2 x 9-1/2 LVL", "71%", "or 5-1/2 x 9 glulam", "120%", "DOES NOT WORK"] {
            assert!(summary.contains(text), "{text}");
        }
        let report = print(&|r| { r.options_report(&own, &opts); });
        assert!(report.contains("Option 1: 3-1/2 x 9-1/2 LVL") && report.contains("Option 2: 5-1/2 x 9 glulam"));
        let detailed = print(&|r| { r.options_detailed(&opts); });
        assert!(detailed.contains("Bending of 3-1/2 x 9-1/2 LVL") && detailed.contains("Bending of 5-1/2 x 9 glulam"));
        assert_eq!(print(&|r| { r.options_summary(&own, &[]); }), print(&|_| {}), "no options: nothing prints");
    }
}
