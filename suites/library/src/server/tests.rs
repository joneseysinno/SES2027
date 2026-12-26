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
                shared,
                tags: tags.into(),
                file_tags: file_tags.into(),
                ..Default::default()
            },
            bytes.to_vec(),
        )
        .unwrap()
}

const KEEPER: &[Role] = &[Role::Engineer, Role::Librarian];

fn new_edition(name: &str) -> NewEdition {
    NewEdition { filename: "cat.pdf".into(), name: name.into(), ..Default::default() }
}

fn copy(w: &World, p: &Principal, project: NodeRef, docs: &[NodeRef]) -> Vec<ProjectFile> {
    w.library.copy_to_project(p, project, &CopyTo { docs: docs.to_vec(), ..Default::default() }).unwrap()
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

    assert_eq!(file.edition.byte_len, bytes.len() as u64);
    assert_eq!(whole(&w, &a, file.doc.id), bytes);
    let record = blob_record(&w, &file.edition.sha256);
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
        sha256: file.edition.sha256.clone(),
        media: "application/pdf".into(),
        bytes: b"from before".to_vec(),
    };
    let node = store::blob_id(&file.edition.sha256);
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
    let a = person(&w, "ada", KEEPER);
    let b = person(&w, "bea", KEEPER);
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
    let k = person(&w, "kim", &[Role::Admin]);
    let pa = project(&w, &a, "ADA2");
    let pb = project(&w, &b, "BEA2");
    let bytes = b"geotech report";
    let file = upload(&w, &a, pa, "report.pdf", bytes, false, "soils", "site");

    assert!(w.library.docs(&b, "").unwrap().is_empty());
    for id in [file.doc.id, file.edition.id] {
        assert!(matches!(w.library.open(&b, id).err().unwrap(), SesError::NotFound(_)));
    }
    // The same file on another project is a document of its own, stored once.
    let theirs = upload(&w, &b, pb, "report.pdf", bytes, false, "", "");
    assert_ne!(theirs.doc.id, file.doc.id);
    assert_eq!(store_blob(&theirs), store_blob(&file));
    assert_eq!(w.graph.version(&store_blob(&file)).unwrap(), 1);
    assert_eq!(w.library.docs(&b, "").unwrap().len(), 1);
    // Taken off and added again, it is the same document.
    w.library.unfile(&b, theirs.filing, Some(theirs.version)).unwrap();
    assert_eq!(upload(&w, &b, pb, "report.pdf", bytes, false, "", "").doc.id, theirs.doc.id);

    // Sharing is a keeper's to do.
    let share = DocDraft { title: "Soils report".into(), tags: "soils".into(), shared: true };
    let err = w.library.update_doc(&a, file.doc.id, file.doc.version, &share).unwrap_err();
    assert!(matches!(err, SesError::Forbidden(_)));
    w.library.update_doc(&k, file.doc.id, file.doc.version, &share).unwrap();
    let filed = copy(&w, &b, pb, &[file.doc.id]);
    assert_eq!(filed[0].doc.id, file.doc.id);
    assert_eq!(whole(&w, &b, file.doc.id), bytes);
}

#[test]
fn projects_hold_different_editions_of_one_catalog() {
    let w = world();
    let k = person(&w, "kim", KEEPER);
    let a = person(&w, "ada", &[Role::Engineer]);
    let (pa, pb) = (project(&w, &a, "ADA1"), project(&w, &a, "ADA2"));
    let meta = UploadMeta { filename: "cat.pdf".into(), edition: "C-2023".into(), ..Default::default() };
    let doc = w.library.upload_shared(&k, &meta, b"2023".to_vec()).unwrap();
    let old = copy(&w, &a, pa, &[doc.id]).remove(0);
    let tji = |amount: &str| ProductBody {
        designation: "TJI 230".into(),
        page: "42".into(),
        kind: String::new(),
        quantities: vec![QuantityInput { name: "moment".into(), amount: amount.into(), unit: "lb-ft".into() }],
    };
    w.library.create_product(&k, doc.id, &tji("4000")).unwrap();

    assert!(matches!(w.library.add_edition(&a, doc.id, &new_edition("C-2024"), b"2024".to_vec()), Err(SesError::Forbidden(_))));
    let body = NewEdition { copy_products: true, ..new_edition("C-2024") };
    let now = w.library.add_edition(&k, doc.id, &body, b"2024".to_vec()).unwrap();
    assert_eq!((now.edition.number, now.edition.label().as_str()), (2, "C-2024"));
    assert!(now.version > doc.version, "screens showing the document hear of it");
    let new = copy(&w, &a, pb, &[doc.id]).remove(0);

    // Nothing changed for the first project. It is told.
    let old_now = w.library.filing(&a, old.filing).unwrap();
    assert_eq!((old_now.edition.label().as_str(), old_now.version), ("C-2023", old.version));
    assert_eq!(old_now.newer.as_ref().unwrap().id, now.edition.id);
    assert_eq!((new.edition.label().as_str(), &new.newer), ("C-2024", &None));
    assert_eq!((whole(&w, &a, old_now.edition.id), whole(&w, &a, new.edition.id)), (b"2023".to_vec(), b"2024".to_vec()));

    // Numbers go with the edition: a change to the new one leaves the old.
    let copied = w.library.products_of(&k, now.edition.id).unwrap().remove(0);
    assert_eq!((copied.page.as_str(), copied.quantities[0].amount.as_str()), ("", "4000"));
    w.library.update_product(&k, copied.id, copied.version, &tji("3900")).unwrap();
    let moment = |project| w.library.products_for(project).unwrap()[0].quantities[0].amount.clone();
    assert_eq!((moment(pa), moment(pb)), ("4000".into(), "3900".into()));

    // Taking the update, and going back. A stale screen is refused.
    let took = w.library.use_edition(&a, old.filing, old.version, now.edition.id).unwrap();
    assert_eq!((took.edition.id, &took.newer, moment(pa)), (now.edition.id, &None, "3900".into()));
    assert!(matches!(w.library.use_edition(&a, old.filing, old.version, old.edition.id), Err(SesError::Conflict(_))));
    let back = w.library.use_edition(&a, old.filing, took.version, old.edition.id).unwrap();
    assert!(back.newer.is_some());
    // An edition of some other document is not one of this file's.
    let other = upload(&w, &a, pa, "x.pdf", b"x", false, "", "");
    assert!(w.library.use_edition(&a, old.filing, back.version, other.edition.id).is_err());

    assert!(matches!(w.library.add_edition(&k, doc.id, &new_edition("again"), b"2023".to_vec()), Err(SesError::Conflict(_))));
    // An old edition sent again is that edition, not a new document.
    assert_eq!(w.library.upload_shared(&k, &meta, b"2023".to_vec()).unwrap().id, doc.id);
    assert_eq!(w.library.editions(&a, doc.id).unwrap().len(), 2);
}

#[test]
fn a_shared_file_changed_on_a_project_stays_there() {
    let w = world();
    let k = person(&w, "kim", KEEPER);
    let a = person(&w, "ada", &[Role::Engineer]);
    let b = person(&w, "bea", &[Role::Engineer]);
    let (pa, pb) = (project(&w, &a, "ADA1"), project(&w, &b, "BEA1"));
    let doc = w.library.upload_shared(&k, &UploadMeta { filename: "cat.pdf".into(), ..Default::default() }, b"one".to_vec()).unwrap();
    let mine = copy(&w, &a, pa, &[doc.id]).remove(0);
    let theirs = copy(&w, &b, pb, &[doc.id]).remove(0);

    let saved = w.library.save_edition(&a, mine.filing, &new_edition("marked up"), b"one, marked".to_vec()).unwrap().file;
    assert!(saved.edition.own && saved.edition.can_edit && saved.newer.is_none());
    assert_eq!(whole(&w, &a, saved.edition.id), b"one, marked");
    assert_eq!(w.library.doc(&k, doc.id).unwrap().edition.id, doc.edition.id, "the library's file is as it was");
    assert_eq!(w.library.editions(&k, doc.id).unwrap().len(), 1);
    assert_eq!(w.library.editions_of_filing(&b, theirs.filing).unwrap().len(), 1);
    assert_eq!(w.library.editions_of_filing(&a, mine.filing).unwrap().len(), 2);
    assert!(matches!(w.library.open(&b, saved.edition.id), Err(SesError::NotFound(_))));
    assert!(w.library.use_edition(&b, theirs.filing, theirs.version, saved.edition.id).is_err());

    // Two saves from the same start: both are kept, the copy stays put.
    let late = NewEdition { from: Some(mine.edition.id), ..new_edition("late") };
    let after = w.library.save_edition(&a, mine.filing, &late, b"one, other".to_vec()).unwrap().file;
    assert_eq!(after.edition.id, saved.edition.id);
    assert_eq!(w.library.editions_of_filing(&a, mine.filing).unwrap().len(), 3);

    // A library edition after that is offered to the project all the same.
    w.library.add_edition(&k, doc.id, &new_edition("two"), b"two".to_vec()).unwrap();
    assert_eq!(w.library.filing(&a, mine.filing).unwrap().newer.unwrap().name, "two");

    // A project's own document gets a plain next edition.
    let own = upload(&w, &a, pa, "calc.docx", b"v1", false, "", "");
    let next = w.library.save_edition(&a, own.filing, &new_edition(""), b"v2".to_vec()).unwrap().file;
    assert_eq!((next.edition.number, next.edition.own), (2, false));
}

#[test]
fn others_offer_and_a_keeper_decides() {
    let w = world();
    let k = person(&w, "kim", KEEPER);
    let a = person(&w, "ada", &[Role::Engineer]);
    let b = person(&w, "bea", &[Role::Engineer]);
    let job = project(&w, &a, "ADA1");
    let meta = UploadMeta { filename: "cat.pdf".into(), ..Default::default() };
    assert!(matches!(w.library.upload_shared(&a, &meta, b"new".to_vec()), Err(SesError::Forbidden(_))));
    let shared = UploadMeta { shared: true, ..meta.clone() };
    assert!(matches!(w.library.upload_to_project(&a, job, &shared, b"new".to_vec()), Err(SesError::Forbidden(_))));

    let offer = w.library.offer(&a, &NewOffer { filename: "cat.pdf".into(), title: "Hangers".into(), ..Default::default() }, b"new".to_vec()).unwrap();
    assert_eq!((offer.state, offer.by.as_str()), (OfferState::Open, "ada"));
    assert!(w.library.docs(&a, "").unwrap().is_empty());
    assert_eq!(whole(&w, &k, offer.id), b"new");
    assert!(matches!(w.library.open(&b, offer.id), Err(SesError::NotFound(_))));
    assert!(w.library.offers(&b).unwrap().is_empty());
    let yes = OfferAnswer { accept: true, answer: "Thanks".into() };
    assert!(matches!(w.library.answer_offer(&a, offer.id, offer.version, &yes), Err(SesError::Forbidden(_))));
    w.library.answer_offer(&k, offer.id, offer.version, &yes).unwrap();
    assert!(w.library.answer_offer(&k, offer.id, offer.version, &yes).is_err());
    let doc = w.library.docs(&b, "hangers").unwrap().remove(0);
    assert!(doc.shared && !doc.can_edit);
    assert_eq!(w.library.offers(&a).unwrap()[0].state, OfferState::Accepted);
    assert!(w.library.offers(&k).unwrap().is_empty());

    // A project's change to it, offered back as the next edition.
    let mine = copy(&w, &a, job, &[doc.id]).remove(0);
    assert!(matches!(w.library.offer_filing(&a, mine.filing, &NewOffer::default()), Err(SesError::Conflict(_))));
    w.library.save_edition(&a, mine.filing, &new_edition("fixed"), b"newer".to_vec()).unwrap().file;
    let offer = w.library.offer_filing(&a, mine.filing, &NewOffer::default()).unwrap();
    assert_eq!(offer.doc, Some(doc.id));
    w.library.answer_offer(&k, offer.id, offer.version, &yes).unwrap();
    let doc = w.library.doc(&b, doc.id).unwrap();
    assert_eq!((doc.edition.number, doc.edition.name.as_str()), (2, "fixed"));

    // Declined: the file stays with the offer, and the library as it was.
    let own = upload(&w, &a, job, "soils.pdf", b"soils", false, "", "");
    let offer = w.library.offer_filing(&a, own.filing, &NewOffer::default()).unwrap();
    w.library.answer_offer(&k, offer.id, offer.version, &OfferAnswer { accept: false, answer: "One job only".into() }).unwrap();
    assert_eq!(w.library.offers(&a).unwrap().iter().filter(|o| o.answer == "One job only").count(), 1);
    assert_eq!(w.library.docs(&b, "").unwrap().len(), 1);
    assert_eq!(super::stored_files(w.graph.as_ref()).unwrap().len(), 3);
}

