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
const BOOK: SpaceDecl = SpaceDecl::new(7, "book");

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
    g.declare(&[PROJECT, PERSON, ENTRY, BOOK]).unwrap();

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
        "apply: link 3-way edge     {} (x{n})",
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

    // A record edited many times: Put and version must not read its history.
    let busy = g.alloc_node(ENTRY).unwrap();
    for i in 0..400 {
        g.apply(vec![rec(busy, serde_json::json!({"i": i}), vec![])]).unwrap();
    }
    let t = Instant::now();
    for i in 0..100 {
        let v = g.version(&busy).unwrap();
        g.apply(vec![
            Op::Expect { node: busy, version: v },
            rec(busy, serde_json::json!({"i": i}), vec![]),
        ])
        .unwrap();
    }
    println!("expect + put, 400+ revs    {} (x100)", per(t.elapsed(), 100));
    let t = Instant::now();
    for _ in 0..1000 {
        g.version(&busy).unwrap();
    }
    println!("version, 500 revs          {} (x1000)", per(t.elapsed(), 1000));

    // A hub with many kinds of edge, read for one kind.
    let ops: Vec<Op> = (0..2000)
        .map(|i| {
            Op::Link(NewEdge::new(
                ["a.one", "b.two", "c.three", "d.four"][i % 4],
                vec![Endpoint::new("hub", person), Endpoint::new("entry", entries[i % n])],
            ))
        })
        .collect();
    g.apply(ops).unwrap();
    let t = Instant::now();
    assert_eq!(g.edges_at(&person, Some("a.one")).unwrap().len(), 500);
    println!("edges_at hub, 1 of 4 kinds {} (2000+300 edges)", per(t.elapsed(), 1));
    let t = Instant::now();
    for _ in 0..100 {
        assert_eq!(g.edges_at(&person, Some("a.one")).unwrap().len(), 500);
    }
    println!("  same, warm                 {} (x100)", per(t.elapsed(), 100));
    let t = Instant::now();
    for _ in 0..100 {
        g.commits_after(None).unwrap();
    }
    println!("commits_after(now)         {} (x100)", per(t.elapsed(), 100));

    // A small space in a big ledger: list should cost the space, not the ledger.
    let t = Instant::now();
    for _ in 0..100 {
        assert_eq!(g.list(PROJECT).unwrap().len(), 1);
    }
    println!("list 1 of ~8,000 claims    {} (x100)", per(t.elapsed(), 100));

    // Pinned reads: one sealed cut for a whole page.
    let t = Instant::now();
    for _ in 0..100 {
        let _p = g.pinned().unwrap();
    }
    println!("pinned(): take a cut       {} (x100)", per(t.elapsed(), 100));
    let p = g.pinned().unwrap();
    let t = Instant::now();
    for e in &entries {
        p.get(e).unwrap().unwrap();
    }
    println!("pinned get                 {} (x{n})", per(t.elapsed(), n));
    let t = Instant::now();
    for e in &entries {
        assert_eq!(p.edges_at(e, Some("time.logged")).unwrap().len(), 1);
    }
    println!("pinned edges_at (1 edge)   {} (x{n})", per(t.elapsed(), n));
    let t = Instant::now();
    assert_eq!(p.edges_at(&project, Some("time.logged")).unwrap().len(), n);
    println!("pinned edges_at hub ({n})   {}", per(t.elapsed(), 1));
    let t = Instant::now();
    assert_eq!(p.list(PROJECT).unwrap().len(), 1);
    println!("pinned list 1 of ~8,000    {}", per(t.elapsed(), 1));
    let t = Instant::now();
    assert_eq!(ses_ports::GraphExt::neighbors(&g, &project, "time.logged", "entry").unwrap().len(), n);
    println!("neighbors hub ({n})         {}", per(t.elapsed(), 1));
    drop(p);

    // A small higraph (one book, 50 sections) in a ledger full of other links.
    let book = g.alloc_node(BOOK).unwrap();
    let mut ops = vec![rec(book, serde_json::json!({"t": "book"}), vec![])];
    for i in 0..50 {
        let sec = g.alloc_node(BOOK).unwrap();
        ops.push(rec(sec, serde_json::json!({"t": i}), vec![]));
        ops.push(Op::Link(NewEdge::new(
            "contains",
            vec![Endpoint::new("in", book), Endpoint::new("item", sec)],
        )));
    }
    g.apply(ops).unwrap();
    let spec = ses_ports::lens::HigraphSpec {
        spaces: vec![BOOK.id],
        ..Default::default()
    }
    .nest("contains", "in", "item");
    let t = Instant::now();
    let v = g.higraph(&spec).unwrap();
    assert_eq!(v.children.get(&book).map(|c| c.len()), Some(50));
    println!("higraph 51 nodes, 2,6k other links {} ({} claims read)", per(t.elapsed(), 1), v.claims_read);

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
    g.declare(&[PROJECT, PERSON, ENTRY, BOOK]).unwrap();
    assert_eq!(g.list(ENTRY).unwrap().len(), n + 5001);
    let _ = std::fs::remove_dir_all(&dir);
}

fn tempfile_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ses-ledger-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}
