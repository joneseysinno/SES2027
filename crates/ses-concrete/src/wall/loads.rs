//! Cantilever shear and moment, and the free body of piers and lintels.
//!
//! Strength-level forces at their own heights, plus an optional seismic
//! weight resultant at the net-wall centroid, are the whole diagram. Rectangular
//! openings cut that diagram into bands. A band with openings shares its
//! shear to the piers in proportion to length. Each pier's end moment is
//! its shear times half the band height, and the rest of the overturning
//! is an axial couple between the pier centroids. The lintel over an
//! opening carries that axial force as shear.

/// A rectangular opening. Origin at the left end and the base, inches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectOpening {
    pub x: f64,
    pub sill: f64,
    pub width: f64,
    pub height: f64,
}

/// Net concrete area (in² of elevation) and its centroid above the base.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetWall {
    pub area: f64,
    pub y_cg: f64,
}

/// The cantilever: each force acts at its own height, and `w_seis` acts at
/// `y_cg`. Forces are pounds, heights inches, y measured from the base.
#[derive(Debug, Clone, PartialEq)]
pub struct Cantilever {
    /// `(force, height)` of each applied lateral force.
    pub forces: Vec<(f64, f64)>,
    pub w_seis: f64,
    pub y_cg: f64,
}

impl Cantilever {
    /// One force `v_top` at `h_load`.
    pub fn single(v_top: f64, h_load: f64, w_seis: f64, y_cg: f64) -> Self {
        Self {
            forces: vec![(v_top, h_load)],
            w_seis,
            y_cg,
        }
    }

    /// Shear and moment at height `y`. A force contributes only below where
    /// it is applied, so the base sees every force plus the seismic weight,
    /// and the base moment sees each force at its own height.
    pub fn at(&self, y: f64) -> (f64, f64) {
        let mut v = 0.0;
        let mut m = 0.0;
        for (force, height) in &self.forces {
            if y < *height - 1e-9 {
                v += force;
            }
            m += force * (height - y).max(0.0);
        }
        if y < self.y_cg - 1e-9 {
            v += self.w_seis;
        }
        m += self.w_seis * (self.y_cg - y).max(0.0);
        (v.abs(), m.abs())
    }
}

/// One pier in an opening band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PierForce {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub v: f64,
    /// End moment, lb-in.
    pub m: f64,
    /// Axial force from the overturning couple, lb. Compression positive
    /// on the pier when the couple compresses the left side of the wall.
    pub axial: f64,
    pub shear_stress: f64,
    pub sigma_max: f64,
    pub sigma_min: f64,
    /// Height / length is at least 2, the shape of a wall pier.
    pub wall_pier: bool,
}

/// The beam of concrete over one opening.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LintelForce {
    pub x0: f64,
    pub width: f64,
    pub head: f64,
    pub depth: f64,
    pub v: f64,
    pub m: f64,
    pub shear_stress: f64,
    /// Extreme-fiber bending stress, psi, as a magnitude.
    pub sigma: f64,
    pub span_over_depth: f64,
    /// Concrete over an opening between piers is a coupling beam.
    pub coupling: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpeningForces {
    pub piers: Vec<PierForce>,
    pub lintels: Vec<LintelForce>,
}

/// Refuse an opening that leaves the wall or overlaps another.
pub fn check_openings(lw: f64, hw: f64, openings: &[RectOpening]) -> Result<(), String> {
    if lw <= 0.0 || hw <= 0.0 {
        return Err("wall length and height must be greater than zero".into());
    }
    for (i, o) in openings.iter().enumerate() {
        if o.width <= 1e-9 || o.height <= 1e-9 {
            return Err(format!("opening {} has no size", i + 1));
        }
        if o.x < -1e-6
            || o.sill < -1e-6
            || o.x + o.width > lw + 1e-6
            || o.sill + o.height > hw + 1e-6
        {
            return Err(format!("opening {} does not lie inside the wall", i + 1));
        }
        for p in openings.iter().take(i) {
            let ox = (o.x + o.width).min(p.x + p.width) - o.x.max(p.x);
            let oy = (o.sill + o.height).min(p.sill + p.height) - o.sill.max(p.sill);
            if ox > 1e-6 && oy > 1e-6 {
                return Err("openings intersect".into());
            }
        }
    }
    Ok(())
}

