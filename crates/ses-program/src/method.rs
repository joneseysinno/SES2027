//! A program as a calculator.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use ses_calc::evaluate::Kernels;
use ses_calc::page::Page;
use ses_calc::units::{Dim, dim_of};
use ses_calc::work::Work;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};
use ses_check::CalcError;
use ses_formula::units::measure;

use crate::program::{Program, Role};

/// What the id of a program's calculator starts with; its node follows.
pub const ID_PREFIX: &str = "program.";

/// Every kept version of one program. Sheets are made with the last one;
/// the earlier ones read the sheets that were made with them.
///
/// Version `n` of the program is version `n.0.0` of the calculator, so a
/// sheet never moves to a new version by itself: an engineer sees the two
/// answers side by side and accepts.
pub struct ProgramMethod {
    id: String,
    versions: Vec<Arc<Program>>,
}

impl ProgramMethod {
    /// `None` when no version was kept, or more than a version can count.
    pub fn new(id: String, versions: Vec<Arc<Program>>) -> Option<Self> {
        (!versions.is_empty() && versions.len() <= usize::from(u16::MAX)).then_some(ProgramMethod { id, versions })
    }

    pub fn kept(&self) -> usize {
        self.versions.len()
    }

    fn now(&self) -> &Program {
        self.versions.last().expect("made with at least one version")
    }

    fn at(&self, version: u64) -> Option<&Arc<Program>> {
        self.versions.get(usize::try_from(version).ok()?.checked_sub(1)?)
    }
}

/// The dimension a number box needs. Units spelled as pages print them
/// (`kip`, `lb·in`) go by what they measure.
fn dim(unit: &str) -> Dim {
    dim_of(unit).unwrap_or_else(|| {
        let what = measure(unit).map(|u| u.dims.label()).unwrap_or_default();
        match what.as_str() {
            "a length" => Dim::Length,
            "a force" => Dim::Force,
            "a pressure" => Dim::Pressure,
            "a force per length" => Dim::LineLoad,
            "a weight density" => Dim::UnitWeight,
            "an angle" => Dim::Angle,
            "an area" => Dim::Area,
            "a volume" => Dim::SectionModulus,
            "a moment of inertia" => Dim::Inertia,
            "a moment" => Dim::Moment,
            "a stiffness EI" => Dim::Rigidity,
            "a speed" => Dim::Speed,
            "a time" => Dim::Time,
            _ => Dim::Ratio,
        }
    })
}

/// `x` from one unit to another; `None` when they measure different things.
fn convert(x: f64, from: &str, to: &str) -> Option<f64> {
    if from == to {
        return Some(x);
    }
    let (a, b) = (measure(from)?, measure(to)?);
    (a.dims == b.dims).then(|| x * a.si / b.si)
}

impl Method for ProgramMethod {
    fn id(&self) -> &str {
        &self.id
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::new(self.versions.len() as u16, 0, 0)
    }

    fn name(&self) -> &str {
        &self.now().name
    }

    fn description(&self) -> &str {
        &self.now().about
    }

    fn not_for_issue(&self) -> Option<String> {
        Some("This sheet was built in SES and nobody has checked it yet, so it cannot be issued.".into())
    }

