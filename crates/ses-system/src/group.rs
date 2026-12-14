//! Grouping things that can share one check (ADR 0049).
//!
//! A project can have dozens of things that play the same role and differ
//! only a little: one is 6'-3" long, the next 6'-1", a third 3'-3". Each
//! needs a check, and one check can cover several of them when it is fed
//! the worst number of each input among them (the *envelope*). The rule
//! that decides "alike enough" is this module, and it is data:
//!
//! 1. **Same bucket.** Things only share a check when the method and role
//!    are the same, the kind is the same, and every property the rule does
//!    not ignore is the same text. The caller builds that text, [`Member::bucket`].
//! 2. **Close numbers.** Each input a role is fed with is one number per
//!    thing. A thing may join a group when, for every input, its number is
//!    within the input's [`Tolerance`] of the group's worst number. So no
//!    thing is checked for more than the tolerance above what it needs.
//! 3. **Worst first.** Things are taken worst first, so the first thing in
//!    a group is the one that governs its first input, and the group grows
//!    downward from it. A thing that fits no open group starts one.
//!
//! The envelope is the worst number of each input, and [`Group::governs`]
//! says which thing it came from. When two inputs are governed by two
//! different things, the envelope is a little worse than any one real
//! thing: that is on the safe side, and bounded by the tolerance.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::spec::Worst;

/// How far below the worst number (or above it, for an input whose worst
/// is low) a thing may be and still share the check. The bigger of the two
/// allowances applies: `percent` of the worst number, or `absolute` in the
/// input's own unit. Both zero means "identical numbers only".
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tolerance {
    pub percent: f64,
    #[serde(default)]
    pub absolute: f64,
}

impl Tolerance {
    pub const fn new(percent: f64, absolute: f64) -> Self {
        Self { percent, absolute }
    }

    /// How far from `worst` a number may be.
    pub fn allowance(&self, worst: f64) -> f64 {
        (worst.abs() * self.percent.max(0.0) / 100.0).max(self.absolute.max(0.0))
    }
}

impl Default for Tolerance {
    fn default() -> Self {
        Self::new(10.0, 0.0)
    }
}

/// The rule for one project. Kept on the graph by the calc store; every
/// field has a default, so an empty rule is a working one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupRule {
    /// Every input unless `inputs` names it.
    pub tolerance: Tolerance,
    /// Per input pointer (`/span_ft`).
    #[serde(default)]
    pub inputs: BTreeMap<String, Tolerance>,
    /// Properties that need not match (a mark, a label).
    #[serde(default)]
    pub ignore: BTreeSet<String>,
    /// At most this many things on one check; 0 is no limit.
    #[serde(default)]
    pub most: u32,
}

impl Default for GroupRule {
    fn default() -> Self {
        Self {
            tolerance: Tolerance::default(),
            inputs: BTreeMap::new(),
            ignore: ["mark".to_string(), "name".to_string()].into_iter().collect(),
            most: 0,
        }
    }
}

impl GroupRule {
    pub fn tolerance_of(&self, input: &str) -> Tolerance {
        self.inputs.get(input).copied().unwrap_or(self.tolerance)
    }

    /// The bucket text for a thing: everything that must be equal, in a
    /// stable order. `fixed` is what the caller always compares (method,
    /// role, kind); `props` are the thing's properties, of which the ones
    /// this rule ignores are left out.
    pub fn bucket<'a>(
        &self,
        fixed: &[&str],
        props: impl IntoIterator<Item = (&'a String, &'a String)>,
    ) -> String {
        let mut out = fixed.join("|");
        let mut props: Vec<_> = props
            .into_iter()
            .filter(|(k, _)| !self.ignore.contains(k.as_str()))
            .collect();
        props.sort();
        for (k, v) in props {
            out.push('|');
            out.push_str(k);
            out.push('=');
            out.push_str(v.trim());
        }
        out
    }
}

/// One number a thing feeds its check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Number {
    /// The input it fills (`/span_ft`), or a part of one (`/loads D axial`).
    pub input: String,
    pub value: f64,
    pub worst: Worst,
}

/// A thing that wants a check, as the grouper sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    /// Any id the caller uses; it comes back in [`Group::members`].
    pub id: String,
    /// What must be equal (see [`GroupRule::bucket`]).
    pub bucket: String,
    pub numbers: Vec<Number>,
}

/// Things that share one check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub bucket: String,
    /// Worst first: the first governs the first input.
    pub members: Vec<String>,
    /// The worst number of each input, in the members' input order.
    pub envelope: Vec<Number>,
    /// Which member each input's worst number came from.
    pub governs: BTreeMap<String, String>,
}

/// Worst-first order: by each number in turn, worst first, then by id.
fn order(a: &Member, b: &Member) -> std::cmp::Ordering {
    for (x, y) in a.numbers.iter().zip(&b.numbers) {
        let (p, q) = match x.worst {
            Worst::High => (y.value, x.value),
            Worst::Low => (x.value, y.value),
        };
        match p.partial_cmp(&q) {
            Some(std::cmp::Ordering::Equal) | None => continue,
            Some(o) => return o,
        }
    }
    a.id.cmp(&b.id)
}

/// The envelope of `members`, with who governs each input.
fn envelope(members: &[&Member]) -> (Vec<Number>, BTreeMap<String, String>) {
    let mut env: Vec<Number> = Vec::new();
    let mut governs = BTreeMap::new();
    for m in members {
        for n in &m.numbers {
            match env.iter_mut().find(|e| e.input == n.input) {
                Some(e) => {
                    if n.worst.worse(n.value, e.value) {
                        e.value = n.value;
                        governs.insert(n.input.clone(), m.id.clone());
                    }
                }
                None => {
                    env.push(n.clone());
                    governs.insert(n.input.clone(), m.id.clone());
                }
            }
        }
    }
    (env, governs)
}

