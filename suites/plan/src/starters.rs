//! The four templates the office starts with. They are seeded once (by
//! `starter` key) and are ordinary templates afterwards: edit, duplicate or
//! archive them like any other.
//!
//! Dates are in working days. `offset` is the earliest a task may start after
//! the job starts; most tasks simply wait on the tasks before them.

use crate::dto::{Phase, TemplateBody, TemplateTask};
use crate::flow::{Gate, StepRule};

const OFFICE: &str = "Office";
const ENG: &str = "Engineering";
const DRAFT: &str = "Drafting";
/// Questions that come up while others build: RFIs, submittals, site
/// questions, observations when asked. The office does not run construction
/// (was "Construction Management" until ADR 0063).
const CS: &str = "Construction Support";

/// Starter tasks whose time is not billed by default.
const NON_BILLABLE: &[&str] = &["open-job", "closeout"];

/// `(starter key, template)` for every starter.
pub fn all() -> Vec<(&'static str, TemplateBody)> {
    vec![
        ("residential-wood", residential_wood()),
        ("residential-icf", residential_icf()),
        ("bth", bth()),
        ("lift-plan", lift_plan()),
    ]
}

struct Builder {
    body: TemplateBody,
    phase: String,
}

impl Builder {
    fn new(name: &str, category: &str, description: &str) -> Self {
        Self {
            body: TemplateBody {
                name: name.into(),
                description: description.into(),
                category: category.into(),
                phases: Vec::new(),
                tasks: Vec::new(),
            },
            phase: String::new(),
        }
    }

    fn phase(&mut self, key: &str, name: &str) -> &mut Self {
        self.body.phases.push(Phase::new(key, name));
        self.phase = key.into();
        self
    }

    /// A task in the current phase.
    #[allow(clippy::too_many_arguments)]
    fn task(
        &mut self,
        key: &str,
        name: &str,
        department: &str,
        days: u32,
        hours: u32,
        depends_on: &[&str],
        checklist: &[&str],
    ) -> &mut Self {
        self.body.tasks.push(TemplateTask {
            key: key.into(),
            name: name.into(),
            description: String::new(),
            phase: self.phase.clone(),
            department: department.into(),
            offset: 0,
            days,
            hours,
            depends_on: depends_on.iter().map(|s| s.to_string()).collect(),
            checklist: checklist.iter().map(|s| s.to_string()).collect(),
            rate_class: String::new(),
            // Opening and closing the job is office overhead, not work the
            // client pays for by the hour.
            billable: !NON_BILLABLE.contains(&key),
            rule: Default::default(),
        });
        self
    }

    /// Describe the last task added.
    fn about(&mut self, text: &str) -> &mut Self {
        if let Some(t) = self.body.tasks.last_mut() {
            t.description = text.into();
        }
        self
    }

    /// Make the last task added the engineer's stamp: nothing after it starts
    /// until the person it is assigned to gives it.
    fn stamp(&mut self) -> &mut Self {
        if let Some(t) = self.body.tasks.last_mut() {
            t.rule = StepRule {
                gate: Some(Gate { stamp: true, back_to: String::new() }),
                ..Default::default()
            }
            .into();
        }
        self
    }

    fn build(&mut self) -> TemplateBody {
        std::mem::take(&mut self.body)
    }
}

/// Intake common to the design jobs.
fn intake(b: &mut Builder, criteria: &str, criteria_list: &[&str]) {
    b.phase("intake", "Intake & setup")
        .task(
            "open-job",
            "Open job, confirm scope and fee",
            OFFICE,
            1,
            1,
            &[],
            &[
                "Signed proposal / agreement",
                "Project code assigned (Project Master)",
                "Retainer invoiced if required",
                "Project folder created",
            ],
        )
        .task(
            "collect-docs",
            "Collect plans and site information",
            OFFICE,
            1,
            1,
            &["open-job"],
            &[
                "Latest architectural set",
                "Soils report or presumptive bearing",
                "Truss / I-joist layouts if available",
                "Jurisdiction and code edition",
            ],
        )
        .task("criteria", criteria, ENG, 1, 2, &["collect-docs"], criteria_list);
}

/// Engineer review, revisions, calc package and stamp.
fn review_and_stamp(b: &mut Builder, drawings: &[&str]) {
    b.phase("qa", "Review & stamp")
        .task(
            "eng-review",
            "Engineer review and markups",
            ENG,
            1,
            3,
            drawings,
            &["Drawings match calcs", "Notes and code references current"],
        )
        .task("revisions", "Drafting revisions", DRAFT, 1, 3, &["eng-review"], &[])
        .task(
            "calc-package",
            "Assemble calculation package",
            ENG,
            1,
            2,
            &["eng-review"],
            &["Cover sheet and design criteria", "Calcs in drawing order", "Index"],
        )
        .task(
            "stamp",
            "Stamp and sign",
            ENG,
            0,
            1,
            &["revisions", "calc-package"],
            &[],
        )
        .stamp();
}

