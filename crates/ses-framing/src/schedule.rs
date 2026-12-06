//! Schedules read off the framed floor: the lumber list and the fastener
//! schedule. They are views of the members and details, never typed, so
//! they follow every edit (aj: create the schedule from the drawing).

use serde::Serialize;

use crate::detail::{Repeat, detail};
use crate::expand::{Framing, MemberKind};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LumberRow {
    pub item: String,
    pub kind: MemberKind,
    /// Stock length ordered, ft (even lengths, 8 ft and up).
    pub stock_ft: u32,
    /// Pieces of that stock (a doubled member counts each ply).
    pub pieces: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FastenerRow {
    pub connection: String,
    pub detail: String,
    pub fastener: String,
    pub places: usize,
    /// Fasteners or pieces of hardware, estimated from the framing.
    pub quantity: usize,
    pub source: String,
    pub verify: bool,
}

/// Longest stock length ordered, ft; longer runs are spliced.
pub const MAX_STOCK_FT: u32 = 24;

/// Even stock lengths, 8 ft and up, at most [`MAX_STOCK_FT`].
pub fn stock(length_ft: f64) -> u32 {
    let l = (length_ft - 1e-6).ceil().max(8.0) as u32;
    (l + l % 2).min(MAX_STOCK_FT)
}

/// Pieces of `stock(length)` it takes to make one run of `length_ft`.
fn runs(length_ft: f64) -> usize {
    (length_ft / MAX_STOCK_FT as f64 - 1e-9).ceil().max(1.0) as usize
}

/// The lumber list, grouped by item and stock length. Beams are designed
/// and ordered on their own and are left out.
pub fn lumber(f: &Framing) -> Vec<LumberRow> {
    let mut rows: std::collections::BTreeMap<(String, MemberKind, u32), usize> = Default::default();
    for m in f.members.iter().filter(|m| m.kind != MemberKind::Beam) {
        // Plies are ordered as single pieces.
        let item = if m.plies > 1 { strip_plies(&m.label) } else { m.label.clone() };
        let kind = match m.kind {
            MemberKind::Doubled | MemberKind::Trimmer | MemberKind::Tail => MemberKind::Joist,
            k => k,
        };
        // Blocking is cut from stock: order it by total length.
        let len = if m.kind == MemberKind::Blocking { 0 } else { stock(m.length_ft) };
        *rows.entry((item, kind, len)).or_default() += m.plies as usize * runs(m.length_ft);
    }
    let mut out = Vec::new();
    let blocking_lf: std::collections::BTreeMap<String, f64> = f.members.iter().filter(|m| m.kind == MemberKind::Blocking).fold(Default::default(), |mut acc, m| {
        *acc.entry(m.label.clone()).or_default() += m.length_ft;
        acc
    });
    for ((item, kind, len), n) in rows {
        if kind == MemberKind::Blocking {
            let lf = blocking_lf.get(&item).copied().unwrap_or(0.0);
            let pieces = (lf / 16.0).ceil() as usize;
            out.push(LumberRow { item: format!("{item} ({n} blocks, {lf:.0} lf)"), kind, stock_ft: 16, pieces });
        } else {
            out.push(LumberRow { item, kind, stock_ft: len, pieces: n });
        }
    }
    out
}

fn strip_plies(label: &str) -> String {
    match label.strip_prefix('(').and_then(|r| r.split_once(") ")) {
        Some((_, rest)) => rest.to_string(),
        None => label.to_string(),
    }
}

/// 4 x 8 ft sheathing panels over the floor, less openings, before waste.
pub fn sheathing_panels(f: &Framing, openings_sf: f64) -> usize {
    ((f.outline.length * f.outline.width - openings_sf).max(0.0) / 32.0).ceil() as usize
}

/// The fastener schedule: one row per detail used.
pub fn fasteners(f: &Framing) -> Vec<FastenerRow> {
    let mut out = Vec::new();
    for u in &f.details {
        let Some(d) = detail(&u.detail) else { continue };
        let quantity = match d.repeat {
            Repeat::Each { count } => u.places * count as usize,
            Repeat::Hardware => u.places,
            Repeat::Along { spacing_in } => (u.length_ft * 12.0 / spacing_in).ceil() as usize,
            // Panel ends land on every sixth joist at 16 in (8 ft panels);
            // the perimeter and those joists take edge spacing.
            Repeat::Panel { edge_in, field_in } => {
                let edge_share = (f.spacing_in / 96.0).clamp(0.0, 1.0);
                (u.length_ft * 12.0 * (edge_share / edge_in + (1.0 - edge_share) / field_in)).ceil() as usize
            }
        };
        out.push(FastenerRow {
            connection: u.connection.label().into(),
            detail: d.name.into(),
            fastener: d.fastener.into(),
            places: u.places,
            quantity,
            source: d.source.into(),
            verify: d.verify,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_lengths_are_even_and_at_least_8_ft() {
        assert_eq!(stock(3.96), 8);
        assert_eq!(stock(17.1), 18);
        assert_eq!(stock(16.0), 16);
        assert_eq!(stock(16.01), 18);
        assert_eq!(stock(38.0), 24);
        assert_eq!(super::runs(38.0), 2);
        assert_eq!(super::runs(24.0), 1);
    }
}
