//! The learner: tallies per answer label (overall and per group), nearest
//! past cases by brute force, the reader's own guess as a prior, and the
//! rules, pooled into one suggestion with its reasons.
//!
//! How one suggestion is made:
//!
//! 1. **Reader.** The reader's label gets the reader's confidence; "not
//!    there" (the caller's [`Settings::none_label`]) and the other labels
//!    share the rest by how often they were answered.
//! 2. **Tallies.** A naive Bayes score per label: how far each number sits
//!    from that label's usual value (against everything's usual value), and
//!    how much more often each word came with that label than with any.
//!    Each piece is capped at ±4 (natural log) so one odd number cannot
//!    decide, and the sum is divided by √pieces because the pieces are not
//!    independent (a long one is often a thick one too). The group's tally and
//!    the overall tally are mixed by how many lessons the group has.
//! 3. **Nearest.** The closest answered cases (numbers in spreads, words by
//!    overlap); a past case from another group counts as a little farther.
//!    Close past cases answered alike count on their own, however few
//!    lessons there are, and the reader's say shrinks while they do: a
//!    line rejected twice before is rejected again.
//! 4. **Pool.** A weighted product of the three, where the learner's weight
//!    grows with the lessons it has about this kind of guess: with none,
//!    the reader decides; with many, the lessons do, but the reader always
//!    keeps a say. A little of the reader's view is mixed back in (less,
//!    the more lessons), so a dozen lessons never claim 100 %.
//! 5. **Rules.** A label that breaks a rule is multiplied by the rule's
//!    factor, then everything is normalised again.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::case::{Case, Example};
use crate::rules::Rule;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Below this many lessons the learner only applies the rules.
    pub min_lessons: usize,
    /// Lessons about a guess at which the learner counts as much as the
    /// reader.
    pub trust_half: f64,
    /// Lessons in a group at which its own tally counts as much as the
    /// overall one.
    pub group_half: f64,
    /// Past cases to look at.
    pub neighbors: usize,
    /// A past case this close (0 same, 1 nothing alike) counts as "like".
    pub near: f64,
    /// The label a person uses for "not there"; always a choice.
    pub none_label: Option<String>,
    pub max_reasons: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { min_lessons: 10, trust_half: 15.0, group_half: 20.0, neighbors: 5, near: 0.3, none_label: None, max_reasons: 4 }
    }
}

/// Mean and spread, one value at a time (Welford).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Spread {
    n: f64,
    mean: f64,
    m2: f64,
}

impl Spread {
    fn add(&mut self, x: f64) {
        self.n += 1.0;
        let d = x - self.mean;
        self.mean += d / self.n;
        self.m2 += d * (x - self.mean);
    }
    fn var(&self) -> f64 {
        if self.n > 1.0 { self.m2 / (self.n - 1.0) } else { 0.0 }
    }
}

#[derive(Debug, Clone, Default)]
struct Class {
    n: f64,
    numbers: BTreeMap<String, Spread>,
    words: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Default)]
struct Tally {
    n: f64,
    classes: BTreeMap<String, Class>,
    numbers: BTreeMap<String, Spread>,
    words: BTreeMap<String, f64>,
    /// Lessons by the reader's guess.
    guesses: BTreeMap<String, f64>,
}

impl Tally {
    fn add(&mut self, ex: &Example) {
        self.n += 1.0;
        *self.guesses.entry(ex.case.guess.clone()).or_default() += 1.0;
        let c = self.classes.entry(ex.answer.clone()).or_default();
        c.n += 1.0;
        for (name, x) in ex.case.clean_numbers() {
            c.numbers.entry(name.to_string()).or_default().add(x);
            self.numbers.entry(name.to_string()).or_default().add(x);
        }
        for w in ex.case.clean_words() {
            *c.words.entry(w.to_string()).or_default() += 1.0;
            *self.words.entry(w.to_string()).or_default() += 1.0;
        }
    }