/// Take a document back to what a server before editions wrote.
fn age(w: &World, file: &ProjectFile) {
    let mut ops = Vec::new();
    for node in [file.edition.id, file.filing, file.doc.id] {
        for edge in w.graph.edges_at(&node, None).unwrap() {
            let new = edge.kind.starts_with("edition.") || matches!(edge.kind.as_str(), "file.at" | "product.at");
            if new && !ops.iter().any(|op| matches!(op, Op::Unlink(id) if *id == edge.id)) {
                ops.push(Op::Unlink(edge.id));
            }
        }
    }
    ops.push(Op::Delete { node: file.edition.id });
    ops.push(Op::LinkAs(store::edge(crate::kinds::STORES, &[("doc", file.doc.id), ("blob", store_blob(file))])));
    w.graph.apply(ops).unwrap();
}

#[test]
fn documents_from_before_editions_get_their_first_one() {
    use ses_ports::ProjectFiles;
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let job = project(&w, &a, "ADA1");
    let file = upload(&w, &a, job, "old.pdf", b"old", false, "", "");
    let body = ProductBody { designation: "LUS28".into(), page: "9".into(), kind: String::new(), quantities: vec![] };
    let product = w.library.create_product(&a, file.edition.id, &body).unwrap();
    age(&w, &file);
    assert_eq!(super::stored_files(w.graph.as_ref()).unwrap().len(), 1, "a backup finds its file");
    assert!(w.library.filing(&a, file.filing).is_err());

    assert_eq!(super::adopt_editions(w.graph.as_ref()).unwrap(), 1);
    assert_eq!(super::adopt_editions(w.graph.as_ref()).unwrap(), 0);
    let now = w.library.filing(&a, file.filing).unwrap();
    assert_eq!((now.edition.label().as_str(), now.version), ("Edition 1", file.version));
    assert_eq!(w.library.products_for(job).unwrap(), vec![product]);
    // The same name twice is refused, whatever the first one's id was made of.
    assert!(matches!(w.library.create_product(&a, file.edition.id, &body), Err(SesError::Conflict(_))));

    // A drawing set linked to the document keeps the file it was read from.
    w.library.save_edition(&a, file.filing, &new_edition("two"), b"new".to_vec()).unwrap().file;
    assert_eq!(w.library.bytes(&a, job, file.doc.id).unwrap(), b"old");
    assert_eq!(whole(&w, &a, file.doc.id), b"new");
}

#[test]
fn products_are_what_a_project_sizes_from_and_the_file_stays_put() {
    let w = world();
    let a = person(&w, "ada", KEEPER);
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
    assert_eq!(w.library.products_of(&a, file.doc.id).unwrap().len(), 1);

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
    super::store::blob_id(&file.edition.sha256)
}

impl UploadMeta {
    fn blank() -> Self {
        Self::default()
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
    let a = w.library.keep(&eng, job, "plans.pdf", &tags, b"%PDF-1.5 plans".to_vec()).unwrap();
    let b = w.library.keep(&eng, job, "plans.pdf", &tags, b"%PDF-1.5 plans".to_vec()).unwrap();
    assert_eq!(a, b);
    for file in [a.doc, a.edition] {
        assert_eq!(w.library.bytes(&eng, job, file).unwrap(), b"%PDF-1.5 plans".to_vec());
    }
    let list = w.library.files_of(&eng, job, "", "drawing set").unwrap();
    assert_eq!(list.files.len(), 1);
    assert_eq!(list.files[0].tags, tags);
    assert_eq!(list.files[0].edition.filename, "plans.pdf");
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

    let png = w.library.tile(&ada, doc, 1, 0, [0, 0], false).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    let again = w.library.tile(&ada, doc, 1, 0, [0, 0], false).unwrap();
    assert!(Arc::ptr_eq(&png, &again), "drawn once");

    // Drawn already, and still not for someone off the project.
    assert!(matches!(w.library.tile(&bea, doc, 1, 0, [0, 0], false), Err(SesError::NotFound(_))));
    assert!(matches!(w.library.sheets(&bea, doc), Err(SesError::NotFound(_))));

    assert!(w.library.tile(&ada, doc, 1, 0, [9999, 0], false).is_err());
    assert!(w.library.tile(&ada, doc, 99, 0, [0, 0], false).is_err());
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
                cache.tile((blob, false), 1, 0, [0, 0], read).unwrap()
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
            s.spawn(|| roomy.tile((blob, false), 1, 0, [0, 0], read).unwrap());
        }
    });
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

/// Send files in pieces, to be kept together. The first is the main one.
fn sent(w: &World, p: &Principal, files: &[(&str, &[u8])]) -> Incoming {
    let one = |(path, bytes): &(&str, &[u8])| {
        let id = w.library.begin_transfer(p, bytes.len() as u64).unwrap().id.parse().unwrap();
        w.library.append_transfer(p, id, 0, bytes).unwrap();
        (path.to_string(), id)
    };
    Incoming::Set(files.iter().map(one).collect())
}

fn dwg(name: &str) -> UploadMeta {
    UploadMeta { filename: name.into(), ..Default::default() }
}

const S1: (&str, &[u8]) = ("Plans/S-1.dwg", b"AC1032 main");
const GRID: (&str, &[u8]) = ("Refs/grid.dwg", b"AC1032 grid");
const LOGO: (&str, &[u8]) = ("Refs/logo.png", b"\x89PNG logo");

#[test]
fn a_drawing_and_its_references_are_one_item_everywhere() {
    let w = world();
    let k = person(&w, "kay", KEEPER);
    let a = person(&w, "ada", &[Role::Engineer]);
    let (job, other) = (project(&w, &a, "ADA1"), project(&w, &a, "ADA2"));
    let mine = w.library.upload_to_project(&a, job, &dwg("S-1.dwg"), sent(&w, &a, &[S1, GRID, LOGO])).unwrap();
    let e = &mine.edition;
    assert_eq!((e.filename.as_str(), e.media.as_str(), e.byte_len), ("S-1.dwg", "image/vnd.dwg", 11));
    assert_eq!(e.set.iter().map(|p| (p.path.as_str(), p.media.as_str())).collect::<Vec<_>>(), [(S1.0, "image/vnd.dwg"), (GRID.0, "image/vnd.dwg"), (LOGO.0, "image/png")]);
    assert_eq!(w.library.files_of(&a, job, "grid", "").unwrap().files.len(), 1, "found by a reference");

    // Offered, accepted, and copied to another project whole.
    let offer = w.library.offer_filing(&a, mine.filing, &NewOffer::default()).unwrap();
    assert_eq!(offer.set.len(), 3);
    w.library.answer_offer(&k, offer.id, offer.version, &OfferAnswer { accept: true, answer: String::new() }).unwrap();
    let doc = w.library.docs(&k, "").unwrap().into_iter().find(|d| d.shared).unwrap();
    let copy = w.library.copy_to_project(&a, other, &CopyTo { docs: vec![doc.id], ..Default::default() }).unwrap().remove(0);
    for (n, (_, bytes)) in [S1, GRID, LOGO].iter().enumerate() {
        let file = w.library.open_part(&a, copy.edition.id, n).unwrap();
        assert_eq!(w.library.read_part(&file, 0, file.size).unwrap(), *bytes);
    }
    assert!(w.library.open_part(&a, copy.edition.id, 3).is_err());
    assert_eq!(super::stored_files(w.graph.as_ref()).unwrap().len(), 3, "a backup takes every file, once");

    // One reference changed: a new edition, though the main file is the same.
    let grid2 = (GRID.0, &b"AC1032 grid moved"[..]);
    let next = w.library.add_edition(&k, doc.id, &new_edition("B"), sent(&w, &k, &[S1, grid2, LOGO])).unwrap();
    assert_eq!(next.edition.number, 2);
    assert_eq!(w.library.filing(&a, copy.filing).unwrap().newer.unwrap().id, next.edition.id);
    assert_eq!(super::stored_files(w.graph.as_ref()).unwrap().len(), 4);
    // The very same set again is refused, in whatever order it comes.
    let again = w.library.add_edition(&k, doc.id, &new_edition("C"), sent(&w, &k, &[S1, LOGO, grid2]));
    assert!(matches!(again, Err(SesError::Conflict(_))));
}

#[test]
fn a_file_alone_is_not_the_set_that_holds_it() {
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let job = project(&w, &a, "ADA1");
    let set = w.library.upload_to_project(&a, job, &dwg("S-1.dwg"), sent(&w, &a, &[S1, GRID])).unwrap();
    let alone = w.library.upload_to_project(&a, job, &dwg("S-1.dwg"), S1.1.to_vec()).unwrap();
    let grid = w.library.upload_to_project(&a, job, &dwg("grid.dwg"), GRID.1.to_vec()).unwrap();
    assert!(set.doc.id != alone.doc.id && set.doc.id != grid.doc.id);
    assert!(alone.edition.set.is_empty());
    let again = w.library.upload_to_project(&a, job, &dwg("S-1.dwg"), sent(&w, &a, &[S1, GRID])).unwrap();
    assert_eq!(again.filing, set.filing);
    // A set of one is a file.
    let one = w.library.upload_to_project(&a, job, &dwg("S-1.dwg"), sent(&w, &a, &[S1])).unwrap();
    assert_eq!(one.filing, alone.filing);
}

#[test]
fn a_set_cannot_reach_outside_its_folder() {
    assert_eq!(store::clean_path(r"Refs\grid.dwg").unwrap(), "Refs/grid.dwg");
    assert_eq!(store::clean_path("/C:/x/./a?.dwg").unwrap(), "C_/x/a_.dwg");
    for bad in ["../a.dwg", "Refs/../../a.dwg", "Refs/.. /a.dwg", "", "/", "..."] {
        assert!(store::clean_path(bad).is_err(), "{bad}");
    }
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let b = person(&w, "bea", &[Role::Engineer]);
    let job = project(&w, &a, "ADA1");
    let twice = sent(&w, &a, &[S1, ("plans/s-1.DWG", b"x")]);
    assert!(w.library.upload_to_project(&a, job, &dwg("S-1.dwg"), twice).is_err());
    let hers = sent(&w, &b, &[S1, GRID]);
    assert!(w.library.upload_to_project(&a, job, &dwg("S-1.dwg"), hers).is_err(), "another person's uploads");
}

#[test]
fn the_type_is_read_from_the_file() {
    let w = world();
    let a = person(&w, "ada", &[Role::Engineer]);
    let job = project(&w, &a, "ADA1");
    let file = w.library.upload_to_project(&a, job, &dwg("plan.pdf"), b"MZ\x90\0 not a plan".to_vec()).unwrap();
    assert_eq!(crate::filetype::says(&file.edition.media), "Program");
}

mod markup {
    use super::*;
    use crate::markup::*;
    use ses_ports::{Documents, Scope};

