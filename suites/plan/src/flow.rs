//! What a workflow step can say beyond "a person does this": when it
//! applies, what proves it done, who must approve it, what repeats, and what
//! happens next (ADR 0131). Pure: the editor previews with the same code the
//! server runs.
//!
//! These are plain values inside a template or a card. They name signals and
//! requests by id (see `ses_ports::evidence`), never another suite's records.

use serde::{Deserialize, Serialize};
use ses_ports::{ProjectBasics, SignalDecl};

use crate::dto::{TemplateBody, TemplateTask};

/// A fact a step waits for: a signal, narrowed by an optional detail
/// ("a document tagged *soils report* is filed").
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Need {
    #[n(0)]
    pub signal: String,
    #[serde(default)]
    #[n(1)]
    pub detail: String,
}

impl Need {
    pub fn new(signal: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { signal: signal.into(), detail: detail.into() }
    }
}

/// An approval stop: nothing after the step starts until someone approves.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Gate {
    /// The engineer's stamp. It can be reassigned but never overridden, and
    /// only the person it is assigned to can approve it.
    #[serde(default)]
    #[n(0)]
    pub stamp: bool,
    /// Key of the step a rejection goes back to; empty means the steps this
    /// one waits on.
    #[serde(default)]
    #[n(1)]
    pub back_to: String,
}

/// What a condition looks at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum Fact {
    #[default]
    #[n(0)]
    Category,
    #[n(1)]
    City,
    #[n(2)]
    State,
    #[n(3)]
    Name,
    #[n(4)]
    Description,
}

impl Fact {
    pub const ALL: [Fact; 5] = [Fact::Category, Fact::State, Fact::City, Fact::Name, Fact::Description];

    pub fn label(self) -> &'static str {
        match self {
            Fact::Category => "project type",
            Fact::City => "city",
            Fact::State => "state",
            Fact::Name => "project name",
            Fact::Description => "project description",
        }
    }

    fn of(self, p: &ProjectBasics) -> &str {
        match self {
            Fact::Category => &p.category,
            Fact::City => &p.city,
            Fact::State => &p.state,
            Fact::Name => &p.name,
            Fact::Description => &p.description,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum Test {
    #[default]
    #[n(0)]
    Is,
    #[n(1)]
    IsNot,
    #[n(2)]
    Contains,
}

impl Test {
    pub const ALL: [Test; 3] = [Test::Is, Test::IsNot, Test::Contains];

    pub fn label(self) -> &'static str {
        match self {
            Test::Is => "is",
            Test::IsNot => "is not",
            Test::Contains => "contains",
        }
    }
}

/// One condition on the project. Compared without case or outer spaces.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Clause {
    #[n(0)]
    pub fact: Fact,
    #[n(1)]
    pub test: Test,
    #[n(2)]
    pub value: String,
}

impl Clause {
    pub fn holds(&self, p: &ProjectBasics) -> bool {
        let have = self.fact.of(p).trim().to_lowercase();
        let want = self.value.trim().to_lowercase();
        match self.test {
            Test::Is => have == want,
            Test::IsNot => have != want,
            Test::Contains => have.contains(&want),
        }
    }

    pub fn words(&self) -> String {
        format!("{} {} {}", self.fact.label(), self.test.label(), self.value.trim())
    }
}

/// How a step sits among the others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum Mode {
    /// After the steps it waits on.
    #[default]
    #[n(0)]
    InOrder,
    /// Whenever it comes up while the job runs (site questions).
    #[n(1)]
    Anytime,
    /// Not on the job until someone adds it, as often as needed (an RFI).
    #[n(2)]
    Optional,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::InOrder, Mode::Anytime, Mode::Optional];

    pub fn label(self) -> &'static str {
        match self {
            Mode::InOrder => "In order",
            Mode::Anytime => "Any time",
            Mode::Optional => "Only when added",
        }
    }
}

/// When a reaction happens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum Moment {
    /// Everything it waits on is finished and approved.
    #[default]
    #[n(0)]
    Ready,
    /// Everything in "done when" is true.
    #[n(1)]
    Proven,
    #[n(2)]
    Done,
}

impl Moment {
    pub const ALL: [Moment; 3] = [Moment::Ready, Moment::Proven, Moment::Done];

    pub fn label(self) -> &'static str {
        match self {
            Moment::Ready => "When it can start",
            Moment::Proven => "When its proof is ready",
            Moment::Done => "When it is done",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Moment::Ready => "ready",
            Moment::Proven => "proven",
            Moment::Done => "done",
        }
    }
}

/// Requests the plan carries out itself; others are asked of their suite.
pub mod asks {
    /// Give the card to its department's lead, if nobody has it.
    pub const ASSIGN: &str = "plan.assign";
    /// Put a reminder on the card and in its person's work list.
    pub const REMIND: &str = "plan.remind";
    /// Mark the card done. Only for a step with proof, never an approval.
    pub const FINISH: &str = "plan.finish";
}

/// "At this moment, ask for this."
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Then {
    #[n(0)]
    pub at: Moment,
    /// A request id: one of [`asks`], or another suite's.
    #[n(1)]
    pub ask: String,
}

/// Everything a step says beyond its name, dates and checklist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(default)]
pub struct StepRule {
    /// All of these prove the step done.
    #[n(0)]
    pub done_when: Vec<Need>,
    #[n(1)]
    pub gate: Option<Gate>,
    /// The step applies only where all of these hold.
    #[n(2)]
    pub when: Vec<Clause>,
    #[n(3)]
    pub mode: Mode,
    /// One card for each item of this signal (each filed shop drawing).
    #[n(4)]
    pub repeat: Option<Need>,
    #[n(5)]
    pub then: Vec<Then>,
}

