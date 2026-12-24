//! Sharing a line's shear among its segments so that every one of them moves
//! the same at the top (SDPWS 4.3.5.5.1). Each segment is a spring: posts and
//! panels give in proportion to its shear, and its hold-down only once the
//! dead load no longer holds the end down.

/// One segment under one load, as a spring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    /// Movement from the posts and the panels, in. per lb of shear.
    pub give: f64,
    /// Movement from the hold-down, in. per lb of pull in it.
    pub turn: f64,
    /// Movement from a slip typed by the engineer, in.
    pub fixed: f64,
    /// Pull in the hold-down: (shear × `height` − `held`) / `arm`, ft and lb·ft.
    pub height: f64,
    pub held: f64,
    pub arm: f64,
}

impl Spring {
    pub fn pull(&self, shear: f64) -> f64 {
        ((shear * self.height - self.held) / self.arm).max(0.0)
    }

    /// Movement at the top under `shear`, in.
    pub fn moves(&self, shear: f64) -> f64 {
        if shear <= 0.0 { 0.0 } else { self.give * shear + self.turn * self.pull(shear) + self.fixed }
    }

    /// The shear that moves the top by `by` in.: `moves` turned around.
    pub fn takes(&self, by: f64) -> f64 {
        let held_down = (by - self.fixed) / self.give;
        let shear = if held_down * self.height <= self.held {
            held_down
        } else {
            (by - self.fixed + self.turn * self.held / self.arm) / (self.give + self.turn * self.height / self.arm)
        };
        shear.max(0.0)
    }
}

/// One wall of a line. It moves by the mean of its springs, each under its
/// own part of the wall's shear: (its weight in the mean, its part, itself).
#[derive(Debug, Clone, PartialEq)]
pub struct Mover(pub Vec<(f64, f64, Spring)>);

impl Mover {
    pub fn one(spring: Spring) -> Self {
        Self(vec![(1.0, 1.0, spring)])
    }

    pub fn moves(&self, shear: f64) -> f64 {
        self.0.iter().map(|(weight, part, s)| weight * s.moves(part * shear)).sum()
    }

    /// The shear that moves the top by `by` in.
    pub fn takes(&self, by: f64) -> f64 {
        if let [(weight, part, s)] = self.0.as_slice() {
            return s.takes(by / weight) / part;
        }
        let mut high = self.0.iter().map(|(weight, part, s)| s.takes(by / weight) / part).fold(f64::INFINITY, f64::min);
        let mut low = 0.0;
        for _ in 0..60 {
            let mid = (low + high) / 2.0;
            if self.moves(mid) < by { low = mid } else { high = mid }
        }
        high
    }
}

/// Each wall's shear when together they carry `total` and move alike, and
/// that movement. The movement is found by halving, since a hold-down that
/// starts to pull makes its wall softer.
pub fn share(springs: &[Mover], total: f64) -> (Vec<f64>, f64) {
    if total <= 0.0 || springs.is_empty() {
        return (vec![0.0; springs.len()], 0.0);
    }
    let sum = |by: f64| springs.iter().map(|s| s.takes(by)).sum::<f64>();
    let (mut low, mut high) = (0.0, springs.iter().map(|s| s.moves(total)).fold(0.0, f64::max));
    for _ in 0..100 {
        let mid = (low + high) / 2.0;
        if sum(mid) < total { low = mid } else { high = mid }
    }
    let mut out: Vec<f64> = springs.iter().map(|s| s.takes(high)).collect();
    // What halving leaves over is in the last digits.
    let k = total / out.iter().sum::<f64>();
    out.iter_mut().for_each(|v| *v *= k);
    (out, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A segment `b` ft wide and 9 ft high: 2x6 double posts, Ga 15 k/in.
    fn segment(b: f64, turn: f64, held: f64) -> Mover {
        let h: f64 = 9.0;
        Mover::one(Spring { give: 8.0 * h.powi(3) / (1.6e6 * 16.5 * b * b) + h / (15_000.0 * b), turn: turn * h / b, fixed: 0.0, height: h, held, arm: b - 0.4 })
    }

    #[test]
    fn twins_share_alike_and_a_wide_one_takes_more_than_its_width() {
        let (v, _) = share(&[segment(4.0, 5e-5, 0.0), segment(4.0, 5e-5, 0.0)], 2000.0);
        assert!((v[0] - 1000.0).abs() < 1e-6 && (v[1] - 1000.0).abs() < 1e-6);
        let list = [segment(4.0, 5e-5, 0.0), segment(8.0, 5e-5, 0.0)];
        let (v, by) = share(&list, 3000.0);
        assert!(v[1] / v[0] > 2.0, "{v:?}");
        for (s, v) in list.iter().zip(&v) {
            assert!((s.moves(*v) - by).abs() < 1e-9);
        }
    }

    #[test]
    fn panels_alone_share_by_width() {
        let only = |b: f64| Mover::one(Spring { give: 9.0 / (15_000.0 * b), turn: 0.0, fixed: 0.0, height: 9.0, held: 0.0, arm: b });
        let (v, _) = share(&[only(3.0), only(9.0)], 1200.0);
        assert!((v[0] - 300.0).abs() < 1e-6 && (v[1] - 900.0).abs() < 1e-6);
    }

    /// Dead load that holds a wide segment down keeps it stiff, so it takes
    /// more; both still move the same.
    #[test]
    fn a_hold_down_softens_only_once_it_pulls() {
        let (free, held) = (segment(4.0, 2e-4, 0.0), segment(4.0, 2e-4, 20_000.0));
        let (v, by) = share(&[free.clone(), held.clone()], 2000.0);
        assert!(v[1] > v[0] && held.0[0].2.pull(v[1]) == 0.0 && free.0[0].2.pull(v[0]) > 0.0);
        assert!((v[0] + v[1] - 2000.0).abs() < 1e-6 && (free.moves(v[0]) - by).abs() < 1e-9 && (held.moves(v[1]) - by).abs() < 1e-9);
    }

    /// A wall that moves by the mean of several piers, beside one that is a
    /// pier itself.
    #[test]
    fn a_mean_of_springs_moves_with_the_rest() {
        let spring = |b, held| segment(b, 1e-4, held).0[0].2;
        let mean = Mover(vec![(0.5, 0.3, spring(3.0, 1000.0)), (0.5, 0.7, spring(7.0, 9000.0))]);
        for v in [10.0, 700.0, 5000.0] {
            assert!((mean.takes(mean.moves(v)) - v).abs() < 1e-6 * v);
        }
        let one = segment(5.0, 1e-4, 500.0);
        let (v, by) = share(&[mean.clone(), one.clone()], 6000.0);
        assert!((v[0] + v[1] - 6000.0).abs() < 1e-6 && (mean.moves(v[0]) - by).abs() < 1e-6 && (one.moves(v[1]) - by).abs() < 1e-6);
    }
}