/// Every member is within tolerance of the envelope.
fn fits(rule: &GroupRule, members: &[&Member]) -> bool {
    let (env, _) = envelope(members);
    members.iter().all(|m| {
        m.numbers.iter().all(|n| {
            let Some(e) = env.iter().find(|e| e.input == n.input) else {
                return false;
            };
            (e.value - n.value).abs() <= rule.tolerance_of(&n.input).allowance(e.value) + 1e-9
        })
    })
}

/// The shape of a member's numbers: two members only share a check when
/// they are fed the same inputs.
fn shape(m: &Member) -> String {
    let mut out = m.bucket.clone();
    for n in &m.numbers {
        out.push('#');
        out.push_str(&n.input);
    }
    out
}

/// Group `members` by `rule`. Every member is in exactly one group. Groups
/// come out by bucket, then worst first.
pub fn group(rule: &GroupRule, members: &[Member]) -> Vec<Group> {
    let mut buckets: BTreeMap<String, Vec<&Member>> = BTreeMap::new();
    for m in members {
        buckets.entry(shape(m)).or_default().push(m);
    }
    let mut out = Vec::new();
    for (_, mut list) in buckets {
        list.sort_by(|a, b| order(a, b));
        let mut open: Vec<Vec<&Member>> = Vec::new();
        for m in list {
            let mut placed = false;
            for g in open.iter_mut() {
                if rule.most > 0 && g.len() >= rule.most as usize {
                    continue;
                }
                g.push(m);
                if fits(rule, g) {
                    placed = true;
                    break;
                }
                g.pop();
            }
            if !placed {
                open.push(vec![m]);
            }
        }
        for g in open {
            let (env, governs) = envelope(&g);
            out.push(Group {
                bucket: g[0].bucket.clone(),
                members: g.iter().map(|m| m.id.clone()).collect(),
                envelope: env,
                governs,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, nums: &[(&str, f64, Worst)]) -> Member {
        Member {
            id: id.into(),
            bucket: "x".into(),
            numbers: nums
                .iter()
                .map(|(i, v, w)| Number {
                    input: (*i).into(),
                    value: *v,
                    worst: *w,
                })
                .collect(),
        }
    }

    use Worst::{High, Low};

    #[test]
    fn close_numbers_share_and_far_ones_do_not() {
        let rule = GroupRule::default();
        let got = group(
            &rule,
            &[
                m("a", &[("/span", 6.25, High)]),
                m("b", &[("/span", 3.25, High)]),
                m("c", &[("/span", 6.0, High)]),
                m("d", &[("/span", 5.5, High)]),
            ],
        );
        // 10%: 6.25 covers 6.0 (4% less) but not 5.5 (12% less).
        let members: Vec<_> = got.iter().map(|g| g.members.clone()).collect();
        assert_eq!(
            members,
            vec![vec!["a".to_string(), "c".into()], vec!["d".into()], vec!["b".into()]]
        );
        assert_eq!(got[0].envelope[0].value, 6.25);
        assert_eq!(got[0].governs["/span"], "a");
    }

    #[test]
    fn an_absolute_allowance_wins_when_it_is_bigger() {
        let mut rule = GroupRule::default();
        rule.inputs.insert("/span".into(), Tolerance::new(0.0, 1.0));
        let got = group(
            &rule,
            &[m("a", &[("/span", 6.25, High)]), m("d", &[("/span", 5.5, High)])],
        );
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn zero_tolerance_keeps_every_different_number_apart() {
        let mut rule = GroupRule::default();
        rule.tolerance = Tolerance::new(0.0, 0.0);
        let got = group(
            &rule,
            &[
                m("a", &[("/span", 6.0, High)]),
                m("b", &[("/span", 6.0, High)]),
                m("c", &[("/span", 6.1, High)]),
            ],
        );
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].members, vec!["a".to_string(), "b".into()]);
    }

    #[test]
    fn a_low_input_takes_the_smallest_as_worst_and_governors_can_differ() {
        let rule = GroupRule::default();
        let got = group(
            &rule,
            &[
                m("long", &[("/force", 1000.0, High), ("/length", 10.0, Low)]),
                m("short", &[("/force", 950.0, High), ("/length", 9.5, Low)]),
            ],
        );
        assert_eq!(got.len(), 1);
        let env: Vec<_> = got[0].envelope.iter().map(|n| n.value).collect();
        assert_eq!(env, vec![1000.0, 9.5]);
        assert_eq!(got[0].governs["/force"], "long");
        assert_eq!(got[0].governs["/length"], "short");
    }

    #[test]
    fn different_buckets_and_limits_split_groups() {
        let mut rule = GroupRule {
            most: 2,
            ..GroupRule::default()
        };
        let mut other = m("z", &[("/span", 6.0, High)]);
        other.bucket = "y".into();
        let got = group(
            &rule,
            &[
                m("a", &[("/span", 6.0, High)]),
                m("b", &[("/span", 6.0, High)]),
                m("c", &[("/span", 6.0, High)]),
                other.clone(),
            ],
        );
        assert_eq!(got.len(), 3, "two of x, one of x, one of y");
        rule.most = 0;
        assert_eq!(group(&rule, &[m("a", &[("/span", 6.0, High)]), other]).len(), 2);
    }

    #[test]
    fn the_bucket_leaves_out_ignored_properties() {
        let rule = GroupRule::default();
        let a: BTreeMap<String, String> = [("mark", "H1"), ("grade", "No.2")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let b: BTreeMap<String, String> = [("mark", "H7"), ("grade", "No.2 ")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert_eq!(rule.bucket(&["m", "r"], &a), rule.bucket(&["m", "r"], &b));
    }
}
