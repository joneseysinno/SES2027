use std::sync::Arc;

use ses_blobs::LocalBlobs;
use ses_graph::GraphDb;
use ses_ports::blobs::UploadId;
use ses_ports::{
    CatalogRead, Graph, GraphExt as _, NodeRef, Op, Principal, ProjectBasics, ProjectWork, Role, SesError,
    SuiteMeta, spaces,
};
use suite_project::server::ProjectService;

use super::{Incoming, LibraryService, store};
use crate::LibrarySuite;
use crate::dto::*;

struct World {
    library: LibraryService,
    projects: Arc<ProjectService>,
    graph: Arc<GraphDb>,
    blobs: Arc<LocalBlobs>,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph
        .declare(&[spaces::PERSON, spaces::KIND_LIBRARY, spaces::SYSTEM_THING])
        .unwrap();
    graph.declare(suite_project::ProjectSuite.spaces()).unwrap();
    graph.declare(LibrarySuite.spaces()).unwrap();
    let projects = Arc::new(ProjectService::new(graph.clone()));
    let blobs = Arc::new(LocalBlobs::open(dir.path(), None).unwrap());
    let library = LibraryService::new(graph.clone(), projects.clone(), blobs.clone());
    World {
        library,
        projects,
        graph,
        blobs,
        _dir: dir,
    }
}

fn person(w: &World, name: &str, roles: &[Role]) -> Principal {
    let node = w.graph.alloc_node(spaces::PERSON).unwrap();
    w.graph
        .apply(vec![Op::Put {
            node,
            payload: vec![1],
            tags: vec![],
        }])
        .unwrap();
    Principal {
        person: node,
        name: name.into(),
        email: format!("{name}@example.com"),
        roles: roles.to_vec(),
    }
}

