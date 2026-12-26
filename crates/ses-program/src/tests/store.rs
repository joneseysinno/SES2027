//! Programs on the graph, and sheets made with them.

use std::sync::Arc;

use ses_calc::{Method, MethodSource, Registry};
use ses_calc_store::CalcStore;
use ses_calc_store::dto::{IssueBody, NewNode, SaveNode};
use ses_graph::GraphDb;
use ses_ports::shared::kinds as shared_kinds;
use ses_ports::{ActivityLog, Endpoint, ExpectVersion, Graph, GraphExt, NewEdge, NodeRef, Op, Principal, Role as Job, SesError, SesResult, spaces};

use super::{beam, near};
use crate::dto::*;
use crate::{Formula, Level, ProgramStore, kinds};

struct Quiet;

impl ActivityLog for Quiet {
    fn record(&self, _: NodeRef, _: NodeRef, _: &str) -> SesResult<()> {
        Ok(())
    }
}

struct World {
    graph: Arc<GraphDb>,
    programs: Arc<ProgramStore>,
    calcs: CalcStore,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON, spaces::PROJECT, ses_codes::CODE_LIBRARY]).unwrap();
    graph.declare(crate::SPACES).unwrap();
    graph.declare(ses_calc_store::SPACES).unwrap();
    let programs = Arc::new(ProgramStore::new(graph.clone()));
    let registry = Registry::new().with(calc_members::WoodBeamCalc).with_source(programs.clone());
    let calcs = CalcStore::new(graph.clone(), Arc::new(registry), Arc::new(Quiet));
    World { graph, programs, calcs, _dir: dir }
}

impl World {
    fn put(&self, space: ses_ports::SpaceDecl) -> NodeRef {
        let node = self.graph.alloc_node(space).unwrap();
        self.graph.apply(vec![Op::Put { node, payload: vec![0], tags: vec![] }]).unwrap();
        node
    }

    fn person(&self, roles: &[Job]) -> Principal {
        Principal { person: self.put(spaces::PERSON), name: "a".into(), email: "a@example.com".into(), roles: roles.to_vec() }
    }

    fn project(&self, p: &Principal) -> NodeRef {
        let project = self.put(spaces::PROJECT);
        let ends = vec![Endpoint::new("person", p.person), Endpoint::new("project", project)];
        self.graph.apply(vec![Op::Link(NewEdge::new(shared_kinds::MEMBER, ends))]).unwrap();
        project
    }
}

fn at(version: u64) -> ExpectVersion {
    ExpectVersion { version: Some(version) }
}

fn new_sheet(method: &str) -> NewNode {
    serde_json::from_value(serde_json::json!({ "method": method })).unwrap()
}

#[test]
fn a_sheet_is_made_with_a_kept_version_and_moves_only_when_told() {
    let w = world();
    let ada = w.person(&[Job::Engineer]);
    let project = w.project(&ada);
    let made = w.programs.create(&ada, beam()).unwrap();
    assert_eq!((made.kept, &made.method, made.changed), (0, &None, true));
    let method = format!("program.{}", made.id);
    // Nothing to make a sheet with until a version is kept.
    assert!(MethodSource::get(w.programs.as_ref(), &method).is_none());

    let kept = w.programs.keep(&ada, made.id, Keep { note: "first".into() }, at(made.revision)).unwrap();
    assert_eq!((kept.kept, kept.method.as_deref(), kept.changed), (1, Some(method.as_str()), false));
    assert!(w.programs.keep(&ada, made.id, Keep::default(), at(kept.revision)).is_err(), "nothing changed");

    let sheet = w.calcs.create(&ada, project, new_sheet(&method)).unwrap();
    assert_eq!((sheet.method_name.as_str(), sheet.passes), ("Simple beam", Some(true)));
    assert!(near(sheet.result["values"]["fb"].as_f64().unwrap(), 1514.726));
    // The page run and every formula agree with what is stored.
    let page = w.calcs.page(&ada, sheet.id).unwrap().unwrap();
    assert!(page.checks.iter().all(|c| c.agrees), "{:?}", page.checks);
    assert!(page.run.unwrap().differs.is_empty());

    // Typed with an expression, like any sheet.
    let mut input = sheet.input.clone();
    input["L"] = 14.into();
    let exprs = [("/L".to_string(), "2*7".to_string())].into();
    let sheet = w.calcs.save(&ada, sheet.id, SaveNode { title: String::new(), input, exprs }, at(sheet.revision)).unwrap();
    assert_eq!(sheet.passes, Some(false));
    let first = sheet.result.clone();

    // The program changes: the sheet does not, until a version is kept and
    // an engineer accepts it.
    let mut two = beam();
    two.steps[2].formula = Formula::units("w*L^2/10");
    let saved = w.programs.save(&ada, made.id, two, at(kept.revision)).unwrap();
    assert!(saved.changed);
    assert!(!w.calcs.get(&ada, sheet.id).unwrap().needs_upgrade);
    w.programs.keep(&ada, made.id, Keep::default(), at(saved.revision)).unwrap();
    let waiting = w.calcs.get(&ada, sheet.id).unwrap();
    assert!(waiting.needs_upgrade && waiting.result == first);
    let page = w.calcs.page(&ada, sheet.id).unwrap().unwrap();
    assert!(page.checks.iter().all(|c| c.agrees), "an old sheet opens with the version that made it");
    let moved = w.calcs.upgrade(&ada, sheet.id, at(waiting.revision)).unwrap();
    assert!(!moved.needs_upgrade);
    // 150·14²/10 = 2940 lb-ft, over 21.39 in³.
    assert!(near(moved.result["values"]["fb"].as_f64().unwrap(), 1649.369));
    assert_eq!(moved.exprs["/L"], "2*7");

    // Nobody checked the program, so its sheets are not issued.
    let why = w.calcs.issue(&ada, sheet.id, IssueBody { issued: true }).unwrap_err();
    assert!(why.message().contains("nobody has checked"), "{why}");

    let versions = w.programs.versions(&ada, made.id).unwrap();
    assert_eq!(versions.iter().map(|v| (v.number, v.note.as_str())).collect::<Vec<_>>(), [(2, ""), (1, "first")]);
    assert_eq!(versions[1].program, beam());
    assert!(w.programs.delete(&ada, made.id).is_err(), "sheets are made with it");
}