    fn cloud(x: f64) -> Shape {
        Shape { kind: MarkKind::Cloud, points: vec![[x, 10.0], [x + 90.0, 60.0]], text: String::new(), color: "#d32f2f".into(), width: 1.5, symbol: None, look: None }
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
        let one = w.library.change_marks(&ada, f, None, 1, &[add(1, 0.0), add(2, 100.0)]).unwrap();
        assert_eq!(one.refused, [None, None]);
        let two = w.library.change_marks(&bea, f, None, 1, &[add(3, 200.0)]).unwrap();
        assert!(two.revision > one.revision);
        // Ada's answer was lost and her computer sends both again.
        let again = w.library.change_marks(&ada, f, None, 1, &[add(1, 0.0), add(2, 100.0)]).unwrap();
        assert_eq!((again.refused, again.revision), (vec![None, None], two.revision));

        let seen = w.library.marks(&bea, f, None, 1).unwrap();
        assert_eq!(seen.marks.len(), 3);
        assert_eq!(seen.revision, two.revision);
        assert_eq!(seen.marks.iter().filter(|m| m.author == bea.person).count(), 1);
        assert!(w.library.marks(&ada, f, None, 2).unwrap().marks.is_empty(), "another page has its own");
        assert_eq!(w.library.mark_counts(&bea, f, None).unwrap(), [(1, 3)]);
    }

    #[test]
    fn anyone_on_the_project_changes_a_mark_and_every_version_is_kept() {
        let w = world();
        let (ada, bea, f) = job(&w);
        let mark = add(1, 0.0).mark;
        let change = |p: &Principal, what| w.library.change_marks(p, f, None, 1, &[Change { mark, what }]).unwrap();
        change(&ada, What::Add(cloud(0.0)));
        change(&bea, What::Edit(MarkEdit { points: Some(cloud(40.0).points), ..Default::default() }));
        change(&ada, What::Edit(MarkEdit { color: Some("#1565c0".into()), ..Default::default() }));
        change(&bea, What::Remove);
        // Sent again after a lost answer: no new version.
        change(&bea, What::Remove);

        let page = w.library.marks(&ada, f, None, 1).unwrap();
        let m = &page.marks[0];
        assert!(m.removed && m.author == ada.person && m.changed_by == bea.person);
        assert_eq!((m.shape.points[0][0], m.shape.color.as_str()), (40.0, "#1565c0"), "a place and a color sent apart both stay");

        let past = w.library.mark_history(&ada, f, 1, mark).unwrap();
        let by: Vec<NodeRef> = past.iter().map(|v| v.by).collect();
        assert_eq!(by, [ada.person, bea.person, ada.person, bea.person]);
        let did: Vec<String> = (0..4).map(|i| past[i].did(i.checked_sub(1).map(|b| &past[b]), &Default::default(), &|_| String::new())).collect();
        assert_eq!(did, ["drew it", "moved it", "changed the color", "removed it"]);
        assert_eq!(past[0].shape, cloud(0.0), "the first version is still there");

        change(&ada, What::Restore);
        let after = w.library.marks(&ada, f, None, 1).unwrap();
        assert!(!after.marks[0].removed && after.revision > page.revision);

        let eve = person(&w, "eve", &[Role::Engineer]);
        assert!(w.library.mark_history(&eve, f, 1, mark).is_err());
        assert!(w.library.mark_history(&ada, f, 2, mark).is_err());
    }

    #[test]
    fn replies_status_and_who_it_goes_to_are_kept_with_the_mark() {
        let w = world();
        let (ada, bea, f) = job(&w);
        let mark = add(1, 0.0).mark;
        let change = |p: &Principal, what| w.library.change_marks(p, f, None, 1, &[Change { mark, what }]).unwrap();
        let seen = || w.library.marks(&ada, f, None, 1).unwrap();
        // No two records share a number, of whatever kind.
        let id = |n: u128| NodeRef::new(spaces::SHEET_REPLY.id, 100 + n);
        let say = |n, text: &str| What::Reply { id: id(n), text: text.into() };
        change(&ada, What::Add(cloud(0.0)));
        assert_eq!(seen().marks[0].status, Status::Plain);

        let give = |person| What::Edit(MarkEdit { assign: Some(Assign { person }), ..Default::default() });
        change(&ada, give(Some(bea.person)));
        assert_eq!((seen().marks[0].status, seen().marks[0].assigned), (Status::Open, Some(bea.person)));
        let eve = person(&w, "eve", &[Role::Engineer]);
        assert!(change(&ada, give(Some(eve.person))).refused[0].is_some(), "not on the project");

        let before = seen().revision;
        assert_eq!(change(&bea, say(1, " It is a W12. ")).refused, [None]);
        // Sent again after a lost answer; someone else with that id.
        let after = change(&bea, say(1, "It is a W12."));
        assert_eq!((after.refused, after.revision, seen().revision), (vec![None], seen().revision, after.revision));
        assert!(after.revision > before && change(&ada, say(1, "Mine")).refused[0].is_some());
        assert!(change(&ada, say(2, "  ")).refused[0].is_some());
        let m = seen().marks.remove(0);
        assert_eq!((m.status, m.replies.len(), m.replies[0].text.as_str(), m.replies[0].by), (Status::Answered, 1, "It is a W12.", bea.person));

        // Whoever asked is not satisfied, then is.
        change(&ada, say(3, "Which one?"));
        assert_eq!(seen().marks[0].status, Status::Open);
        change(&ada, What::Edit(MarkEdit { status: Some(Status::Resolved), ..Default::default() }));
        let known = seen().revision;
        change(&bea, say(4, "Thanks"));
        assert_eq!(seen().marks[0].status, Status::Resolved);
        assert!(seen().revision > known, "open screens hear of a reply alone");

        // Anyone here can take one off; it stays, and says who did.
        change(&ada, What::ReplyOff { id: id(1), off: true });
        let r = seen().marks[0].replies[0].clone();
        assert!(r.removed && r.by == bea.person && r.last == ada.person);
        change(&bea, What::ReplyOff { id: id(1), off: false });
        assert!(!seen().marks[0].replies[0].removed);

        let past = w.library.mark_history(&ada, f, 1, mark).unwrap();
        let did: Vec<String> = (0..past.len()).map(|i| past[i].did(i.checked_sub(1).map(|b| &past[b]), &Default::default(), &|p| if *p == bea.person { "Bea" } else { "?" }.into())).collect();
        assert_eq!(did, ["drew it", "assigned it to Bea, made it open", "made it answered", "made it open", "made it resolved"]);

        let all = w.library.review(&bea, f, None).unwrap();
        assert!(all.team.contains(&ada.person) && all.team.contains(&bea.person) && !all.team.contains(&eve.person));
        assert_eq!((all.rows.len(), all.rows[0].page, all.rows[0].says.as_str(), all.rows[0].mark.replies.len()), (1, 1, "Cloud", 3));
        assert!(w.library.review(&eve, f, None).is_err());
        // Off the team, it is still theirs until someone gives it on.
        let job = w.library.filing_project(f).unwrap();
        w.projects.remove_member(&ada, job, bea.person).unwrap();
        assert_eq!(change(&ada, What::Edit(MarkEdit { color: Some("#1565c0".into()), ..Default::default() })).refused, [None]);
        change(&ada, give(None));
        assert_eq!(seen().marks[0].assigned, None);
    }

    #[tokio::test]
    async fn only_people_on_the_project_see_who_is_there() {
        use crate::live::{Doing, Seat};
        let w = world();
        let (ada, bea, f) = job(&w);
        let first = w.library.filing(&ada, f).unwrap().edition.id;
        let mark = add(1, 0.0).mark;
        let now = Seat { seat: 7, page: 1, at: Some([5.0, 6.0]), doing: Some(Doing::Move { mark, by: [1.0, 0.0] }), ..Default::default() };
        w.library.say_live(&ada, f, first, now.clone()).unwrap();
        let seen = w.library.hear_live(&bea, f, first, 1, 0).await;
        assert_eq!((seen.here[0].person, &seen.here[0].now), (ada.person, &now));

        let eve = person(&w, "eve", &[Role::Engineer]);
        assert!(w.library.may_hear(&eve, f, first).is_err());
        assert!(w.library.say_live(&eve, f, first, now.clone()).is_err());
        let far = Seat { at: Some([f64::NAN, 0.0]), ..now };
        assert!(w.library.say_live(&ada, f, first, far).is_err());
        assert_eq!(w.library.marks(&ada, f, None, 1).unwrap().revision, 0, "nothing is stored");

        // Someone at another edition looks at other sheets.
        let second = w.library.save_edition(&ada, f, &new_edition("Rev B"), b"%PDF-1.5 rev b".to_vec()).unwrap().file.edition.id;
        assert!(w.library.hear_live(&bea, f, second, 1, 0).await.here.is_empty());
        assert_eq!(w.library.hear_live(&bea, f, first, 1, 0).await.here.len(), 1);
        assert!(w.library.may_hear(&bea, f, mark).is_err(), "not an edition of this file");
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
            w.library.change_marks(p, f, None, 1, &[Change { mark, what }]).unwrap().refused[0].clone()
        };
        w.library.change_marks(&ada, f, None, 1, &[Change { mark, what: What::Add(shape) }]).unwrap();
        assert_eq!((set(&ada, "high", "60"), set(&bea, "width", "12")), (None, None));
        assert_eq!(set(&bea, "width", "-3").as_deref(), Some("invalid: Drift width must be from 0.5 to 200 ft"));
        let m = &w.library.marks(&ada, f, None, 1).unwrap().marks[0];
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
        w.library.change_marks(&ada, f, None, 1, &[Change { mark, what: What::Add(shape) }]).unwrap();
        w.library.save_symbol(&ada, here, id, 1, body("Pad footing", Keep::Project)).unwrap();
        assert!(matches!(w.library.save_symbol(&ada, here, id, 1, body("Old", Keep::Project)), Err(SesError::Conflict(_))));
        assert_eq!((names(&bea, here), names(&ada, other).len()), (vec!["Pad footing".to_string()], 0));
        let page = w.library.marks(&bea, f, None, 1).unwrap();
        assert_eq!((page.symbols[0].name.as_str(), page.symbols[0].version), ("Pad", 1));

