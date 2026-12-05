//! From a calculator's citation to a provision in the library.
//!
//! Calculators cite codes two ways today: `ses_calc::schema::ClauseRef`
//! (`aci-318-19` + `22.2.2.4.1`) on inputs, and `ses_check::CodeRef`
//! (`Aci` + `Table 22.5.5.1(c)`) on results. Neither names an edition
//! reliably ("ASCE 7" with no year), so a citation is resolved **in a
//! frame**: an adoption bundle picks the edition (D-CG13/14). The answer is
//! the provision's address, which is also its node key in the graph, so a
//! calc can later draw a `calc.cites` edge to it.
//!
//! A citation may hold several locators (`Table 5.3.1, Eq. (5.3.1a), 5.3.8`)
//! and sub-items (`(c)`, commentary `R11.8.3.1`); each resolves on its own.

use crate::outline::{Bundle, Catalog, EditionDoc, Kind, ancestors};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// The cited provision is in the library. `exact` is false when only an
    /// enclosing provision matched (a list item, or a clause not yet encoded).
    Found {
        edition: String,
        loc: String,
        exact: bool,
    },
    /// The source is not a standard the library holds (Bowles, AASHTO...).
    OutOfLibrary { source: String },
    /// A standard the library holds, but nothing in it matches.
    Missing { edition: String, loc: String },
}

impl Resolution {
    /// `code:asce-7-22/Eq. 7.3-1`, matching `ClauseRef::address`.
    pub fn address(&self, cat: &Catalog) -> Option<String> {
        match self {
            Resolution::Found { edition, loc, .. } => {
                Some(format!("code:{}/{}", cat.edition(edition)?.key, loc))
            }
            _ => None,
        }
    }
}

/// Family prefix for a `ses_check::Source` name or a family word.
fn families(source: &str) -> &'static [&'static str] {
    match source.to_ascii_lowercase().as_str() {
        "aci" => &["ACI 318"],
        "asce" => &["ASCE 7"],
        "aisc" => &["AISC 360"],
        "ibc" => &["IBC"],
        "awc" => &["NDS", "SDPWS"],
        _ => &[],
    }
}

/// The editions a citation could mean, in the frame's preference order.
fn editions<'a>(cat: &'a Catalog, frame: &Bundle, source: &str) -> Vec<&'a EditionDoc> {
    if let Some(e) = cat.edition_by_key(source).or_else(|| cat.edition(source)) {
        return vec![e];
    }
    let fams = families(source);
    frame
        .editions
        .iter()
        .filter_map(|id| cat.edition(id))
        .filter(|e| fams.iter().any(|f| e.id.starts_with(f)))
        .collect()
}

/// One locator, cleaned: `§12-6` → `12-6`, `Eq. (5.3.1b)` → (`Eq.`, `5.3.1b`).
/// Candidate locators, nearest first, and how many of them name the cited
/// provision itself (the rest are enclosing provisions).
fn candidates(raw: &str) -> (Vec<String>, usize) {
    let mut s = raw.trim().trim_start_matches('§').trim().to_string();
    // Commentary cites its provision.
    if let Some(rest) = s.strip_prefix('R')
        && rest.starts_with(|c: char| c.is_ascii_digit())
    {
        s = rest.to_string();
    }
    let (kind, num) = if let Some(n) = s.strip_prefix("Table ") {
        (Some(Kind::Table), n)
    } else if let Some(n) = s.strip_prefix("Eq. ").or_else(|| s.strip_prefix("Eq ")) {
        (Some(Kind::Equation), n)
    } else if let Some(n) = s.strip_prefix("Fig. ") {
        (Some(Kind::Figure), n)
    } else {
        (None, s.as_str())
    };
    let num = num.trim();
    // `(5.3.1b)` → `5.3.1b`; `19.2.2.1(b)` → also `19.2.2.1b` (ACI equation
    // numbering) and `19.2.2.1` (list item).
    let bare = num
        .trim_start_matches('(')
        .trim_end_matches(')')
        .to_string();
    let joined: String = num.chars().filter(|c| *c != '(' && *c != ')').collect();
    let mut out: Vec<String> = Vec::new();
    fn add(out: &mut Vec<String>, k: Option<Kind>, n: &str) {
        let loc = match k {
            Some(k) => k.loc(n),
            None => n.to_string(),
        };
        if !out.contains(&loc) {
            out.push(loc);
        }
    }
    let push = |out: &mut Vec<String>, k: Option<Kind>, n: &str| add(out, k, n);
    for n in [bare.as_str(), joined.as_str()] {
        push(&mut out, kind, n);
        if kind.is_none() {
            push(&mut out, Some(Kind::Equation), n);
        }
    }
    // A lettered item `(c)` belongs to the provision it is cut from.
    let item = num.ends_with(')') && !num.starts_with('(');
    if item {
        if let Some(a) = ancestors(&bare).first() {
            push(&mut out, kind, a);
        }
    }
    let exact = out.len();
    // Enclosing provisions, nearest first.
    for a in ancestors(&bare) {
        push(&mut out, kind, &a);
        push(&mut out, None, &a);
    }
    (out, exact)
}