fn project(w: &World, p: &Principal, code: &str) -> NodeRef {
    let client = w
        .projects
        .create_client(
            p,
            suite_project::dto::NewClient {
                name: format!("{code} client"),
                ..Default::default()
            },
        )
        .unwrap()
        .id;
    ProjectWork::create_project(
        w.projects.as_ref(),
        p,
        ProjectBasics {
            code: code.into(),
            name: code.into(),
            client: Some(client),
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

fn upload(
    w: &World,
    p: &Principal,
    project: NodeRef,
    name: &str,
    bytes: &[u8],
    shared: bool,
    tags: &str,
    file_tags: &str,
) -> ProjectFile {
    w.library
        .upload_to_project(
            p,
            project,
            &UploadMeta {
                filename: name.into(),
                title: String::new(),
                media: "application/pdf".into(),
                shared,
                tags: tags.into(),
                file_tags: file_tags.into(),
                note: String::new(),
            },
            bytes.to_vec(),
        )
        .unwrap()
}

fn whole(w: &World, p: &Principal, doc: NodeRef) -> Vec<u8> {
    let file = w.library.open(p, doc).unwrap();
    w.library.read_part(&file, 0, file.size).unwrap()
}

/// The ledger's record of a file, as it is stored.
fn blob_record(w: &World, sha: &str) -> store::BlobNode {
    w.graph.get_record(&store::blob_id(sha)).unwrap().unwrap()
}

#[test]
fn a_large_file_comes_in_pieces_and_its_bytes_stay_out_of_the_ledger() {
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let b = person(&w, "bea", &[Role::Engineer]);
    let project = project(&w, &a, "ADA9");
    let unit = ses_ports::blobs::PIECE_UNIT as usize;
    let bytes: Vec<u8> = (0..unit * 2 + 9).map(|i| (i / 7) as u8).collect();

    let sending = w.library.begin_transfer(&a, bytes.len() as u64).unwrap();
    let id: UploadId = sending.id.parse().unwrap();
    let now = w.library.append_transfer(&a, id, 0, &bytes[..unit]).unwrap();
    assert_eq!(now.held, unit as u64);
    // Nobody else can see it, add to it, stop it or claim it.
    assert!(matches!(w.library.transfer(&b, id), Err(SesError::NotFound(_))));
    assert!(w.library.append_transfer(&b, id, now.held, b"x").is_err());
    w.library.cancel_transfer(&b, id).unwrap();
    let meta = UploadMeta { filename: "tower.dwg".into(), ..UploadMeta::blank() };
    assert!(w.library.upload_shared(&b, &meta, Incoming::Transfer(id)).is_err());
    // A name that is refused does not cost the upload.
    let long = UploadMeta { title: "x".repeat(300), ..meta.clone() };
    w.library.append_transfer(&a, id, now.held, &bytes[unit..]).unwrap();
    assert!(w.library.upload_to_project(&a, project, &long, Incoming::Transfer(id)).is_err());
    let file = w.library.upload_to_project(&a, project, &meta, Incoming::Transfer(id)).unwrap();

    assert_eq!(file.doc.byte_len, bytes.len() as u64);
    assert_eq!(whole(&w, &a, file.doc.id), bytes);
    let record = blob_record(&w, &file.doc.sha256);
    assert_eq!((record.bytes, record.size), (None, Some(bytes.len() as u64)));
    let port: &dyn ses_ports::ProjectFiles = &w.library;
    assert_eq!(port.part(&a, project, file.doc.id, 10, 5).unwrap(), &bytes[10..15]);
    assert_eq!(port.about(&a, project, file.doc.id).unwrap().filename, "tower.dwg");
    assert!(port.part(&b, project, file.doc.id, 10, 5).is_err());
    let too_large = w.library.begin_transfer(&a, crate::MAX_FILE_BYTES + 1).unwrap_err();
    assert!(too_large.message().contains("1 GB"), "{too_large}");
}

/// The record as it was written before the file store.
#[derive(minicbor::Encode)]
struct OldBlobNode {
    #[n(0)]
    sha256: String,
    #[n(1)]
    media: String,
    #[n(2)]
    bytes: Vec<u8>,
}

#[test]
fn a_file_the_ledger_still_holds_opens_as_before() {
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let project = project(&w, &a, "ADA8");
    let file = upload(&w, &a, project, "old.pdf", b"from before", false, "", "");
    let old = OldBlobNode {
        sha256: file.doc.sha256.clone(),
        media: "application/pdf".into(),
        bytes: b"from before".to_vec(),
    };
    let node = store::blob_id(&file.doc.sha256);
    w.graph.apply(vec![Op::put_cbor(node, &old).unwrap()]).unwrap();
    for found in w.blobs.found().unwrap() {
        w.blobs.delete(&found).unwrap();
    }
    assert_eq!(whole(&w, &a, file.doc.id), b"from before");
    let opened = w.library.open(&a, file.doc.id).unwrap();
    assert_eq!(w.library.read_part(&opened, 5, 100).unwrap(), b"before");
}

#[test]
fn the_same_pdf_is_one_document_filed_on_many_projects() {
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let b = person(&w, "bea", &[Role::Engineer]);
    let pa = project(&w, &a, "ADA1");
    let pb = project(&w, &b, "BEA1");
    let bytes = b"%PDF-1.4 hanger catalog";

    let first = upload(
        &w,
        &a,
        pa,
        "LUS.pdf",
        bytes,
        true,
        "Simpson, hanger",
        "roof",
    );
    let second = upload(&w, &b, pb, "LUS.pdf", bytes, true, "ignored", "wall");

    assert_eq!(first.doc.id, second.doc.id);
    assert_eq!(
        w.graph.version(&store_blob(&first)).unwrap(),
        1,
        "bytes stored once"
    );
    assert_eq!(
        first.doc.version, 1,
        "the second upload does not rewrite the document"
    );
    assert_eq!(second.tags, vec!["wall".to_string()]);
    assert_eq!(
        second.doc.tags,
        vec!["Simpson".to_string(), "hanger".to_string()]
    );

    let listed = w.library.files_of(&b, pb, "hanger", "").unwrap();
    assert_eq!(listed.files.len(), 1);
    assert!(
        w.library
            .files_of(&b, pb, "", "roof")
            .unwrap()
            .files
            .is_empty()
    );
    assert_eq!(
        w.library.files_of(&b, pb, "", "wall").unwrap().files.len(),
        1
    );

    let opened = w.library.open(&b, first.doc.id).unwrap();
    assert_eq!(opened.filename, "LUS.pdf");
    assert_eq!(opened.media, "application/pdf");
    assert_eq!(whole(&w, &b, first.doc.id), bytes);
}

#[test]
fn a_private_file_stays_with_the_projects_that_filed_it() {
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let b = person(&w, "bea", &[Role::Engineer]);
    let pa = project(&w, &a, "ADA2");
    let pb = project(&w, &b, "BEA2");
    let bytes = b"geotech report";
    let file = upload(&w, &a, pa, "report.pdf", bytes, false, "soils", "site");

    assert!(w.library.docs(&b, "").unwrap().is_empty());
    let err = w.library.open(&b, file.doc.id).err().unwrap();
    assert!(matches!(err, SesError::NotFound(_)));
    let err = w
        .library
        .upload_to_project(
            &b,
            pb,
            &UploadMeta {
                filename: "report.pdf".into(),
                media: "application/pdf".into(),
                ..UploadMeta::blank()
            },
            bytes.to_vec(),
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Conflict(_)));

    w.library
        .update_doc(
            &a,
            file.doc.id,
            file.doc.version,
            &DocDraft {
                title: "Soils report".into(),
                tags: "soils".into(),
                shared: true,
            },
        )
        .unwrap();
    let filed = w
        .library
        .file_on(
            &b,
            pb,
            &FileOn {
                doc: file.doc.id,
                tags: "foundation".into(),
                note: String::new(),
            },
        )
        .unwrap();
    assert_eq!(filed.doc.id, file.doc.id);
    assert_eq!(w.library.files_of(&a, pa, "", "").unwrap().files.len(), 1);
    assert_eq!(whole(&w, &b, file.doc.id), bytes);
}

#[test]
fn products_are_what_a_project_sizes_from_and_the_file_stays_put() {
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let project = project(&w, &a, "ADA3");
    let file = upload(
        &w,
        &a,
        project,
        "TJI.pdf",
        b"span tables",
        true,
        "joist",
        "",
    );
    w.graph
        .apply(vec![
            Op::put_cbor(super::store::kind_node("member/joist"), &1u8).unwrap(),
        ])
        .unwrap();

    let err = w
        .library
        .create_product(
            &a,
            file.doc.id,
            &ProductBody {
                designation: "TJI 230".into(),
                page: "42".into(),
                kind: "member/missing".into(),
                quantities: vec![],
            },
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Invalid(_)));

    let product = w
        .library
        .create_product(
            &a,
            file.doc.id,
            &ProductBody {
                designation: "TJI 230".into(),
                page: "42".into(),
                kind: "member/joist".into(),
                quantities: vec![
                    QuantityInput {
                        name: "depth".into(),
                        amount: "9.5".into(),
                        unit: "in".into(),
                    },
                    QuantityInput {
                        name: "moment".into(),
                        amount: "4000".into(),
                        unit: "lb-ft".into(),
                    },
                ],
            },
        )
        .unwrap();
    assert_eq!(product.kind, "member/joist");
    assert_eq!(product.quantities.len(), 2);

    let updated = w
        .library
        .update_product(
            &a,
            product.id,
            product.version,
            &ProductBody {
                designation: "TJI 230".into(),
                page: "43".into(),
                kind: "member/joist".into(),
                quantities: vec![QuantityInput {
                    name: "depth".into(),
                    amount: "9.50".into(),
                    unit: "in".into(),
                }],
            },
        )
        .unwrap();
    assert_eq!(updated.page, "43");
    assert_eq!(updated.quantities.len(), 1);
    assert_eq!(updated.quantities[0].amount, "9.50");
    assert!(updated.version > product.version);

    let stale = w.library.update_product(
        &a,
        product.id,
        product.version,
        &ProductBody {
            designation: "TJI 230".into(),
            page: "44".into(),
            kind: String::new(),
            quantities: vec![],
        },
    );
    assert!(matches!(stale.unwrap_err(), SesError::Conflict(_)));

    assert_eq!(w.library.products_for(project).unwrap().len(), 1);
    w.library
        .unfile(&a, file.filing, Some(file.version))
        .unwrap();
    assert!(w.library.products_for(project).unwrap().is_empty());
    assert_eq!(w.library.products_of_doc(&a, file.doc.id).unwrap().len(), 1);

    let thing = w.graph.alloc_node(spaces::SYSTEM_THING).unwrap();
    w.graph
        .apply(vec![
            Op::put_cbor(thing, &1u8).unwrap(),
            Op::Link(ses_ports::NewEdge::new(
                crate::kinds::SYSTEM_HAS,
                vec![
                    ses_ports::Endpoint::new("thing", thing),
                    ses_ports::Endpoint::new("project", project),
                ],
            )),
        ])
        .unwrap();
    // The document is still shared, so the project can size from it
    // without filing a second copy of the PDF.
    let sizing = w.library.set_sizing(&a, thing, product.id, 0).unwrap();
    assert_eq!(sizing.product.designation, "TJI 230");
    assert_eq!(sizing.filename, "TJI.pdf");
    let opened = w.library.open(&a, sizing.product.document).unwrap();
    assert_eq!(opened.filename, "TJI.pdf");
    assert_eq!(whole(&w, &a, sizing.product.document), b"span tables");
    assert_eq!(w.library.sizing_of(thing).unwrap().unwrap().id, product.id);

    let err = w
        .library
        .update_filing(
            &a,
            file.filing,
            file.version,
            &FilingDraft {
                tags: "gone".into(),
                note: String::new(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, SesError::NotFound(_) | SesError::Conflict(_)));
}

#[test]
fn outsiders_cannot_read_a_project_and_empty_files_are_refused() {
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let outsider = person(&w, "cam", &[Role::Drafter]);
    let accountant = person(&w, "dee", &[Role::Accountant]);
    let project = project(&w, &a, "ADA4");
    upload(&w, &a, project, "note.pdf", b"hello", false, "", "");

    assert!(matches!(
        w.library.files_of(&outsider, project, "", "").unwrap_err(),
        SesError::Forbidden(_)
    ));
    assert!(
        !w.library
            .files_of(&accountant, project, "", "")
            .unwrap()
            .can_work
    );
    let err = w
        .library
        .upload_to_project(
            &a,
            project,
            &UploadMeta {
                filename: "x.pdf".into(),
                ..UploadMeta::blank()
            },
            vec![],
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Invalid(_)));
}

#[test]
fn kind_ids_match_the_system_catalog() {
    assert_eq!(
        super::store::kind_node("member/beam"),
        ses_system::kind_node("member/beam")
    );
}

fn store_blob(file: &ProjectFile) -> NodeRef {
    super::store::blob_id(&file.doc.sha256)
}

impl UploadMeta {
    fn blank() -> Self {
        Self {
            filename: String::new(),
            title: String::new(),
            media: String::new(),
            shared: false,
            tags: String::new(),
            file_tags: String::new(),
            note: String::new(),
        }
    }
}

/// Another suite keeps a file through the `ProjectFiles` port (ADR 0064):
/// it shows in the project's files with its tags, the same bytes twice are
/// one document, and the bytes come back.
#[test]
fn another_suite_keeps_a_file_through_the_port() {
    use ses_ports::ProjectFiles;
    let w = world();
    let eng = person(&w, "Erin", &[Role::Engineer]);
    let job = project(&w, &eng, "AJ200");
    let tags = vec!["drawing set".to_string(), "AJ200".to_string()];
    let a = w.library.keep(&eng, job, "plans.pdf", "application/pdf", &tags, b"%PDF-1.5 plans".to_vec()).unwrap();
    let b = w.library.keep(&eng, job, "plans.pdf", "application/pdf", &tags, b"%PDF-1.5 plans".to_vec()).unwrap();
    assert_eq!(a, b);
    assert_eq!(w.library.bytes(&eng, job, a.doc).unwrap(), b"%PDF-1.5 plans".to_vec());
    let list = w.library.files_of(&eng, job, "", "drawing set").unwrap();
    assert_eq!(list.files.len(), 1);
    assert_eq!(list.files[0].tags, tags);
    assert_eq!(list.files[0].doc.filename, "plans.pdf");
}

#[test]
fn a_workflow_can_wait_for_a_tagged_document() {
    use ses_ports::SignalSource;
    let w = world();
    let p = person(&w, "Erin", &[Role::Engineer]);
    let job = project(&w, &p, "J1");
    let read = |tag: &str| w.library.read(job, "library.filed", tag).unwrap();
    assert!(!read("soils report").met);
    let f = upload(&w, &p, job, "geo.pdf", b"%PDF-geo", false, "", "Soils Report");
    let s = read("soils report");
    assert!(s.met && !read("truss").met);
    assert_eq!((s.proof[0].node, s.says.as_str()), (f.filing, "1 filed"));
    assert_eq!(w.library.title(f.filing).unwrap(), Some(f.doc.title));
    assert!(w.library.read(job, "library.other", "").is_err());
}

#[test]
fn a_sheet_is_served_in_tiles_to_those_who_may_read_it() {
    let w = world();
    let ada = person(&w, "ada", &[Role::Engineer]);
    let bea = person(&w, "bea", &[Role::Engineer]);
    let job = project(&w, &ada, "ADA1");
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let doc = upload(&w, &ada, job, "S-2.pdf", &pdf, false, "", "").doc.id;

    let sheets = w.library.sheets(&ada, doc).unwrap();
    assert_eq!(sheets.pages, ses_plan_read::tiles::page_sizes(&pdf).unwrap());
    assert_eq!(sheets.dpi, [25.0, 50.0, 100.0, 200.0, 400.0]);

    let png = w.library.tile(&ada, doc, 1, 0, [0, 0]).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    let again = w.library.tile(&ada, doc, 1, 0, [0, 0]).unwrap();
    assert!(Arc::ptr_eq(&png, &again), "drawn once");

    // Drawn already, and still not for someone off the project.
    assert!(matches!(w.library.tile(&bea, doc, 1, 0, [0, 0]), Err(SesError::NotFound(_))));
    assert!(matches!(w.library.sheets(&bea, doc), Err(SesError::NotFound(_))));

    assert!(w.library.tile(&ada, doc, 1, 0, [9999, 0]).is_err());
    assert!(w.library.tile(&ada, doc, 99, 0, [0, 0]).is_err());
    assert_eq!(w.library.tiles.blocks(), 1, "a refusal is not kept");

    let text = upload(&w, &ada, job, "note.txt", b"not a drawing", false, "", "").doc.id;
    assert!(matches!(w.library.sheets(&ada, text), Err(SesError::Invalid(_))));
}

#[test]
fn many_people_on_one_sheet_share_one_drawing_and_old_ones_go() {
    use super::tiles::TileCache;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let blob = NodeRef::new(spaces::LIBRARY_BLOB.id, 7);
    let cache = TileCache::new(1);
    let reads = AtomicUsize::new(0);
    let read = || {
        reads.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(50));
        Ok(pdf.clone())
    };
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                start.wait();
                cache.tile(blob, 1, 0, [0, 0], read).unwrap()
            });
        }
    });
    // The limit is one byte, so a drawing may go as soon as it is answered.
    assert!(reads.load(Ordering::SeqCst) < 8);
    assert_eq!(cache.blocks(), 0);

    let roomy = TileCache::default();
    reads.store(0, Ordering::SeqCst);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| roomy.tile(blob, 1, 0, [0, 0], read).unwrap());
        }
    });
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

