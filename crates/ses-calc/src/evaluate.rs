//! Running a page graph (ADR 0105, stage C).
//!
//! Stage A *described* a run: Rust worked every number, and the page said
//! where each came from. Here the page *is* the run. Start from the input
//! values, then work wave by wave: a wave is every compute node whose
//! reads are all known, and nodes in one wave share nothing, so they run
//! side by side on threads (the hyperedges are the parallelism, as aj
//! expected on 12-04).
//!
//! A formula node is evaluated by `ses_formula`. A sealed node runs its
//! **kernel**: the Rust inside the node, looked up by the node's id. A
//! kernel sees only the numbers the node reads (asking for anything else is
//! an error), so the drawn edges are exactly what flows into it. What it
//! uses that is not a number (the entered load list, species and grade) is
//! named on the node (`Compute::uses`).

use std::collections::{BTreeMap, BTreeSet};

use crate::page::{Page, ValueRole};

/// The numbers a kernel may read: only its node's reads.
pub struct Reads<'a> {
    node: &'a str,
    allowed: &'a [String],
    values: &'a BTreeMap<String, f64>,
}

impl Reads<'_> {
    /// The value `id`; an error when the node does not read it.
    pub fn get(&self, id: &str) -> Result<f64, String> {
        if !self.allowed.iter().any(|r| r == id) {
            return Err(format!("{} asked for {id}, which no edge feeds it", self.node));
        }
        self.values
            .get(id)
            .copied()
            .ok_or_else(|| format!("{} reads {id}, which has no value", self.node))
    }

    /// `get`, or `None` when the node does not read `id` (a value the page
    /// shows only in some cases, such as `FbE` when the beam is unbraced).
    pub fn maybe(&self, id: &str) -> Option<f64> {
        self.allowed
            .iter()
            .any(|r| r == id)
            .then(|| self.values.get(id).copied())
            .flatten()
    }
}

/// The Rust inside a sealed node: from its reads, the values it makes, in
/// the order of `Compute::makes`.
pub type Kernel = Box<dyn Fn(&Reads) -> Result<Vec<f64>, String> + Send + Sync>;

/// Kernels by compute node id.
#[derive(Default)]
pub struct Kernels(BTreeMap<String, Kernel>);

impl Kernels {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(
        &mut self,
        node: &str,
        k: impl Fn(&Reads) -> Result<Vec<f64>, String> + Send + Sync + 'static,
    ) -> &mut Self {
        self.0.insert(node.into(), Box::new(k));
        self
    }

    pub fn has(&self, node: &str) -> bool {
        self.0.contains_key(node)
    }
}

/// One page run.
#[derive(Debug, Clone, Default)]
pub struct Run {
    /// Every value worked out, inputs included.
    pub values: BTreeMap<String, f64>,
    /// Compute node ids, wave by wave.
    pub waves: Vec<Vec<String>>,
    /// Node id -> why it could not run. Values downstream are missing.
    pub failed: BTreeMap<String, String>,
}

impl Run {
    pub fn get(&self, id: &str) -> Option<f64> {
        self.values.get(id).copied()
    }
}

/// A value the run worked out differently from the page.
#[derive(Debug, Clone, PartialEq)]
pub struct Differs {
    pub value: String,
    pub page: f64,
    pub run: Option<f64>,
}

/// Relative tolerance of a run against Rust: 0.1 %.
pub const TOLERANCE: f64 = 1e-3;

pub fn close(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if !(a.is_finite() && b.is_finite()) {
        return false;
    }
    (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1e-9)
}

impl Page {
    /// Run the page from its input values, with `changed` input values
    /// put in their place (a what-if). Inputs only: a worked value is
    /// always worked out.
    pub fn run(&self, kernels: &Kernels, changed: &BTreeMap<String, f64>) -> Run {
        let mut run = Run::default();
        for v in &self.values {
            if v.role == ValueRole::Input {
                let x = changed.get(&v.id).copied().unwrap_or(v.value);
                run.values.insert(v.id.clone(), x);
            }
        }
        let mut left: Vec<&crate::page::Compute> = self.computes.iter().collect();
        let mut dead: BTreeSet<String> = BTreeSet::new();
        while !left.is_empty() {
            let (ready, wait): (Vec<_>, Vec<_>) = left.into_iter().partition(|c| {
                c.reads.iter().all(|r| run.values.contains_key(r) || dead.contains(r))
            });
            if ready.is_empty() {
                for c in wait {
                    run.failed
                        .insert(c.id.clone(), "waits on a value nothing makes (a cycle?)".into());
                }
                break;
            }
            left = wait;
            // Nodes fed by a failed node fail too, without running.
            let (runnable, starved): (Vec<_>, Vec<_>) =
                ready.into_iter().partition(|c| c.reads.iter().all(|r| !dead.contains(r)));
            for c in starved {
                run.failed.insert(c.id.clone(), "a value it reads could not be worked out".into());
                dead.extend(c.makes.iter().cloned());
            }
            let values = &run.values;
            let results: Vec<(usize, Result<Vec<f64>, String>)> = if runnable.len() > 1 {
                std::thread::scope(|s| {
                    let hs: Vec<_> = runnable
                        .iter()
                        .enumerate()
                        .map(|(k, c)| s.spawn(move || (k, one(c, kernels, values))))
                        .collect();
                    hs.into_iter().map(|h| h.join().expect("a kernel panicked")).collect()
                })
            } else {
                runnable.iter().enumerate().map(|(k, c)| (k, one(c, kernels, values))).collect()
            };
            let mut wave = Vec::new();
            for (k, res) in results {
                let c = runnable[k];
                wave.push(c.id.clone());
                match res {
                    Ok(xs) if xs.len() == c.makes.len() => {
                        for (m, x) in c.makes.iter().zip(xs) {
                            run.values.insert(m.clone(), x);
                        }
                    }
                    Ok(xs) => {
                        run.failed.insert(
                            c.id.clone(),
                            format!("made {} values, the node says {}", xs.len(), c.makes.len()),
                        );
                        dead.extend(c.makes.iter().cloned());
                    }
                    Err(e) => {
                        run.failed.insert(c.id.clone(), e);
                        dead.extend(c.makes.iter().cloned());
                    }
                }
            }
            wave.sort();
            run.waves.push(wave);
        }
        run
    }