        // Taking the newer one is a change to the mark, with its history.
        let newer = Change { mark, what: What::Edit(MarkEdit { version: Some(2), ..Default::default() }) };
        assert_eq!(w.library.change_marks(&bea, f, None, 1, &[newer.clone()]).unwrap().refused, [None]);
        assert_eq!(w.library.marks(&ada, f, None, 1).unwrap().symbols[0].name, "Pad footing");
        let missing = Change { mark, what: What::Edit(MarkEdit { version: Some(9), ..Default::default() }) };
        assert!(w.library.change_marks(&bea, f, None, 1, &[missing]).unwrap().refused[0].is_some());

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
        w.library.change_marks(&ada, f, None, 1, &[add(1, 0.0)]).unwrap();
        let lost = Change { mark: add(7, 0.0).mark, what: What::Remove };
        let out = w.library.change_marks(&bea, f, None, 1, &[lost, add(1, 5.0), add(2, 0.0)]).unwrap();
        assert!(out.refused[0].is_some() && out.refused[1].is_some() && out.refused[2].is_none());
    }

    #[test]
    fn outsiders_see_no_marks_and_nonsense_is_refused() {
        let w = world();
        let (ada, _, f) = job(&w);
        let eve = person(&w, "eve", &[Role::Engineer]);
        assert!(w.library.marks(&eve, f, None, 1).is_err());
        assert!(w.library.change_marks(&eve, f, None, 1, &[add(1, 0.0)]).is_err());
        assert!(w.library.scales(&eve, f, None, 1).is_err());
        let bad = |change: &dyn Fn(&mut Shape)| {
            let mut s = cloud(0.0);
            change(&mut s);
            w.library.change_marks(&ada, f, None, 1, &[Change { mark: NodeRef::new(spaces::SHEET_MARK.id, 9), what: What::Add(s) }]).unwrap().refused[0].is_some()
        };
        assert!(bad(&|s| s.points[0][0] = f64::NAN));
        assert!(bad(&|s| s.points.push([0.0, 0.0])));
        assert!(bad(&|s| s.color = "red;}".into()));
        assert!(bad(&|s| s.width = 0.0));
        // An id of some other record is not a mark.
        let stolen = Change { mark: f, what: What::Remove };
        assert!(w.library.change_marks(&ada, f, None, 1, &[stolen]).unwrap().refused[0].is_some());
        assert!(w.library.marks(&ada, f, None, 1).unwrap().marks.is_empty());
    }

    #[test]
    fn open_screens_hear_of_a_mark_at_the_revision_they_will_read() {
        let w = world();
        let (ada, _, f) = job(&w);
        let docs = Documents::default();
        crate::server::register_documents(&docs);
        let from = w.graph.commits_after(None).unwrap().cursor;
        w.library.change_marks(&ada, f, None, 3, &[add(1, 0.0), add(2, 0.0)]).unwrap();
        let news = w.graph.commits_after(Some(&from)).unwrap();
        let heard = docs.changes_of(w.graph.as_ref(), &news.touched, news.at_ms);
        let at = w.library.filing(&ada, f).unwrap().edition.id;
        let page = heard.iter().find(|d| d.key == crate::keys::marks(f, at, 3)).unwrap();
        assert_eq!(page.revision, w.library.marks(&ada, f, None, 3).unwrap().revision);
        assert!(matches!(page.scope, Scope::Project(_)));
    }

    #[test]
    fn a_file_with_marks_stays_filed_until_they_are_gone() {
        let w = world();
        let (ada, _, f) = job(&w);
        w.library.change_marks(&ada, f, None, 1, &[add(1, 0.0)]).unwrap();
        assert!(matches!(w.library.unfile(&ada, f, None), Err(SesError::Conflict(_))));
        w.library.change_marks(&ada, f, None, 1, &[Change { mark: add(1, 0.0).mark, what: What::Remove }]).unwrap();
        w.library.unfile(&ada, f, None).unwrap();
    }

    #[test]
    fn scales_are_read_from_the_sheet_and_kept_by_area() {
        let w = world();
        let (ada, bea, f) = job(&w);
        assert_eq!(w.library.written_scales(&ada, f, None, 1).unwrap(), [4.0]);
        assert_eq!(w.library.scales(&ada, f, None, 1).unwrap().version, 0);
        let plan = SheetScales { views: vec![ScaleView { name: "Plan".into(), rect: [0.0, 0.0, 500.0, 400.0], ft_per_in: 4.0 }] };
        let saved = w.library.save_scales(&ada, f, None, 1, 0, &plan).unwrap();
        assert_eq!((saved.version, &saved.scales), (1, &plan));
        assert!(w.library.save_scales(&bea, f, None, 1, 0, &SheetScales::default()).is_err(), "made from an old copy");
        let mut flat = plan.clone();
        flat.views[0].rect[2] = 0.0;
        assert!(w.library.save_scales(&ada, f, None, 1, 1, &flat).is_err());
    }

    fn plan_scale() -> SheetScales {
        SheetScales { views: vec![ScaleView { name: "Plan".into(), rect: [0.0, 0.0, 500.0, 400.0], ft_per_in: 4.0 }] }
    }

    #[test]
    fn marks_and_scales_stay_with_the_edition_they_were_made_on() {
        let w = world();
        let (ada, bea, f) = job(&w);
        let first = w.library.filing(&ada, f).unwrap().edition.id;
        w.library.change_marks(&ada, f, Some(first), 1, &[add(1, 0.0)]).unwrap();
        w.library.save_scales(&ada, f, Some(first), 1, 0, &plan_scale()).unwrap();

        let now = w.library.save_edition(&ada, f, &new_edition("Rev B"), b"%PDF-1.5 rev b".to_vec()).unwrap().file;
        let second = now.edition.id;
        assert_ne!(first, second);
        assert!(w.library.marks(&bea, f, None, 1).unwrap().marks.is_empty(), "the new sheet starts clean");
        assert_eq!(w.library.scales(&bea, f, Some(second), 1).unwrap().version, 0);
        assert_eq!(w.library.mark_counts(&bea, f, None).unwrap(), []);

        // Bea's screen was still open at the first edition.
        w.library.change_marks(&bea, f, Some(first), 1, &[add(2, 100.0)]).unwrap();
        assert_eq!(w.library.marks(&bea, f, Some(first), 1).unwrap().marks.len(), 2);
        assert_eq!(w.library.mark_counts(&bea, f, Some(first)).unwrap(), [(1, 2)]);
        assert!(w.library.marks(&bea, f, None, 1).unwrap().marks.is_empty());
        // A mark cannot be changed by way of another edition's sheet.
        let gone = Change { mark: add(1, 0.0).mark, what: What::Remove };
        assert!(w.library.change_marks(&ada, f, Some(second), 1, &[gone]).unwrap().refused[0].is_some());
        assert!(matches!(w.library.unfile(&ada, f, None), Err(SesError::Conflict(_))), "marks on an older edition count too");

        w.library.use_edition(&ada, f, now.version, first).unwrap();
        assert_eq!(w.library.marks(&ada, f, None, 1).unwrap().marks.len(), 2, "back at the first, they show again");
        assert_eq!(w.library.scales(&ada, f, None, 1).unwrap().scales, plan_scale());

        let other = upload(&w, &ada, project(&w, &ada, "ADA2"), "x.pdf", b"%PDF other", false, "", "").edition.id;
        assert!(w.library.marks(&ada, f, Some(other), 1).is_err(), "not an edition of this file");
    }

    /// Sheets of one size: a number in the corner, words and lines.
    fn issue(sheets: &[(&str, &[(&str, i32, i32)], &[[i32; 4]])]) -> Vec<u8> {
        use lopdf::{Document, Object, Stream, dictionary};
        let mut doc = Document::with_version("1.5");
        let root = doc.new_object_id();
        let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let kids: Vec<Object> = sheets.iter().map(|(number, words, lines)| {
            let mut c = format!("BT /F 30 Tf 1100 20 Td ({number}) Tj ET\n");
            words.iter().for_each(|(t, x, y)| c += &format!("BT /F 8 Tf {x} {y} Td ({t}) Tj ET\n"));
            lines.iter().for_each(|[a, b, x, y]| c += &format!("{a} {b} m {x} {y} l S\n"));
            let c = doc.add_object(Stream::new(Default::default(), c.into_bytes()));
            doc.add_object(dictionary! { "Type" => "Page", "Parent" => root, "Contents" => c }).into()
        }).collect();
        doc.objects.insert(root, dictionary! {
            "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids, "Resources" => dictionary! { "Font" => dictionary! { "F" => font } },
            "MediaBox" => vec![0.into(), 0.into(), 1200.into(), 800.into()]
        }.into());
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        doc.trailer.set("Root", catalog);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn open_marks_go_on_to_the_next_issue_where_their_drawing_is() {
        let w = world();
        let (ada, bea, f) = job(&w);
        let plan = [("BEAM ONE", 100, 700), ("BEAM TWO", 200, 700), ("POST", 100, 600), ("HEADER", 200, 600), ("LEDGER", 700, 300), ("JOIST", 800, 300), ("HANGER", 700, 200), ("SCALE: 1/4\" = 1'-0\"", 500, 60)];
        let moved = plan.map(|(t, x, y)| if x < 300 { (t, x + 50, y - 10) } else { (t, x, y) });
        let a = issue(&[("S-1", &plan, &[[90, 650, 300, 650]]), ("S-7", &[("OLD ROOF", 5, 5)], &[])]);
        // A sheet in front, the plan moved over, and one line of its detail new.
        let b = issue(&[("S-0", &[("COVER", 9, 9)], &[]), ("S-1", &moved, &[[140, 640, 350, 640], [700, 250, 800, 250]])]);
        let first = w.library.save_edition(&ada, f, &new_edition("Permit"), a).unwrap().file.edition.id;
        let give = |id, person| Change { mark: NodeRef::new(spaces::SHEET_MARK.id, id), what: What::Edit(MarkEdit { assign: Some(Assign { person: Some(person) }), ..Default::default() }) };
        let at = |id, points: [[f64; 2]; 2]| Change { mark: NodeRef::new(spaces::SHEET_MARK.id, id), what: What::Add(Shape { points: points.to_vec(), ..cloud(0.0) }) };
        let ask = Change { mark: NodeRef::new(spaces::SHEET_MARK.id, 1), what: What::Reply { id: NodeRef::new(spaces::SHEET_REPLY.id, 101), text: "Is it an LVL?".into() } };
        let done = Change { mark: NodeRef::new(spaces::SHEET_MARK.id, 4), what: What::Edit(MarkEdit { status: Some(Status::Resolved), ..Default::default() }) };
        // On the moved plan, on the changed detail, a tag, and one resolved.
        let on = [at(1, [[110.0, 110.0], [190.0, 190.0]]), at(2, [[710.0, 520.0], [790.0, 580.0]]), at(3, [[110.0, 110.0], [120.0, 120.0]]), at(4, [[1.0, 1.0], [9.0, 9.0]]), give(1, bea.person), give(2, bea.person), ask, done];
        assert!(w.library.change_marks(&ada, f, None, 1, &on).unwrap().refused.iter().all(Option::is_none));
        w.library.change_marks(&ada, f, None, 2, &[at(5, [[1.0, 1.0], [9.0, 9.0]]), give(5, bea.person)]).unwrap();
        w.library.save_scales(&ada, f, None, 1, 0, &plan_scale()).unwrap();

        w.library.save_edition(&ada, f, &new_edition("Rev A"), b).unwrap();
        let behind = w.library.behind(&bea, f, None).unwrap();
        assert_eq!((behind.count(true), behind.count(false)), ((2, 1), (1, 0)));
        assert_eq!((behind.sheets[0].number.as_deref(), behind.sheets[0].to, behind.sheets[1].to), (Some("S-1"), Some(2), None));
        assert!(w.library.behind(&person(&w, "cy", &[Role::Engineer]), f, None).is_err());

        let did = w.library.carry(&bea, f, None, &Carry::default()).unwrap();
        assert_eq!(did, CarriedMarks { marks: 2, look: 1, first: Some(2) });
        let marks = w.library.marks(&ada, f, None, 2).unwrap().marks;
        let on_the = |left: bool| marks.iter().find(|m| (m.shape.points[0][0] < 400.0) == left).unwrap();
        let (one, two) = (on_the(true), on_the(false));
        assert_eq!((one.shape.points[0], one.fit), ([160.0, 120.0], Fit::Fits), "it moved with the plan");
        assert_eq!((two.shape.points[0], two.fit), ([710.0, 520.0], Fit::Changed));
        assert_eq!((one.author, one.changed_by, one.assigned, one.status), (ada.person, bea.person, Some(bea.person), Status::Open));
        assert_eq!((one.replies[0].text.as_str(), one.carried.as_deref()), ("Is it an LVL?", Some("Permit")));
        assert_eq!(w.library.scales(&ada, f, None, 2).unwrap().scales.views[0].ft_per_in, 4.0);

        // Both have looked: once is enough, and the first issue is as it was.
        assert_eq!(w.library.carry(&ada, f, None, &Carry::default()).unwrap().marks, 0);
        let was = w.library.marks(&ada, f, Some(first), 1).unwrap().marks;
        let asked = was.iter().find(|m| m.id == add(1, 0.0).mark).unwrap();
        assert_eq!((was.len(), asked.status, asked.replies.len()), (4, Status::Open, 1));
        let looked = Change { mark: two.id, what: What::Edit(MarkEdit { fit: Some(Fit::Fits), ..Default::default() }) };
        w.library.change_marks(&ada, f, None, 2, &[looked]).unwrap();
        let history = w.library.mark_history(&ada, f, 2, two.id).unwrap();
        let known = crate::symbol::Symbols::default();
        let said: Vec<String> = (0..history.len()).map(|i| history[i].did(i.checked_sub(1).map(|b| &history[b]), &known, &|_| "Bea".into())).collect();
        assert_eq!(said, ["drew it", "assigned it to Bea, made it open", "carried it forward to a new issue", "said it still fits"]);
        assert_eq!((history[0].on.as_deref(), history[3].on.as_deref()), (Some("Permit"), None));

        // The tag too, and the lost sheet where a person says.
        let rest = Carry { plain: true, to: vec![(first, 2, 1)] };
        assert!(w.library.carry(&ada, f, None, &Carry { plain: true, to: vec![(first, 2, 9)] }).is_err(), "no such sheet");
        assert_eq!(w.library.carry(&ada, f, None, &rest).unwrap(), CarriedMarks { marks: 2, look: 1, first: Some(1) });
        assert!(w.library.behind(&ada, f, None).unwrap().sheets.is_empty());

        // On the issue after that, each is offered once, from where it is now.
        w.library.save_edition(&ada, f, &new_edition("Rev B"), issue(&[("S-1", &moved, &[])])).unwrap();
        let next = w.library.behind(&ada, f, None).unwrap();
        assert!(next.sheets.iter().all(|s| s.issue == "Rev A"));
        assert_eq!(next.count(true), (2, 1));

        // Marked up from a PDF SES wrote: the marks are in it already.
        let marked = w.library.with_marks(&ada, f, Some(next.sheets[0].edition)).unwrap();
        w.library.save_edition(&ada, f, &new_edition("Rev C"), marked).unwrap();
        let last = w.library.behind(&ada, f, None).unwrap();
        assert_eq!((last.in_pdf, last.sheets.len()), (4, 0));
    }

    #[test]
    fn marks_from_before_editions_move_to_the_first() {
        let w = world();
        let (ada, _, f) = job(&w);
        let file = w.library.filing(&ada, f).unwrap();
        w.library.change_marks(&ada, f, None, 1, &[add(1, 0.0)]).unwrap();
        let saved = w.library.save_scales(&ada, f, None, 1, 0, &plan_scale()).unwrap();
        let mut ops = Vec::new();
        for (kind, role) in [(crate::kinds::MARK_ON, "mark"), (crate::kinds::SCALES_ON, "scales")] {
            for e in w.graph.edges_at(&f, Some(kind)).unwrap() {
                let old = store::edge_attr(kind, &[(role, e.role(role).unwrap()), ("filing", f)], "page", "1");
                ops.extend([Op::Unlink(e.id), Op::LinkAs(old)]);
            }
        }
        w.graph.apply(ops).unwrap();
        age(&w, &file);

        assert_eq!(crate::server::adopt_editions(w.graph.as_ref()).unwrap(), 1);
        assert_eq!(w.library.marks(&ada, f, None, 1).unwrap().marks.len(), 1);
        assert_eq!(w.library.scales(&ada, f, None, 1).unwrap(), saved);
        let again = w.library.save_scales(&ada, f, None, 1, saved.version, &SheetScales::default()).unwrap();
        assert_eq!(again.version, saved.version + 1, "still the same record");
    }

    mod in_pdf {
        use super::*;
        use crate::server::annots::{self, Frame};
        use crate::symbol;
        use lopdf::{Dictionary, Document, Object, dictionary};

        /// The sample plan, turned and cropped, with these annotations on it.
        /// A `Group` one belongs to the one before it.
        fn pdf(turn: i64, annots: Vec<Dictionary>) -> Vec<u8> {
            let mut doc = Document::load_mem(&ses_plan_read::sample::cad_plan_pdf()).unwrap();
            let page = *doc.get_pages().values().next().unwrap();
            let mut ids: Vec<Object> = Vec::new();
            for mut a in annots {
                if a.has(b"RT") {
                    a.set("IRT", ids.last().unwrap().clone());
                }
                ids.push(doc.add_object(a).into());
            }
            let page = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
            page.set("Annots", ids);
            page.set("Rotate", turn);
            page.set("CropBox", vec![20.into(), 30.into(), 700.into(), 500.into()]);
            let mut out = Vec::new();
            doc.save_to(&mut out).unwrap();
            out
        }

        fn nums(v: &[f32]) -> Object {
            v.iter().map(|v| Object::Real(*v)).collect::<Vec<_>>().into()
        }

        /// As Bluebeam writes them.
        fn bluebeam() -> Vec<Dictionary> {
            let s = Object::string_literal;
            let unit = |c: f32, u: &str| Object::from(vec![dictionary! { "C" => c, "U" => Object::string_literal(u) }.into()]);
            vec![
                dictionary! {
                    "Subtype" => "FreeText", "IT" => "FreeTextCallout", "NM" => s("CALL"), "T" => s("Aaron"), "CreationDate" => s("D:20260105034907-07'00'"),
                    "Contents" => s("F30"), "Rect" => nums(&[100.0, 100.0, 200.0, 160.0]), "RD" => nums(&[60.0, 40.0, 2.0, 2.0]), "C" => nums(&[1.0, 1.0, 1.0]),
                    "CL" => nums(&[102.0, 102.0, 140.0, 150.0, 160.0, 150.0]), "CLEx" => nums(&[110.0, 104.0]), "BE" => dictionary! { "S" => "C" },
                    "DA" => s("1 0 0 rg /Times 10 Tf"), "DS" => s("font: Times-Roman 10pt; color:#0000A0")
                },
                dictionary! {
                    "Subtype" => "Polygon", "NM" => s("BOX"), "T" => s("Aaron"), "C" => nums(&[1.0, 0.0, 0.0]), "IC" => nums(&[1.0, 1.0, 1.0]),
                    "Rect" => nums(&[300.0, 200.0, 314.0, 237.0]), "Vertices" => nums(&[288.0, 211.0, 325.0, 211.0, 325.0, 225.0, 288.0, 225.0]), "Rotation" => 270
                },
                dictionary! {
                    "Subtype" => "FreeText", "RT" => "Group", "NM" => s("WORD"), "Contents" => s("B2-3"), "Rect" => nums(&[300.0, 200.0, 314.0, 237.0]), "Rotation" => 270,
                    "DA" => s("1 0 0 rg /Helv 10 Tf"), "DS" => s("font: Helvetica 10pt; color:#0000FF")
                },
                dictionary! {
                    "Subtype" => "Line", "IT" => "LineDimension", "NM" => s("DIM"), "T" => s("Aaron"), "C" => nums(&[1.0, 0.0, 0.0]), "Contents" => s("10'-0\""),
                    "Rect" => nums(&[400.0, 300.0, 580.0, 330.0]), "L" => nums(&[400.0, 300.0, 580.0, 300.0]), "LL" => 20,
                    "Measure" => dictionary! { "X" => unit(0.055_556, "ft' in\""), "D" => unit(1.0, "'") }
                },
                dictionary! { "Subtype" => "Stamp", "Subj" => s("Approved"), "Rect" => nums(&[400.0, 400.0, 500.0, 430.0]) },
                dictionary! { "Subtype" => "Square", "T" => s("AutoCAD SHX Text"), "Contents" => s("NOTE"), "Rect" => nums(&[50.0, 50.0, 90.0, 60.0]) },
                dictionary! { "Subtype" => "Link", "Rect" => nums(&[50.0, 50.0, 90.0, 60.0]) },
            ]
        }

        fn filed(w: &World, pdf: &[u8]) -> (Principal, Principal, NodeRef) {
            let ada = person(w, "ada", &[Role::Engineer]);
            let id = project(w, &ada, "ADA1");
            let f = upload(w, &ada, id, "S-2.pdf", pdf, false, "", "").filing;
            (ada, person(w, "bea", &[Role::Drafter]), f)
        }

        #[test]
        fn marks_from_another_program_become_marks_here_once() {
            let w = world();
            let (ada, bea, f) = filed(&w, &pdf(0, bluebeam()));
            let there = w.library.in_pdf(&ada, f, None).unwrap();
            assert_eq!((there.waiting.as_slice(), there.left.as_slice()), (&[(1, 3)][..], &[("Approved".to_string(), 1)][..]));
            assert!(w.library.in_pdf(&bea, f, None).is_err() && w.library.bring_in(&bea, f, None).is_err(), "not on the project");

            assert_eq!(w.library.bring_in(&ada, f, None).unwrap().total(), 0);
            let on = w.library.marks(&ada, f, None, 1).unwrap();
            assert!(on.brought() && on.marks.iter().all(|m| m.came.as_ref().unwrap().author == "Aaron" && m.author == ada.person));
            let of = |k: MarkKind| on.marks.iter().find(|m| m.shape.kind == k).unwrap();
            let note = of(MarkKind::Text);
            let look = note.shape.look.clone().unwrap();
            assert_eq!((note.made_ms, note.shape.text.as_str(), note.shape.color.as_str(), look.size, look.clouded), (1_767_610_147_000, "F30", "#ff0000", 10.0, true));
            assert_eq!(look.ink.unwrap()[1], "#0000a0");
            assert_eq!(note.shape.points[1..], [[82.0, 398.0], [90.0, 396.0]], "every arrow, from the crop box's top left");
            let tag = of(MarkKind::Symbol);
            assert_eq!(tag.shape.symbol.as_ref().unwrap().values["mark"], "B2-3");
            let [a, b] = tag.shape.points[..] else { panic!("a tag runs one way") };
            assert_eq!((a, b[0] == a[0], b[1] < a[1]), ([286.5, 282.0], true, true), "it reads up the sheet");
            let measured = of(MarkKind::Dimension);
            assert_eq!((measured.shape.text.as_str(), measured.shape.look.as_ref().unwrap().lift), ("", 20.0), "SES reads the length itself");
            assert_eq!(w.library.scales(&ada, f, None, 1).unwrap().scales.views[0].ft_per_in, 4.0);

            // Changed and removed here, then asked for again: nothing comes back.
            w.library.change_marks(&ada, f, None, 1, &[Change { mark: note.id, what: What::Remove }]).unwrap();
            let before = w.library.marks(&ada, f, None, 1).unwrap();
            w.library.bring_in(&ada, f, None).unwrap();
            assert_eq!(w.library.marks(&ada, f, None, 1).unwrap(), before);
            let first = &w.library.mark_history(&ada, f, 1, note.id).unwrap()[0];
            assert_eq!(first.did(None, &symbol::Symbols::default(), &|_| String::new()), "brought it in from the PDF");
        }

        /// As Acrobat and Bluebeam write a talk about a mark.
        fn talked_about() -> Vec<Dictionary> {
            let s = |v: &str| Object::string_literal(v);
            let say = |name: &str, who: &str, day: u32, words: &str| {
                dictionary! {
                    "Subtype" => "Text", "RT" => "R", "F" => 30, "NM" => s(name), "T" => s(who), "Contents" => s(words), "Rect" => nums(&[0.0, 0.0, 20.0, 20.0]),
                    "CreationDate" => s(&format!("D:202601{day:02}120000Z"))
                }
            };
            let state = |day, state: &str| {
                let mut d = say(state, "Aaron", day, "Status set by Aaron");
                d.set("State", s(state));
                d.set("StateModel", s("Review"));
                d
            };
            let mut all = bluebeam();
            // Listed out of order, and each answers the one before it.
            all.splice(4..4, [say("R2", "Bo", 7, "No, 12"), say("R1", "Cy", 6, "Is it 10?"), state(9, "Completed"), state(8, "Rejected")]);
            all
        }

        #[test]
        fn a_talk_about_a_mark_comes_in_with_it_and_goes_out_again() {
            let w = world();
            let (ada, _, f) = filed(&w, &pdf(0, talked_about()));
            let there = w.library.in_pdf(&ada, f, None).unwrap();
            assert_eq!((there.total(), there.left.as_slice()), (3, &[("Approved".to_string(), 1)][..]));
            w.library.bring_in(&ada, f, None).unwrap();
            let talk = |f| {
                let all = w.library.marks(&ada, f, None, 1).unwrap().marks;
                let m = all.into_iter().find(|m| m.shape.kind == MarkKind::Dimension).unwrap();
                let said: Vec<(String, String)> = m.replies.iter().map(|r| (r.came.as_ref().map_or("ada".into(), |c| c.author.clone()), r.text.clone())).collect();
                (m.id, m.status, said)
            };
            let (mark, status, said) = talk(f);
            assert_eq!(status, Status::Resolved);
            assert_eq!(said, [("Cy".to_string(), "Is it 10?".to_string()), ("Bo".into(), "No, 12".into())]);
            let before = w.library.marks(&ada, f, None, 1).unwrap();
            w.library.bring_in(&ada, f, None).unwrap();
            assert_eq!(w.library.marks(&ada, f, None, 1).unwrap(), before, "once is enough");

            let open = MarkEdit { status: Some(Status::Open), ..Default::default() };
            let reply = What::Reply { id: NodeRef::new(spaces::SHEET_REPLY.id, 107), text: "12 \u{d7} 2".into() };
            w.library.change_marks(&ada, f, None, 1, &[Change { mark, what: What::Edit(open) }, Change { mark, what: reply }]).unwrap();
            for want in [Status::Answered, Status::Resolved] {
                w.library.change_marks(&ada, f, None, 1, &[Change { mark, what: What::Edit(MarkEdit { status: Some(want), ..Default::default() }) }]).unwrap();
                let out = w.library.with_marks(&ada, f, None).unwrap();
                let job = w.library.filing_project(f).unwrap();
                let again = upload(&w, &ada, job, "S-3.pdf", &out, false, "", "").filing;
                assert_eq!(w.library.in_pdf(&ada, again, None).unwrap().total(), 3, "a reply is not a mark");
                w.library.bring_in(&ada, again, None).unwrap();
                let (_, status, said) = talk(again);
                assert_eq!((status, said.len(), said[2].1.as_str()), (want, 3, "12 \u{d7} 2"));
            }
        }

        #[test]
        fn a_reply_to_what_stays_in_the_pdf_stays_too() {
            let s = Object::string_literal;
            let mut all = bluebeam();
            all.insert(5, dictionary! { "Subtype" => "Text", "RT" => "R", "Contents" => s("Why?"), "Rect" => nums(&[0.0, 0.0, 9.0, 9.0]) });
            let w = world();
            let (ada, _, f) = filed(&w, &pdf(0, all));
            assert_eq!(w.library.in_pdf(&ada, f, None).unwrap().left, [("Approved".to_string(), 1), ("Reply".to_string(), 1)]);
        }

        #[test]
        fn a_scale_people_set_stays_and_a_measure_that_differs_says_so() {
            let w = world();
            let (ada, _, f) = filed(&w, &pdf(0, bluebeam()));
            let mine = SheetScales { views: vec![ScaleView { name: "Plan".into(), rect: [0.0, 0.0, 700.0, 500.0], ft_per_in: 8.0 }] };
            w.library.save_scales(&ada, f, None, 1, 0, &mine).unwrap();
            w.library.bring_in(&ada, f, None).unwrap();
            assert_eq!(w.library.scales(&ada, f, None, 1).unwrap().scales, mine);
            let on = w.library.marks(&ada, f, None, 1).unwrap();
            assert_eq!(on.marks.iter().find(|m| m.shape.kind == MarkKind::Dimension).unwrap().shape.text, "(PDF says 10'-0\")");
        }

        /// One of each kind, with something in every field.
        fn every_kind() -> Vec<Shape> {
            let (a, b) = ([120.0, 90.0], [260.0, 150.0]);
            let look = |l: Look| Some(l);
            let mut tag = symbol::all().find(|s| s.id == "beam-tag").unwrap().fresh();
            tag.values.insert("size".into(), "W12\u{d7}26".into());
            let drift = symbol::all().find(|s| s.id == "snow-drift").unwrap().fresh();
            let footing = symbol::all().find(|s| s.id == "footing").unwrap().fresh();
            vec![
                Shape::new(MarkKind::Pen, vec![a, [130.0, 100.0], [150.0, 95.0]]),
                Shape { look: look(Look { fill: Some("#c0c0c0".into()), faint: 0.5, dashed: true, ..Default::default() }), ..Shape::new(MarkKind::Pen, vec![a, [160.0, 90.0], b, a]) },
                Shape::new(MarkKind::Highlight, vec![a, b]),
                Shape { text: "check \u{201c}this\u{201d}".into(), ..Shape::new(MarkKind::Cloud, vec![a, b]) },
                Shape { text: "here".into(), ..Shape::new(MarkKind::Arrow, vec![a, b]) },
                Shape { text: "One\nTwo".into(), look: look(Look { turn: 90.0, size: 9.0, bare: true, ..Default::default() }), ..Shape::new(MarkKind::Text, vec![a]) },
                Shape { text: "Which post?".into(), look: look(Look { clouded: true, ..Default::default() }), ..Shape::new(MarkKind::Text, vec![a, b, [90.0, 200.0]]) },
                Shape { look: look(Look { lift: 12.0, ..Default::default() }), ..Shape::new(MarkKind::Dimension, vec![a, b]) },
                Shape { symbol: Some(tag), ..Shape::new(MarkKind::Symbol, vec![a, [120.0, 50.0]]) },
                Shape { symbol: Some(drift), ..Shape::new(MarkKind::Symbol, vec![a, b]) },
                Shape { symbol: Some(footing), ..Shape::new(MarkKind::Symbol, vec![b]) },
            ]
        }

        #[test]
        fn a_saved_pdf_is_the_original_with_more_and_reads_back_the_same() {
            for turn in [0, 90, 180, 270] {
                let w = world();
                let from = pdf(turn, bluebeam());
                let (ada, _, f) = filed(&w, &from);
                w.library.bring_in(&ada, f, None).unwrap();
                let adds: Vec<Change> = every_kind().into_iter().zip(1u128..).map(|(s, n)| Change { mark: NodeRef::new(spaces::SHEET_MARK.id, n), what: What::Add(s) }).collect();
                let made = w.library.change_marks(&ada, f, None, 1, &adds).unwrap();
                assert!(made.refused.iter().all(Option::is_none), "{:?}", made.refused);

                let out = w.library.with_marks(&ada, f, None).unwrap();
                assert!(out.starts_with(&from), "the original comes first, whole");
                let job = w.library.filing_project(f).unwrap();
                let again = upload(&w, &ada, job, "S-3.pdf", &out, false, "", "").filing;
                let there = w.library.in_pdf(&ada, again, None).unwrap();
                assert_eq!(there.left, [("Approved".to_string(), 1)], "what SES cannot draw is still in it");
                w.library.bring_in(&ada, again, None).unwrap();
                let shapes = |f| {
                    let mut all: Vec<String> = w.library.marks(&ada, f, None, 1).unwrap().marks.iter().map(|m| format!("{:?}", m.shape)).collect();
                    all.sort();
                    all
                };
                assert_eq!(shapes(f), shapes(again), "turned {turn}");
            }
        }

        /// The annotations on the first page, changed.
        fn changed(bytes: &[u8], mut change: impl FnMut(&mut Dictionary)) -> Vec<Shape> {
            let mut doc = Document::load_mem(bytes).unwrap();
            let page = *doc.get_pages().values().next().unwrap();
            let ids: Vec<_> = doc.get_dictionary(page).unwrap().get(b"Annots").unwrap().as_array().unwrap().iter().map(|o| o.as_reference().unwrap()).collect();
            for id in ids {
                change(doc.get_object_mut(id).unwrap().as_dict_mut().unwrap());
            }
            annots::read(&doc, &|_| true).remove(0).found.into_iter().map(|f| f.shape).collect()
        }

        #[test]
        fn a_symbol_moved_in_another_program_keeps_its_values_and_a_reworded_one_is_read_anew() {
            let w = world();
            let (ada, _, f) = filed(&w, &pdf(90, vec![]));
            let mut tag = symbol::all().find(|s| s.id == "beam-tag").unwrap().fresh();
            tag.values.insert("mark".into(), "B7".into());
            tag.values.insert("size".into(), "W8".into());
            let shape = Shape { symbol: Some(tag.clone()), ..Shape::new(MarkKind::Symbol, vec![[100.0, 100.0], [140.0, 100.0]]) };
            w.library.change_marks(&ada, f, None, 1, &[Change { mark: NodeRef::new(spaces::SHEET_MARK.id, 1), what: What::Add(shape) }]).unwrap();
            let out = w.library.with_marks(&ada, f, None).unwrap();

            let moved = changed(&out, |a| {
                let r: Vec<f32> = a.get(b"Rect").unwrap().as_array().unwrap().iter().map(|o| o.as_float().unwrap()).collect();
                a.set("Rect", nums(&[r[0] + 30.0, r[1] + 5.0, r[2] + 30.0, r[3] + 5.0]));
            });
            // Up the paper is to the right on this turned sheet.
            assert_eq!((moved.len(), moved[0].symbol.as_ref(), moved[0].points[0]), (1, Some(&tag), [105.0, 130.0]));

            let reworded = changed(&out, |a| a.set("Contents", Object::string_literal("B9")));
            assert_eq!((reworded.len(), reworded[0].kind, reworded[0].text.as_str()), (1, MarkKind::Text, "B9"));
        }

        #[test]
        fn a_place_is_the_same_place_on_paper_and_back() {
            for turn in [0, 90, 180, 270] {
                let bytes = pdf(turn, vec![]);
                let doc = Document::load_mem(&bytes).unwrap();
                let frame = Frame::of(&doc, *doc.get_pages().values().next().unwrap()).unwrap();
                assert_eq!(frame.size(), ses_plan_read::tiles::page_sizes(&bytes).unwrap()[0]);
                let p = [12.0, 34.0];
                assert_eq!(frame.shown(frame.on_paper(p)), p);
            }
        }

        #[test]
        fn the_sheet_is_drawn_without_the_marks_that_were_brought_in() {
            let w = world();
            let mut box_ = bluebeam().remove(1);
            let ap = lopdf::Stream::new(dictionary! { "Subtype" => "Form", "BBox" => nums(&[0.0, 0.0, 10.0, 10.0]) }, b"1 0 0 rg 0 0 10 10 re f".to_vec());
            box_.set("Rect", nums(&[100.0, 100.0, 300.0, 300.0]));
            let mut bytes = Document::load_mem(&pdf(0, vec![box_])).unwrap();
            let form = bytes.add_object(ap);
            let page = *bytes.get_pages().values().next().unwrap();
            let first = bytes.get_dictionary(page).unwrap().get(b"Annots").unwrap().as_array().unwrap()[0].as_reference().unwrap();
            bytes.get_object_mut(first).unwrap().as_dict_mut().unwrap().set("AP", dictionary! { "N" => form });
            let mut with = Vec::new();
            bytes.save_to(&mut with).unwrap();
            let (ada, _, f) = filed(&w, &with);
            let edition = w.library.filing(&ada, f).unwrap().edition.id;
            let draw = |bare| w.library.tile(&ada, edition, 1, 0, [0, 0], bare).unwrap();
            let (seen, bare) = (draw(false), draw(true));
            let clean = pdf(0, vec![]);
            let plain = ses_plan_read::tiles::block(&clean, 1, 0, [0, 0]).unwrap().remove(0).1;
            assert!(*seen != plain && *bare == plain);
        }
    }
}