/// Gross wall minus the openings. Thickness is constant, so the elevation
/// area fixes the weight and the centroid.
pub fn net_wall(lw: f64, hw: f64, openings: &[RectOpening]) -> Result<NetWall, String> {
    check_openings(lw, hw, openings)?;
    let mut area = lw * hw;
    let mut moment = lw * hw * hw / 2.0;
    for o in openings {
        let a = o.width * o.height;
        area -= a;
        moment -= a * (o.sill + o.height / 2.0);
    }
    if area <= 1e-6 {
        return Err("the openings remove the whole wall".into());
    }
    Ok(NetWall {
        area,
        y_cg: moment / area,
    })
}

/// Lowest elevation at which a horizontal cut is solid, if there is one.
pub fn solid_elevation(hw: f64, openings: &[RectOpening]) -> Option<f64> {
    let mut y = 0.0;
    loop {
        let head = openings
            .iter()
            .filter(|o| o.sill <= y + 1e-8 && o.sill + o.height > y + 1e-8)
            .map(|o| o.sill + o.height)
            .fold(None, |acc: Option<f64>, h| {
                Some(acc.map(|a| a.max(h)).unwrap_or(h))
            });
        let Some(head) = head else {
            return Some(y.min(hw));
        };
        if head <= y + 1e-8 || head >= hw - 1e-8 {
            return None;
        }
        y = head;
    }
}

/// Piers and lintels cut from `diagram`, the lintels coupling the piers.
/// `tw` is the wall thickness, inches.
pub fn opening_forces(
    lw: f64,
    tw: f64,
    hw: f64,
    openings: &[RectOpening],
    diagram: &Cantilever,
) -> Result<OpeningForces, String> {
    opening_forces_with(lw, tw, hw, openings, diagram, true)
}

/// Piers and lintels cut from `diagram`.
///
/// `coupled`: the lintels are in the lateral system. Each pier's end moment
/// is its shear times half the band height and the rest of the band's
/// overturning is an axial couple, which the lintels carry as shear.
///
/// Not coupled: the lintels are not counted in the lateral system (a drag
/// link only). Nothing carries vertical shear between piers, so there is no
/// couple: each pier, with the wall above it, is its own cantilever and
/// takes its share (by length, as the shear) of the whole moment at the foot
/// of the band, `M = (ℓi/Σℓ)·M(y0)`. That is V·h for the band plus the
/// moment of the forces above it. The lintels get no lateral force.
pub fn opening_forces_with(
    lw: f64,
    tw: f64,
    hw: f64,
    openings: &[RectOpening],
    diagram: &Cantilever,
    coupled: bool,
) -> Result<OpeningForces, String> {
    check_openings(lw, hw, openings)?;
    if tw <= 0.0 {
        return Err("wall thickness must be greater than zero".into());
    }
    let mut edges = vec![0.0, hw];
    for o in openings {
        edges.push(o.sill.clamp(0.0, hw));
        edges.push((o.sill + o.height).clamp(0.0, hw));
    }
    edges.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    edges.dedup_by(|a, b| (*a - *b).abs() < 1e-6);

    let mut piers = Vec::new();
    let mut lintel_best: Vec<Option<LintelForce>> = openings.iter().map(|_| None).collect();
    for w in edges.windows(2) {
        let (y0, y1) = (w[0], w[1]);
        if y1 - y0 < 1e-6 {
            continue;
        }
        let covering: Vec<&RectOpening> = openings
            .iter()
            .filter(|o| o.sill <= y0 + 1e-6 && o.sill + o.height >= y1 - 1e-6)
            .collect();
        if covering.is_empty() {
            continue;
        }
        let mut gaps: Vec<(f64, f64)> = covering
            .iter()
            .map(|o| (o.x.max(0.0), (o.x + o.width).min(lw)))
            .collect();
        gaps.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut spans = Vec::new();
        let mut cursor = 0.0;
        for (a, b) in gaps {
            if a > cursor + 1e-6 {
                spans.push((cursor, a));
            }
            cursor = cursor.max(b);
        }
        if cursor < lw - 1e-6 {
            spans.push((cursor, lw));
        }
        if spans.is_empty() {
            return Err("an opening removes the whole length of the wall".into());
        }
        let (v_band, m_band) = diagram.at(y0);
        let solid: f64 = spans.iter().map(|(a, b)| b - a).sum();
        let h = y1 - y0;
        let mut band: Vec<PierForce> = spans
            .iter()
            .map(|(a, b)| {
                let length = b - a;
                let v = if solid > 1e-9 {
                    v_band * length / solid
                } else {
                    0.0
                };
                PierForce {
                    x0: *a,
                    x1: *b,
                    y0,
                    y1,
                    v,
                    m: 0.0,
                    axial: 0.0,
                    shear_stress: 0.0,
                    sigma_max: 0.0,
                    sigma_min: 0.0,
                    wall_pier: h / length >= 2.0 - 1e-9,
                }
            })
            .collect();
        if band.len() < 2 {
            if let Some(p) = band.first_mut() {
                p.v = v_band;
                p.m = m_band;
            }
        } else if !coupled {
            for p in &mut band {
                p.m = if solid > 1e-9 { m_band * (p.x1 - p.x0) / solid } else { 0.0 };
            }
        } else {
            let mut m_piers = 0.0;
            for p in &mut band {
                p.m = p.v * h / 2.0;
                m_piers += p.m;
            }
            let m_couple = (m_band - m_piers).max(0.0);
            let sum_l: f64 = band.iter().map(|p| p.x1 - p.x0).sum();
            let x_bar = band
                .iter()
                .map(|p| 0.5 * (p.x0 + p.x1) * (p.x1 - p.x0))
                .sum::<f64>()
                / sum_l;
            let inertia = band
                .iter()
                .map(|p| {
                    let len = p.x1 - p.x0;
                    let x = 0.5 * (p.x0 + p.x1);
                    len * (x - x_bar).powi(2)
                })
                .sum::<f64>();
            let k = if inertia > 1e-6 {
                m_couple / inertia
            } else {
                0.0
            };
            for p in &mut band {
                let len = p.x1 - p.x0;
                let x = 0.5 * (p.x0 + p.x1);
                p.axial = k * (x - x_bar) * len;
            }
        }
        for p in &mut band {
            let len = p.x1 - p.x0;
            let (tau, hi, lo) = fiber(p.v, p.axial, p.m, len, tw);
            p.shear_stress = tau;
            p.sigma_max = hi;
            p.sigma_min = lo;
        }
        for o in &covering {
            let left: f64 = band
                .iter()
                .filter(|p| 0.5 * (p.x0 + p.x1) < o.x + o.width / 2.0)
                .map(|p| p.axial)
                .sum();
            let depth = lintel_depth(o, hw, openings);
            if depth <= 1e-6 {
                continue;
            }
            let v = if coupled { left.abs() } else { 0.0 };
            let m = v * o.width / 2.0;
            let (tau, hi, lo) = fiber(v, 0.0, m, depth, tw);
            let lintel = LintelForce {
                x0: o.x,
                width: o.width,
                head: o.sill + o.height,
                depth,
                v,
                m,
                shear_stress: tau,
                sigma: hi.abs().max(lo.abs()),
                span_over_depth: o.width / depth,
                coupling: coupled,
            };
            if let Some(ix) = openings.iter().position(|p| std::ptr::eq(p, *o)) {
                let slot = &mut lintel_best[ix];
                if slot.as_ref().map(|have| v > have.v).unwrap_or(true) {
                    *slot = Some(lintel);
                }
            }
        }
        piers.extend(band);
    }
    let lintels = lintel_best.into_iter().flatten().collect();
    Ok(OpeningForces { piers, lintels })
}

