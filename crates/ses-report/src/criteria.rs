//! A criteria sheet's own result tables: its pods as the screen shows them,
//! each value with where it comes from (ADR 0131).

use ses_criteria::CriteriaWork;

use crate::doc::Report;

/// One part per pod, then the tables beside the pods.
pub fn tables(r: &mut Report, c: &CriteriaWork) {
    for t in &c.tables {
        r.h2(&t.title);
        let head: Vec<&str> = t.head.iter().map(String::as_str).collect();
        r.table(&head, &t.rows, None);
    }
    for p in c.pods.iter().filter(|p| !p.lines.is_empty() || !p.notes.is_empty()) {
        r.h2(&p.title);
        if !p.lines.is_empty() {
            let rows: Vec<[String; 4]> = p
                .lines
                .iter()
                .map(|l| {
                    let what = if l.symbol.is_empty() { l.label.clone() } else { format!("{}, {}", l.label, l.symbol) };
                    let on = if l.on_label.is_empty() { String::new() } else { format!(" On {}.", l.on_label) };
                    [what, l.display(), format!("{}{on}", l.source), l.cite.as_ref().map(|c| c.label()).unwrap_or_default()]
                })
                .collect();
            r.texts(&["Value", "", "From", "Code"], &rows);
        }
        for n in &p.notes {
            r.para(n);
        }
    }
}
