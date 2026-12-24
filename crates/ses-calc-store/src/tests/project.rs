//! One change, every sheet downstream (ADR 0163): project values named in
//! expressions, what sheets give each other, and refreshing them.

use calc_members::{BeamCalc, ConcreteBeamCalc, ConnectionCalc, FloorJoistCalc, FoundationCalc, WallStudCalc, WoodBeamCalc};
use calc_wood_lateral::{WoodDiaphragm, WoodShearwall};

use super::*;

struct P {
    l: Linked,
    store: Arc<CalcStore>,
    eng: Principal,
    project: NodeRef,
}

impl P {
    fn new() -> Self {
        let l = Linked::new();
        let registry = Registry::new()
            .with(FoundationCalc)
            .with(ConcreteBeamCalc)
            .with(ConnectionCalc)
            .with(BeamCalc)
            .with(FloorJoistCalc)
            .with(WallStudCalc)
            .with(WoodBeamCalc)
            .with(WoodDiaphragm)
            .with(WoodShearwall);
        let store = Arc::new(CalcStore::new(l.w.graph.clone(), Arc::new(registry), l.w.feed.clone()));
        let eng = l.w.person(&[Role::Engineer]);
        let project = l.w.project(&[&eng]);
        P { l, store, eng, project }
    }

    fn sheet(&self, method: &str, title: &str) -> CalcNodeDto {
        let new = NewNode { method: method.into(), title: title.into(), ..NewNode::default() };
        self.store.create(&self.eng, self.project, new).unwrap()
    }

    /// Save `c` with `edit` made to its input and `exprs` typed.
    fn try_type(&self, c: &CalcNodeDto, exprs: &[(&str, &str)]) -> SesResult<CalcNodeDto> {
        let c = self.get(c.id);
        let mut all = c.exprs.clone();
        all.extend(exprs.iter().map(|(p, e)| (p.to_string(), e.to_string())));
        let save = SaveNode { title: c.title.clone(), input: c.input.clone(), exprs: all };
        self.store.save(&self.eng, c.id, save, ExpectVersion::default())
    }

    fn typed(&self, c: &CalcNodeDto, exprs: &[(&str, &str)]) -> CalcNodeDto {
        self.try_type(c, exprs).unwrap()
    }

    fn get(&self, id: NodeRef) -> CalcNodeDto {
        self.store.get(&self.eng, id).unwrap()
    }

    fn refresh(&self) -> RefreshDto {
        self.store.refresh(&self.eng, self.project).unwrap()
    }

    fn values(&self) -> Vec<String> {
        self.store.project_values(self.project).unwrap().into_iter().map(|e| e.value.key).collect()
    }

    fn value(&self, key: &str) -> f64 {
        let all = self.store.project_values(self.project).unwrap();
        all.iter().find(|e| e.value.key == key).unwrap_or_else(|| panic!("no {key}")).value.value
    }
}

