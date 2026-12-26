//! `cargo run -p suite-draft --features server --example scan_sheets -- set.pdf out_dir`
//! Reads a drawing set, proposes its structure and writes the structural
//! sheets as SVG (ADR 0052), with every proposal printed.
use ses_ports::NodeRef;
use suite_draft::scan::{FindDto, FindShape, ScanReview, ScanViewDto, SetFactsDto, frame, sheets};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let set = ses_plan_read::read_set(&std::fs::read(&a[1]).unwrap()).unwrap();
    let mut n = 0u128;
    let mut next = || {
        n += 1;
        NodeRef::new(54, n)
    };
    let views: Vec<ScanViewDto> = set
        .views
        .iter()
        .map(|v| {
            let ids: Vec<(String, NodeRef)> = v.finds.iter().map(|f| (f.key.clone(), next())).collect();
            let finds = v
                .finds
                .iter()
                .zip(&ids)
                .map(|(f, (_, id))| FindDto {
                    id: *id,
                    key: f.key.clone(),
                    proposed: f.kind.clone(),
                    confidence: f.confidence,
                    why: f.why.clone(),
                    shape: match &f.shape {
                        ses_plan_read::Shape::Line { a, b, width } => FindShape::Line { a: *a, b: *b, width: *width },
                        ses_plan_read::Shape::Rect { x0, y0, x1, y1 } => FindShape::Rect { x0: *x0, y0: *y0, x1: *x1, y1: *y1 },
                    },
                    host: f.host.as_ref().and_then(|h| ids.iter().find(|(k, _)| k == h).map(|(_, i)| *i)),
                    props: f.props.clone(),
                    made: None,
                })
                .collect();
            ScanViewDto { id: next(), sheet: v.sheet.clone(), page: v.page, title: v.title.clone(), scale_text: v.scale_text.clone(), source: v.source.id().into(), size: v.size, notes: v.notes.clone(), lines: vec![], finds, offset: v.offset, file: v.file.clone() }
        })
        .collect();
    let facts = SetFactsDto::from(&set.facts);
    let fr = frame::propose(&views, &ScanReview::default(), &facts);
    println!("heights {:?}", fr.heights);
    for s in &fr.storeys {
        println!("storey {} floor {:?} outline {:?}", s.title, s.floor_ft, s.outline);
        for w in s.walls.iter().filter(|w| w.bearing) {
            println!("   bearing {} {} at {:.2} {:.2}..{:.2} {}\" ({})", w.key, if w.runs_x { "x" } else { "y" }, w.at, w.s0, w.s1, w.thk_in, w.bears_why);
        }
    }
    for p in &fr.proposals {
        println!("{:<7} {:<20} {:<10} {}", p.key, p.kind, p.plan, p.why);
    }
    for n in &fr.notes {
        println!("note: {n}");
    }
    let out = std::path::Path::new(&a[2]);
    std::fs::create_dir_all(out).unwrap();
    for p in sheets::structural_sheets("Anderson residence", &views, &ScanReview::default(), &facts, &sheets::preview(&views, &ScanReview::default(), &facts), false) {
        std::fs::write(out.join(format!("{}.svg", p.page.number)), suite_draft::page::svg::page_svg(&p.page, None)).unwrap();
    }
}