mod markup {
    use super::*;
    use crate::markup::*;
    use ses_ports::{Documents, Scope};

    fn cloud(x: f64) -> Shape {
        Shape { kind: MarkKind::Cloud, points: vec![[x, 10.0], [x + 90.0, 60.0]], text: String::new(), color: "#d32f2f".into(), width: 1.5, symbol: None }
    }

    fn add(id: u128, x: f64) -> Change {
        Change { mark: NodeRef::new(spaces::SHEET_MARK.id, id), what: What::Add(cloud(x)) }
    }

    /// Ada and Bea on one project, with a plan filed on it.
    fn job(w: &World) -> (Principal, Principal, NodeRef) {
        let ada = person(w, "ada", &[Role::Engineer]);
        let bea = person(w, "bea", &[Role::Drafter]);
        let id = project(w, &ada, "ADA1");
        w.projects.add_member(&ada, id, suite_project::dto::NewMember { person: bea.person, manager: false }).unwrap();
        let filing = upload(w, &ada, id, "S-2.pdf", &ses_plan_read::sample::cad_plan_pdf(), false, "", "").filing;
        (ada, bea, filing)
    }

    #[test]
    fn two_people_mark_one_sheet_and_nothing_is_lost_or_doubled() {
        let w = world();
        let (ada, bea, f) = job(&w);
        let one = w.library.change_marks(&ada, f, 1, &[add(1, 0.0), add(2, 100.0)]).unwrap();
        assert_eq!(one.refused, [None, None]);
        let two = w.library.change_marks(&bea, f, 1, &[add(3, 200.0)]).unwrap();
        assert!(two.revision > one.revision);
        // Ada's answer was lost and her computer sends both again.
        let again = w.library.change_marks(&ada, f, 1, &[add(1, 0.0), add(2, 100.0)]).unwrap();
        assert_eq!((again.refused, again.revision), (vec![None, None], two.revision));

        let seen = w.library.marks(&bea, f, 1).unwrap();
        assert_eq!(seen.marks.len(), 3);
        assert_eq!(seen.revision, two.revision);
        assert_eq!(seen.marks.iter().filter(|m| m.author == bea.person).count(), 1);
        assert!(w.library.marks(&ada, f, 2).unwrap().marks.is_empty(), "another page has its own");
        assert_eq!(w.library.mark_counts(&bea, f).unwrap(), [(1, 3)]);
    }

