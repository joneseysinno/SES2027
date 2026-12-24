//! What an opening does to the sheathing around it, and the sub-diaphragm
//! that takes it: how far the straps and blocking run past each corner until
//! the shear left is what the sheathing may carry ([`crate::around_opening`]).

use serde::{Deserialize, Serialize};
use ses_check::{CalcError, Check, Step, awc_confirm};

use super::checks::{ChordCheckInput, check_chord_or_collector};
use super::lines::{self, Loads};
use super::statics::Opening;
use crate::around_opening::{across, alike, along, beside, corner, in_line};

/// Less sheathing than this beside or past an opening is not counted on, ft.
pub const LEAST_ROOM_FT: f64 = 1.0;

/// Openings with a side longer than this get ties and blocking under the
/// IBC's rules for conventional framing, ft.
const PRESCRIPTIVE_OVER_FT: f64 = 4.0;

/// How far past the corners the IBC's prescriptive rule runs the ties and
/// blocking, ft: along the length and across the depth, each at least the
/// opening's own size that way (IBC 2024 2308.8.4.1 floors, 2308.11.5.1
/// roofs; 2021 2308.4.4.1 and 2308.7.6.1). None where the opening is too
/// small for it. For conventional light-frame construction only, so it is
/// shown beside the engineered length and never checked.
pub fn prescriptive(length_ft: f64, width_ft: f64) -> Option<[f64; 2]> {
    (length_ft.max(width_ft) > PRESCRIPTIVE_OVER_FT + 1e-9).then_some([length_ft, width_ft])
}

/// One combination on one basis, as the openings see it.
pub(super) struct Case {
    pub name: String,
    pub cd: f64,
    pub allow_plf: f64,
    pub reactions: Vec<f64>,
    pub loads: Loads,
}

/// Past one end of the opening, along the diaphragm's length.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OpeningEnd {
    /// The opening's edge, ft from the left end.
    pub x_ft: f64,
    /// Strap and blocking along the opening's edges, past the corner, ft.
    pub run_ft: f64,
    /// Sheathing there is: to the wall line, the diaphragm's end or half way
    /// to the next opening, ft.
    pub room_ft: f64,
    /// The part of the opening's length this end answers for, ft.
    pub takes_ft: f64,
    /// Force in the strap along the edge at this corner, lb.
    pub strap_lb: f64,
    /// Shear in line with the opening, plf.
    pub shear_plf: f64,
}

/// Beside the opening, across the diaphragm.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OpeningSide {
    /// The opening's edge, ft from the bottom chord.
    pub y_ft: f64,
    /// Strap and blocking across the opening's ends, past the corner, ft.
    pub run_ft: f64,
    pub room_ft: f64,
    /// The part of the opening's width this side answers for, ft.
    pub takes_ft: f64,
    pub strap_lb: f64,
    /// Shear beside the opening, plf.
    pub shear_plf: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OpeningResult {
    /// The combination that works the sheathing hardest.
    pub combo: String,
    /// What the sub-diaphragm's sheathing may carry then, plf.
    pub allow_plf: f64,
    /// Mean and largest shear along the opening were it not there, plf.
    pub mean_plf: f64,
    pub base_plf: f64,
    /// Left and right.
    pub ends: [OpeningEnd; 2],
    /// Toward the bottom chord and toward the top.
    pub sides: [OpeningSide; 2],
    pub beside_plf: f64,
    pub in_line_plf: f64,
    pub corner_plf: f64,
    /// What a strap's row of nails gives the sheathing, plf.
    pub nails_plf: f64,
    /// The worst of the four over what is allowed, at these lengths and at
    /// the best there are.
    pub shear_ratio: f64,
    pub best_ratio: f64,
    /// Length used over the room, or how far the sheathing is over.
    pub ratio: f64,
    /// Largest strap force of every combination and where it is.
    pub strap_lb: f64,
    pub strap_at: String,
    /// Load duration factor it comes with.
    pub strap_cd: f64,
    pub strap: String,
    pub strap_cap_lb: f64,
    pub strap_ratio: f64,
    pub fasteners: String,
    pub block_cap_lb: f64,
    pub block_ratio: f64,
    /// Largest force in the framing around the sub-diaphragm, lb.
    pub border_lb: f64,
    /// Force along the strap at the opening's edge, (x ft, lb), and along
    /// the one across its end, (y ft, lb), at their worst.
    #[serde(skip)]
    pub fall_along: Vec<[f64; 2]>,
    /// The diaphragm's own shear, (x ft, plf), from strap end to strap end
    /// in the same combination.
    #[serde(skip)]
    pub field: Vec<[f64; 2]>,
    #[serde(skip)]
    pub fall_across: Vec<[f64; 2]>,
    /// The end `fall_across` is at.
    #[serde(skip)]
    pub across_end: usize,
}