    /// A number's spread within a label, pooled over the labels (how much it
    /// varies among things of one kind, not between kinds), with a floor.
    fn within(&self, name: &str) -> Option<f64> {
        let (mut m2, mut dof) = (0.0, 0.0);
        for c in self.classes.values() {
            if let Some(s) = c.numbers.get(name).filter(|s| s.n >= 2.0) {
                m2 += s.m2;
                dof += s.n - 1.0;
            }
        }
        let (gm, gsd) = self.spread(name)?;
        let floor = (0.02 * gm.abs()).max(1e-3);
        Some(if dof >= 2.0 { (m2 / dof).sqrt().max(floor) } else { gsd })
    }

    /// A number's spread overall, with a floor so a constant does not
    /// divide by zero.
    fn spread(&self, name: &str) -> Option<(f64, f64)> {
        let g = self.numbers.get(name).filter(|g| g.n >= 2.0)?;
        let floor = (0.02 * g.mean.abs()).max(1e-3);
        Some((g.mean, g.var().sqrt().max(floor)))
    }
}

/// One piece of evidence for a label.
#[derive(Debug, Clone)]
enum Piece {
    Number { name: String, x: f64, mean: f64, sd: f64, n: f64, score: f64 },
    Word { word: String, with: f64, of: f64, score: f64 },
}

impl Piece {
    fn score(&self) -> f64 {
        match self {
            Piece::Number { score, .. } | Piece::Word { score, .. } => *score,
        }
    }
}

fn ln_normal(x: f64, mean: f64, sd: f64) -> f64 {
    let z = (x - mean) / sd;
    -0.5 * z * z - sd.ln()
}

/// Per label: chance (normalised) and the pieces behind it.
fn evidence(t: &Tally, case: &Case, labels: &[String]) -> Vec<(f64, Vec<Piece>)> {
    let k = 2.0; // pseudo-lessons pulling a label's spread toward the overall one
    let nl = labels.len().max(1) as f64;
    let mut out: Vec<(f64, Vec<Piece>)> = Vec::with_capacity(labels.len());
    let empty = Class::default();
    for label in labels {
        let c = t.classes.get(label).unwrap_or(&empty);
        let mut pieces = Vec::new();
        for (name, x) in case.clean_numbers() {
            let Some((gm, gsd)) = t.spread(name) else { continue };
            let wsd = t.within(name).unwrap_or(gsd);
            let s = c.numbers.get(name).copied().unwrap_or_default();
            let mean = (s.n * s.mean + k * gm) / (s.n + k);
            let var = ((s.m2 + k * wsd * wsd) / (s.n + k)).max(wsd * wsd * 1e-2);
            let score = (ln_normal(x, mean, var.sqrt()) - ln_normal(x, gm, gsd)).clamp(-4.0, 4.0);
            pieces.push(Piece::Number { name: name.to_string(), x, mean: s.mean, sd: var.sqrt(), n: s.n, score });
        }
        for w in case.clean_words() {
            let Some(all) = t.words.get(w).copied() else { continue };
            let with = c.words.get(w).copied().unwrap_or(0.0);
            let p_c = (with + 0.5) / (c.n + 1.0);
            let p_all = (all + 0.5) / (t.n + 1.0);
            let score = (p_c / p_all).ln().clamp(-4.0, 4.0);
            pieces.push(Piece::Word { word: w.to_string(), with, of: c.n, score });
        }
        let prior = ((c.n + 1.0) / (t.n + nl)).ln();
        let tau = (pieces.len().max(1) as f64).sqrt();
        let total = prior + pieces.iter().map(Piece::score).sum::<f64>() / tau;
        out.push((total, pieces));
    }
    let max = out.iter().map(|(s, _)| *s).fold(f64::NEG_INFINITY, f64::max);
    let sum: f64 = out.iter().map(|(s, _)| (s - max).exp()).sum();
    for (s, _) in &mut out {
        *s = (*s - max).exp() / sum;
    }
    out
}

/// A past case that looked like this one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Neighbor {
    pub id: String,
    pub name: String,
    pub answer: String,
    /// 0 the same, 1 nothing alike.
    pub distance: f64,
}