    #[test]
    fn anyone_on_the_project_changes_a_mark_and_every_version_is_kept() {
        let w = world();
        let (ada, bea, f) = job(&w);
        let mark = add(1, 0.0).mark;
        let change = |p: &Principal, what| w.library.change_marks(p, f, 1, &[Change { mark, what }]).unwrap();
        change(&ada, What::Add(cloud(0.0)));
        change(&bea, What::Edit(MarkEdit { points: Some(cloud(40.0).points), ..Default::default() }));
        change(&ada, What::Edit(MarkEdit { color: Some("#1565c0".into()), ..Default::default() }));
        change(&bea, What::Remove);
        // Sent again after a lost answer: no new version.
        change(&bea, What::Remove);

        let page = w.library.marks(&ada, f, 1).unwrap();
        let m = &page.marks[0];
        assert!(m.removed && m.author == ada.person && m.changed_by == bea.person);
        assert_eq!((m.shape.points[0][0], m.shape.color.as_str()), (40.0, "#1565c0"), "a place and a color sent apart both stay");

        let past = w.library.mark_history(&ada, f, 1, mark).unwrap();
        let by: Vec<NodeRef> = past.iter().map(|v| v.by).collect();
        assert_eq!(by, [ada.person, bea.person, ada.person, bea.person]);
        let did: Vec<String> = (0..4).map(|i| past[i].did(i.checked_sub(1).map(|b| &past[b]), &Default::default())).collect();
        assert_eq!(did, ["drew it", "moved it", "changed the color", "removed it"]);
        assert_eq!(past[0].shape, cloud(0.0), "the first version is still there");

        change(&ada, What::Restore);
        let after = w.library.marks(&ada, f, 1).unwrap();
        assert!(!after.marks[0].removed && after.revision > page.revision);

        let eve = person(&w, "eve", &[Role::Engineer]);
        assert!(w.library.mark_history(&eve, f, 1, mark).is_err());
        assert!(w.library.mark_history(&ada, f, 2, mark).is_err());
    }

