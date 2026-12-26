//! The SES server is the composition root. It is the only place that knows
//! which suites exist: it declares their graph spaces, constructs their
//! services, hands later suites the ports they need, and mounts their routers
//! under `/api/<suite>`. Adding a suite means adding one block to [`build`].

pub mod api;
pub mod assets;
pub mod auth;
pub mod config;
pub mod files;
mod graph_view;
pub mod keys;
pub mod migrate;

use std::sync::Arc;

use axum::middleware::from_fn_with_state;
use axum::routing::get;
use axum::{Json, Router};
use ses_graph::GraphDb;
use ses_ports::blobs::BlobStore;
use ses_ports::{Graph, SesResult, SuiteMeta, spaces};
use tower_http::trace::TraceLayer;

pub use auth::Auth;
pub use suite_invoice::server::Company;

pub struct App {
    pub router: Router,
    pub auth: Arc<Auth>,
    /// To begin reading what is inside the files, once the server runs.
    pub library: Arc<suite_library::server::LibraryService>,
}

/// Every suite the server hosts, for declaring spaces.
fn suites() -> Vec<Box<dyn SuiteMeta>> {
    vec![
        Box::new(suite_project::ProjectSuite),
        Box::new(suite_analysis::AnalysisSuite),
        Box::new(suite_invoice::InvoiceSuite),
        Box::new(suite_plan::PlanSuite),
        Box::new(suite_draft::DraftSuite),
        Box::new(suite_library::LibrarySuite),
    ]
}

/// Every space the server stores nodes in.
pub fn all_spaces() -> Vec<ses_ports::SpaceDecl> {
    let mut out = vec![
        spaces::PERSON,
        spaces::SESSION,
        spaces::PERSON_PREFS,
        spaces::KIND_LIBRARY,
        spaces::FILES_KEY,
    ];
    // Calc nodes are not a suite's: they are shared by every suite that
    // shows calculations. Things are not a suite's either (ADR 0037).
    out.extend_from_slice(ses_calc_store::SPACES);
    out.extend_from_slice(ses_program::SPACES);
    out.extend_from_slice(ses_system_store::SPACES);
    out.push(spaces::GRAPH_VIEW);
    for suite in suites() {
        out.extend_from_slice(suite.spaces());
    }
    out.sort_by_key(|s| s.id);
    out.dedup_by_key(|s| s.id);
    out
}

/// How each space that used to store JSON is converted (ADR 0036). A space
/// listed here must hold no JSON: the server refuses to start until
/// `ses-server migrate` has run.
pub fn converters() -> Vec<ses_ports::migrate::Converter> {
    let mut out = Vec::new();
    out.extend(auth::converters());
    out.extend(suite_project::server::converters());
    out.extend(suite_invoice::server::converters());
    out.extend(suite_plan::server::converters());
    out.extend(ses_calc_store::converters());
    out.extend(suite_analysis::server::converters());
    out.extend(suite_draft::server::converters());
    out
}