/// The contractor's questions while the job is built: RFIs, submittals and
/// site questions. All three wait only on the permit set going out; they stay
/// open while construction runs and are ticked off as each question is
/// answered. `submittals` is the checklist for what usually gets submitted.
fn construction_questions(b: &mut Builder, submittals: &[&str]) {
    b.phase("field", "Construction questions")
        .task(
            "rfis",
            "Answer contractor RFIs",
            CS,
            5,
            3,
            &["issue"],
            &[
                "Log the question, who asked and when",
                "Check it against the stamped set",
                "Written answer sent (sketch if needed)",
                "Revision issued if the answer changes the design",
            ],
        )
        .about("Requests for information from the contractor, framer or supplier. Each answer goes out in writing.")
        .task("submittals", "Review submittals and shop drawings", CS, 5, 3, &["issue"], submittals)
        .about("Mark each one reviewed, or revise and resubmit, and keep a copy with the job.")
        .task(
            "site-questions",
            "Site questions and field fixes",
            CS,
            5,
            2,
            &["issue"],
            &[
                "Photos and measurements from the site",
                "Fix detail or sketch sent",
                "Owner and building department told when they need to be",
            ],
        )
        .about("Something built differently, a conflict found on site, a call from the owner or inspector.");
}

fn closeout(b: &mut Builder, after: &[&str]) {
    b.task(
        "closeout",
        "Close out and final invoice",
        OFFICE,
        1,
        1,
        after,
        &["Final invoice sent", "Documents filed", "Project closed in SES"],
    );
}

pub fn residential_wood() -> TemplateBody {
    let mut b = Builder::new(
        "Residential Wood",
        "house",
        "Wood-framed house or addition: criteria, gravity and lateral design, \
         foundation, construction documents, permit, construction questions.",
    );
    intake(
        &mut b,
        "Set design criteria (wind, snow, seismic)",
        &[
            "Ultimate wind speed and exposure",
            "Ground snow load",
            "Seismic design category",
            "Soil bearing",
            "Code edition (IRC / IBC)",
        ],
    );
    b.phase("design", "Engineering design")
        .task(
            "gravity",
            "Gravity design: joists, beams, headers, posts",
            ENG,
            3,
            8,
            &["criteria"],
            &[
                "Roof and floor framing",
                "Beams and headers",
                "Point loads traced to the foundation",
                "Truss girder reactions",
            ],
        )
        .task(
            "lateral",
            "Lateral design: shear walls, holdowns, diaphragms",
            ENG,
            3,
            8,
            &["criteria"],
            &[
                "Wind and seismic base shear",
                "Shear wall lengths and nailing",
                "Holdowns and straps",
                "Diaphragms and collectors",
            ],
        )
        .task(
            "foundation",
            "Foundation design: footings and stem walls",
            ENG,
            2,
            4,
            &["gravity", "lateral"],
            &[
                "Footing sizes",
                "Foundation wall reinforcement",
                "Anchor bolts and holdown embedment",
                "Basement / retaining walls checked",
            ],
        )
        .task(
            "supplier",
            "Coordinate trusses / I-joists with supplier",
            ENG,
            2,
            1,
            &["gravity"],
            &["Layout received", "Girder reactions checked", "Bearing points match the plans"],
        );
    b.phase("drafting", "Drafting")
        .task("notes", "General notes and schedules", DRAFT, 1, 2, &["criteria"], &[])
        .task("framing-plans", "Framing plans", DRAFT, 3, 10, &["gravity"], &[])
        .task("shear-plan", "Shear wall and holdown plan", DRAFT, 2, 6, &["lateral"], &[])
        .task("foundation-plan", "Foundation plan", DRAFT, 2, 6, &["foundation"], &[])
        .task("details", "Details and sections", DRAFT, 2, 6, &["framing-plans"], &[]);
    review_and_stamp(
        &mut b,
        &["notes", "framing-plans", "shear-plan", "foundation-plan", "details"],
    );
    b.phase("permit", "Permit")
        .task(
            "issue",
            "Issue for permit",
            OFFICE,
            1,
            1,
            &["stamp"],
            &["Stamped PDFs sent to client", "Transmittal logged", "Design-phase invoice sent"],
        )
        .task("plan-review", "Answer plan review comments", ENG, 3, 2, &["issue"], &[])
        .about("Only if the jurisdiction returns comments; mark done otherwise.");
    construction_questions(
        &mut b,
        &[
            "Truss / I-joist layout and reactions",
            "Beam and LVL substitutions",
            "Holdown and connector substitutions",
            "Returned: reviewed, or revise and resubmit",
        ],
    );
    b.task(
        "footing-obs",
        "Footing / foundation observation (when asked)",
        CS,
        1,
        2,
        &["issue"],
        &["Rebar size and spacing", "Anchor bolts and holdowns placed", "Photos"],
    )
    .task(
        "framing-obs",
        "Framing and shear wall observation (when asked)",
        CS,
        1,
        3,
        &["footing-obs"],
        &[
            "Nailing per schedule",
            "Holdowns and straps installed",
            "Beams and headers per plan",
            "Photos and punch list",
        ],
    )
    .task("final-letter", "Final observation letter", ENG, 1, 1, &["framing-obs"], &[]);
    closeout(&mut b, &["final-letter", "rfis"]);
    b.build()
}

