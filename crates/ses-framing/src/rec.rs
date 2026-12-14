//! The stored record of a floor system: compact CBOR with numbered fields
//! (no names on disk). One record per floor, linked from the floor part
//! by a `part.system` edge.

use ses_wood::joist::JoistSection;
use ses_wood::lumber::{Grade, Species};
use ses_wood::section::Nominal;

use crate::spec::{Axis, Evidence, FloorSystem, Opening, Support, SupportKind, WallAbove};

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub struct SupportRec {
    #[n(0)]
    pub at_ft: f64,
    /// 0 drop beam, 1 flush beam, 2 bearing wall.
    #[n(1)]
    pub kind: u8,
    #[n(2)]
    pub mark: String,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub struct OpeningRec {
    #[n(0)]
    pub name: String,
    /// x0, y0, x1, y1, ft.
    #[n(1)]
    pub rect: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub struct WallRec {
    #[n(0)]
    pub name: String,
    /// ax, ay, bx, by, ft.
    #[n(1)]
    pub line: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub struct EvidenceRec {
    #[n(0)]
    pub what: String,
    #[n(1)]
    pub sheet: String,
    #[n(2)]
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub struct SystemRec {
    #[n(0)]
    pub template: String,
    #[n(1)]
    pub mark: String,
    /// 0 x, 1 y.
    #[n(2)]
    pub span: u8,
    /// Joist code (`joist_code`), when this floor changes it.
    #[n(3)]
    pub joist: Option<String>,
    #[n(4)]
    pub spacing_in: Option<f64>,
    #[n(5)]
    pub live_psf: Option<f64>,
    /// "connection=detail" swaps.
    #[n(6)]
    pub details: Vec<String>,
    #[n(7)]
    pub supports: Vec<SupportRec>,
    #[n(8)]
    pub openings: Vec<OpeningRec>,
    #[n(9)]
    pub walls_above: Vec<WallRec>,
    #[n(10)]
    pub evidence: Vec<EvidenceRec>,
}

const NOMINALS: [Nominal; 6] = [Nominal::N2x4, Nominal::N2x6, Nominal::N2x8, Nominal::N2x10, Nominal::N2x12, Nominal::N4x4];

/// `sawn:2x10:df:1`, `sawn:2x10:spf:2`, `ij:tji210-1178:1`.
pub fn joist_code(j: &JoistSection) -> String {
    match j {
        JoistSection::Sawn { nominal, species, plies, .. } => {
            let sp = match species {
                Species::DougFirLarch => "df",
                Species::Spf => "spf",
                Species::HemFir => "hf",
                Species::SouthernPine => "sp",
            };
            format!("sawn:{}:{sp}:{plies}", nominal.label())
        }
        JoistSection::IJoist { key, plies } => format!("ij:{key}:{plies}"),
    }
}

pub fn parse_joist(code: &str) -> Option<JoistSection> {
    let p: Vec<&str> = code.split(':').collect();
    match p.as_slice() {
        ["sawn", nom, sp, plies] => Some(JoistSection::Sawn {
            nominal: NOMINALS.into_iter().find(|n| n.label() == *nom)?,
            species: match *sp {
                "spf" => Species::Spf,
                "hf" => Species::HemFir,
                "sp" => Species::SouthernPine,
                _ => Species::DougFirLarch,
            },
            grade: Grade::No2,
            plies: plies.parse().ok()?,
        }),
        ["ij", key, plies] => Some(JoistSection::IJoist { key: key.to_string(), plies: plies.parse().ok()? }),
        _ => None,
    }
}

fn kind_ix(k: SupportKind) -> u8 {
    SupportKind::ALL.iter().position(|x| *x == k).unwrap_or(0) as u8
}

impl From<&FloorSystem> for SystemRec {
    fn from(s: &FloorSystem) -> Self {
        Self {
            template: s.template.clone(),
            mark: s.mark.clone(),
            span: if s.span == Axis::Y { 1 } else { 0 },
            joist: s.joist.as_ref().map(joist_code),
            spacing_in: s.spacing_in,
            live_psf: s.live_psf,
            details: s.details.iter().map(|(c, d)| format!("{c}={d}")).collect(),
            supports: s.supports.iter().map(|x| SupportRec { at_ft: x.at_ft, kind: kind_ix(x.kind), mark: x.mark.clone() }).collect(),
            openings: s.openings.iter().map(|o| OpeningRec { name: o.name.clone(), rect: vec![o.x0, o.y0, o.x1, o.y1] }).collect(),
            walls_above: s.walls_above.iter().map(|w| WallRec { name: w.name.clone(), line: vec![w.a[0], w.a[1], w.b[0], w.b[1]] }).collect(),
            evidence: s.evidence.iter().map(|e| EvidenceRec { what: e.what.clone(), sheet: e.sheet.clone(), note: e.note.clone() }).collect(),
        }
    }
}

impl From<SystemRec> for FloorSystem {
    fn from(r: SystemRec) -> Self {
        let at = |v: &Vec<f64>, i: usize| v.get(i).copied().unwrap_or(0.0);
        Self {
            template: r.template,
            mark: r.mark,
            span: if r.span == 1 { Axis::Y } else { Axis::X },
            joist: r.joist.as_deref().and_then(parse_joist),
            spacing_in: r.spacing_in,
            live_psf: r.live_psf,
            details: r.details.iter().filter_map(|x| x.split_once('=')).map(|(c, d)| (c.to_string(), d.to_string())).collect(),
            supports: r.supports.into_iter().map(|x| Support { at_ft: x.at_ft, kind: SupportKind::ALL.get(x.kind as usize).copied().unwrap_or_default(), mark: x.mark }).collect(),
            openings: r.openings.iter().map(|o| Opening { name: o.name.clone(), x0: at(&o.rect, 0), y0: at(&o.rect, 1), x1: at(&o.rect, 2), y1: at(&o.rect, 3) }).collect(),
            walls_above: r.walls_above.iter().map(|w| WallAbove { name: w.name.clone(), a: [at(&w.line, 0), at(&w.line, 1)], b: [at(&w.line, 2), at(&w.line, 3)] }).collect(),
            evidence: r.evidence.into_iter().map(|e| Evidence { what: e.what, sheet: e.sheet, note: e.note }).collect(),
        }
    }
}