/// What the openings are worked with.
pub(super) struct Around<'a> {
    pub openings: &'a [Opening],
    pub depth_ft: f64,
    pub length_ft: f64,
    /// Wall lines, sorted.
    pub xs: &'a [f64],
    pub cases: &'a [Case],
    pub cd_short: f64,
    pub g: f64,
    /// Strap by name, or blank.
    pub strap: &'a str,
    pub member: &'a ChordCheckInput<'a>,
    pub sheathing: String,
}

/// The lengths tried.
#[derive(Clone, Copy)]
struct Runs {
    d: [f64; 2],
    s: [f64; 2],
}

/// One opening's room and shares.
struct Site {
    x: [f64; 2],
    y: [f64; 2],
    room_d: [f64; 2],
    room_s: [f64; 2],
    takes_d: [f64; 2],
    takes_s: [f64; 2],
}

/// Shear at mid-section `v` is V over the whole depth, plf.
struct Demand {
    beside: [f64; 2],
    in_line: [f64; 2],
    corner: f64,
    nails: f64,
}

impl Demand {
    fn worst(&self) -> f64 {
        self.beside.iter().chain(&self.in_line).copied().fold(self.corner.max(self.nails), f64::max)
    }
}

fn over(top: f64, bottom: f64) -> f64 {
    if top <= 0.0 || bottom <= 0.0 { 0.0 } else { top / bottom }
}