    /// Every worked value the run did not reproduce within [`TOLERANCE`].
    pub fn differs(&self, run: &Run) -> Vec<Differs> {
        self.values
            .iter()
            .filter(|v| v.role != ValueRole::Input)
            .filter_map(|v| {
                let r = run.get(&v.id);
                match r {
                    Some(x) if close(v.value, x) => None,
                    _ => Some(Differs { value: v.id.clone(), page: v.value, run: r }),
                }
            })
            .collect()
    }

    /// Sealed nodes with no kernel: the page cannot run without them.
    pub fn missing_kernels(&self, kernels: &Kernels) -> Vec<String> {
        self.computes
            .iter()
            .filter(|c| c.expr.is_none() && !kernels.has(&c.id))
            .map(|c| c.id.clone())
            .collect()
    }
}

fn one(
    c: &crate::page::Compute,
    kernels: &Kernels,
    values: &BTreeMap<String, f64>,
) -> Result<Vec<f64>, String> {
    if let Some(src) = &c.expr {
        let e = ses_formula::parse(src)?;
        let reads = &c.reads;
        let x = e.eval(&|n: &str| {
            reads.iter().any(|r| r == n).then(|| values.get(n).copied()).flatten()
        })?;
        return Ok(vec![x]);
    }
    let k = kernels
        .0
        .get(&c.id)
        .ok_or_else(|| format!("{} is sealed and has no Rust kernel", c.id))?;
    k(&Reads { node: &c.id, allowed: &c.reads, values })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Compute;

    fn page() -> Page {
        let mut p = Page::new("t");
        p.pod("a", "A");
        p.input("a", "x", "x", "x", 2.0, "")
            .input("a", "y", "y", "y", 3.0, "")
            .worked("a", "s", "s", "sum", 5.0, "")
            .worked("a", "t", "t", "twice", 10.0, "")
            .worked("a", "u", "u", "square", 4.0, "")
            .result("a", "z", "z", "both", 14.0, "");
        p.compute(Compute::formula("sum", "Add", "a", "s", &["x", "y"], "x + y"));
        p.compute(Compute::sealed("twice", "Twice", "a", &["t"], &["s"], "Doubles."));
        p.compute(Compute::formula("sq", "Square", "a", "u", &["x"], "x^2"));
        p.compute(Compute::formula("z", "Add", "a", "z", &["t", "u"], "t + u"));
        p
    }

    fn kernels() -> Kernels {
        let mut k = Kernels::new();
        k.add("twice", |r| Ok(vec![2.0 * r.get("s")?]));
        k
    }

    #[test]
    fn a_page_runs_wave_by_wave() {
        let p = page();
        assert!(p.problems().is_empty(), "{:?}", p.problems());
        let run = p.run(&kernels(), &BTreeMap::new());
        assert!(run.failed.is_empty(), "{:?}", run.failed);
        assert_eq!(run.waves, vec![vec!["sq".to_string(), "sum".into()], vec!["twice".into()], vec!["z".into()]]);
        assert!(p.differs(&run).is_empty());
    }

    #[test]
    fn a_what_if_changes_only_what_is_downstream() {
        let p = page();
        let run = p.run(&kernels(), &[("y".to_string(), 4.0)].into());
        assert_eq!(run.get("u"), Some(4.0));
        assert_eq!(run.get("z"), Some(16.0));
        let d: Vec<_> = p.differs(&run).into_iter().map(|d| d.value).collect();
        assert_eq!(d, ["s", "t", "z"]);
    }

    #[test]
    fn a_kernel_sees_only_its_reads() {
        let p = page();
        let mut k = Kernels::new();
        k.add("twice", |r| Ok(vec![2.0 * r.get("x")?]));
        let run = p.run(&k, &BTreeMap::new());
        assert!(run.failed["twice"].contains("no edge feeds it"));
        assert!(run.failed["z"].contains("could not be worked out"));
        assert_eq!(run.get("u"), Some(4.0));
        assert_eq!(p.missing_kernels(&Kernels::new()), ["twice"]);
    }
}