/// Resolve one locator in one edition.
fn in_edition(ed: &EditionDoc, raw: &str) -> Option<Resolution> {
    let (c, exact) = candidates(raw);
    c.iter().enumerate().find_map(|(i, loc)| {
        ed.provision(loc).map(|p| Resolution::Found {
            edition: ed.id.clone(),
            loc: p.loc.clone(),
            exact: i < exact,
        })
    })
}

/// Resolve a citation (`source`, `loc`) in `frame`. One answer per locator.
pub fn resolve(cat: &Catalog, frame: &Bundle, source: &str, loc: &str) -> Vec<Resolution> {
    let mut out = Vec::new();
    for part in loc.split([',', ';']).flat_map(|p| p.split(" / ")) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        // A locator may name its edition: `SDPWS 2021 4.3.2`, `ASCE 7-22 2.4.1`.
        let named = cat
            .editions
            .iter()
            .filter(|e| part.starts_with(&format!("{} ", e.id)))
            .max_by_key(|e| e.id.len());
        let (eds, part) = match named {
            Some(e) => (vec![e], part[e.id.len()..].trim()),
            None => (editions(cat, frame, source), part),
        };
        if eds.is_empty() {
            out.push(Resolution::OutOfLibrary {
                source: source.to_string(),
            });
            continue;
        }
        let found: Vec<_> = eds.iter().filter_map(|e| in_edition(e, part)).collect();
        let best = found
            .iter()
            .find(|r| matches!(r, Resolution::Found { exact: true, .. }))
            .or(found.first())
            .cloned();
        out.push(best.unwrap_or(Resolution::Missing {
            edition: eds[0].id.clone(),
            loc: part.to_string(),
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::catalog;

    fn frame() -> &'static Bundle {
        catalog().bundle("IBC 2024 adoption").unwrap()
    }

    fn one(source: &str, loc: &str) -> Resolution {
        let r = resolve(catalog(), frame(), source, loc);
        assert_eq!(r.len(), 1, "{r:?}");
        r[0].clone()
    }

    fn found(edition: &str, loc: &str, exact: bool) -> Resolution {
        Resolution::Found {
            edition: edition.into(),
            loc: loc.into(),
            exact,
        }
    }

    #[test]
    fn the_frame_picks_the_edition() {
        assert_eq!(one("Asce", "2.3.1"), found("ASCE 7-22", "2.3.1", true));
        let old = catalog().bundle("IBC 2021 adoption").unwrap();
        assert_eq!(
            resolve(catalog(), old, "Asce", "2.3.1")[0],
            found("ASCE 7-16", "2.3.1", true)
        );
        assert_eq!(
            one("asce-7-16", "Eq. 7.3-1"),
            found("ASCE 7-16", "Eq. 7.3-1", true)
        );
    }

    #[test]
    fn spellings_normalise() {
        assert_eq!(
            one("Aci", "Eq. (5.3.1b)"),
            found("ACI 318-19", "Eq. 5.3.1b", true)
        );
        assert_eq!(
            one("Aci", "19.2.2.1(b)"),
            found("ACI 318-19", "Eq. 19.2.2.1b", true)
        );
        assert_eq!(
            one("Aci", "R11.8.3.1"),
            found("ACI 318-19", "11.8.3.1", true)
        );
        assert_eq!(
            one("Aci", "Table 22.5.5.1(c)"),
            found("ACI 318-19", "Table 22.5.5.1", true)
        );
        assert_eq!(
            one("Aci", "11.8.1.1(b)"),
            found("ACI 318-19", "11.8.1.1", true)
        );
        assert_eq!(
            one("Awc", "SDPWS 2021 Table 4.3A"),
            found("SDPWS 2021", "Table 4.3A", true)
        );
        assert_eq!(
            one("Awc", "NDS 2024 Table 4A"),
            found("NDS 2024", "Table 4A", true)
        );
        assert_eq!(
            one("Awc", "ASCE 7-22 2.4.1"),
            found("ASCE 7-22", "2.4.1", true)
        );
    }

    #[test]
    fn several_locators_resolve_separately() {
        let r = resolve(
            catalog(),
            frame(),
            "Aci",
            "Table 5.3.1, Eq. (5.3.1a), 5.3.8",
        );
        assert_eq!(r.len(), 3);
        assert!(
            r.iter()
                .all(|x| matches!(x, Resolution::Found { exact: true, .. })),
            "{r:?}"
        );
    }

    #[test]
    fn unknown_sources_and_clauses_are_reported() {
        assert!(matches!(
            one("Bowles", "§11-5"),
            Resolution::OutOfLibrary { .. }
        ));
        // An unencoded clause falls back to its enclosing section, inexact.
        assert_eq!(one("Aci", "22.5.9.9"), found("ACI 318-19", "22.5", false));
    }

    #[test]
    fn address_matches_clause_ref() {
        let r = one("aci-318-19", "22.2.2.4.1");
        assert_eq!(r.address(catalog()).unwrap(), "code:aci-318-19/22.2.2.4.1");
    }
}