pub fn residential_icf() -> TemplateBody {
    let mut b = Builder::new(
        "Residential ICF",
        "ICF",
        "Insulated concrete form house or basement: ICF walls, lintels, \
         below-grade walls, wood framing above, construction questions and pour observations.",
    );
    intake(
        &mut b,
        "Set design criteria (wind, snow, seismic, soil)",
        &[
            "Ultimate wind speed and exposure",
            "Ground snow load",
            "Seismic design category",
            "Soil bearing and lateral soil pressure",
            "ICF system (block width, web spacing)",
        ],
    );
    b.phase("design", "Engineering design")
        .task(
            "icf-walls",
            "ICF wall design (IRC R608 / ACI 318)",
            ENG,
            3,
            8,
            &["criteria"],
            &[
                "Core thickness",
                "Vertical and horizontal bars",
                "Out-of-plane wind",
                "In-plane shear (bracing)",
            ],
        )
        .task(
            "below-grade",
            "Basement / retaining walls",
            ENG,
            2,
            6,
            &["criteria"],
            &[
                "Run the Retaining wall calculator",
                "Backfill and drainage note",
                "Top restraint: floor in place before backfill",
            ],
        )
        .task("lintels", "Lintels over openings", ENG, 1, 4, &["icf-walls"], &[])
        .task(
            "gravity",
            "Wood framing above: floors, roof, beams",
            ENG,
            2,
            6,
            &["criteria"],
            &[],
        )
        .task(
            "connections",
            "Floor and roof connections to ICF (ledgers, anchors)",
            ENG,
            1,
            3,
            &["icf-walls", "gravity"],
            &["Ledger bolts or hangers", "Sill plate anchors", "Uplift straps"],
        )
        .task("footings", "Footings", ENG, 1, 3, &["icf-walls", "below-grade"], &[]);
    b.phase("drafting", "Drafting")
        .task("notes", "General notes and schedules", DRAFT, 1, 2, &["criteria"], &[])
        .task(
            "wall-elevations",
            "ICF wall elevations and rebar layout",
            DRAFT,
            3,
            10,
            &["icf-walls", "lintels"],
            &[],
        )
        .task("foundation-plan", "Foundation and footing plan", DRAFT, 2, 6, &["footings"], &[])
        .task("framing-plans", "Framing plans", DRAFT, 2, 6, &["gravity"], &[])
        .task("details", "Connection details and sections", DRAFT, 2, 6, &["connections"], &[]);
    review_and_stamp(
        &mut b,
        &["notes", "wall-elevations", "foundation-plan", "framing-plans", "details"],
    );
    b.phase("permit", "Permit")
        .task(
            "issue",
            "Issue for permit",
            OFFICE,
            1,
            1,
            &["stamp"],
            &["Stamped PDFs sent to client", "Transmittal logged", "Design-phase invoice sent"],
        )
        .task("plan-review", "Answer plan review comments", ENG, 3, 2, &["issue"], &[]);
    construction_questions(
        &mut b,
        &[
            "ICF block and bracing system",
            "Rebar shop drawings",
            "Concrete mix",
            "Returned: reviewed, or revise and resubmit",
        ],
    );
    b.task(
        "footing-obs",
        "Footing rebar observation (when asked)",
        CS,
        1,
        2,
        &["issue"],
        &["Dowels at the right spacing", "Footing size", "Photos"],
    )
    .task(
        "wall-obs",
        "ICF wall rebar and bracing check before the pour (when asked)",
        CS,
        1,
        3,
        &["footing-obs"],
        &[
            "Vertical bar spacing and laps",
            "Lintel reinforcement",
            "Bracing and alignment",
            "Embeds, ledgers and sleeves",
        ],
    )
    .task(
        "pour-obs",
        "Pour observation (when asked)",
        CS,
        1,
        3,
        &["wall-obs"],
        &["Lift heights and consolidation", "Blowouts repaired", "Cylinders taken if required"],
    )
    .task("framing-obs", "Framing observation (when asked)", CS, 1, 2, &["pour-obs"], &[])
    .task("final-letter", "Final observation letter", ENG, 1, 1, &["framing-obs"], &[]);
    closeout(&mut b, &["final-letter", "rfis"]);
    b.build()
}