/// The world with its files read, in this process.
fn reading_world() -> (World, Arc<LibraryService>) {
    let w = world();
    let library = Arc::new(LibraryService::new(w.graph.clone(), w.projects.clone(), w.blobs.clone()));
    let derived = ses_blobs::LocalDerived::open(w._dir.path(), None).unwrap();
    library.read_files(Box::new(ses_file_read::InPlace), Box::new(derived)).unwrap();
    (w, library)
}

fn all_read(library: &LibraryService) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while library.left_to_read() > 0 {
        assert!(std::time::Instant::now() < end, "the files were not read in time");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn titles(found: &SearchDto) -> Vec<&str> {
    found.found.iter().map(|f| f.title.as_str()).collect()
}

#[test]
fn a_search_finds_words_inside_files_and_shows_the_place() {
    let (w, library) = reading_world();
    let keeper = person(&w, "keeper", KEEPER);
    let project = project(&w, &keeper, "25-001");
    let add = |name: &str, text: &str| {
        let meta = UploadMeta { filename: name.into(), ..Default::default() };
        library.upload_to_project(&keeper, project, &meta, text.as_bytes().to_vec()).unwrap()
    };
    let far = add("far.txt", "The uplift of this hanger is allowable");
    add("near.txt", "Table 3: allowable uplift 1165 lb");
    add("none.txt", "Nothing about it");
    all_read(&library);

    let found = library.search(&keeper, Some(project), "Allowable UPLIFT").unwrap();
    assert_eq!(titles(&found), ["near", "far"], "words that stand together come first");
    let place = &found.found[0].places[0];
    assert_eq!((place.page, place.before.as_str(), place.hit.as_str(), place.after.as_str()), (0, "Table 3: ", "allowable uplift", " 1165 lb"));
    assert_eq!(found.found[1].filing, Some(far.filing));
    assert_eq!((found.waiting, found.more), (0, false));
    assert!(library.search(&keeper, Some(project), " , ").is_err());
}

#[test]
fn a_search_tells_nobody_of_a_file_they_may_not_read() {
    let (w, library) = reading_world();
    let ann = person(&w, "ann", &[Role::Engineer]);
    let hers = project(&w, &ann, "25-001");
    let meta = UploadMeta { filename: "secret.txt".into(), ..Default::default() };
    library.upload_to_project(&ann, hers, &meta, b"cantilever moment".to_vec()).unwrap();
    all_read(&library);
    assert_eq!(titles(&library.search(&ann, None, "cantilever").unwrap()), ["secret"]);
    let other = person(&w, "eve", &[]);
    assert!(library.search(&other, None, "cantilever").unwrap().found.is_empty());
    assert!(library.search(&other, Some(hers), "cantilever").is_err());
}

#[test]
fn a_project_is_searched_at_the_edition_it_is_at() {
    let (w, library) = reading_world();
    let keeper = person(&w, "keeper", KEEPER);
    let project = project(&w, &keeper, "25-001");
    let meta = UploadMeta { filename: "cat.txt".into(), shared: true, ..Default::default() };
    let doc = library.upload_shared(&keeper, &meta, b"old hanger LUS28".to_vec()).unwrap();
    library.copy_to_project(&keeper, project, &CopyTo { docs: vec![doc.id], ..Default::default() }).unwrap();
    let next = NewEdition { filename: "cat.txt".into(), name: "2026".into(), ..Default::default() };
    library.add_edition(&keeper, doc.id, &next, b"new hanger LUS210".to_vec()).unwrap();
    all_read(&library);
    let says = |project, words| library.search(&keeper, project, words).unwrap().found.len();
    assert_eq!((says(Some(project), "LUS28"), says(Some(project), "LUS210")), (1, 0));
    assert_eq!((says(None, "LUS28"), says(None, "LUS210")), (0, 1));
}

#[test]
fn a_reference_in_a_set_is_searched_too() {
    let (w, library) = reading_world();
    let ann = person(&w, "ann", &[Role::Engineer]);
    let project = project(&w, &ann, "25-001");
    let send = |bytes: &[u8]| {
        let id: UploadId = library.begin_transfer(&ann, bytes.len() as u64).unwrap().id.parse().unwrap();
        library.append_transfer(&ann, id, 0, bytes).unwrap();
        id
    };
    let set = vec![("Plans/S-1.dwg".to_string(), send(b"AC1032 main")), ("Refs/notes.txt".to_string(), send(b"grout under plates"))];
    let meta = UploadMeta { filename: "S-1.dwg".into(), ..Default::default() };
    library.upload_to_project(&ann, project, &meta, Incoming::Set(set)).unwrap();
    all_read(&library);
    let found = library.search(&ann, Some(project), "grout").unwrap();
    assert_eq!(found.found[0].places[0].file, "Refs/notes.txt");
}

#[test]
fn what_was_read_is_shown_and_kept_for_the_next_start() {
    let (w, library) = reading_world();
    let ann = person(&w, "ann", &[Role::Engineer]);
    let project = project(&w, &ann, "25-001");
    let meta = UploadMeta { filename: "plan.pdf".into(), ..Default::default() };
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let filed = library.upload_to_project(&ann, project, &meta, pdf).unwrap();
    all_read(&library);
    let read = library.edition(&ann, filed.edition.id).unwrap().read;
    assert_eq!(read, ReadDto { pages: 1, picture: true, ..Default::default() });
    let picture = library.picture(&ann, filed.edition.id).unwrap();
    assert!(picture.starts_with(&[0x89, b'P', b'N', b'G']));
    drop(library);

    /// Would tell if a file were read a second time.
    struct Never;
    impl ses_ports::readings::FileReader for Never {
        fn version(&self) -> u32 {
            ses_file_read::VERSION
        }
        fn reads(&self, _: &str) -> bool {
            true
        }
        fn read(&self, _: &str, _: u64, _: &mut ses_ports::readings::Bytes<'_>) -> ses_ports::SesResult<(ses_ports::readings::Reading, Vec<u8>)> {
            panic!("it was read before");
        }
    }
    let again = Arc::new(LibraryService::new(w.graph.clone(), w.projects.clone(), w.blobs.clone()));
    let derived = ses_blobs::LocalDerived::open(w._dir.path(), None).unwrap();
    again.read_files(Box::new(Never), Box::new(derived)).unwrap();
    all_read(&again);
    assert_eq!(again.edition(&ann, filed.edition.id).unwrap().read, read);
}

fn in_folder(w: &World, p: &Principal, project: NodeRef, name: &str, folder: &str) -> ProjectFile {
    let meta = UploadMeta { filename: name.into(), folder: folder.into(), ..Default::default() };
    w.library.upload_to_project(p, project, &meta, name.as_bytes().to_vec()).unwrap()
}

fn folder_of(w: &World, p: &Principal, file: &ProjectFile) -> String {
    w.library.filing(p, file.filing).unwrap().folder
}

#[test]
fn files_sit_in_folders_and_move_together() {
    let w = world();
    let ann = person(&w, "ann", &[Role::Engineer]);
    let job = project(&w, &ann, "25-001");
    let a = in_folder(&w, &ann, job, "a.pdf", " Vendor\\Simpson/ ");
    let b = in_folder(&w, &ann, job, "b.pdf", "vendor");
    let c = in_folder(&w, &ann, job, "c.pdf", "");
    assert_eq!((a.folder.as_str(), b.folder.as_str(), c.folder.as_str()), ("Vendor/Simpson", "vendor", ""));
    assert_eq!(in_folder(&w, &ann, job, "a.pdf", "Elsewhere").folder, "Vendor/Simpson", "sent again, it stays");

    // Its tags may be typed at the same moment: a move leaves the version.
    w.library.move_files(&ann, job, &MoveFiles { files: vec![c.filing, b.filing], to: "Calcs".into() }).unwrap();
    assert_eq!((folder_of(&w, &ann, &b), folder_of(&w, &ann, &c)), ("Calcs".into(), "Calcs".into()));
    let draft = FilingDraft { tags: "roof".into(), note: String::new() };
    assert_eq!(w.library.update_filing(&ann, c.filing, c.version, &draft).unwrap().folder, "Calcs");
    assert_eq!(w.library.files_of(&ann, job, "simpson", "").unwrap().files.len(), 1, "found by its folder");

    let rename = |from: &str, to: &str| w.library.move_folder(&ann, job, &MoveFolder { from: from.into(), to: to.into() });
    rename("VENDOR", "Archive/Vendor").unwrap();
    assert_eq!(folder_of(&w, &ann, &a), "Archive/Vendor/Simpson");
    assert!(matches!(rename("Vendor", "x"), Err(SesError::NotFound(_))));
    assert!(matches!(rename("", "x"), Err(SesError::Invalid(_))));
    assert!(rename("Calcs", "../up").is_err());
    w.library.move_files(&ann, job, &MoveFiles { files: vec![c.filing], to: " / ".into() }).unwrap();
    assert_eq!(folder_of(&w, &ann, &c), "");
}

#[test]
fn only_those_who_work_on_a_project_move_its_files() {
    let w = world();
    let ann = person(&w, "ann", &[Role::Engineer]);
    let (job, other) = (project(&w, &ann, "25-001"), project(&w, &ann, "25-002"));
    let file = in_folder(&w, &ann, job, "a.pdf", "Calcs");
    let outsider = person(&w, "out", &[Role::Engineer]);
    let to = MoveFiles { files: vec![file.filing], to: "x".into() };
    assert!(matches!(w.library.move_files(&outsider, job, &to), Err(SesError::Forbidden(_))));
    assert!(matches!(w.library.move_folder(&outsider, job, &MoveFolder { from: "Calcs".into(), to: "x".into() }), Err(SesError::Forbidden(_))));
    assert!(matches!(w.library.move_files(&ann, other, &to), Err(SesError::NotFound(_))));
    assert_eq!(folder_of(&w, &ann, &file), "Calcs");
}

#[test]
fn a_list_hears_of_all_that_changes_it() {
    let w = world();
    let ann = person(&w, "ann", KEEPER);
    let (job, other) = (project(&w, &ann, "25-001"), project(&w, &ann, "25-002"));
    let docs = ses_ports::Documents::default();
    super::register_documents(&docs);
    let heard = |act: &dyn Fn()| {
        let before = w.graph.commits_after(None).unwrap().cursor;
        act();
        let now = w.graph.commits_after(Some(&before)).unwrap();
        let keys = docs.changes_of(w.graph.as_ref(), &now.touched, now.at_ms).into_iter().map(|d| d.key).collect::<Vec<_>>();
        [crate::keys::files(job), crate::keys::files(other), crate::keys::DOCS.to_string()].map(|key| keys.contains(&key))
    };
    let shared = w.library.upload_shared(&ann, &UploadMeta { filename: "cat.pdf".into(), ..Default::default() }, b"one".to_vec()).unwrap();
    assert_eq!(heard(&|| drop(copy(&w, &ann, job, &[shared.id])))[..2], [true, false], "copied");
    let filing = w.library.files_of(&ann, job, "", "").unwrap().files[0].filing;
    assert_eq!(heard(&|| w.library.move_files(&ann, job, &MoveFiles { files: vec![filing], to: "a".into() }).unwrap())[..2], [true, false], "moved");
    assert_eq!(heard(&|| drop(w.library.add_edition(&ann, shared.id, &new_edition("2"), b"two".to_vec()).unwrap())), [true, false, true], "a new edition");
    assert_eq!(heard(&|| w.library.unfile(&ann, filing, None).unwrap())[..2], [true, false], "taken off");
}

#[test]
fn one_person_edits_a_file_at_a_time() {
    let mut w = world();
    let admin = person(&w, "root", &[Role::Admin]);
    let ann = person(&w, "ann", &[Role::Admin]);
    let bob = person(&w, "bob", &[Role::Admin]);
    let bob = Principal { roles: vec![Role::Engineer], ..bob };
    let job = project(&w, &bob, "25-001");
    let file = in_folder(&w, &bob, job, "beam.docx", "").filing;

    assert_eq!(w.library.hold(&ann, file).unwrap().held.unwrap().name, "ann");
    let version = w.library.filing(&bob, file).unwrap().version;
    w.library.hold(&ann, file).unwrap();
    assert_eq!(w.library.filing(&bob, file).unwrap().version, version, "a hold is no new version");
    assert!(matches!(w.library.hold(&bob, file), Err(SesError::Conflict(m)) if m.contains("ann")));
    assert!(matches!(w.library.let_go(&bob, file), Err(SesError::Forbidden(_))));
    assert!(matches!(w.library.freeze(&bob, file), Err(SesError::Conflict(_))));

    // What bob saves meanwhile is kept, beside the one ann works on.
    let first = w.library.filing(&bob, file).unwrap().edition.id;
    let bobs = w.library.save_edition(&bob, file, &new_edition("bob's"), b"bob".to_vec()).unwrap();
    assert_eq!((bobs.saved.name.as_str(), bobs.file.edition.id), ("bob's", first));
    let from = |id| NewEdition { from: Some(id), ..new_edition("") };
    let anns = w.library.save_edition(&ann, file, &from(first), b"ann".to_vec()).unwrap();
    assert_eq!(anns.saved.id, anns.file.edition.id);

    assert!(w.library.let_go(&admin, file).unwrap().held.is_none(), "an admin ends it");
    w.library.hold(&bob, file).unwrap();
    w.library.holds.run_out(file);
    assert!(w.library.filing(&ann, file).unwrap().held.is_none());
    assert_eq!(w.library.hold(&ann, file).unwrap().held.unwrap().person, ann.person, "it ran out");
}

#[test]
fn a_frozen_file_stays_at_its_edition() {
    let w = world();
    let ann = person(&w, "ann", &[Role::Admin]);
    let bob = Principal { roles: vec![Role::Engineer], ..person(&w, "bob", &[]) };
    let job = project(&w, &bob, "25-001");
    let filed = in_folder(&w, &bob, job, "S-101.pdf", "");
    let (file, first) = (filed.filing, filed.edition.id);
    let next = w.library.save_edition(&bob, file, &new_edition("2"), b"two".to_vec()).unwrap().file;
    w.library.hold(&ann, file).unwrap();
    let frozen = w.library.freeze(&ann, file).unwrap();
    assert_eq!((frozen.frozen.unwrap().name.as_str(), frozen.held), ("ann", None));

    assert!(matches!(w.library.save_edition(&bob, file, &new_edition("3"), b"three".to_vec()), Err(SesError::Conflict(_))));
    assert!(matches!(w.library.use_edition(&bob, file, next.version, first), Err(SesError::Conflict(_))));
    assert!(matches!(w.library.hold(&bob, file), Err(SesError::Conflict(_))));
    assert!(matches!(w.library.unfile(&bob, file, None), Err(SesError::Conflict(_))));
    assert!(matches!(w.library.unfreeze(&bob, file), Err(SesError::Forbidden(_))));
    // Where it is and what it is tagged is not what was sealed.
    w.library.move_files(&bob, job, &MoveFiles { files: vec![file], to: "Issued".into() }).unwrap();
    assert!(w.library.filing(&bob, file).unwrap().frozen.is_some());

    assert!(w.library.unfreeze(&ann, file).unwrap().frozen.is_none());
    w.library.save_edition(&bob, file, &new_edition("3"), b"three".to_vec()).unwrap();
}

/// One calculation that names a page of a catalog.
struct Sheet(&'static str);

impl ses_ports::cite::Citations for Sheet {
    fn citing(&self, _project: NodeRef) -> ses_ports::SesResult<Vec<ses_ports::cite::CitingSheet>> {
        Ok(vec![ses_ports::cite::CitingSheet {
            sheet: NodeRef::new(9, 1),
            title: "Porch hanger".into(),
            method: "wood.connection".into(),
            issued: false,
            model: "LUS28".into(),
            cites: ses_ports::cite::cites(self.0),
        }])
    }
}

#[test]
fn a_new_edition_names_the_calculations_it_affects() {
    let mut w = world();
    w.library = w.library.with_citations(Arc::new(Sheet("Simpson C-C-2026 p. 114-123 and ESR-2105")));
    let admin = person(&w, "root", &[Role::Admin]);
    let bob = Principal { roles: vec![Role::Engineer], ..person(&w, "bob", &[]) };
    let job = project(&w, &bob, "25-001");
    assert_eq!(w.library.cited(&bob, job, "C-C-2026", "114", None).unwrap(), CitedDto::default(), "nobody added it");

    let meta = UploadMeta { filename: "C-C-2026.pdf".into(), title: "Wood connectors".into(), shared: true, ..Default::default() };
    let doc = w.library.upload_shared(&admin, &meta, b"2026".to_vec()).unwrap();
    assert_eq!(w.library.cited(&bob, job, "c-c-2026", "114", None).unwrap().library.unwrap().id, doc.id);
    w.library.copy_to_project(&bob, job, &CopyTo { docs: vec![doc.id], ..Default::default() }).unwrap();
    let at = w.library.cited(&bob, job, "C-C-2026", "114", None).unwrap();
    let filing = at.file.unwrap().filing;
    let uses = w.library.uses_of_filing(&bob, filing).unwrap();
    assert_eq!((uses.len(), uses[0].cites.len(), uses[0].other), (1, 1, false));

    let next = NewEdition { filename: "C-C-2028.pdf".into(), ..new_edition("C-C-2028") };
    w.library.add_edition(&admin, doc.id, &next, b"2028".to_vec()).unwrap();
    assert!(w.library.uses_of_doc(&admin, doc.id).unwrap()[0].other, "the library has moved on");
    let file = w.library.filing(&bob, filing).unwrap();
    assert!(!w.library.uses_of_filing(&bob, filing).unwrap()[0].other, "the project has not");
    w.library.use_edition(&bob, filing, file.version, file.newer.unwrap().id).unwrap();
    assert!(w.library.uses_of_filing(&bob, filing).unwrap()[0].other);
    assert_eq!(w.library.cited(&bob, job, "C-C-2026", "114", None).unwrap().other.unwrap().filing, filing);

    let ann = Principal { roles: vec![Role::Engineer], ..person(&w, "ann", &[]) };
    assert!(w.library.uses_of_doc(&ann, doc.id).unwrap().is_empty(), "not on that project");
    assert!(w.library.cited(&ann, job, "C-C-2026", "", None).is_err());
}

/// A PDF whose pages say these words, and that has a link and a layer.
fn paged(words: &[&str]) -> Vec<u8> {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::with_version("1.5");
    let root = doc.new_object_id();
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let layer = doc.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Draft") });
    let ids: Vec<_> = words.iter().map(|_| doc.new_object_id()).collect();
    for (n, words) in words.iter().enumerate() {
        let content = doc.add_object(Stream::new(Default::default(), format!("BT /F 12 Tf 50 700 Td ({words}) Tj ET").into_bytes()));
        let link = dictionary! { "Subtype" => "Link", "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()], "Dest" => vec![ids[0].into(), "Fit".into()] };
        let page = dictionary! { "Type" => "Page", "Parent" => root, "Contents" => content, "Annots" => vec![link.into()] };
        doc.objects.insert(ids[n], page.into());
    }
    let resources = dictionary! { "Font" => dictionary! { "F" => font }, "Properties" => dictionary! { "L" => layer } };
    let kids: Vec<Object> = ids.iter().map(|id| (*id).into()).collect();
    doc.objects.insert(root, dictionary! {
        "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids, "Resources" => resources,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()], "Rotate" => 90
    }.into());
    let layers = dictionary! { "OCGs" => vec![layer.into()], "D" => dictionary! { "OFF" => vec![layer.into()] } };
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root, "OCProperties" => layers });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

#[test]
fn a_submittal_has_only_the_pages_with_the_products() {
    let w = world();
    let library = LibraryService::new(w.graph.clone(), w.projects.clone(), w.blobs.clone());
    let library = Arc::new(library.with_citations(Arc::new(Sheet("Simpson C-C-2026 p. 114-116, ESR-2105 and TJ-9020"))).with_firm("Our office".into()));
    let bob = Principal { roles: vec![Role::Engineer], ..person(&w, "bob", &[]) };
    let job = project(&w, &bob, "25-001");
    let ask = SubmittalAsk { date: "2026-12-26".into(), ..Default::default() };
    assert!(matches!(library.submittal_pdf(&bob, job, &ask), Err(SesError::Invalid(_))), "no document is here yet");
    let add = |name: &str, bytes: Vec<u8>| {
        let meta = UploadMeta { filename: name.into(), ..Default::default() };
        library.upload_to_project(&bob, job, &meta, bytes).unwrap()
    };
    let catalog = add("C-C-2026-p113-117.pdf", paged(&["LUS28 113", "HUC 114", "LUS28 115", "LUS28 116", "117"]));
    add("ESR-2105.pdf", paged(&["Straps", "More"]));
    let waiting = library.submittal(&bob, job, false).unwrap().rows;
    assert!(waiting.iter().all(|r| r.filing.is_none()) && waiting[0].note.contains("could not read"), "{waiting:?}");

    let derived = ses_blobs::LocalDerived::open(w._dir.path(), None).unwrap();
    library.read_files(Box::new(ses_file_read::InPlace), Box::new(derived)).unwrap();
    all_read(&library);
    let rows = library.submittal(&bob, job, false).unwrap().rows;
    let of = |code: &str| rows.iter().find(|r| r.cite.code == code).unwrap();
    assert_eq!((of("C-C-2026").pages.clone(), of("C-C-2026").note.as_str()), (vec![3], ""), "the first of its pages that names it");
    assert_eq!(of("ESR-2105").pages, [1, 2], "a short one goes in whole");
    assert!(!of("ESR-2105").note.is_empty(), "as it does not name the product");
    assert!(of("TJ-9020").filing.is_none() && of("TJ-9020").note.contains("have no TJ-9020"));
    let every = library.submittal(&bob, job, true).unwrap().rows;
    assert_eq!(every.iter().find(|r| r.cite.code == "C-C-2026").unwrap().pages, [2, 3, 4]);

    let pdf = library.submittal_pdf(&bob, job, &ask).unwrap();
    let doc = lopdf::Document::load_mem(&pdf).unwrap();
    let pages = doc.get_pages();
    assert_eq!(pages.len(), 4, "the cover, one page of the catalog, and the report");
    let says = |n: u32| String::from_utf8_lossy(&doc.get_page_content(pages[&n]).unwrap()).into_owned();
    assert!(says(2).contains("LUS28 115") && says(3).contains("Straps") && says(4).contains("More"));
    let page = doc.get_dictionary(pages[&2]).unwrap();
    assert_eq!(page.get(b"Rotate").unwrap().as_i64().unwrap(), 90, "as the pages above it said");
    assert!(page.get(b"Annots").unwrap().as_array().unwrap().is_empty(), "a link has nowhere to lead");
    assert!(!String::from_utf8_lossy(&pdf).contains("LUS28 116"), "nothing else came along");
    let layers = doc.catalog().unwrap().get(b"OCProperties").unwrap().as_dict().unwrap();
    assert_eq!(layers.get(b"D").unwrap().as_dict().unwrap().get(b"OFF").unwrap().as_array().unwrap().len(), 2);

    let less = SubmittalAsk { leave: of("ESR-2105").key.clone(), ..ask.clone() };
    let doc = lopdf::Document::load_mem(&library.submittal_pdf(&bob, job, &less).unwrap()).unwrap();
    assert_eq!(doc.get_pages().len(), 2);

    let first = library.keep_submittal(&bob, job, &ask).unwrap();
    assert_eq!((first.folder.as_str(), first.edition.name.as_str()), ("Submittals", "2026-12-26"));
    let next = library.keep_submittal(&bob, job, &SubmittalAsk { date: "2026-12-27".into(), ..less.clone() }).unwrap();
    assert_eq!((next.filing, next.edition.name.as_str()), (first.filing, "2026-12-27"));
    library.freeze(&bob, first.filing).unwrap();
    let after = library.keep_submittal(&bob, job, &SubmittalAsk { all: true, ..ask.clone() }).unwrap();
    assert_ne!(after.filing, first.filing, "what was sealed stays");

    let ann = Principal { roles: vec![Role::Engineer], ..person(&w, "ann", &[]) };
    assert!(library.submittal(&ann, job, false).is_err() && library.submittal_pdf(&ann, job, &ask).is_err());
    assert!(library.filing(&bob, catalog.filing).is_ok());
}