/// `auth_disabled` is the development bypass; see `Config::auth_disabled`.
pub fn build(
    graph: Arc<GraphDb>,
    blobs: Arc<dyn BlobStore>,
    company: Company,
    auth_disabled: bool,
) -> SesResult<App> {
    graph.declare(&all_spaces())?;
    let firm = company.name.clone();
    let moved: Vec<_> = converters().iter().map(|c| c.space).collect();
    let left = ses_graph::migrate::json_left(graph.as_ref(), &moved)?;
    if !left.is_empty() {
        let list = left
            .iter()
            .map(|(s, n)| format!("{} ({n})", s.name))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(ses_ports::SesError::Internal(format!(
            "the database still holds records in the old JSON form: {list}. \
             Stop here and run `ses-server migrate` once (it keeps the old database as a backup)."
        )));
    }
    let graph: Arc<dyn Graph> = graph;

    // Open screens long-poll GET /api/changes and reload what changed. The
    // feed comes from the ledger's commits, mapped to documents by what each
    // suite registers in `docs` (ADR 0120); no save announces itself.
    let docs = Arc::new(ses_ports::Documents::default());
    register_documents(&docs);

    let auth = Arc::new(
        Auth::new(graph.clone())?
            .with_dev_bypass(auth_disabled),
    );

    // --- suites, in dependency order --------------------------------------
    // The project suite comes first: later suites receive it as a port
    // (BillableTime, ProjectLookup, ActivityLog) and never see its types.
    let project = Arc::new(
        suite_project::server::ProjectService::new(graph.clone()),
    );

    // Calculations live on the graph as calc nodes. Methods come from the
    // shared registry; each port kind is fed by the suite that owns that
    // data (analysis owns design criteria).
    // Sheets people built are found beside them (ADR 0232).
    let programs = Arc::new(ses_program::ProgramStore::new(graph.clone()));
    let calcs = Arc::new(
        ses_calc_store::CalcStore::new(
            graph.clone(),
            Arc::new(ses_calcs::registry().with_source(programs.clone())),
            project.clone(),
        )
        // Drafting reads its own drawing: sizes, and what each member of a
        // built set carries (ADR 0164).
        .with_things(Arc::new(
            suite_draft::server::DrawnLoads::new(
                graph.clone(),
                Arc::new(suite_analysis::server::CriteriaSource::new(graph.clone())),
            )
            // A beam's weight and the loads typed on its sheet go down with
            // it (ADR 0179).
            .with_sheets(Arc::new(ses_calc_store::SheetReader(graph.clone()))),
        ))
        .with_source(Arc::new(suite_analysis::server::CriteriaSource::new(
            graph.clone(),
        )))
        // One change moves every sheet downstream of it (ADR 0163).
        .with_auto_refresh(),
    );

    let analysis = Arc::new(
        suite_analysis::server::AnalysisService::new(graph.clone(), project.clone(), calcs.clone())
            .with_systems(Arc::new(suite_draft::server::DrawnSystems::new(graph.clone())))
            .with_shapes(Arc::new(suite_draft::server::DrawnShapes::new(graph.clone()))),
    );

    let invoice = Arc::new(
        suite_invoice::server::InvoiceService::new(
            graph.clone(),
            project.clone(),
            project.clone(),
            auth.clone(),
            project.clone(),
            company,
        ),
    );

    // The design-code library lives in the database, which is its master
    // copy (ADR 0007). The release built into this binary is imported once;
    // the stamp skips it after that. Then read the library back as a
    // higraph, which checks its structure on the way.
    match ses_codes::seed_document(graph.as_ref()) {
        Ok((0, _)) => {}
        Ok((n, _)) => tracing::info!("code library: imported the built-in release ({n} graph ops)"),
        Err(e) => tracing::warn!("code library not imported: {e}"),
    }
    match ses_codes::higraph::CodeHigraph::read(graph.as_ref()) {
        Ok(h) if h.report().is_clean() => tracing::info!(
            "code library: {} editions read as a higraph from {} claims",
            h.editions().len(),
            h.view.claims_read
        ),
        Ok(h) => tracing::warn!("code library higraph has problems: {:?}", h.report()),
        Err(e) => tracing::warn!("code library higraph not read: {e}"),
    }

    // The audit textbook (ADR 0066): each calculator's commentary, after the
    // code library because its cites are edges to provisions there.
    match ses_book::seed(graph.as_ref()) {
        Ok(0) => {}
        Ok(n) => tracing::info!("audit textbook: imported the built-in books ({n} graph ops)"),
        Err(e) => tracing::warn!("audit textbook not imported: {e}"),
    }

    // Kind libraries are data in the graph (ADR 0037). The files shipped
    // with this binary are imported once; a second start writes nothing
    // when they are unchanged.
    match ses_system::import_seeds(graph.as_ref()) {
        Ok(0) => {}
        Ok(n) => tracing::info!("kind library: imported the built-in libraries ({n} graph ops)"),
        Err(e) => tracing::warn!("kind library not imported: {e}"),
    }
    // Shipped types (step 6) are written once, unchecked; one already in the
    // graph is never overwritten (an engineer may have checked it).
    match ses_system_store::types::seed(graph.as_ref()) {
        Ok(0) => {}
        Ok(n) => tracing::info!("types: wrote {n} built-in types"),
        Err(e) => tracing::warn!("types not seeded: {e}"),
    }
    // Shipped prototypes (ADR 0083) the same way: written once, unchecked,
    // never over one already in the graph.
    match ses_system_store::protos::seed(graph.as_ref()) {
        Ok(0) => {}
        Ok(n) => tracing::info!("prototypes: wrote {n} built-in prototypes"),
        Err(e) => tracing::warn!("prototypes not seeded: {e}"),
    }

    // Outside documents live once. A project's copy of one is fixed to an
    // edition; it does not keep the bytes again. Documents from before
    // editions get their first one here, once.
    let adopted = suite_library::server::adopt_editions(graph.as_ref())?;
    if adopted > 0 {
        tracing::info!("library: gave {adopted} documents their first edition");
    }
    let library = Arc::new(
        suite_library::server::LibraryService::new(graph.clone(), project.clone(), blobs)
            .with_people(auth.clone())
            .with_firm(firm)
            .with_citations(Arc::new(ses_calc_store::SheetReader(graph.clone()))),
    );

    // Planning drives projects and tasks through the project suite's rules
    // (ProjectWork) and reports to the project feed (ActivityLog). What its
    // workflows may wait for and ask is whatever the suites here answer.
    let plan = Arc::new(
        suite_plan::server::PlanService::new(graph.clone(), project.clone(), project.clone())
            .with_source(calcs.clone())
            .with_source(Arc::new(ses_system_store::SystemGraph::new(graph.clone(), "drafting")))
            .with_source(library.clone())
            .with_source(project.clone())
            .with_source(invoice.clone())
            .with_target(invoice.clone()),
    );
    let seeded = plan.seed_starters()?;
    if seeded > 0 {
        tracing::info!("added {seeded} starter project templates");
    }
    // Weak, so the watcher never keeps a closed database open.
    let people = Arc::downgrade(&auth);
    plan.watch(move |person| people.upgrade()?.principal(person));

    // Drafting keeps each assembly's fields; relations, clouds and the
    // similarity index are derived on demand. Access follows the project.
    let draft = Arc::new(
        suite_draft::server::DraftService::new(graph.clone(), project.clone(), project.clone())
            .with_building(analysis.clone())
            .with_wall_checks(analysis.clone())
            .with_member_checks(analysis.clone())
            .with_files(library.clone()),
    );
    // Buildings saved before system-core step 5 are copied into their
    // project's system once (the old part nodes stay).
    match suite_analysis::server::move_buildings(graph.as_ref()) {
        Ok(0) => {}
        Ok(n) => tracing::info!("moved {n} criteria buildings into the system store"),
        Err(e) => tracing::warn!("could not move old criteria buildings: {e}"),
    }
    // Designs saved before system-core step 4 are copied into their
    // project's system once (the old records stay).
    match draft.move_designs() {
        Ok(0) => {}
        Ok(n) => tracing::info!("moved {n} drafting designs into the system store"),
        Err(e) => tracing::warn!("could not move old drafting designs: {e}"),
    }

    // The node editor reads every suite's part of a project through one
    // hub (ADR 0038). Things are owned by the drafting screens for now.
    let graph_hub = Arc::new(
        ses_graphview::GraphHub::new()
            .with(Arc::new(ses_system_store::SystemGraph::new(
                graph.clone(),
                "drafting",
            )))
            .with(calcs.clone())
            .with(plan.clone())
            .with_beside(project.clone())
            .with_beside(library.clone())
            .with_beside(invoice.clone()),
    );

    let protected = Router::new()
        .merge(api::private_routes(auth.clone()))
        .merge(api::change_routes(Arc::new(ses_ports::LedgerFeed::new(
            graph.clone(),
            docs,
            {
                // A person hears only of documents in projects they may read.
                let project = project.clone();
                Arc::new(move |p: &ses_ports::Principal, id| {
                    ses_ports::ProjectWork::access(project.as_ref(), p, id).is_ok_and(|a| a.read)
                })
            },
        ))))
        .nest("/project", suite_project::server::router(project))
        .nest("/calc", ses_calc_store::router(calcs))
        .nest("/programs", ses_program::router(programs))
        .nest("/analysis", suite_analysis::server::router(analysis))
        .nest("/invoice", suite_invoice::server::router(invoice))
        .nest("/plan", suite_plan::server::router(plan))
        .nest("/draft", suite_draft::server::router(draft))
        .nest("/library", suite_library::server::router(library.clone()))
        .nest(
            "/graph",
            graph_view::router(graph_hub.clone()).merge(graph_view::views_router(Arc::new(
                graph_view::Views {
                    hub: graph_hub,
                    graph: graph.clone(),
                },
            ))),
        )
        .layer(from_fn_with_state(auth.clone(), api::require_auth));

    let api = Router::new()
        .merge(api::public_routes(auth.clone()))
        .merge(protected);

    let router = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({ "status": "ok" })) }),
        )
        .nest("/api", api)
        .merge(assets::routes())
        .layer(TraceLayer::new_for_http());

    Ok(App { router, auth, library })
}

/// Every suite's answer to "which open documents does this node belong to"
/// (ADR 0120). A suite that keeps documents registers here.
fn register_documents(docs: &ses_ports::Documents) {
    auth::register_documents(docs);
    suite_project::server::register_documents(docs);
    suite_invoice::server::register_documents(docs);
    suite_library::server::register_documents(docs);
    suite_plan::server::register_documents(docs);
    suite_analysis::server::register_documents(docs);
    suite_draft::server::register_documents(docs);
    ses_calc_store::register_documents(docs);
    ses_program::register_documents(docs);
    ses_system_store::register_documents(docs);
    ses_graphview::register_documents(docs);
}