impl StepRule {
    pub fn applies(&self, p: &ProjectBasics) -> bool {
        self.when.iter().all(|c| c.holds(p))
    }

    /// Laid out with the rest of the template, rather than added later.
    pub fn laid_out(&self) -> bool {
        self.mode != Mode::Optional && self.repeat.is_none()
    }

    /// What is wrong with it, as sentences about the step called `name`.
    pub fn problems(&self, name: &str, step_keys: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(g) = &self.gate {
            if !g.back_to.is_empty() && !step_keys(&g.back_to) {
                out.push(format!("\"{name}\" sends work back to a step that is not in the template."));
            }
            if self.then.iter().any(|t| t.ask == asks::FINISH) {
                out.push(format!("\"{name}\" is an approval, so a person has to give it."));
            }
        }
        if self.then.iter().any(|t| t.ask == asks::FINISH && t.at != Moment::Proven) {
            out.push(format!("\"{name}\" can only finish itself when its proof is ready."));
        }
        if self.then.iter().any(|t| t.at == Moment::Proven) && self.done_when.is_empty() {
            out.push(format!("\"{name}\" reacts to its proof but has no \"done when\"."));
        }
        if self.when.iter().any(|c| c.value.trim().is_empty()) {
            out.push(format!("A condition of \"{name}\" is not filled in."));
        }
        if self.mode == Mode::Optional && self.repeat.is_some() {
            out.push(format!("\"{name}\" is either added by hand or repeated, not both."));
        }
        out
    }
}

/// How a need reads: "a document is filed (soils report)".
pub fn need_words(need: &Need, signals: &[SignalDecl]) -> String {
    let label = signals
        .iter()
        .find(|s| s.id == need.signal)
        .map(|s| s.label.clone())
        .unwrap_or_else(|| need.signal.clone());
    if need.detail.trim().is_empty() {
        label
    } else {
        format!("{label} ({})", need.detail.trim())
    }
}

fn list(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The step as one sentence, the way a person would say it.
pub fn sentence(body: &TemplateBody, t: &TemplateTask, signals: &[SignalDecl]) -> String {
    let rule = &t.rule;
    let mut out = String::new();
    if !rule.when.is_empty() {
        let w: Vec<String> = rule.when.iter().map(Clause::words).collect();
        out.push_str(&format!("If {}, ", list(&w)));
    }
    let before: Vec<String> = t
        .depends_on
        .iter()
        .filter_map(|k| body.tasks.iter().find(|x| x.key == *k))
        .map(|x| x.name.clone())
        .collect();
    match rule.mode {
        Mode::Anytime => out.push_str("any time during the job, "),
        Mode::Optional => out.push_str("when someone adds it, "),
        Mode::InOrder if !before.is_empty() => out.push_str(&format!("after {}, ", list(&before))),
        Mode::InOrder => {}
    }
    if let Some(r) = &rule.repeat {
        out.push_str(&format!("once for each item of \"{}\", ", need_words(r, signals)));
    }
    let who = t.department.trim();
    let verb = match &rule.gate {
        Some(g) if g.stamp => "stamps",
        Some(_) => "approves",
        None => "does",
    };
    out.push_str(&format!("{} {verb} {}", if who.is_empty() { "someone" } else { who }, t.name.trim()));
    if !rule.done_when.is_empty() {
        let n: Vec<String> = rule.done_when.iter().map(|n| need_words(n, signals)).collect();
        out.push_str(&format!(", done when {}", list(&n)));
    }
    out.push('.');
    let mut c = out.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::Phase;

    fn step(key: &str, name: &str, after: &[&str], rule: StepRule) -> TemplateTask {
        TemplateTask {
            key: key.into(),
            name: name.into(),
            phase: "d".into(),
            department: "Engineering".into(),
            days: 1,
            depends_on: after.iter().map(|s| s.to_string()).collect(),
            rule: rule.into(),
            ..TemplateTask::default()
        }
    }

    #[test]
    fn a_step_reads_as_a_sentence() {
        let signals = [SignalDecl::new("analysis.issued", "Analysis", "every calculation is issued")];
        let body = TemplateBody {
            phases: vec![Phase::new("d", "Design")],
            tasks: vec![
                step("a", "gravity design", &[], StepRule::default()),
                step("b", "wall design", &["a"], StepRule {
                    when: vec![Clause { fact: Fact::Category, test: Test::Is, value: "ICF".into() }],
                    done_when: vec![Need::new("analysis.issued", "wall")],
                    ..Default::default()
                }),
            ],
            ..Default::default()
        };
        assert_eq!(
            sentence(&body, &body.tasks[1], &signals),
            "If project type is ICF, after gravity design, Engineering does wall design, \
             done when every calculation is issued (wall)."
        );
    }

    #[test]
    fn conditions_ignore_case_and_all_must_hold() {
        let p = ProjectBasics { category: "Retaining Wall".into(), state: "UT".into(), ..Default::default() };
        let c = |fact, test, value: &str| Clause { fact, test, value: value.into() };
        let rule = |when| StepRule { when, ..Default::default() };
        assert!(rule(vec![]).applies(&p));
        assert!(rule(vec![c(Fact::Category, Test::Contains, "wall"), c(Fact::State, Test::Is, "ut")]).applies(&p));
        assert!(!rule(vec![c(Fact::Category, Test::Contains, "wall"), c(Fact::State, Test::IsNot, "UT")]).applies(&p));
    }

    #[test]
    fn an_approval_cannot_give_itself() {
        let r = StepRule {
            gate: Some(Gate { stamp: true, back_to: "gone".into() }),
            then: vec![Then { at: Moment::Proven, ask: asks::FINISH.into() }],
            ..Default::default()
        };
        assert_eq!(r.problems("Stamp", &|_| false).len(), 3);
    }
}
