//! Criteria and surfaces as they were stored before ADR 0036 (the JSON
//! form of [`CriteriaRec`] and [`SurfaceRec`]), kept only so
//! `ses-server migrate` can convert them. The author becomes
//! `criteria.author`. Delete this module once every database has migrated.

use ses_ports::migrate::{Converted, Converter};
use ses_ports::{NodeRef, spaces};

use super::record::{CriteriaBody, SurfaceBody, author_edge};
use super::{CriteriaRec, SurfaceRec};

pub fn converters() -> Vec<Converter> {
    vec![
        Converter { space: spaces::ANALYSIS_CRITERIA, convert: criteria },
        Converter { space: spaces::ANALYSIS_SURFACE, convert: surface },
    ]
}

fn criteria(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let old: CriteriaRec = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let out = Converter::check::<CriteriaRec, CriteriaBody>(
        bytes,
        |j| CriteriaBody::of(&j),
        |b| b.clone().view(old.author),
    )?;
    Ok(out.with_link(author_edge(node, old.author)))
}

fn surface(_: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    Converter::check::<SurfaceRec, SurfaceBody>(bytes, |j| SurfaceBody::of(&j), |b| b.clone().view())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn old_flat_site_criteria_convert() {
        let json = json!({
            "revision": 3,
            "site": {"address": "1 Main", "risk_category": "II", "wind_speed_mph": 105.0, "ground_snow_psf": 30.0},
            "author": NodeRef::new(spaces::PERSON.id, 1), "updated_at": 5
        });
        let out = criteria(NodeRef::new(spaces::ANALYSIS_CRITERIA.id, 2), json.to_string().as_bytes());
        let out = out.unwrap();
        assert_eq!(out.links.len(), 1);
    }
}