    fn blank(&self) -> Value {
        Value::Object(self.now().inputs.iter().map(|i| (i.id.clone(), json!(i.start))).collect())
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        use ses_calc::schema::{Group, InputSpec, Kind, Schema};
        let p = self.now();
        let asked = |g: &str| p.inputs.iter().any(|i| i.group == g);
        Some(Schema {
            groups: p.groups.iter().filter(|g| asked(&g.id)).map(|g| Group::new(&g.id, &g.title)).collect(),
            inputs: p
                .inputs
                .iter()
                .map(|i| {
                    let mut s = InputSpec::new(&format!("/{}", i.id), &i.label, &i.group, Kind::range(dim(&i.unit), &i.unit, i.min, i.max));
                    s.symbol = Some(if i.symbol.trim().is_empty() { i.id.clone() } else { i.symbol.clone() });
                    s.help = (!i.help.trim().is_empty()).then(|| i.help.clone());
                    s
                })
                .collect(),
            ..Default::default()
        })
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let p = self.now();
        let mut numbers = BTreeMap::new();
        for i in &p.inputs {
            let x = inputs.value.get(&i.id).and_then(Value::as_f64).filter(|x| x.is_finite());
            let x = x.ok_or_else(|| CalcError::Invalid(format!("{}: enter a number.", i.label)))?;
            let unit = if i.unit.is_empty() { String::new() } else { format!(" {}", i.unit) };
            if let Some(m) = i.min.filter(|m| x < *m) {
                return Err(CalcError::Invalid(format!("{} must be at least {m}{unit}.", i.label)));
            }
            if let Some(m) = i.max.filter(|m| x > *m) {
                return Err(CalcError::Invalid(format!("{} must be at most {m}{unit}.", i.label)));
            }
            numbers.insert(i.id.clone(), x);
        }
        let page = p.run(&self.id, &numbers).map_err(CalcError::Invalid)?;
        let values: Map<String, Value> = p.steps.iter().filter_map(|s| Some((s.id.clone(), json!(page.get(&s.id)?.value)))).collect();
        let mut checks: Vec<Governing> = p
            .steps
            .iter()
            .filter(|s| s.role == Role::Check)
            .filter_map(|s| {
                let x = page.get(&s.id)?.value;
                Some(Governing::new(&s.label, x, x <= 1.0 + 1e-9))
            })
            .collect();
        checks.sort_by(|a, b| b.ratio.total_cmp(&a.ratio));
        let mut out = Outcome::new(json!({ "program_version": self.versions.len(), "values": values }));
        // A sheet with no check has no pass or fail.
        out.passes = (!checks.is_empty()).then(|| checks.iter().all(|c| c.ok));
        Ok(out.governing(checks))
    }

    /// Inputs keep their numbers by name, converted when the new version
    /// asks in another unit. A new input, or one that now measures something
    /// else, starts as on a new sheet.
    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        let was = self.at(from.major.into()).ok_or_else(|| {
            CalcError::Invalid(format!("Version {} of {} is not there to upgrade from.", from.major, self.name()))
        })?;
        let kept = |i: &crate::InputDef| {
            let old = was.inputs.iter().find(|o| o.id == i.id)?;
            convert(input.get(&i.id)?.as_f64()?, &old.unit, &i.unit)
        };
        Ok(Value::Object(self.now().inputs.iter().map(|i| (i.id.clone(), json!(kept(i).unwrap_or(i.start)))).collect()))
    }

    /// An expression whose input is gone, or whose unit changed, is dropped;
    /// the number it gave stays. `2*9.25` in a box of inches is not the same
    /// in a box of feet.
    fn migrate_exprs(&self, from: MethodVersion, _: &Value, mut exprs: ses_calc::exprs::Exprs) -> ses_calc::exprs::Exprs {
        let Some(was) = self.at(from.major.into()) else { return exprs };
        exprs.retain(|path, _| {
            let id = path.trim_start_matches('/');
            let unit = |p: &Program| p.inputs.iter().find(|i| i.id == id).map(|i| i.unit.clone());
            unit(self.now()).is_some_and(|now| unit(was) == Some(now))
        });
        exprs
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<Page> {
        // The version that made the result, not the one of today.
        let p = self.at(outcome.result.get("program_version")?.as_u64()?)?;
        let values = outcome.result.get("values")?;
        let number = |id: &str| input.get(id).or_else(|| values.get(id)).and_then(Value::as_f64);
        let ids = p.inputs.iter().map(|i| &i.id).chain(p.steps.iter().map(|s| &s.id));
        let numbers = ids.filter_map(|id| Some((id.clone(), number(id)?))).collect();
        Some(p.page(&self.id, &numbers))
    }

    fn kernels(&self, _: &Value, _: &Outcome) -> Option<Kernels> {
        Some(Kernels::new())
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> Work {
        match self.page(input, outcome) {
            Some(page) => Work { steps: page.work_steps(), key: page.key_results(), ..Default::default() },
            None => Work::default(),
        }
    }
}
