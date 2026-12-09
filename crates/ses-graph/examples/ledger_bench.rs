//! Rough timings for SES on infinite-db. Numbers go into
//! docs/infinite-db/feedback.md; rerun after any engine or reader bump:
//!
//! ```text
//! cargo run -p ses-graph --release --example ledger_bench
//! ```

use std::time::{Duration, Instant};

use ses_graph::GraphDb;
use ses_ports::{Endpoint, Graph, NewEdge, NodeRef, Op, SpaceDecl, Tag};

const CODE: u32 = Tag::FIRST_KEY;

/// A record the way suites store big shapes: keyed CBOR (ADR 0036).
fn rec(node: NodeRef, value: serde_json::Value, tags: Vec<Tag>) -> Op {
    Op::Put {
        node,
        payload: ses_ports::cbor::keyed::encode(&value).unwrap(),
        tags,
    }
}

const PROJECT: SpaceDecl = SpaceDecl::new(4, "project");
const PERSON: SpaceDecl = SpaceDecl::new(1, "person");
const ENTRY: SpaceDecl = SpaceDecl::new(6, "time_entry");

fn per(total: Duration, n: usize) -> String {
    format!("{:>9.3} ms", total.as_secs_f64() * 1000.0 / n as f64)
}

fn main() {
    let dir = tempfile_dir();
    let t = Instant::now();
    let g = GraphDb::open(&dir).unwrap();
    println!(
        "open empty ledger          {:>9.3} ms",
        t.elapsed().as_secs_f64() * 1000.0
    );
    g.declare(&[PROJECT, PERSON, ENTRY]).unwrap();

    let project = g.alloc_node(PROJECT).unwrap();
    let person = g.alloc_node(PERSON).unwrap();
    g.apply(vec![
        rec(
            project,
            serde_json::json!({"code": "WCS250", "name": "Bench"}),
            vec![Tag::text(CODE, "WCS250")],
        ),
        rec(person, serde_json::json!({"name": "A"}), vec![]),
    ])
    .unwrap();

    // A time entry: a CBOR record (its project and person are edges in SES;
    // here only the payload cost is timed).
    let n = 300;
    let t = Instant::now();
    let mut entries = Vec::new();
    for i in 0..n {
        let e = g.alloc_node(ENTRY).unwrap();
        let body = serde_json::json!({
            "date": "2026-12-04", "minutes": 60 + i, "note": "bench", "billable": true,
            "status": "draft", "updated_at": 1_796_000_000i64
        });
        g.apply(vec![rec(e, body, vec![])]).unwrap();
        entries.push(e);
    }
    println!("apply: put one node        {} (x{n})", per(t.elapsed(), n));

    let t = Instant::now();
    for e in &entries {
        g.apply(vec![Op::Link(NewEdge::new(
            "time.logged",
            vec![
                Endpoint::new("entry", *e),
                Endpoint::new("person", person),
                Endpoint::new("project", project),
            ],
        ))])
        .unwrap();
    }
    println!(
        "apply: link 3-way edge     {} (x{n}, includes seal)",
        per(t.elapsed(), n)
    );

    let t = Instant::now();
    for e in &entries {
        let v = g.version(e).unwrap();
        g.apply(vec![
            Op::Expect {
                node: *e,
                version: v,
            },
            rec(*e, serde_json::json!({"minutes": 90}), vec![]),
        ])
        .unwrap();
    }
    println!("apply: expect + put        {} (x{n})", per(t.elapsed(), n));

    let t = Instant::now();
    for e in &entries {
        g.get(e).unwrap().unwrap();
    }
    println!("get                        {} (x{n})", per(t.elapsed(), n));

    let t = Instant::now();
    for e in &entries {
        assert_eq!(g.edges_at(e, Some("time.logged")).unwrap().len(), 1);
    }
    println!("edges_at (1 edge)          {} (x{n})", per(t.elapsed(), n));

    let t = Instant::now();
    assert_eq!(g.edges_at(&project, Some("time.logged")).unwrap().len(), n);
    println!("edges_at hub ({n} edges)    {}", per(t.elapsed(), 1));

    let t = Instant::now();
    assert_eq!(g.list(ENTRY).unwrap().len(), n);
    println!("list {n}                   {}", per(t.elapsed(), 1));

    let t = Instant::now();
    for _ in 0..1000 {
        g.find_tag(PROJECT, Tag::text(CODE, "WCS250")).unwrap();
    }
    println!(
        "find_tag                   {} (x1000)",
        per(t.elapsed(), 1000)
    );

    // Bulk: one command with many nodes.
    let t = Instant::now();
    let ops: Vec<Op> = (0..5000)
        .map(|i| rec(g.alloc_node(ENTRY).unwrap(), serde_json::json!({"i": i}), vec![]))
        .collect();
    g.apply(ops).unwrap();
    println!("apply: 5000 puts, one cmd  {}", per(t.elapsed(), 1));

    let s = g.stats();
    println!(
        "commits {} avg {}, seals {} avg {}",
        s.commits,
        per(s.commit_total, s.commits as usize),
        s.seals,
        per(s.seal_total, s.seals.max(1) as usize)
    );
    drop(g);
    let t = Instant::now();
    let g = GraphDb::open(&dir).unwrap();
    println!(
        "reopen ({} claims)        {:>9.3} ms",
        s.claims_written,
        t.elapsed().as_secs_f64() * 1000.0
    );
    g.declare(&[PROJECT, PERSON, ENTRY]).unwrap();
    assert_eq!(g.list(ENTRY).unwrap().len(), n + 5000);
    let _ = std::fs::remove_dir_all(&dir);
}

fn tempfile_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ses-ledger-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}
