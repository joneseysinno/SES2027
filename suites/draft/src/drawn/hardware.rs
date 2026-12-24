//! Where a detail's holdowns or straps sit on its wall (ADR 0135), worked
//! out from the wall, what is under it and the product picked from the
//! maker's table. They go where the wall's shear wall check holds it down
//! (ADR 0162), or at its two ends. Inches in the wall's own frame: x along it, y across, z up from its bottom. Nothing here is saved.

use ses_hardware::{Make, Product, Site, Table};

/// What is under the wall, as a box in the wall's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Under {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub made: Material,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Material {
    /// A wood wall with this much top plate.
    Wood { plates: f64 },
    /// A floor: nothing to nail to, but in the way of a strap.
    Floor,
    /// Concrete behind this much foam on each face.
    Concrete { foam: f64 },
}

/// The wall a detail is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Wall {
    pub size: [f64; 3],
    /// Its studs' depth and its sole plate's thickness.
    pub stud: f64,
    pub plate: f64,
}

/// One end of a length of wall that is held down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Inches from the wall's start.
    pub x: f64,
    /// The length ends here, so its end post is on the start's side of `x`.
    pub ends: bool,
}

/// The two ends of a wall this long.
pub fn both_ends(long: f64) -> [Spot; 2] {
    [Spot { x: 0.0, ends: false }, Spot { x: long, ends: true }]
}