/// The learner's second opinion on one case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub label: String,
    /// 0 to 1.
    pub sure: f64,
    pub runner_up: Option<(String, f64)>,
    /// The learner's label is the reader's.
    pub agrees: bool,
    /// In words, most telling first.
    pub reasons: Vec<String>,
    /// The nearest past case, when one is close.
    pub like: Option<Neighbor>,
    /// Lessons it learnt from in all.
    pub lessons: usize,
    /// How much the lessons counted against the reader, 0 to 1.
    pub weight: f64,
}

/// A small learner built from lessons; rebuild it when the lessons change.
#[derive(Debug, Clone)]
pub struct Model {
    settings: Settings,
    rules: Vec<Rule>,
    all: Tally,
    groups: BTreeMap<String, Tally>,
    memory: Vec<Example>,
    labels: Vec<String>,
}

fn pct(p: f64) -> String {
    format!("{}%", (p * 100.0).round() as i64)
}

/// A number for a person: whole if near whole, else two places at most.
pub fn num(x: f64) -> String {
    if (x - x.round()).abs() < 0.005 {
        format!("{}", x.round() as i64)
    } else {
        let s = format!("{x:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

impl Model {
    /// Learn from these lessons. Their order does not matter.
    pub fn train(mut lessons: Vec<Example>, rules: Vec<Rule>, settings: Settings) -> Self {
        lessons.sort_by(|a, b| a.case.id.cmp(&b.case.id).then(a.answer.cmp(&b.answer)));
        lessons.dedup_by(|a, b| a.case.id == b.case.id);
        let mut all = Tally::default();
        let mut groups: BTreeMap<String, Tally> = BTreeMap::new();
        let mut labels: BTreeSet<String> = BTreeSet::new();
        for ex in &lessons {
            all.add(ex);
            if let Some(g) = &ex.case.group {
                groups.entry(g.clone()).or_default().add(ex);
            }
            labels.insert(ex.answer.clone());
        }
        if let Some(n) = &settings.none_label {
            labels.insert(n.clone());
        }
        Model { settings, rules, all, groups, memory: lessons, labels: labels.into_iter().collect() }
    }

    /// Lessons learnt from.
    pub fn len(&self) -> usize {
        self.memory.len()
    }

    pub fn is_empty(&self) -> bool {
        self.memory.is_empty()
    }

    /// Lessons in one group.
    pub fn group_len(&self, group: &str) -> usize {
        self.groups.get(group).map(|t| t.n as usize).unwrap_or(0)
    }

    /// How often a person answered `answer` when the reader said `guess`,
    /// in a group or overall, most often first.
    pub fn answers(&self, group: Option<&str>) -> Vec<(String, String, usize)> {
        let mut m: BTreeMap<(String, String), usize> = BTreeMap::new();
        for ex in self.memory.iter().filter(|e| group.is_none_or(|g| e.case.group.as_deref() == Some(g))) {
            *m.entry((ex.case.guess.clone(), ex.answer.clone())).or_default() += 1;
        }
        let mut v: Vec<(String, String, usize)> = m.into_iter().map(|((g, a), n)| (g, a, n)).collect();
        v.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
        v
    }

    /// Words that most often came with one answer in a group, with how
    /// often (`with` of the label's lessons) — what an office's own names
    /// mean, read straight off the lessons.
    pub fn telling_words(&self, group: Option<&str>, min: usize) -> Vec<(String, String, usize, usize)> {
        let t = match group {
            Some(g) => match self.groups.get(g) {
                Some(t) => t,
                None => return Vec::new(),
            },
            None => &self.all,
        };
        let mut out = Vec::new();
        for (label, c) in &t.classes {
            for (w, with) in &c.words {
                let all = t.words.get(w).copied().unwrap_or(0.0);
                // Telling: mostly with this label, and seen enough.
                if *with as usize >= min && *with / all >= 0.8 {
                    out.push((w.clone(), label.clone(), *with as usize, all as usize));
                }
            }
        }
        out.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
        out
    }

    fn distance(&self, a: &Case, b: &Case) -> f64 {
        let an = a.clean_numbers();
        let bn = b.clean_numbers();
        let mut names: BTreeSet<&str> = an.iter().map(|(n, _)| *n).collect();
        names.extend(bn.iter().map(|(n, _)| *n));
        let mut dn = 0.0;
        let mut cn = 0.0;
        for name in names {
            let Some((_, sd)) = self.all.spread(name) else { continue };
            let x = an.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
            let y = bn.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
            dn += match (x, y) {
                (Some(x), Some(y)) => ((x - y).abs() / sd).min(3.0) / 3.0,
                _ => 1.0,
            };
            cn += 1.0;
        }
        let aw: BTreeSet<&str> = a.clean_words().into_iter().collect();
        let bw: BTreeSet<&str> = b.clean_words().into_iter().collect();
        let uni = aw.union(&bw).count();
        let mut parts = Vec::new();
        if cn > 0.0 {
            parts.push(dn / cn);
        }
        if uni > 0 {
            parts.push(1.0 - aw.intersection(&bw).count() as f64 / uni as f64);
        }
        let mut d = if parts.is_empty() { 1.0 } else { parts.iter().sum::<f64>() / parts.len() as f64 };
        if a.group.is_some() && b.group.is_some() && a.group != b.group {
            d += 0.1;
        }
        d.min(1.0)
    }

    /// The closest past cases (never the case itself), nearest first.
    pub fn nearest(&self, case: &Case, k: usize) -> Vec<Neighbor> {
        let mut v: Vec<(f64, &Example)> = self.memory.iter().filter(|e| e.case.id != case.id).map(|e| (self.distance(case, &e.case), e)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.case.id.cmp(&b.1.case.id)));
        v.into_iter().take(k).map(|(d, e)| Neighbor { id: e.case.id.clone(), name: e.case.name.clone(), answer: e.answer.clone(), distance: d }).collect()
    }

    /// A second opinion on one case.
    pub fn suggest(&self, case: &Case) -> Suggestion {
        let s = &self.settings;
        let mut labels = self.labels.clone();
        if !labels.contains(&case.guess) {
            labels.push(case.guess.clone());
            labels.sort();
        }
        let n = labels.len();
        let at = |l: &str| labels.iter().position(|x| x == l).unwrap_or(0);
        let floor = 1e-4;

        // 1. The reader.
        let sure = case.guess_sure.clamp(0.02, 0.98);
        let mut reader = vec![0.0; n];
        let freq: Vec<f64> = labels.iter().map(|l| self.all.classes.get(l).map(|c| c.n).unwrap_or(0.0) + 1.0).collect();
        let rest: f64 = labels.iter().zip(&freq).filter(|(l, _)| **l != case.guess).map(|(_, f)| *f).sum();
        for (i, l) in labels.iter().enumerate() {
            reader[i] = if *l == case.guess { sure } else if rest > 0.0 { (1.0 - sure) * freq[i] / rest } else { 0.0 };
        }
        if n == 1 {
            reader[0] = 1.0;
        }

        // 2. The tallies, overall and the group's.
        let learning = self.memory.len() >= s.min_lessons;
        let like_guess = self.all.guesses.get(&case.guess).copied().unwrap_or(0.0);
        let trust = if learning { like_guess / (like_guess + s.trust_half) } else { 0.0 };
        let overall = evidence(&self.all, case, &labels);
        let group = case.group.as_ref().and_then(|g| self.groups.get(g)).map(|t| (t.n / (t.n + s.group_half), evidence(t, case, &labels)));
        let tally: Vec<f64> = (0..n).map(|i| match &group {
            Some((a, g)) => a * g[i].0 + (1.0 - a) * overall[i].0,
            None => overall[i].0,
        }).collect();
        let (from_group, pieces_of) = match &group {
            Some((a, g)) if *a >= 0.5 => (true, g),
            _ => (false, &overall),
        };

        // 3. The nearest past cases.
        let near = if learning { self.nearest(case, s.neighbors) } else { Vec::new() };
        let mut knn = vec![0.1; n];
        for nb in near.iter().filter(|nb| nb.distance <= 2.0 * s.near) {
            if let Some(i) = labels.iter().position(|l| *l == nb.answer) {
                knn[i] += 1.0 / (nb.distance + 0.01);
            }
        }
        let ks: f64 = knn.iter().sum();
        knn.iter_mut().for_each(|p| *p /= ks);
        let close = near.first().map(|nb| (1.0 - nb.distance / s.near).clamp(0.0, 1.0)).unwrap_or(0.0);
        // Past cases that look the same and were answered the same way are
        // the strongest evidence there is ("rejected this very line twice
        // before"), however few lessons there are about the guess.
        let top = (0..n).max_by(|a, b| knn[*a].total_cmp(&knn[*b]).then(b.cmp(a))).unwrap_or(0);
        let alike = near.iter().filter(|nb| nb.distance <= s.near && nb.answer == labels[top]).count() as f64;
        let memory = close * alike / (alike + 0.5);

        // 4. Pool.
        let (wr, wt, wk) = ((1.0 - 0.7 * trust) * (1.0 - 0.5 * memory), trust, memory.max(0.7 * trust * close));
        let mut p: Vec<f64> = (0..n).map(|i| wr * reader[i].max(floor).ln() + wt * tally[i].max(floor).ln() + wk * knn[i].max(floor).ln()).collect();
        let max = p.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        p.iter_mut().for_each(|x| *x = (*x - max).exp());

        // However many lessons agree, a few more could still say otherwise:
        // keep a little of the reader's view (less, the more lessons).
        let eps = 2.0 / (like_guess + 4.0);
        let ps: f64 = p.iter().sum();
        p.iter_mut().zip(&reader).for_each(|(x, r)| *x = (1.0 - eps) * *x / ps + eps * r);

        // 5. Rules.
        let mut broke: Vec<(usize, &Rule)> = Vec::new();
        for (i, l) in labels.iter().enumerate() {
            for r in self.rules.iter().filter(|r| r.broken(l, &case.links)) {
                p[i] *= r.factor.clamp(0.0, 1.0);
                broke.push((i, r));
            }
        }
        let sum: f64 = p.iter().sum();
        if sum > 0.0 {
            p.iter_mut().for_each(|x| *x /= sum);
        }

        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| p[*b].total_cmp(&p[*a]).then(a.cmp(b)));
        let best = order[0];
        let label = labels[best].clone();
        let runner_up = order.get(1).map(|i| (labels[*i].clone(), p[*i]));

        // Reasons, most telling first.
        let mut reasons = Vec::new();
        let gi = at(&case.guess);
        for (i, r) in &broke {
            if *i == gi || *i == best {
                reasons.push(format!("Breaks a rule as {}: {}", labels[*i], r.says));
            }
        }
        let like = near.first().filter(|nb| nb.distance <= s.near).cloned();
        if let Some(nb) = &like {
            reasons.push(format!("Like {}, which was answered {} ({} alike).", nb.name, nb.answer, pct(1.0 - nb.distance)));
        }
        if learning && trust > 0.0 {
            let scope = if from_group { " in this group" } else { "" };
            // Only what really is usual for the label: a number within one
            // spread of its average, a word mostly seen with it.
            let usual = |pc: &&Piece| match pc {
                Piece::Number { x, mean, sd, n, score, .. } => *score >= 0.4 && *n >= 2.0 && (x - mean).abs() <= *sd,
                Piece::Word { score, .. } => *score >= 0.4,
            };
            let mut pieces: Vec<&Piece> = pieces_of[best].1.iter().filter(usual).collect();
            pieces.sort_by(|a, b| b.score().total_cmp(&a.score()));
            for pc in pieces.into_iter().take(3) {
                reasons.push(match pc {
                    Piece::Number { name, x, mean, n, .. } => format!("{name} {} is usual for {label}{scope} (average {} over {}).", num(*x), num(*mean), *n as usize),
                    Piece::Word { word, with, of, .. } => format!("\"{word}\" came with {label}{scope} {} of {} times.", *with as usize, *of as usize),
                });
            }
        }
        if !learning {
            reasons.push(format!("Still learning: {} of {} checked answers needed.", self.memory.len(), s.min_lessons));
        } else if like_guess < 3.0 {
            reasons.push(format!("Few lessons about {} yet ({}).", case.guess, like_guess as usize));
        }
        reasons.truncate(s.max_reasons);

        Suggestion { agrees: label == case.guess, label, sure: p[best], runner_up, reasons, like, lessons: self.memory.len(), weight: trust }
    }
}