    #[tokio::test]
    async fn only_people_on_the_project_see_who_is_there() {
        use crate::live::{Doing, Seat};
        let w = world();
        let (ada, bea, f) = job(&w);
        let mark = add(1, 0.0).mark;
        let now = Seat { seat: 7, page: 1, at: Some([5.0, 6.0]), doing: Some(Doing::Move { mark, by: [1.0, 0.0] }), ..Default::default() };
        w.library.say_live(&ada, f, now.clone()).unwrap();
        let seen = w.library.hear_live(&bea, f, 1, 0).await;
        assert_eq!((seen.here[0].person, &seen.here[0].now), (ada.person, &now));

        let eve = person(&w, "eve", &[Role::Engineer]);
        assert!(w.library.may_hear(&eve, f).is_err());
        assert!(w.library.say_live(&eve, f, now.clone()).is_err());
        let far = Seat { at: Some([f64::NAN, 0.0]), ..now };
        assert!(w.library.say_live(&ada, f, far).is_err());
        assert_eq!(w.library.marks(&ada, f, 1).unwrap().revision, 0, "nothing is stored");
    }

    #[test]
    fn a_symbol_keeps_its_values_and_refuses_what_does_not_fit() {
        let w = world();
        let (ada, bea, f) = job(&w);
        let mark = add(1, 0.0).mark;
        let drift = crate::symbol::all().find(|s| s.id == "snow-drift").map(crate::symbol::Symbol::fresh);
        let shape = Shape { kind: MarkKind::Symbol, symbol: drift, points: vec![[100.0, 100.0]], ..cloud(0.0) };
        let set = |p: &Principal, k: &str, v: &str| {
            let what = What::Edit(MarkEdit { values: [(k.to_string(), v.to_string())].into(), ..Default::default() });
            w.library.change_marks(p, f, 1, &[Change { mark, what }]).unwrap().refused[0].clone()
        };
        w.library.change_marks(&ada, f, 1, &[Change { mark, what: What::Add(shape) }]).unwrap();
        assert_eq!((set(&ada, "high", "60"), set(&bea, "width", "12")), (None, None));
        assert_eq!(set(&bea, "width", "-3").as_deref(), Some("invalid: Drift width must be from 0.5 to 200 ft"));
        let m = &w.library.marks(&ada, f, 1).unwrap().marks[0];
        let v = &m.shape.symbol.as_ref().unwrap().values;
        assert_eq!((v["high"].as_str(), v["low"].as_str(), v["width"].as_str()), ("60", "0", "12"));
        assert_eq!(w.library.mark_history(&ada, f, 1, mark).unwrap().len(), 3);
    }