/// One solid piece in the wall's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Plate { lo: [f64; 3], hi: [f64; 3] },
    /// A rod straight up from `at`.
    Rod { at: [f64; 3], radius: f64, height: f64 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laid {
    pub steel: Vec<Part>,
    /// The rest of each end post past the wall's own end stud.
    pub posts: Vec<Part>,
    /// The longest of the clear spans where they sit.
    pub clear: Option<f64>,
    /// What does not fit, in words.
    pub wrong: Vec<String>,
}

/// How far under a wall its concrete or lower wall may be: a deep floor.
const REACH: f64 = 36.0;
/// How far out of line two faces may be for a flat strap.
const FLUSH: f64 = 0.25;
/// The anchor bolt is drawn this far into the concrete. Its embedment is
/// the engineer's; nothing here sizes it.
pub const ANCHOR_DRAWN: f64 = 8.0;
const END_STUD: f64 = 1.5;

/// Base metal thickness, for drawing only.
fn sheet(gauge: u32) -> f64 {
    match gauge {
        ..=7 => 0.18,
        8..=10 => 0.14,
        11..=12 => 0.10,
        13..=14 => 0.07,
        _ => 0.06,
    }
}

pub(crate) fn say(v: f64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(ses_units::Length::from_in_f64(v))
}

/// Where a spot is, as a person would say it.
pub fn place_name(s: Spot, long: f64) -> String {
    if s.x < 0.5 {
        "the wall's start".into()
    } else if s.x > long - 0.5 {
        "the wall's end".into()
    } else {
        format!("{} from the wall's start", say(s.x))
    }
}

/// Lay `product` at each of `spots`, in order along `wall`.
pub fn lay(product: &Product, site: &Site, wall: &Wall, under: &[Under], spots: &[Spot]) -> Laid {
    let mut out = Laid::default();
    let long = wall.size[0];
    let base = match product.make {
        Make::Holdown { base, .. } => base,
        _ => 0.0,
    };
    for w in spots.windows(2).filter(|w| !w[0].ends && w[1].ends) {
        let piece = w[1].x - w[0].x;
        if piece < 2.0 * (site.post + base) {
            let what = if spots.len() > 2 { format!("The length of wall at {}", place_name(w[0], long)) } else { "The wall".into() };
            out.wrong.push(format!("{what} is {} long: too short for one at each end", say(piece)));
        }
    }
    if !out.wrong.is_empty() {
        return out;
    }
    let mut wrong: Vec<(String, String)> = Vec::new();
    for s in spots {
        // Along the wall from this edge, into the length it holds.
        let x = |a: f64, b: f64| if s.ends { (s.x - b, s.x - a) } else { (s.x + a, s.x + b) };
        // The wall is drawn with a stud at each end; at an opening the whole
        // post is drawn.
        let stud = if s.x < 0.5 || s.x > long - 0.5 { END_STUD } else { 0.0 };
        if site.post > stud {
            let (a, b) = x(stud, site.post);
            out.posts.push(Part::Plate { lo: [a, 0.0, wall.plate], hi: [b, wall.stud, wall.size[2] - 2.0 * wall.plate] });
        }
        if let Err(why) = one(product, site, wall, under, &x, &mut out) {
            wrong.push((place_name(*s, long), why));
        }
    }
    match wrong.as_slice() {
        [(_, why), rest @ ..] if !rest.is_empty() && wrong.len() == spots.len() && rest.iter().all(|(_, w)| w == why) => {
            out.wrong.push(format!("{}: {why}", if spots.len() == 2 { "At both ends" } else { "Everywhere it goes" }));
        }
        _ => out.wrong.extend(wrong.iter().map(|(at, why)| format!("At {at}: {why}"))),
    }
    out
}

fn one(product: &Product, site: &Site, wall: &Wall, under: &[Under], x: &dyn Fn(f64, f64) -> (f64, f64), out: &mut Laid) -> Result<(), String> {
    let t = sheet(product.gauge);
    let mid = (site.post / 2.0).max(product.width / 2.0);
    if let Make::Holdown { height, base, centerline, anchor, .. } = product.make {
        let across = ((wall.stud - product.width) / 2.0, (wall.stud + product.width) / 2.0);
        let mut plate = |(a, b): (f64, f64), z0: f64, z1: f64| {
            out.steel.push(Part::Plate { lo: [a, across.0, z0], hi: [b, across.1, z1] });
        };
        let seat = wall.plate;
        plate(x(site.post, site.post + t), seat, seat + height);
        plate(x(site.post, site.post + base), seat, seat + 0.25);
        let (c, _) = x(site.post + centerline, site.post + centerline);
        out.steel.push(Part::Rod { at: [c, wall.stud / 2.0, -ANCHOR_DRAWN], radius: anchor / 2.0, height: ANCHOR_DRAWN + seat + 1.5 });
        return Ok(());
    }
    // The strap lies on the wall's outside, over its end post.
    let (a, b) = x(mid - product.width / 2.0, mid + product.width / 2.0);
    let wood = product.table == Table::FloorStrap;
    let below = under
        .iter()
        .filter(|u| match u.made {
            Material::Wood { .. } => wood,
            Material::Concrete { .. } => !wood,
            Material::Floor => false,
        })
        .filter(|u| u.lo[0] <= a + 0.1 && u.hi[0] >= b - 0.1 && u.lo[1] < wall.size[1] && u.hi[1] > 0.0)
        .filter(|u| u.hi[2] <= 0.1 && u.hi[2] >= -REACH)
        .max_by(|p, q| p.hi[2].total_cmp(&q.hi[2]))
        .ok_or_else(|| if wood { "there is no wood wall below for the strap to reach".to_string() } else { "there is no concrete below to cast the strap into".to_string() })?;
    let gap = (-below.hi[2]).max(0.0);
    // The side of the wall that lines up best with what is below.
    let foam = match below.made {
        Material::Concrete { foam } => foam,
        _ => 0.0,
    };
    let front = (below.lo[1] + foam).abs();
    let back = (below.hi[1] - foam - wall.size[1]).abs();
    // A strap down the outside passes the floor's edge; on a side where the
    // floor runs on it would have to go through it.
    let floors = || under.iter().filter(|u| u.made == Material::Floor && u.lo[0] < b && u.hi[0] > a && u.lo[2] < -0.1 && u.hi[2] > below.hi[2] + 0.1);
    let clear_front = floors().all(|u| u.lo[1] >= -FLUSH);
    let clear_back = floors().all(|u| u.hi[1] <= wall.size[1] + FLUSH);
    let (off, on_front) = match (clear_front, clear_back) {
        (false, false) => return Err("the floor runs past the wall on both sides, so a strap cannot pass outside it".into()),
        (true, false) => (front, true),
        (false, true) => (back, false),
        (true, true) => (front.min(back), front + 1e-6 < back),
    };
    let (y0, y1) = if on_front { (-t, 0.0) } else { (wall.size[1], wall.size[1] + t) };
    let (z0, z1) = match (&product.make, below.made) {
        (Make::Cast { above, embed, .. }, _) => {
            if product.table == Table::RimStrap {
                let clear = gap + wall.plate;
                out.clear = Some(out.clear.unwrap_or(0.0).max(clear));
            } else if gap > 0.1 {
                return Err(format!("the concrete is {} below the wall; use a rim joist (RJ) strap", say(gap)));
            }
            let deep = below.hi[2] - below.lo[2];
            if deep + 1e-6 < *embed {
                return Err(format!("{} is cast {} deep and the concrete is {} deep", product.model, say(*embed), say(deep)));
            }
            let thick = below.hi[1] - below.lo[1] - 2.0 * foam;
            if thick + 1e-6 < site.stem {
                return Err(format!("the concrete is {} thick and the detail says {}", say(thick), say(site.stem)));
            }
            (-gap - embed, -gap + above)
        }
        (make, Material::Wood { plates }) => {
            let clear = gap + wall.plate + plates;
            out.clear = Some(out.clear.unwrap_or(0.0).max(clear));
            let long = match make {
                Make::Strap { length, .. } => *length,
                _ => product.rate(&Site { clear: Some(clear), ..site.clone() })?.length.unwrap_or(clear),
            };
            let middle = (wall.plate - gap - plates) / 2.0;
            (middle - long / 2.0, middle + long / 2.0)
        }
        _ => return Err("nothing below takes it".into()),
    };
    if off > FLUSH {
        return Err(format!("the wall's face is {} out of line with {} below; the strap must lie flat", say(off), if wood { "the wall" } else { "the concrete" }));
    }
    out.steel.push(Part::Plate { lo: [a, y0, z0], hi: [b, y1, z1] });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALL: Wall = Wall { size: [96.0, 5.9375, 109.125], stud: 5.5, plate: 1.5 };

    fn under(z: [f64; 2], y: [f64; 2], made: Material) -> Under {
        Under { lo: [-5.0, y[0], z[0]], hi: [120.0, y[1], z[1]], made }
    }

    fn put(model: &str, site: &Site, u: &[Under]) -> Laid {
        lay(ses_hardware::find(model).unwrap(), site, &WALL, u, &both_ends(WALL.size[0]))
    }

    #[test]
    fn each_length_beside_an_opening_is_held_where_the_check_says() {
        let at = |x: f64, ends: bool| Spot { x, ends };
        let hdu5 = ses_hardware::find("HDU5").unwrap();
        let l = lay(hdu5, &Site::default(), &WALL, &[], &[at(0.0, false), at(36.0, true), at(60.0, false), at(96.0, true)]);
        assert!(l.wrong.is_empty() && l.posts.len() == 4 && l.steel.len() == 12, "{:?}", l.wrong);
        // Each post is in its length of wall, not in the opening.
        let along: Vec<[f64; 2]> = l.posts.iter().map(|p| match p { Part::Plate { lo, hi } => [lo[0], hi[0]], _ => panic!() }).collect();
        assert_eq!(along, [[1.5, 3.0], [33.0, 36.0], [60.0, 63.0], [93.0, 94.5]]);
        // One place alone, and a length too short for its two.
        assert_eq!(lay(hdu5, &Site::default(), &WALL, &[], &[at(96.0, true)]).posts.len(), 1);
        let l = lay(hdu5, &Site::default(), &WALL, &[], &[at(0.0, false), at(8.0, true), at(60.0, false), at(96.0, true)]);
        assert!(l.steel.is_empty() && l.wrong[0].contains("too short"), "{:?}", l.wrong);
    }

    #[test]
    fn a_holdown_sits_on_the_plate_inside_each_post() {
        let l = put("HDU5", &Site::default(), &[]);
        assert!(l.wrong.is_empty() && l.posts.len() == 2 && l.steel.len() == 6);
        assert_eq!(l.steel[0], Part::Plate { lo: [3.0, 1.25, 1.5], hi: [3.07, 4.25, 14.6875] });
        // The far one is the near one's mirror image.
        let Part::Rod { at, .. } = l.steel[5] else { panic!() };
        assert_eq!(at[0], 96.0 - 4.25);
        assert!(put("HDU5", &Site { post: 50.0, ..Site::default() }, &[]).wrong[0].contains("too short"));
    }

    #[test]
    fn a_cast_strap_goes_into_the_concrete_flush_with_the_wall() {
        let site = Site { stem: 8.0, ..Site::default() };
        let stem = |z: f64, y: [f64; 2]| under([z - 24.0, z], y, Material::Concrete { foam: 0.0 });
        let l = put("STHD14", &site, &[stem(0.0, [-2.0625, 5.9375])]);
        assert!(l.wrong.is_empty(), "{:?}", l.wrong);
        assert_eq!(l.steel[0], Part::Plate { lo: [0.0, 5.9375, -14.0], hi: [3.0, 6.0375, 26.125] });
        // Out of line, too shallow, too thin, or with a floor in between.
        assert!(put("STHD14", &site, &[stem(0.0, [-7.0, 13.0])]).wrong[0].contains("out of line"));
        assert!(put("STHD14", &site, &[under([-10.0, 0.0], [-2.0625, 5.9375], Material::Concrete { foam: 0.0 })]).wrong[0].contains("deep"));
        assert!(put("STHD14", &site, &[stem(0.0, [0.0, 5.9375])]).wrong[0].contains("thick"));
        assert!(put("STHD14", &site, &[stem(-12.0, [-2.0625, 5.9375])]).wrong[0].contains("RJ"));
        let rj = put("STHD14RJ", &site, &[stem(-12.0, [-2.0625, 5.9375])]);
        assert_eq!((rj.wrong.len(), rj.clear), (0, Some(13.5)));
        assert_eq!(rj.steel[0], Part::Plate { lo: [0.0, 5.9375, -26.0], hi: [3.0, 6.0375, 27.625] });
    }

    #[test]
    fn a_floor_strap_is_centred_on_the_clear_span() {
        let low = under([-121.71875, -12.59375], [0.0, 5.9375], Material::Wood { plates: 3.0 });
        let l = put("MSTC52", &Site::default(), std::slice::from_ref(&low));
        assert_eq!((l.wrong.len(), l.clear), (0, Some(17.09375)));
        let Part::Plate { lo, hi } = l.steel[0] else { panic!() };
        assert_eq!(hi[2] - lo[2], 52.25);
        // The same length of strap on the studs above and below.
        assert_eq!(hi[2] - 1.5, -15.59375 - lo[2]);
        assert!(put("CS16", &Site::default(), &[]).wrong[0].contains("no wood wall below"));
        // The floor goes on from the back, so the strap is on the front; it
        // cannot pass where the floor runs both ways.
        let floor = |y: [f64; 2]| under([-12.59375, 0.0], y, Material::Floor);
        let l = put("MSTC52", &Site::default(), &[low.clone(), floor([0.0, 96.0])]);
        assert!(matches!(l.steel[0], Part::Plate { hi, .. } if hi[1] == 0.0), "{:?}", l.steel);
        let l = put("MSTC52", &Site::default(), &[low.clone(), floor([-90.0, 5.9375])]);
        assert!(matches!(l.steel[0], Part::Plate { lo, .. } if lo[1] == 5.9375), "{:?}", l.steel);
        assert!(put("MSTC52", &Site::default(), &[low.clone(), floor([-90.0, 96.0])]).wrong[0].contains("both sides"));
        // The lower wall stops short of this one's end.
        let short = Under { hi: [90.0, 5.9375, -12.59375], ..low };
        assert_eq!(put("CS16", &Site::default(), &[short]).wrong.len(), 1);
    }
}