fn lintel_depth(opening: &RectOpening, hw: f64, openings: &[RectOpening]) -> f64 {
    let head = opening.sill + opening.height;
    let mut top = hw;
    for o in openings {
        if std::ptr::eq(o, opening) {
            continue;
        }
        let overlap = (opening.x + opening.width).min(o.x + o.width) - opening.x.max(o.x);
        if overlap > 1e-6 && o.sill >= head - 1e-6 && o.sill < top {
            top = o.sill;
        }
    }
    (top - head).max(0.0)
}

/// V/(t·L) and P/A ± Mc/I for a rectangle of length `len` and thickness `tw`.
fn fiber(v: f64, axial: f64, m: f64, len: f64, tw: f64) -> (f64, f64, f64) {
    let area = len * tw;
    if area <= 1e-9 || len <= 1e-9 {
        return (0.0, 0.0, 0.0);
    }
    let i = tw * len.powi(3) / 12.0;
    let bend = if i > 1e-9 { m * (len / 2.0) / i } else { 0.0 };
    let p = axial / area;
    (v.abs() / area, p + bend, p - bend)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: f64, expect: f64) {
        let scale = expect.abs().max(1.0);
        assert!((got - expect).abs() <= 1e-6 * scale, "{got} vs {expect}");
    }

    #[test]
    fn point_load_and_seismic_weight_meet_at_the_base() {
        let d = Cantilever::single(80_000.0, 480.0, 12_000.0, 240.0);
        let (v, m) = d.at(0.0);
        close(v, 92_000.0);
        close(m, 80_000.0 * 480.0 + 12_000.0 * 240.0);
        let (v_mid, m_mid) = d.at(240.0);
        close(v_mid, 80_000.0);
        close(m_mid, 80_000.0 * 240.0);
        let (v_top, m_top) = d.at(480.0);
        close(v_top, 0.0);
        close(m_top, 0.0);
    }

    #[test]
    fn uncoupled_piers_are_cantilevers_with_no_couple() {
        // 20 ft wall, 4 ft opening in the middle from 0 to 7 ft, load at 10 ft.
        let d = Cantilever::single(10_000.0, 120.0, 0.0, 60.0);
        let o = RectOpening { x: 96.0, sill: 0.0, width: 48.0, height: 84.0 };
        let cut = opening_forces_with(240.0, 6.0, 120.0, &[o], &d, false).unwrap();
        assert_eq!(cut.piers.len(), 2);
        let m: f64 = cut.piers.iter().map(|p| p.m).sum();
        close(m, 10_000.0 * 120.0);
        for p in &cut.piers {
            close(p.axial, 0.0);
            close(p.v, 5_000.0);
            close(p.m, 5_000.0 * 120.0);
        }
        assert!(cut.lintels.iter().all(|l| l.v == 0.0 && !l.coupling));
        let coupled = opening_forces(240.0, 6.0, 120.0, &[o], &d).unwrap();
        close(coupled.piers[0].m, 5_000.0 * 42.0);
        assert!(coupled.piers[0].axial.abs() > 1.0);
    }

    #[test]
    fn two_forces_add_at_their_own_heights() {
        let d = Cantilever {
            forces: vec![(10_000.0, 480.0), (6_000.0, 240.0)],
            w_seis: 0.0,
            y_cg: 240.0,
        };
        let (v, m) = d.at(0.0);
        close(v, 16_000.0);
        close(m, 10_000.0 * 480.0 + 6_000.0 * 240.0);
        let (v, m) = d.at(300.0);
        close(v, 10_000.0);
        close(m, 10_000.0 * 180.0);
    }

    #[test]
    fn one_opening_splits_shear_and_couples_the_piers() {
        let opening = RectOpening {
            x: 96.0,
            sill: 36.0,
            width: 48.0,
            height: 72.0,
        };
        let d = Cantilever::single(100_000.0, 480.0, 0.0, 240.0);
        let cut = opening_forces(240.0, 12.0, 480.0, &[opening], &d).unwrap();
        assert_eq!(cut.piers.len(), 2);
        assert_eq!(cut.lintels.len(), 1);
        for p in &cut.piers {
            close(p.v, 50_000.0);
            close(p.m, 1_800_000.0);
            close(p.shear_stress, 50_000.0 / (12.0 * 96.0));
            assert!(!p.wall_pier);
        }
        close(cut.piers[0].axial, -283_333.333333);
        close(cut.piers[1].axial, 283_333.333333);
        let lintel = &cut.lintels[0];
        close(lintel.v, 283_333.333333);
        close(lintel.m, 283_333.333333 * 24.0);
        close(lintel.depth, 372.0);
        assert!(lintel.coupling);
        assert!(lintel.span_over_depth < 4.0);
    }

    #[test]
    fn a_tall_narrow_pier_is_named_and_intersections_are_refused() {
        let slot = RectOpening {
            x: 24.0,
            sill: 0.0,
            width: 192.0,
            height: 192.0,
        };
        let d = Cantilever::single(1_000.0, 480.0, 0.0, 240.0);
        let cut = opening_forces(240.0, 12.0, 480.0, &[slot], &d).unwrap();
        assert!(cut.piers.iter().any(|p| p.wall_pier));
        assert!(solid_elevation(480.0, &[slot]).is_some());
        let overlap = RectOpening {
            x: 90.0,
            sill: 30.0,
            width: 20.0,
            height: 20.0,
        };
        let err = check_openings(
            240.0,
            480.0,
            &[
                RectOpening {
                    x: 96.0,
                    sill: 36.0,
                    width: 48.0,
                    height: 72.0,
                },
                overlap,
            ],
        );
        assert!(err.is_err(), "{err:?}");
    }

    #[test]
    fn an_opening_shifts_the_centroid() {
        let solid = net_wall(240.0, 480.0, &[]).unwrap();
        close(solid.y_cg, 240.0);
        let cut = net_wall(
            240.0,
            480.0,
            &[RectOpening {
                x: 96.0,
                sill: 36.0,
                width: 48.0,
                height: 72.0,
            }],
        )
        .unwrap();
        let gross = 240.0 * 480.0;
        let hole = 48.0 * 72.0;
        close(cut.area, gross - hole);
        let moment = gross * 240.0 - hole * (36.0 + 36.0);
        close(cut.y_cg, moment / (gross - hole));
    }
}