#[test]
fn a_program_is_changed_by_its_maker_one_save_at_a_time() {
    let w = world();
    let (ada, bea, kim) = (w.person(&[Job::Engineer]), w.person(&[Job::Engineer]), w.person(&[Job::Admin]));
    let made = w.programs.create(&ada, beam()).unwrap();
    assert!(!w.programs.get(&bea, made.id).unwrap().can_change);
    let refused = w.programs.save(&bea, made.id, beam(), at(made.revision)).unwrap_err();
    assert!(matches!(refused, SesError::Forbidden(_)));
    assert!(matches!(w.programs.keep(&bea, made.id, Keep::default(), at(made.revision)), Err(SesError::Forbidden(_))));
    assert!(matches!(w.programs.delete(&bea, made.id), Err(SesError::Forbidden(_))));
    let outside = w.person(&[]);
    assert!(w.programs.get(&outside, made.id).is_err() && w.programs.list(&outside).is_err() && w.programs.create(&outside, beam()).is_err());

    // An unfinished program is saved, and says what is wrong.
    let mut half = beam();
    half.steps[1].formula = Formula::units("M/");
    let saved = w.programs.save(&kim, made.id, half, at(made.revision)).unwrap();
    assert!(saved.problems.iter().any(|p| p.level == Level::Wrong && p.at == "fb"));
    assert_eq!((saved.by, w.graph.follow(&made.id, kinds::LAST, "person").unwrap()), (ada.person, Some(kim.person)));
    let why = w.programs.keep(&ada, made.id, Keep::default(), at(saved.revision)).unwrap_err();
    assert!(why.message().contains("fb: The formula does not read"), "{why}");
    // A save from an old copy is refused.
    assert!(w.programs.save(&ada, made.id, beam(), at(made.revision)).is_err());

    w.programs.delete(&ada, made.id).unwrap();
    assert!(w.programs.list(&ada).unwrap().is_empty());
}

#[test]
fn a_kept_version_is_linked_to_the_provisions_it_cites() {
    let w = world();
    let ada = w.person(&[Job::Engineer]);
    let (edition, loc) = ("NDS 2024", "Eq. 3.3-6");
    let mut p = beam();
    p.steps[1].cites = vec![crate::Cited { edition: edition.into(), loc: loc.into() }];
    let provision = ses_codes::ids::provision(edition, loc);
    w.graph.apply(vec![Op::Put { node: provision, payload: vec![0], tags: vec![] }]).unwrap();
    let made = w.programs.create(&ada, p.clone()).unwrap();
    assert!(made.problems.is_empty(), "{:?}", made.problems);
    w.programs.keep(&ada, made.id, Keep::default(), at(made.revision)).unwrap();
    let cites = w.graph.edges_at(&provision, Some(kinds::CITES)).unwrap();
    assert_eq!((cites.len(), cites[0].attr("step")), (1, Some("fb")));
    let version = cites[0].role("version").unwrap();
    assert_eq!(w.graph.follow(&version, kinds::VERSION_OF, "program").unwrap(), Some(made.id));

    p.steps[1].cites[0].loc = "Eq. 99".into();
    let said = w.programs.try_out(&ada, Try { program: p, inputs: [("L".to_string(), 24.0)].into() }).unwrap();
    assert!(said.problems[0].text.contains("no NDS 2024 Eq. 99"), "{:?}", said.problems);
    assert!(near(said.page.unwrap().get("M").unwrap().value, 4.0 * 2700.0));
}

#[test]
fn a_built_in_calculator_can_still_be_issued() {
    assert!(calc_members::WoodBeamCalc.not_for_issue().is_none());
}
