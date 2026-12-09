//! Calc nodes and snapshots as they were stored before ADR 0036 (the JSON
//! form of [`Rec`]), kept only so `ses-server migrate` can convert them.
//! The author becomes `calc.author`. A calc's `calc.input` edges already
//! exist (they were always written with the bindings); a snapshot's
//! bindings become `calc.was_input` edges. Delete this module once every
//! database has migrated.

use ses_ports::migrate::{Converted, Converter};
use ses_ports::{NodeRef, spaces};

use super::Rec;
use super::record::{CalcBody, author_edge, input_edge, refs};

pub fn converters() -> Vec<Converter> {
    vec![
        Converter { space: spaces::ANALYSIS_RUN, convert: calc },
        Converter { space: spaces::ANALYSIS_REVISION, convert: snapshot },
    ]
}

fn convert(bytes: &[u8]) -> Result<(Rec, Converted), String> {
    let old: Rec = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let out = Converter::check::<Rec, CalcBody>(
        bytes,
        |j| CalcBody::of(&j),
        |b| {
            b.clone().view(old.author, |port| {
                let was = &old.bindings[port];
                Some((was.source, was.version))
            })
        },
    )?;
    Ok((old, out))
}

fn calc(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let (old, out) = convert(bytes)?;
    Ok(out.with_link(author_edge(node, old.author)))
}

fn snapshot(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let (old, mut out) = convert(bytes)?;
    out.links.push(author_edge(node, old.author));
    for (port, b) in &old.bindings {
        out.links.extend(input_edge(refs::WAS_INPUT, node, port, b));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn n(space: ses_ports::SpaceDecl, id: u128) -> NodeRef {
        NodeRef::new(space.id, id)
    }

    #[test]
    fn a_full_calc_round_trips_and_links_its_author() {
        let crit = n(spaces::ANALYSIS_CRITERIA, 4);
        let json = json!({
            "calculator": "beam", "version": 1, "method_version": "1.2.0", "title": "B-1",
            "input": {"span": 12.5, "loads": [{"d": 15, "l": 40.0}]},
            "result": {"m": 1234.5, "ok": true, "rows": [1, 2.5, null]},
            "author": n(spaces::PERSON, 1), "created_at": 5, "updated_at": 9,
            "criteria_revision": 3,
            "governing": [{"label": "Bending", "ratio": 0.82, "ok": true}],
            "passes": true, "warnings": ["w"], "fingerprint": "abc",
            "bindings": {
                "criteria": {"source": crit, "version": 7, "revision": 3},
                "field:/fc": {"source": null, "revision": 0}
            },
            "issued_at": 11
        });
        let out = calc(n(spaces::ANALYSIS_RUN, 2), json.to_string().as_bytes()).unwrap();
        assert_eq!(out.links.len(), 1);
        assert_eq!(out.tags.len(), 2);
    }

    #[test]
    fn an_old_run_without_new_fields_converts() {
        let json = json!({
            "calculator": "retaining_wall", "version": 1, "title": "RW", "input": {},
            "result": null, "author": n(spaces::PERSON, 1), "created_at": 1
        });
        assert!(calc(n(spaces::ANALYSIS_RUN, 3), json.to_string().as_bytes()).is_ok());
    }

    #[test]
    fn a_snapshot_keeps_what_it_read() {
        let json = json!({
            "calculator": "beam", "version": 1, "title": "B", "input": {"a": 1},
            "result": {}, "author": n(spaces::PERSON, 1), "created_at": 1,
            "bindings": {"criteria": {"source": n(spaces::ANALYSIS_CRITERIA, 4), "version": 2, "revision": 1}}
        });
        let out = snapshot(n(spaces::ANALYSIS_REVISION, 9), json.to_string().as_bytes()).unwrap();
        assert_eq!(out.links.len(), 2);
        assert_eq!(out.links[1].kind, refs::WAS_INPUT);
    }
}