pub fn bth() -> TemplateBody {
    let mut b = Builder::new(
        "BTH",
        "BTH",
        "Below-the-hook lifting device (spreader or lifting beam, lugs, padeyes) \
         to ASME BTH-1, marked and proof tested to ASME B30.20.",
    );
    b.phase("intake", "Intake & setup")
        .task(
            "open-job",
            "Open job, confirm scope and fee",
            OFFICE,
            1,
            1,
            &[],
            &[
                "Signed proposal / agreement",
                "Project code assigned (Project Master)",
                "Project folder created",
            ],
        )
        .task(
            "requirements",
            "Collect lift requirements",
            ENG,
            1,
            2,
            &["open-job"],
            &[
                "Rated load and load geometry",
                "Hook / crane interface",
                "Sling and rigging arrangement",
                "Environment (temperature, outdoors)",
                "Expected number of lifts",
            ],
        )
        .task(
            "category",
            "Set Design Category and Service Class (BTH-1 Ch. 2 & 3)",
            ENG,
            1,
            1,
            &["requirements"],
            &[
                "Design Category A or B",
                "Service Class from load cycles",
                "Design factor Nd",
            ],
        );
    b.phase("design", "Engineering design")
        .task(
            "structure",
            "Lifting beam / spreader design (BTH-1 Ch. 3)",
            ENG,
            3,
            8,
            &["category"],
            &[
                "Member strength and lateral-torsional buckling",
                "Combined stresses",
                "Deflection",
            ],
        )
        .task(
            "lugs",
            "Lugs, pins and padeyes (BTH-1 3-3.3)",
            ENG,
            2,
            6,
            &["category"],
            &[
                "Tension, double plane shear, bearing",
                "Pin diameter and hole clearance",
                "Fatigue for the service class",
            ],
        )
        .task("welds", "Weld design (BTH-1 3-3.4)", ENG, 1, 3, &["structure", "lugs"], &[])
        .task(
            "hardware",
            "Select rigging hardware (shackles, hooks, slings)",
            ENG,
            1,
            1,
            &["lugs"],
            &["Working load limits cover the reactions", "Shackle pin fits the lug hole"],
        );
    b.phase("drafting", "Drafting")
        .task(
            "fab-drawings",
            "Fabrication drawings",
            DRAFT,
            2,
            8,
            &["structure", "welds"],
            &[
                "Material specifications and grades",
                "Weld symbols and NDT callouts",
                "Hole tolerances",
            ],
        )
        .task(
            "marking",
            "Rated load marking / nameplate (ASME B30.20)",
            DRAFT,
            1,
            1,
            &["fab-drawings"],
            &[
                "Rated load",
                "Device weight",
                "Manufacturer and serial number",
                "Design Category and Service Class",
            ],
        );
    b.phase("qa", "Review & stamp")
        .task(
            "check",
            "Independent calculation check",
            ENG,
            1,
            3,
            &["fab-drawings", "hardware"],
            &[],
        )
        .task("revisions", "Drafting revisions", DRAFT, 1, 2, &["check"], &[])
        .task("stamp", "Stamp and sign", ENG, 0, 1, &["revisions", "marking"], &[])
        .stamp();
    b.phase("fab", "Fabrication & testing")
        .task(
            "shop-review",
            "Answer fabricator questions and review shop submittals",
            CS,
            2,
            2,
            &["stamp"],
            &[
                "Fabricator questions answered in writing",
                "Mill certs",
                "Welder qualifications",
                "NDT reports",
            ],
        )
        .task(
            "proof-test",
            "Witness proof load test (125% of rated load)",
            CS,
            1,
            3,
            &["shop-review"],
            &[
                "Test load is 125% of the rated load",
                "Inspect welds and look for deformation after the test",
                "Photos and test record",
            ],
        )
        .task("certificate", "Test certificate and documentation", ENG, 1, 1, &["proof-test"], &[]);
    b.phase("close", "Close")
        .task(
            "deliver",
            "Deliver calcs, drawings and test certificate",
            OFFICE,
            1,
            1,
            &["certificate"],
            &[],
        );
    closeout(&mut b, &["deliver"]);
    b.build()
}