    #[test]
    fn a_made_symbol_goes_where_it_is_kept_and_placed_ones_keep_their_version() {
        use crate::symbol::{Keep, SaveSymbol, all};
        let w = world();
        let (ada, bea, f) = job(&w);
        let here = w.library.filing_project(f).unwrap();
        let (other, eve) = (project(&w, &ada, "ADA2"), person(&w, "eve", &[Role::Engineer]));
        let id = NodeRef::new(spaces::SHEET_SYMBOL.id, 7);
        let footing = all().find(|s| s.id == "footing").unwrap().clone();
        let body = |name: &str, keep| SaveSymbol { symbol: crate::symbol::Symbol { name: name.into(), ..footing.clone() }, keep, retired: false };
        let names = |p: &Principal, project| w.library.symbols(p, project).unwrap().into_iter().map(|k| k.symbol.name).collect::<Vec<_>>();

        let first = w.library.save_symbol(&ada, here, id, 0, body("Pad", Keep::Mine)).unwrap();
        assert_eq!((names(&ada, here).len(), names(&bea, here).len()), (1, 0));
        assert!(w.library.save_symbol(&bea, here, id, 1, body("Bea's", Keep::Project)).is_err(), "Bea cannot take Ada's");

        // Placed, then changed: the one on the sheet stays as it was, for
        // everyone who may read the sheet.
        let mark = add(1, 0.0).mark;
        let shape = Shape { kind: MarkKind::Symbol, symbol: Some(first.symbol.fresh()), points: vec![[9.0, 9.0]], ..cloud(0.0) };
        w.library.change_marks(&ada, f, 1, &[Change { mark, what: What::Add(shape) }]).unwrap();
        w.library.save_symbol(&ada, here, id, 1, body("Pad footing", Keep::Project)).unwrap();
        assert!(matches!(w.library.save_symbol(&ada, here, id, 1, body("Old", Keep::Project)), Err(SesError::Conflict(_))));
        assert_eq!((names(&bea, here), names(&ada, other).len()), (vec!["Pad footing".to_string()], 0));
        let page = w.library.marks(&bea, f, 1).unwrap();
        assert_eq!((page.symbols[0].name.as_str(), page.symbols[0].version), ("Pad", 1));

        // Taking the newer one is a change to the mark, with its history.
        let newer = Change { mark, what: What::Edit(MarkEdit { version: Some(2), ..Default::default() }) };
        assert_eq!(w.library.change_marks(&bea, f, 1, &[newer.clone()]).unwrap().refused, [None]);
        assert_eq!(w.library.marks(&ada, f, 1).unwrap().symbols[0].name, "Pad footing");
        let missing = Change { mark, what: What::Edit(MarkEdit { version: Some(9), ..Default::default() }) };
        assert!(w.library.change_marks(&bea, f, 1, &[missing]).unwrap().refused[0].is_some());

        // The office's: engineers only.
        assert!(w.library.save_symbol(&bea, here, id, 2, body("Pad", Keep::Office)).is_err(), "Bea is a drafter");
        w.library.save_symbol(&ada, here, id, 2, body("Pad", Keep::Office)).unwrap();
        assert_eq!(names(&ada, other), ["Pad"]);
        assert!(w.library.symbols(&eve, here).is_err());
        let past = w.library.symbol_history(&bea, here, id).unwrap();
        assert_eq!(past.iter().map(|v| (v.symbol.version, v.symbol.name.as_str(), v.by)).collect::<Vec<_>>(), [(1, "Pad", ada.person), (2, "Pad footing", ada.person), (3, "Pad", ada.person)]);
    }