impl Around<'_> {
    fn site(&self, k: usize) -> Result<Site, CalcError> {
        let o = &self.openings[k];
        let bad = |t: &str| CalcError::Invalid(format!("Opening {}: {t}", k + 1));
        let (x, y) = ([o.x_ft, o.x_ft + o.length_ft], [o.y_ft, o.y_ft + o.width_ft]);
        if y[0] < -1e-9 || y[1] > self.depth_ft + 1e-9 {
            return Err(bad("y and its width must lie within the depth"));
        }
        let left = self.xs.iter().copied().filter(|l| *l <= x[0] + 1e-9).fold(0.0, f64::max);
        let right = self.xs.iter().copied().filter(|l| *l >= x[1] - 1e-9).fold(self.length_ft, f64::min);
        let mut room_d = [x[0] - left, right - x[1]];
        let mut room_s = [y[0], self.depth_ft - y[1]];
        for (n, p) in self.openings.iter().enumerate().filter(|(n, _)| *n != k) {
            let (px, py) = ([p.x_ft, p.x_ft + p.length_ft], [p.y_ft, p.y_ft + p.width_ft]);
            let gap_x = (px[0] - x[1]).max(x[0] - px[1]);
            let gap_y = (py[0] - y[1]).max(y[0] - py[1]);
            if gap_x < -1e-9 && gap_y < -1e-9 {
                return Err(bad(&format!("it overlaps opening {}", n + 1)));
            }
            // Two sub-diaphragms may not lie over each other: they meet half
            // way, in the direction with more between them.
            if gap_x >= gap_y {
                let side = usize::from(px[0] >= x[1] - 1e-9);
                room_d[side] = room_d[side].min(gap_x / 2.0);
            } else {
                let side = usize::from(py[0] >= y[1] - 1e-9);
                room_s[side] = room_s[side].min(gap_y / 2.0);
            }
        }
        for r in room_d.iter_mut().chain(&mut room_s) {
            if *r < LEAST_ROOM_FT {
                *r = 0.0;
            }
        }
        let shared = |room: [f64; 2], size: f64, whole: bool| {
            let sum = room[0] + room[1];
            room.map(|r| if r <= 0.0 { 0.0 } else if whole { size * r / sum } else if room[0] > 0.0 && room[1] > 0.0 { size / 2.0 } else { size })
        };
        if room_d == [0.0, 0.0] {
            return Err(bad("it runs from wall line to wall line, so nothing past its ends can take its shear. Enter the two sides as separate diaphragms."));
        }
        if room_s == [0.0, 0.0] {
            return Err(bad("there is under 1 ft of sheathing beside it on both sides"));
        }
        Ok(Site { x, y, room_d, room_s, takes_d: shared(room_d, o.length_ft, false), takes_s: shared(room_s, o.width_ft, true) })
    }

    /// Shear over the whole depth at `x`, plf.
    fn v(&self, c: &Case, x: f64, left: bool) -> f64 {
        lines::shear_at(self.xs, &c.reactions, &c.loads, x, left) / self.depth_ft
    }

    /// (x, v) at both sides of every break from `a` to `b`: straight between.
    fn along_x(&self, c: &Case, a: f64, b: f64) -> Vec<[f64; 2]> {
        let mut out = vec![[a, self.v(c, a, false)]];
        for x in lines::breakpoints(self.length_ft, self.xs, &c.loads, &[]).into_iter().filter(|x| *x > a + 1e-9 && *x < b - 1e-9) {
            out.push([x, self.v(c, x, true)]);
            out.push([x, self.v(c, x, false)]);
        }
        out.push([b, self.v(c, b, true)]);
        out
    }

    fn mean(&self, c: &Case, s: &Site) -> f64 {
        let p = self.along_x(c, s.x[0], s.x[1]);
        p.windows(2).map(|w| (w[1][0] - w[0][0]) * (w[0][1] + w[1][1]) / 2.0).sum::<f64>() / (s.x[1] - s.x[0])
    }

    fn demand(&self, c: &Case, s: &Site, r: &Runs) -> Demand {
        let m = self.mean(c, s);
        let q = [0, 1].map(|j| over(s.takes_s[j], r.s[j]));
        let p = [0, 1].map(|e| over(s.takes_d[e], r.d[e]));
        let most = |pts: &[[f64; 2]], f: &dyn Fn(f64) -> f64| pts.iter().map(|x| f(x[1]).abs()).fold(0.0, f64::max);
        let hole = self.along_x(c, s.x[0], s.x[1]);
        let mut out = Demand { beside: q.map(|q| most(&hole, &|v| beside(v, q))), in_line: [0.0; 2], corner: 0.0, nails: 0.0 };
        for e in [0, 1] {
            let edge = self.v(c, s.x[e], e == 1);
            if r.d[e] > 0.0 {
                let (a, b) = if e == 0 { (s.x[0] - r.d[0], s.x[0]) } else { (s.x[1], s.x[1] + r.d[1]) };
                let band = self.along_x(c, a, b);
                out.in_line[e] = most(&band, &|v| in_line(v, m, p[e]));
                for q in q {
                    out.corner = out.corner.max(most(&band, &|v| corner(v, m, p[e], q)));
                    out.nails = out.nails.max(over(along(m, s.takes_d[e], q).abs(), r.d[e]));
                }
            }
            for j in [0, 1] {
                out.nails = out.nails.max(over(across(edge, m, p[e], s.takes_s[j]).abs(), r.s[j]));
            }
        }
        out
    }

    /// The worst shear over its allowable, of every combination.
    fn stress(&self, s: &Site, r: &Runs) -> (f64, usize) {
        let mut worst = (0.0, 0);
        for (n, c) in self.cases.iter().enumerate() {
            let x = self.demand(c, s, r).worst();
            let x = if c.allow_plf > 0.0 { x / c.allow_plf } else { f64::MAX };
            if x > worst.0 {
                worst = (x, n);
            }
        }
        worst
    }

    /// The shortest straps that bring the shear down, none shorter than
    /// `ends` (what the strap's own nails take) nor longer than the room.
    /// Both ways grow together, alike in what they add to the shear.
    fn runs(&self, o: &Opening, s: &Site, ends: f64) -> Runs {
        let typed = [o.along_ft, o.across_ft].map(|t| t.filter(|t| *t > 0.0));
        let one = |takes: f64, room: f64, typed: Option<f64>, u: f64| {
            if room <= 0.0 { 0.0 } else { typed.unwrap_or_else(|| ((takes / u).max(ends) * 12.0 - 1e-6).ceil() / 12.0).min(room) }
        };
        let at = |u: f64| Runs {
            d: [0, 1].map(|e| one(s.takes_d[e], s.room_d[e], typed[0], u)),
            s: [0, 1].map(|j| one(s.takes_s[j], s.room_s[j], typed[1], u)),
        };
        let least = [0, 1].iter().flat_map(|k| [over(s.takes_d[*k], s.room_d[*k]), over(s.takes_s[*k], s.room_s[*k])]).filter(|u| *u > 0.0).fold(f64::INFINITY, f64::min);
        // No case needs less than the sheathing's spare at the opening asks.
        let spare = |c: &Case| {
            let m = self.mean(c, s).abs();
            if m > 0.0 { alike(c.allow_plf / m) } else { Some(1e6) }
        };
        let Some(most) = self.cases.iter().map(spare).try_fold(1e6_f64, |a, u| u.map(|u| a.min(u))) else { return at(least) };
        // From the shortest up. Longer is not always better: past the opening
        // the straps run toward the wall line, where the field's own shear
        // grows. Where no length works, the best there is.
        const TRIES: i32 = 200;
        let mut best = (f64::INFINITY, at(least));
        for n in 0..=TRIES {
            let r = at(most.max(least) * (least / most.max(least)).powf(f64::from(n) / f64::from(TRIES)));
            let x = self.stress(s, &r).0;
            if x <= 1.0 {
                return r;
            }
            if x < best.0 - 1e-9 {
                best = (x, r);
            }
        }
        best.1
    }

    /// Force along the strap at the opening's edge, (x, lb).
    fn fall_along(&self, c: &Case, s: &Site, r: &Runs) -> Vec<[f64; 2]> {
        let m = self.mean(c, s);
        let q = over(s.takes_s[0], r.s[0]).max(over(s.takes_s[1], r.s[1]));
        let mut out = Vec::new();
        if r.d[0] > 0.0 {
            out.push([s.x[0] - r.d[0], 0.0]);
        }
        let mut n = along(m, s.takes_d[0], q);
        out.push([s.x[0], n]);
        for w in self.along_x(c, s.x[0], s.x[1]).windows(2) {
            let ([a, va], [b, vb]) = (w[0], w[1]);
            // The force peaks where the shear crosses zero.
            if va * vb < 0.0 {
                let z = (b - a) * va / (va - vb);
                out.push([a + z, n - (1.0 + q) * va * z / 2.0]);
            }
            n -= (1.0 + q) * (va + vb) / 2.0 * (b - a);
            if b > a {
                out.push([b, n]);
            }
        }
        if r.d[1] > 0.0 {
            out.push([s.x[1] + r.d[1], 0.0]);
        }
        out
    }

    /// Force along the strap across end `e`, (y, lb).
    fn fall_across(&self, c: &Case, s: &Site, r: &Runs, e: usize) -> Vec<[f64; 2]> {
        let f = |j: usize| across(self.v(c, s.x[e], e == 1), self.mean(c, s), over(s.takes_d[e], r.d[e]), s.takes_s[j]);
        vec![[s.y[0] - r.s[0], 0.0], [s.y[0], -f(0)], [s.y[1], f(1)], [s.y[1] + r.s[1], 0.0]]
    }

    fn one(&self, k: usize) -> Result<OpeningResult, CalcError> {
        let (o, s) = (&self.openings[k], self.site(k)?);
        let peak = |pts: &[[f64; 2]]| pts.iter().map(|p| p[1].abs()).fold(0.0, f64::max);
        // (force over CD, force, CD, case, where: 0 along, 1 and 2 across).
        let force = |r: &Runs| {
            let mut worst = (0.0_f64, 0.0, self.cd_short, 0, 0);
            for (n, c) in self.cases.iter().enumerate() {
                let all = [self.fall_along(c, &s, r), self.fall_across(c, &s, r, 0), self.fall_across(c, &s, r, 1)];
                for (at, f) in all.iter().map(|p| peak(p)).enumerate() {
                    if f / c.cd > worst.0 {
                        worst = (f / c.cd, f, c.cd, n, at);
                    }
                }
            }
            worst
        };
        // A coil, cut to run past both corners.
        let coils: Vec<_> = ses_hardware::opening_straps(super::joints::dense(self.g)).into_iter().filter(|c| c.coil).collect();
        let name = self.strap.trim();
        let offered: Vec<_> = coils.iter().filter(|c| name.is_empty() || c.model.eq_ignore_ascii_case(name)).collect();
        if offered.is_empty() {
            return Err(CalcError::Invalid(format!("\"{name}\" is not a coil strap SES has values for: {}", coils.iter().map(|c| c.model.as_str()).collect::<Vec<_>>().join(", "))));
        }
        let mut picked = None;
        for c in offered {
            let r = self.runs(o, &s, c.length / 24.0);
            let f = force(&r);
            let cap = c.allowable * (f.2 / self.cd_short).min(1.0);
            let enough = f.1 <= cap;
            picked = Some((c, r, f, cap));
            if enough {
                break;
            }
        }
        let Some((strap, r, (_, f, cd, by, at), cap)) = picked else { return Err(CalcError::Invalid("No strap to use".into())) };

        let ends = strap.length / 24.0;
        let (shear_ratio, worst) = self.stress(&s, &r);
        let best_ratio = self.stress(&s, &self.runs(&Opening { along_ft: None, across_ft: None, ..o.clone() }, &s, ends)).0;
        let used = |run: f64, room: f64| if room > 0.0 { run.max(ends) / room } else { 0.0 };
        let typed = o.along_ft.or(o.across_ft).is_some_and(|t| t > 0.0);
        let short_of = [0, 1].iter().flat_map(|k| [(r.d[*k], s.room_d[*k]), (r.s[*k], s.room_s[*k])]).filter(|x| x.1 > 0.0).map(|x| ends / x.0).fold(0.0, f64::max);
        let ratio = if typed || shear_ratio > 1.0 + 1e-9 {
            shear_ratio.max(if short_of > 1.0 + 1e-9 { short_of } else { 0.0 })
        } else {
            [0, 1].iter().flat_map(|k| [used(r.d[*k], s.room_d[*k]), used(r.s[*k], s.room_s[*k])]).fold(0.0, f64::max)
        };

        let c = &self.cases[worst];
        let (d, m) = (self.demand(c, &s, &r), self.mean(c, &s));
        // Each strap's own largest force, whatever the combination.
        let most = |f: &dyn Fn(&Case) -> f64| self.cases.iter().map(|c| f(c).abs()).fold(0.0, f64::max);
        let q = [0, 1].map(|j| over(s.takes_s[j], r.s[j]));
        let p = [0, 1].map(|e| over(s.takes_d[e], r.d[e]));
        let block = check_chord_or_collector("Blocking", "7", &ChordCheckInput { force_lb: f, cd, ..*self.member });
        let end = if at == 2 { 1 } else if at == 1 { 0 } else { usize::from(r.d[1] > 0.0 && self.v(&self.cases[by], s.x[1], true).abs() > self.v(&self.cases[by], s.x[0], false).abs()) };
        Ok(OpeningResult {
            combo: c.name.clone(),
            allow_plf: c.allow_plf,
            mean_plf: m,
            base_plf: self.along_x(c, s.x[0], s.x[1]).iter().map(|x| x[1].abs()).fold(0.0, f64::max),
            ends: [0, 1].map(|e| OpeningEnd {
                x_ft: s.x[e],
                run_ft: r.d[e],
                room_ft: s.room_d[e],
                takes_ft: s.takes_d[e],
                strap_lb: most(&|c| along(self.mean(c, &s), s.takes_d[e], q[0].max(q[1]))),
                shear_plf: d.in_line[e],
            }),
            sides: [0, 1].map(|j| OpeningSide {
                y_ft: s.y[j],
                run_ft: r.s[j],
                room_ft: s.room_s[j],
                takes_ft: s.takes_s[j],
                strap_lb: most(&|c| [0, 1].map(|e| across(self.v(c, s.x[e], e == 1), self.mean(c, &s), p[e], s.takes_s[j]).abs()).into_iter().fold(0.0, f64::max)),
                shear_plf: if r.s[j] > 0.0 { d.beside[j] } else { 0.0 },
            }),
            beside_plf: d.beside[0].max(d.beside[1]),
            in_line_plf: d.in_line[0].max(d.in_line[1]),
            corner_plf: d.corner,
            nails_plf: d.nails,
            shear_ratio,
            best_ratio,
            ratio,
            strap_lb: f,
            strap_at: match at {
                0 => "along the opening's edges",
                1 => "across its left end",
                _ => "across its right end",
            }
            .into(),
            strap_cd: cd,
            strap: strap.model.clone(),
            strap_cap_lb: cap,
            strap_ratio: if cap > 0.0 { f / cap } else { 0.0 },
            fasteners: strap.fasteners.clone(),
            block_cap_lb: block.capacity_lb,
            block_ratio: block.ratio,
            border_lb: most(&|c| {
                let m = self.mean(c, &s).abs();
                [0, 1].iter().flat_map(|e| [0, 1].map(|j| (q[j] * s.takes_d[*e] * m).max(s.takes_s[j] * p[*e] * m))).fold(0.0, f64::max)
            }),
            fall_along: self.fall_along(&self.cases[by], &s, &r),
            field: self.along_x(&self.cases[by], s.x[0] - r.d[0], s.x[1] + r.d[1]),
            fall_across: self.fall_across(&self.cases[by], &s, &r, end),
            across_end: end,
        })
    }

    /// Every opening with its steps. No load, nothing to say.
    pub fn work(&self) -> Result<(Vec<OpeningResult>, Vec<Step>), CalcError> {
        if self.cases.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let all = (0..self.openings.len()).map(|k| self.one(k)).collect::<Result<Vec<_>, _>>()?;
        let steps = all.iter().enumerate().flat_map(|(k, r)| self.steps(k, r)).collect();
        Ok((all, steps))
    }

    fn steps(&self, k: usize, r: &OpeningResult) -> Vec<Step> {
        let o = &self.openings[k];
        let n = |i: usize| format!("7.{}", 4 * k + i);
        let refs = || vec![awc_confirm("IBC 2024 2305.1.1", "Openings in shear panels"), awc_confirm("ASCE 7-22 12.10.1", "Diaphragm design")];
        let check = |ratio: f64, text: String| Some(Check { ok: ratio <= 1.0 + 1e-9, text, ratio: Some(ratio) });
        let feet = |x: f64| format!("{x:.2} ft");
        let two = |a: String, b: String, sep: &str| [a, b].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(sep);
        let names = [["left", "right"], ["below", "above"]];
        let ends = |f: &dyn Fn(&OpeningEnd, &str) -> String| two(if r.ends[0].room_ft > 0.0 { f(&r.ends[0], names[0][0]) } else { String::new() }, if r.ends[1].room_ft > 0.0 { f(&r.ends[1], names[0][1]) } else { String::new() }, "; ");
        let sides = |f: &dyn Fn(&OpeningSide, &str) -> String| two(if r.sides[0].room_ft > 0.0 { f(&r.sides[0], names[1][0]) } else { String::new() }, if r.sides[1].room_ft > 0.0 { f(&r.sides[1], names[1][1]) } else { String::new() }, "; ");

        let mut idle = Vec::new();
        for (e, name) in r.ends.iter().zip(["left", "right"]) {
            if e.room_ft <= 0.0 {
                idle.push(format!("No sheathing is counted past its {name} end, so the other end takes all of a; the strut at that end is the wall line's drag or the end framing."));
            }
        }
        for (s, name) in r.sides.iter().zip(["below", "above"]) {
            if s.room_ft <= 0.0 {
                idle.push(format!("No strip is counted {name} it, so the other side takes all of b. The chord must run on past the opening."));
            }
        }
        let cure = if r.ratio <= 1.0 + 1e-9 {
            String::new()
        } else if r.best_ratio <= 1.0 + 1e-9 {
            " The lengths typed are too short: leave them blank for the shortest that work.".into()
        } else {
            " No length brings the shear down to what the sheathing may carry; these come nearest: block every panel edge in the sub-diaphragm, nail it closer, or move the opening away from the wall line.".into()
        };
        // The section numbers follow the edition with the rest of the words.
        let rule = match prescriptive(o.length_ft, o.width_ft) {
            Some([a, b]) => format!(
                " For comparison only: IBC 2024 2308.8.4.1 (floors) and 2308.11.5.1 (roofs) would run the ties and blocking at least the opening's own size, {} along the length and {} across the depth. Those sections are for conventional light-frame construction in Seismic Design Categories B to E and openings over 4 ft. This diaphragm is engineered under 2305, so they do not govern it; use them where the building is framed by 2308, or type the longer lengths.",
                feet(a),
                feet(b)
            ),
            None => " IBC 2024 2308.8.4.1 (floors) and 2308.11.5.1 (roofs) ask for ties and blocking only at openings over 4 ft, so there is no prescriptive length to compare.".into(),
        };
        let forces = Step {
            n: n(1),
            title: format!("Strap forces at opening {}", k + 1),
            refs: refs(),
            formula: "Along the edges F = m c a (1 + q); across the ends F = T (v + p m); q = T / s; p = c a / d; T = b h / Σh, h the depth of each strip".into(),
            subst: format!(
                "a = {}; b = {}; mean shear with no opening m = {:.1} plf ({}); {}; {}",
                feet(o.length_ft),
                feet(o.width_ft),
                r.mean_plf,
                r.combo,
                ends(&|e, w| format!("c a {w} = {}", feet(e.takes_ft))),
                sides(&|s, w| format!("T {w} = {}", feet(s.takes_ft))),
            ),
            result: format!("Along the edges: {}. Across the ends: {}", ends(&|e, w| format!("{:.0} lb at the {w} corners", e.strap_lb)), sides(&|s, w| format!("{:.0} lb into the strip {w}", s.strap_lb))),
            check: None,
            note: format!(
                "The largest of every combination at each corner, either direction. The strips beside the opening bend with no moment at mid-opening; what the sheathing cut out would have carried goes through the straps into the sub-diaphragm around it. {}",
                idle.join(" ")
            )
            .trim()
            .to_string(),
        };
        let length = Step {
            n: n(2),
            title: format!("Strap and blocking length at opening {}", k + 1),
            refs: refs(),
            formula: "v1 = v (1 + q); v2 = v + p m; v3 = v − p q m; v4 = F / run; each ≤ va".into(),
            subst: format!(
                "v1 = {:.1} plf; v2 = {:.1} plf; v3 = {:.1} plf; v4 = {:.1} plf; va = {:.1} plf",
                r.beside_plf, r.in_line_plf, r.corner_plf, r.nails_plf, r.allow_plf
            ),
            result: format!(
                "Past each corner, strap and blocking: along the length {}; across the depth {}",
                ends(&|e, w| format!("{} {w} (of {})", feet(e.run_ft), feet(e.room_ft))),
                sides(&|s, w| format!("{} {w} (of {})", feet(s.run_ft), feet(s.room_ft)))
            ),
            check: check(
                r.ratio,
                if r.shear_ratio > 1.0 + 1e-9 || o.along_ft.or(o.across_ft).is_some_and(|t| t > 0.0) { format!("shear {:.2} of allowed = {:.2}", r.shear_ratio, r.ratio) } else { format!("longest run / room = {:.2}", r.ratio) },
            ),
            note: format!(
                "Under {}, the sub-diaphragm nailed {}. v1 is beside the opening, v2 in line with it, v3 at the corners and v4 along the strap's nails; the runs are the shortest that bring all four down to va unless you type longer ones. Past the corner the force falls evenly to zero at the strap's end, as the nails hand it to the sheathing. Blocking runs the strap's whole length, nailed to the sheathing at the boundary spacing. The part between the ends of the straps is the sub-diaphragm: nail all of it as printed here. The framing at its outer edges carries up to {:.0} lb and must run its full width without a break, or be strapped.{cure}{rule}",
                r.combo, self.sheathing, r.border_lb
            ),
        };
        let strap = Step {
            n: n(3),
            title: format!("Corner straps at opening {}", k + 1),
            refs: vec![awc_confirm("NDS 2024 Table 2.3.2", "Load duration factor")],
            formula: "F ≤ strap allowable (maker, 160 column) × CD / 1.6".into(),
            subst: format!("F = {:.0} lb {}; {} = {:.0} lb", r.strap_lb, r.strap_at, r.strap, r.strap_cap_lb),
            result: format!("{} coil at every corner, both ways, {} each end", r.strap, r.fasteners.replace(" nails", "")),
            check: check(r.strap_ratio, format!("{:.0} / {:.0} = {:.2}", r.strap_lb, r.strap_cap_lb, r.strap_ratio)),
            note: "One coil runs the whole length of the opening's edge and past both corners, or laps the header or trimmer there with the end nails. Past the corner, nail every hole into the blocking.".into(),
        };
        let mut block = check_chord_or_collector("Blocking", &n(4), &ChordCheckInput { force_lb: r.strap_lb, cd: r.strap_cd, ..*self.member }).step;
        block.title = format!("Blocking at opening {}", k + 1);
        block.note = format!("Blocks and the framing at the opening's edges, the chord's size at least, push back when the load reverses. Blocks fit tight between joists. {}", block.note).trim().to_string();
        vec![forces, length, strap, block]
    }
}