pub fn lift_plan() -> TemplateBody {
    let mut b = Builder::new(
        "Lift Plans",
        "lift plan",
        "Engineered crane lift plan: load and site data, crane capacity, \
         rigging, ground bearing, drawings, and the contractor's questions.",
    );
    b.phase("intake", "Intake & setup")
        .task(
            "open-job",
            "Open job, confirm scope and fee",
            OFFICE,
            1,
            1,
            &[],
            &["Signed proposal / agreement", "Project code assigned", "Lift date confirmed"],
        )
        .task(
            "load-data",
            "Collect load data (weight, CG, dimensions, pick points)",
            ENG,
            1,
            2,
            &["open-job"],
            &[],
        )
        .task(
            "crane-info",
            "Crane and rigging information from the crane company",
            OFFICE,
            1,
            1,
            &["open-job"],
            &["Crane model and configuration", "Load chart", "Outrigger pad / mat sizes"],
        )
        .task(
            "site-visit",
            "Site visit: photos and ground conditions",
            ENG,
            1,
            3,
            &["open-job"],
            &[
                "Crane setup location",
                "Underground utilities and voids",
                "Overhead power lines",
                "Access and swing area",
            ],
        );
    b.phase("engineering", "Engineering")
        .task(
            "capacity",
            "Crane capacity check (% of chart)",
            ENG,
            1,
            3,
            &["load-data", "crane-info"],
            &[
                "Radius and boom length",
                "Gross load incl. rigging and block",
                "Percent of chart (flag above 75%)",
            ],
        )
        .task(
            "rigging",
            "Rigging design (slings, angles, spreader)",
            ENG,
            1,
            3,
            &["load-data"],
            &[],
        )
        .about("If a spreader or lifting beam is needed, start a BTH plan for it.")
        .task(
            "ground",
            "Outrigger / crawler ground bearing (crane pad)",
            ENG,
            1,
            3,
            &["capacity", "site-visit"],
            &[
                "Run the Crane pad calculator",
                "Mat size and bearing against allowable",
                "Voids and utilities under the pads",
            ],
        )
        .task(
            "clearances",
            "Clearances (power lines, structures, swing)",
            ENG,
            1,
            1,
            &["site-visit"],
            &[],
        );
    b.phase("drafting", "Drafting")
        .task(
            "lift-drawings",
            "Lift plan drawings (plan, elevation, radius)",
            DRAFT,
            1,
            4,
            &["capacity", "ground", "clearances"],
            &[],
        )
        .task("rigging-diagram", "Rigging diagram", DRAFT, 1, 2, &["rigging"], &[]);
    b.phase("qa", "Review & stamp")
        .task(
            "eng-review",
            "Engineer review",
            ENG,
            1,
            1,
            &["lift-drawings", "rigging-diagram"],
            &[],
        )
        .task("stamp", "Stamp and issue lift plan", ENG, 0, 1, &["eng-review"], &[])
        .stamp();
    b.phase("field", "Contractor questions and lift day")
        .task(
            "pre-lift",
            "Answer crane and rigging contractor questions",
            CS,
            1,
            1,
            &["stamp"],
            &[
                "Crane or configuration changes checked against the plan",
                "Mat and outrigger changes checked",
                "Written answer sent; plan revised if needed",
            ],
        )
        .about("The crane company or rigger runs the lift; we answer their questions about the plan.")
        .task(
            "lift-obs",
            "Lift-day observation (when asked)",
            CS,
            1,
            4,
            &["pre-lift"],
            &[
                "Setup matches the plan",
                "Mats and outriggers as designed",
                "Wind within limits",
                "Tag lines and exclusion zone",
            ],
        )
        .task("report", "Post-lift report", CS, 1, 1, &["lift-obs"], &[]);
    b.phase("close", "Close");
    closeout(&mut b, &["report"]);
    b.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::{problems, template_span};

    #[test]
    fn every_starter_is_valid() {
        for (key, t) in all() {
            assert_eq!(problems(&t), Vec::<String>::new(), "{key}");
            assert!(t.tasks.len() >= 10, "{key} is thin");
            let span = template_span(&t);
            assert!((5..=60).contains(&span), "{key} spans {span} working days");
        }
    }

    #[test]
    fn starters_cross_departments() {
        for (key, t) in all() {
            let d = t.departments();
            for want in [OFFICE, ENG, DRAFT, CS] {
                assert!(d.iter().any(|x| x == want), "{key} has no {want} task");
            }
        }
    }
}