    #[test]
    fn one_refusal_does_not_stop_the_rest() {
        let w = world();
        let (ada, bea, f) = job(&w);
        w.library.change_marks(&ada, f, 1, &[add(1, 0.0)]).unwrap();
        let lost = Change { mark: add(7, 0.0).mark, what: What::Remove };
        let out = w.library.change_marks(&bea, f, 1, &[lost, add(1, 5.0), add(2, 0.0)]).unwrap();
        assert!(out.refused[0].is_some() && out.refused[1].is_some() && out.refused[2].is_none());
    }

    #[test]
    fn outsiders_see_no_marks_and_nonsense_is_refused() {
        let w = world();
        let (ada, _, f) = job(&w);
        let eve = person(&w, "eve", &[Role::Engineer]);
        assert!(w.library.marks(&eve, f, 1).is_err());
        assert!(w.library.change_marks(&eve, f, 1, &[add(1, 0.0)]).is_err());
        assert!(w.library.scales(&eve, f, 1).is_err());
        let bad = |change: &dyn Fn(&mut Shape)| {
            let mut s = cloud(0.0);
            change(&mut s);
            w.library.change_marks(&ada, f, 1, &[Change { mark: NodeRef::new(spaces::SHEET_MARK.id, 9), what: What::Add(s) }]).unwrap().refused[0].is_some()
        };
        assert!(bad(&|s| s.points[0][0] = f64::NAN));
        assert!(bad(&|s| s.points.push([0.0, 0.0])));
        assert!(bad(&|s| s.color = "red;}".into()));
        assert!(bad(&|s| s.width = 0.0));
        // An id of some other record is not a mark.
        let stolen = Change { mark: f, what: What::Remove };
        assert!(w.library.change_marks(&ada, f, 1, &[stolen]).unwrap().refused[0].is_some());
        assert!(w.library.marks(&ada, f, 1).unwrap().marks.is_empty());
    }