/// "8d at 6 in., blocked": how the sub-diaphragm is nailed.
pub(super) fn sheathing_words(nail: &str, spacing: &str, blocked: bool) -> String {
    format!("{nail} at {}, {}", spacing, if blocked { "every panel edge blocked" } else { "unblocked" })
}

#[cfg(test)]
mod tests {
    use super::super::{Opening, WindLoad, WoodDiaphragmInput, evaluate};

    /// The 40 x 30 ft example under `w` plf of wind at strength level.
    fn roof(w: f64, openings: Vec<Opening>) -> WoodDiaphragmInput {
        WoodDiaphragmInput {
            wind: vec![WindLoad { p_psf: 0.0, h_ft: 0.0, add_plf: w, from_ft: None, to_ft: None }],
            seismic: Vec::new(),
            openings,
            ..WoodDiaphragmInput::simple_example()
        }
    }

    fn stair() -> Opening {
        Opening { x_ft: 10.0, length_ft: 8.0, width_ft: 10.0, y_ft: 8.0, ..Default::default() }
    }

    /// By hand: 1,000 plf W is 600 ASD, V(x) = 12,000 − 600 x; v = 200 plf at
    /// x = 10, 40 at 18, 120 on the mean. The strips are 8 and 12 ft, so they
    /// answer for 4 and 6 ft of the opening's 10. Straps typed 5 ft along
    /// and 8 ft across: q = 0.5 and 0.75, p = 4 / 5 = 0.8.
    #[test]
    fn by_hand() {
        let r = evaluate(&roof(1000.0, vec![Opening { along_ft: Some(5.0), across_ft: Some(8.0), ..stair() }])).unwrap();
        let o = &r.openings[0];
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} against {b}: {o:?}");
        near(o.mean_plf, 120.0);
        near(o.sides[0].takes_ft, 4.0);
        near(o.sides[1].takes_ft, 6.0);
        // 200 × 1.75 beside; at x = 5, V / W = 300 and 300 + 0.8 × 120.
        near(o.beside_plf, 350.0);
        near(o.in_line_plf, 396.0);
        // Edge strap 120 × 4 × 1.75; across, 6 × (200 + 96).
        near(o.ends[0].strap_lb, 840.0);
        near(o.sides[1].strap_lb, 1776.0);
        near(o.strap_lb, 1776.0);
        // Its nails, 1,776 / 8 ft; the lower one 4 × 296 / 8 is less.
        near(o.nails_plf, 222.0);
        assert_eq!(o.strap_at, "across its left end");
        // 405 plf allowed, 396 the worst.
        near(o.shear_ratio, 396.0 / 405.0);
    }

    /// The prescriptive length is the opening's own size each way, only over
    /// 4 ft, and changes nothing that is checked.
    #[test]
    fn the_prescriptive_length_is_shown_and_not_checked() {
        assert_eq!(super::prescriptive(4.0, 4.0), None);
        assert_eq!(super::prescriptive(3.0, 4.5), Some([3.0, 4.5]));
        let mut i = roof(1000.0, vec![stair()]);
        let note = |i: &WoodDiaphragmInput| {
            let r = evaluate(i).unwrap();
            assert!(r.openings[0].ends[0].run_ft < 8.0, "{:?}", r.openings[0]);
            r.steps.iter().find(|s| s.n == "7.2").unwrap().note.clone()
        };
        let n = note(&i);
        assert!(n.contains("IBC 2024 2308.8.4.1") && n.contains("8.00 ft along the length and 10.00 ft across"), "{n}");
        i.asce7 = "asce-7-16".into();
        let n = note(&i);
        assert!(n.contains("IBC 2021 2308.4.4.1 (floors) and 2308.7.6.1 (roofs)"), "{n}");
    }

    /// Blank: the shortest that works; an inch and a half less both ways is
    /// over.
    #[test]
    fn a_blank_length_is_the_shortest_that_works() {
        let i = roof(1000.0, vec![stair()]);
        let o = evaluate(&i).unwrap().openings.remove(0);
        assert!(o.shear_ratio <= 1.0 && o.shear_ratio > 0.95 && o.ratio <= 1.0, "{o:?}");
        let less = Opening { along_ft: Some(o.ends[0].run_ft - 0.125), across_ft: Some(o.sides[1].run_ft - 0.125), ..stair() };
        let t = evaluate(&roof(1000.0, vec![less])).unwrap().openings.remove(0);
        assert!(t.shear_ratio > 1.0, "{t:?}");
    }

    /// Every cut through the opening carries V, every lengthwise cut in line
    /// with it loses nothing, and each strap ends with no force.
    #[test]
    fn every_cut_balances() {
        let r = evaluate(&roof(1000.0, vec![stair()])).unwrap();
        let o = &r.openings[0];
        let q = |j: usize| o.sides[j].takes_ft / o.sides[j].run_ft;
        // V(10) = 6,000 lb, through strips whose far part still carries 200.
        let strips: f64 = [0, 1].map(|j| 200.0 * (1.0 + q(j)) * o.sides[j].run_ft + 200.0 * (o.sides[j].room_ft - o.sides[j].run_ft)).iter().sum();
        assert!((strips - 6000.0).abs() < 1e-6, "{strips}");
        let added: f64 = o.ends.iter().map(|e| e.takes_ft / e.run_ft * o.mean_plf * e.run_ft).sum();
        assert!((added - o.mean_plf * 8.0).abs() < 1e-6);
        // The jump in force at the two corners of an end is what the strip
        // of roof past it pushes on the opening's width.
        let f = &o.fall_across;
        assert_eq!((f[0][1], f[3][1]), (0.0, 0.0));
        let p = o.ends[0].takes_ft / o.ends[0].run_ft;
        assert!((f[2][1] - f[1][1] - 10.0 * (200.0 + p * o.mean_plf)).abs() < 1e-6, "{f:?}");
        // Along the edge the force changes sign through the opening.
        let g = &o.fall_along;
        assert_eq!((g[0][1], g[g.len() - 1][1]), (0.0, 0.0));
        assert!(g[1][1] > 0.0 && g[g.len() - 2][1] < 0.0 && (g[1][1] + g[g.len() - 2][1]).abs() < 1e-6, "{g:?}");
    }

    #[test]
    fn against_a_wall_line_and_a_chord_the_other_side_takes_it_all() {
        let o = evaluate(&roof(400.0, vec![Opening { x_ft: 0.0, y_ft: 0.0, ..stair() }])).unwrap().openings.remove(0);
        assert_eq!((o.ends[0].run_ft, o.ends[1].takes_ft), (0.0, 8.0));
        assert_eq!((o.sides[0].run_ft, o.sides[1].takes_ft), (0.0, 10.0));
        assert!(o.fall_along.first().unwrap()[1].abs() < 1e-6, "{:?}", o.fall_along);
    }

    #[test]
    fn too_much_shear_fails_at_every_length() {
        let r = evaluate(&roof(1300.0, vec![Opening { x_ft: 4.0, ..stair() }])).unwrap();
        let o = &r.openings[0];
        assert!(!r.passes && o.ratio > 1.0 && o.best_ratio > 1.0, "{o:?}");
        assert!((o.shear_ratio - o.best_ratio).abs() < 1e-9);
    }

    /// Blocking the sub-diaphragm of an unblocked floor shortens the straps.
    #[test]
    fn blocking_the_sub_diaphragm_shortens_the_straps() {
        let run = |block_openings| {
            let i = WoodDiaphragmInput { blocked: false, block_openings, ..roof(600.0, vec![stair()]) };
            evaluate(&i).unwrap().openings.remove(0)
        };
        let (a, b) = (run(false), run(true));
        assert!(b.allow_plf > a.allow_plf && b.ends[0].run_ft < a.ends[0].run_ft, "{a:?} {b:?}");
    }

    #[test]
    fn two_openings_share_the_roof_between_them() {
        let two = |x| roof(300.0, vec![stair(), Opening { x_ft: x, ..stair() }]);
        let r = evaluate(&two(24.0)).unwrap();
        assert_eq!((r.openings[0].ends[1].room_ft, r.openings[1].ends[0].room_ft), (3.0, 3.0));
        assert!(evaluate(&two(15.0)).unwrap_err().to_string().contains("overlaps"));
    }
}