fn num(c: &CalcNodeDto, path: &str) -> f64 {
    c.input.pointer(path).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

#[test]
fn sds_from_the_site_goes_into_a_stud_wall_and_follows() {
    let p = P::new();
    let site = |sds| p.l.values(p.project, &[("seismic/sds", "seismic.sds", sds, "g"), ("wind_cc/garage/wall_5", "", -28.6, "psf")]);
    site(0.52);
    let wall = p.sheet("wall_stud", "Garage wall");
    let wall = p.typed(&wall, &[("/sds", "seismic_sds"), ("/wind_psf", "-wind_cc_garage_wall_5")]);
    assert_eq!(num(&wall, "/sds"), 0.52);
    assert!((num(&wall, "/wind_psf") - 28.6).abs() < 1e-9);
    assert!(!wall.stale);
    // What it read is an edge, so "where is S_DS used" finds it.
    let sds = p.l.value(p.project, "seismic/sds");
    assert_eq!(crate::dependents(p.l.w.graph.as_ref(), sds).unwrap(), vec![(wall.id, 1)]);

    site(0.8);
    assert!(p.get(wall.id).stale, "S_DS moved");
    assert_eq!(p.refresh().updated, vec![wall.id]);
    let now = p.get(wall.id);
    assert_eq!(num(&now, "/sds"), 0.8);
    assert!(!now.stale);
    assert_ne!(now.result, wall.result);
    assert_eq!(p.refresh(), RefreshDto::default(), "nothing left to do");
}

/// Wind pressure, diaphragm, shear wall: one number changed at the site
/// moves the hold-down two sheets down.
#[test]
fn one_wind_change_reaches_the_hold_down() {
    let p = P::new();
    let site = |plf| p.l.values(p.project, &[("wind_building/roof_plf", "", plf, "plf"), ("seismic/sds", "seismic.sds", 0.52, "g")]);
    site(200.0);
    let roof = p.sheet("wood_diaphragm", "Roof");
    // Only the criteria's wind on it.
    let mut input = roof.input.clone();
    input["wind"].as_array_mut().unwrap().truncate(1);
    input["wind"][0]["p_psf"] = json!(0.0);
    let save = SaveNode { title: "Roof".into(), input, exprs: Default::default() };
    p.store.save(&p.eng, roof.id, save, ExpectVersion::default()).unwrap();
    let roof = p.typed(&roof, &[("/wind/0/add_plf", "wind_building_roof_plf")]);
    let line = roof.result["lines"][0]["label"].as_str().unwrap().to_string();
    let wind = format!("roof/line_{}/wind", ses_calc::gives::part(&line));
    let before = p.value(&wind);
    assert!(before > 0.0);

    let wall = p.sheet("wood_shearwall", "Line 1 wall");
    let mut input = wall.input.clone();
    input["loads"] = json!([{ "label": "Roof", "source": "entered", "cases": [{ "load": "wind", "value": 1.0, "unit": "lb" }] }]);
    let save = SaveNode { title: wall.title.clone(), input, exprs: Default::default() };
    p.store.save(&p.eng, wall.id, save, ExpectVersion::default()).unwrap();
    let wall = p.typed(&wall, &[("/loads/0/wind", &wind.replace('/', "_"))]);
    assert_eq!(num(&wall, "/loads/0/cases/0/value"), before);
    let tension = p.value("line_1_wall/tension");

    site(300.0);
    let done = p.refresh();
    assert_eq!(done.updated, vec![roof.id, wall.id], "the diaphragm first, then the wall: {done:?}");
    assert!((p.value(&wind) / before - 1.5).abs() < 0.2, "{} from {before}", p.value(&wind));
    assert_eq!(num(&p.get(wall.id), "/loads/0/cases/0/value"), p.value(&wind));
    assert!(p.value("line_1_wall/tension") > tension);
    // The change is one walk along the graph.
    let node = p.l.value(p.project, "wind_building/roof_plf");
    assert_eq!(crate::dependents(p.l.w.graph.as_ref(), node).unwrap(), vec![(roof.id, 1), (wall.id, 2)]);
}

#[test]
fn a_reaction_is_named_after_its_sheet_and_the_name_holds_while_used() {
    let p = P::new();
    let up = p.sheet("wood.beam", "Ridge");
    let down = p.sheet("wood.beam", "Garage header");
    // Not used yet: the names follow the title.
    let save = |title: &str| SaveNode { title: title.into(), input: up.input.clone(), exprs: Default::default() };
    p.store.save(&p.eng, up.id, save("B2-11"), ExpectVersion::default()).unwrap();
    assert!(p.values().contains(&"b2_11/support_a/snow".to_string()), "{:?}", p.values());
    assert!(!p.values().iter().any(|k| k.starts_with("ridge/")));

    // A header takes it as a point load... here as a distance, by dividing.
    p.typed(&down, &[("/supports/1/x_ft", "6 ft + 0*b2_11_support_a_dead/(1 plf)")]);
    p.store.save(&p.eng, up.id, save("Beam at the ridge"), ExpectVersion::default()).unwrap();
    assert!(p.values().contains(&"b2_11/support_a/snow".to_string()), "a used name does not move");
    assert!(!p.get(down.id).stale, "only the title moved");

    // Another sheet of the same title gets its own.
    let other = p.sheet("wood.beam", "Garage header");
    assert!(p.values().contains(&"garage_header_2/support_a/dead".to_string()));
    p.store.delete(&p.eng, other.id).unwrap();
    assert!(!p.values().iter().any(|k| k.starts_with("garage_header_2/")));

    // The source goes: the reader says so and keeps its last result.
    p.store.delete(&p.eng, up.id).unwrap();
    let lost = p.get(down.id);
    assert!(lost.stale);
    let done = p.refresh();
    assert_eq!(done.failed.len(), 1);
    assert!(done.failed[0].1.contains("b2_11_support_a_dead"), "{:?}", done.failed);
    assert_eq!(p.get(down.id).result, lost.result);
    // A new sheet of that name does not step into the link unasked.
    p.sheet("wood.beam", "B2-11");
    assert!(p.values().iter().any(|k| k.starts_with("b2_11_2/")), "{:?}", p.values());
    assert_eq!(p.refresh().failed.len(), 1);
}

#[test]
fn two_sheets_cannot_wait_for_each_other() {
    let p = P::new();
    let (a, b) = (p.sheet("wood.beam", "A1"), p.sheet("wood.beam", "B1"));
    p.typed(&b, &[("/supports/1/x_ft", "6 ft + 0*a1_support_a_dead/(1 plf)")]);
    let e = p.try_type(&a, &[("/supports/1/x_ft", "6 ft + 0*b1_support_a_dead/(1 plf)")]).unwrap_err().to_string();
    assert!(e.contains("each would wait for the other"), "{e}");
    let e = p.try_type(&a, &[("/supports/1/x_ft", "6 ft + 0*a1_support_a_dead/(1 plf)")]).unwrap_err().to_string();
    assert!(e.contains("a1_support_a_dead"), "its own result is no name on it: {e}");
}

#[test]
fn an_issued_sheet_is_left_alone_and_a_copy_follows_too() {
    let p = P::new();
    let site = |sds| p.l.values(p.project, &[("seismic/sds", "seismic.sds", sds, "g")]);
    site(0.5);
    let wall = p.sheet("wall_stud", "Wall");
    let wall = p.typed(&wall, &[("/sds", "seismic_sds")]);
    let copy = NewNode {
        method: "wall_stud".into(),
        title: "Copy of Wall".into(),
        input: Some(wall.input.clone()),
        exprs: wall.exprs.clone(),
        copy_of: Some(wall.id),
        ..NewNode::default()
    };
    let copy = p.store.create(&p.eng, p.project, copy).unwrap();
    p.store.issue(&p.eng, wall.id, IssueBody { issued: true }).unwrap();
    site(0.7);
    assert_eq!(p.refresh().updated, vec![copy.id]);
    assert_eq!((num(&p.get(wall.id), "/sds"), num(&p.get(copy.id), "/sds")), (0.5, 0.7));
    assert!(p.get(wall.id).stale, "and it still says so");
}

#[test]
fn a_change_reaches_the_sheets_by_itself() {
    let l = Linked::new();
    let store = Arc::new(
        CalcStore::new(l.w.graph.clone(), Arc::new(Registry::new().with(WallStudCalc)), l.w.feed.clone()).with_auto_refresh(),
    );
    let eng = l.w.person(&[Role::Engineer]);
    let project = l.w.project(&[&eng]);
    l.values(project, &[("seismic/sds", "seismic.sds", 0.5, "g")]);
    let new = NewNode { method: "wall_stud".into(), exprs: [("/sds".to_string(), "seismic_sds".to_string())].into(), ..NewNode::default() };
    let wall = store.create(&eng, project, new).unwrap();
    for sds in [0.6, 0.7, 0.8] {
        l.values(project, &[("seismic/sds", "seismic.sds", sds, "g")]);
        store.changed(&eng, project);
    }
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while store.get(&eng, wall.id).unwrap().stale {
        assert!(std::time::Instant::now() < end, "never brought up to date");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(num(&store.get(&eng, wall.id).unwrap(), "/sds"), 0.8);
}

/// A blank S_DS is never a quiet zero (ADR 0169): the sheet does not pass
/// without one, and takes the project's as soon as there is one.
#[test]
fn a_blank_sds_takes_the_projects_when_it_comes() {
    let p = P::new();
    let wall = p.sheet("wall_stud", "Wall");
    assert_eq!((wall.passes, wall.input["sds"].is_null()), (Some(false), true));
    assert_eq!(p.refresh(), RefreshDto::default(), "the project has none yet");

    p.l.values(p.project, &[("seismic/sds", "seismic.sds", 0.52, "g")]);
    assert!(p.get(wall.id).stale);
    assert_eq!(p.refresh().updated, vec![wall.id]);
    let now = p.get(wall.id);
    assert_eq!((num(&now, "/sds"), now.passes, now.stale), (0.52, Some(true), false));
    let link = now.links.iter().find(|l| l.field == "/sds").unwrap();
    assert!(link.value.is_some() && link.value_label.is_some(), "it says where the number is from");
    p.l.values(p.project, &[("seismic/sds", "seismic.sds", 0.8, "g")]);
    p.refresh();
    assert_eq!(num(&p.get(wall.id), "/sds"), 0.8, "and follows it");
    assert_eq!(p.refresh(), RefreshDto::default());
}

#[test]
fn a_typed_sds_stays_and_a_cleared_one_is_linked_on_save() {
    let p = P::new();
    let wall = p.sheet("wall_stud", "Wall");
    let save = |sds: Value| {
        let mut input = p.get(wall.id).input;
        input["sds"] = sds;
        let save = SaveNode { title: "Wall".into(), input, exprs: Default::default() };
        p.store.save(&p.eng, wall.id, save, ExpectVersion::default()).unwrap()
    };
    let zero = save(json!(0.0));
    assert_eq!(zero.passes, Some(true), "zero is the engineer's own number");
    p.l.values(p.project, &[("seismic/sds", "seismic.sds", 0.52, "g")]);
    assert_eq!(p.refresh(), RefreshDto::default());
    assert_eq!(num(&p.get(wall.id), "/sds"), 0.0);
    assert_eq!(num(&save(Value::Null), "/sds"), 0.52);
    // Two values of S_DS: the engineer picks.
    p.l.values(p.project, &[("seismic/sds", "seismic.sds", 0.52, "g"), ("other/sds", "seismic.sds", 0.6, "g")]);
    let other = p.sheet("wall_stud", "Other");
    assert!(other.input["sds"].is_null() && other.passes == Some(false));
}

const BEARING: (&str, &str, &str) = ("soil/bearing", "soil.bearing_allowable", "psf");

impl P {
    fn bearing(&self, psf: f64) {
        self.l.values(self.project, &[(BEARING.0, BEARING.1, psf, BEARING.2)]);
    }

    fn save(&self, c: &CalcNodeDto, edit: impl FnOnce(&mut Value)) -> CalcNodeDto {
        let c = self.get(c.id);
        let (mut input, exprs) = (c.input.clone(), c.exprs.clone());
        edit(&mut input);
        self.store.save(&self.eng, c.id, SaveNode { title: c.title, input, exprs }, ExpectVersion::default()).unwrap()
    }
}

/// The input path a footing reads the allowable bearing from.
fn bearing_path() -> &'static str {
    use ses_calc::Method;
    FoundationCalc.links().iter().find(|f| f.concept == BEARING.1).unwrap().path
}

fn starts(c: &CalcNodeDto, path: &str) -> bool {
    c.links.iter().find(|l| l.field == path).unwrap().start
}

#[test]
fn a_starting_number_follows_the_project_once_it_has_one() {
    let p = P::new();
    let at = bearing_path();
    let pad = p.sheet("foundation", "Pad");
    assert!(num(&pad, at) > 0.0 && starts(&pad, at), "it starts at a usual number and says so");
    // Work on the rest of the sheet does not make the number the engineer's.
    let pad = p.save(&pad, |i| i["width_ft"] = json!(7.0));
    assert!(starts(&pad, at) && !pad.stale);
    let copy = NewNode { method: "foundation".into(), title: "Copy".into(), input: Some(pad.input.clone()), copy_of: Some(pad.id), ..NewNode::default() };
    let copy = p.store.create(&p.eng, p.project, copy).unwrap();
    let import = NewNode { method: "foundation".into(), title: "Import".into(), input: Some(pad.input.clone()), ..NewNode::default() };
    let import = p.store.create(&p.eng, p.project, import).unwrap();
    assert!(starts(&copy, at) && !starts(&import, at));

    p.bearing(2250.0);
    assert!(p.get(pad.id).stale && !p.get(import.id).stale);
    p.refresh();
    for id in [pad.id, copy.id] {
        let now = p.get(id);
        assert_eq!((num(&now, at), now.stale, starts(&now, at)), (2250.0, false, false));
        let link = now.links.iter().find(|l| l.field == at).unwrap();
        assert!(link.value_label.is_some(), "it says where the number is from");
    }
    assert_eq!(num(&p.get(import.id), at), num(&import, at));
    p.bearing(3000.0);
    p.refresh();
    assert_eq!(num(&p.get(pad.id), at), 3000.0);
    assert_eq!(p.refresh(), RefreshDto::default());
}

#[test]
fn a_number_the_engineer_typed_does_not_follow() {
    let p = P::new();
    let at = bearing_path();
    let typed = p.sheet("foundation", "Typed");
    let start = num(&typed, at);
    let typed = p.save(&typed, |i| *i.pointer_mut(at).unwrap() = json!(2000.0));
    assert!(!starts(&typed, at));
    // Typed back to what it was: still theirs.
    let typed = p.save(&typed, |i| *i.pointer_mut(at).unwrap() = json!(start));
    let worked = p.typed(&p.sheet("foundation", "Worked"), &[(at, "1000 + 800")]);
    // Linked, then unlinked by hand: the engineer chose to leave the project.
    p.bearing(2250.0);
    let left = p.sheet("foundation", "Left");
    assert_eq!(num(&left, at), 2250.0);
    let off = SetLinks { links: vec![LinkChoice { field: at.into(), value: None }] };
    let left = p.store.set_links(&p.eng, left.id, off, ExpectVersion::default()).unwrap();
    assert!(!starts(&left, at));
    p.bearing(2600.0);
    p.refresh();
    assert_eq!(num(&p.get(typed.id), at), start);
    assert_eq!(num(&p.get(worked.id), at), 1800.0);
    assert_eq!(num(&p.get(left.id), at), 2250.0);
}

#[test]
fn footing_joint_and_concrete_beam_results_can_be_linked() {
    let p = P::new();
    p.sheet("foundation", "Pad F1");
    p.sheet("wood.connection", "Tie");
    p.sheet("concrete.beam", "Lintel");
    let all = p.values();
    for key in ["pad_f1/bearing", "pad_f1/own_weight", "pad_f1/soil/dead", "tie/force/dead", "tie/pull/wind", "lintel/end/dead", "lintel/moment"] {
        assert!(all.iter().any(|k| k == key), "no {key} in {all:?}");
    }
    // A 20 ft beam under 1,000 and 600 plf.
    assert_eq!((p.value("lintel/end/dead"), p.value("lintel/end/live")), (10_000.0, 6_000.0));
    // One sheet's result in another's box.
    let pad = p.typed(&p.sheet("foundation", "Pad F2"), &[(bearing_path(), "pad_f1_bearing + 100 psf")]);
    assert!((num(&pad, bearing_path()) - p.value("pad_f1/bearing") - 100.0).abs() < 1e-6);
}

#[test]
fn criteria_nobody_filled_in_do_not_replace_a_starting_number() {
    let p = P::new();
    let at = "/snow";
    let beam = p.sheet("beam", "B1");
    let linked = |id| p.get(id).links.iter().any(|l| l.field == at && l.value.is_some());
    let snow = |pg: f64, on_roof: f64| {
        p.l.values(p.project, &[("snow/pg", "snow.ground", pg, "psf"), ("surface/roof/snow", "load.snow", on_roof, "psf")]);
        p.refresh();
    };
    snow(0.0, 0.0);
    assert!(!linked(beam.id), "no snow yet is not zero snow");
    assert!(!linked(p.sheet("beam", "Later").id));
    // A steep slippery roof may carry none: that zero is worked.
    snow(64.0, 0.0);
    assert!(linked(beam.id));
    snow(64.0, 44.8);
    assert_eq!(num(&p.get(beam.id), at), 44.8);
}

#[test]
fn a_floors_dead_load_does_not_follow_the_first_surface() {
    let p = P::new();
    let joist = p.sheet("floor_joist", "J1");
    let start = num(&joist, "/dead_psf");
    p.l.values(p.project, &[("surface/roof/dead", "load.dead", 17.0, "psf")]);
    p.refresh();
    assert_eq!(num(&p.get(joist.id), "/dead_psf"), start);
}