    #[test]
    fn open_screens_hear_of_a_mark_at_the_revision_they_will_read() {
        let w = world();
        let (ada, _, f) = job(&w);
        let docs = Documents::default();
        crate::server::register_documents(&docs);
        let from = w.graph.commits_after(None).unwrap().cursor;
        w.library.change_marks(&ada, f, 3, &[add(1, 0.0), add(2, 0.0)]).unwrap();
        let news = w.graph.commits_after(Some(&from)).unwrap();
        let heard = docs.changes_of(w.graph.as_ref(), &news.touched, news.at_ms);
        let page = heard.iter().find(|d| d.key == crate::keys::marks(f, 3)).unwrap();
        assert_eq!(page.revision, w.library.marks(&ada, f, 3).unwrap().revision);
        assert!(matches!(page.scope, Scope::Project(_)));
    }

    #[test]
    fn a_file_with_marks_stays_filed_until_they_are_gone() {
        let w = world();
        let (ada, _, f) = job(&w);
        w.library.change_marks(&ada, f, 1, &[add(1, 0.0)]).unwrap();
        assert!(matches!(w.library.unfile(&ada, f, None), Err(SesError::Conflict(_))));
        w.library.change_marks(&ada, f, 1, &[Change { mark: add(1, 0.0).mark, what: What::Remove }]).unwrap();
        w.library.unfile(&ada, f, None).unwrap();
    }

    #[test]
    fn scales_are_read_from_the_sheet_and_kept_by_area() {
        let w = world();
        let (ada, bea, f) = job(&w);
        assert_eq!(w.library.written_scales(&ada, f, 1).unwrap(), [4.0]);
        assert_eq!(w.library.scales(&ada, f, 1).unwrap().version, 0);
        let plan = SheetScales { views: vec![ScaleView { name: "Plan".into(), rect: [0.0, 0.0, 500.0, 400.0], ft_per_in: 4.0 }] };
        let saved = w.library.save_scales(&ada, f, 1, 0, &plan).unwrap();
        assert_eq!((saved.version, &saved.scales), (1, &plan));
        assert!(w.library.save_scales(&bea, f, 1, 0, &SheetScales::default()).is_err(), "made from an old copy");
        let mut flat = plan.clone();
        flat.views[0].rect[2] = 0.0;
        assert!(w.library.save_scales(&ada, f, 1, 1, &flat).is_err());
    }
}
