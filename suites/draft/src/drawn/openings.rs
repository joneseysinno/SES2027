//! Doors, windows and plain openings in drawn walls (ADR 0177): where they
//! are in the wall, what their framing is, and the wall framed round them.
//!
//! An opening is placed on its wall's front face, hung from its head, so it
//! is `along` from the wall's start whatever the wall does. The framing is
//! worked out each time, like every member, and never saved.

use std::collections::{BTreeMap, BTreeSet};

use ses_system::{Body, Made, Model, Thing, ThingId, ValueOf};
use ses_units::Length;

use super::section_size;

/// What a wall keeps of its openings, as text. A check that reads them
/// records the wall it read, so the wall's own record has to change when one
/// is added, moved or taken out.
pub const NOTE: &str = "openings";

/// An opening in its wall's frame: along from the start, up from the bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Rough {
    pub id: ThingId,
    pub name: String,
    pub x: [Length; 2],
    pub z: [Length; 2],
}

/// How an opening is framed, from its own values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Framing {
    pub header: String,
    pub kings: usize,
    pub trimmers: usize,
}

impl Framing {
    pub fn of(values: &[ValueOf]) -> Self {
        let text = |n: &str| values.iter().find(|v| v.name == n).map(|v| v.text.clone()).unwrap_or_default();
        let count = |n: &str| values.iter().find(|v| v.name == n).and_then(ValueOf::number).map_or(1, |v| v.round().clamp(0.0, 12.0) as usize);
        Self { header: text("header"), kings: count("kings"), trimmers: count("trimmers") }
    }
}

fn say(l: Length) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(l)
}

/// The opening `t` is in its wall, when it is one put there by a click.
pub fn rough(t: &Thing) -> Option<Rough> {
    let p = t.place.as_ref().filter(|p| p.flip && p.face == "front" && t.parent.as_ref() == Some(&p.on))?;
    if !crate::scene::is_hole(t.kind.as_str()) {
        return None;
    }
    let [w, h, _] = t.body.sizes();
    Some(Rough { id: t.id.clone(), name: t.name.clone(), x: [p.at[0], p.at[0] + w], z: [p.at[1] - h, p.at[1]] })
}

/// The openings of `wall`, in order along it.
pub fn in_wall(model: &Model, wall: &ThingId) -> Vec<Rough> {
    let mut out: Vec<Rough> = model.things.iter().filter(|t| t.parent.as_ref() == Some(wall)).filter_map(rough).collect();
    out.sort_by_key(|o| o.x[0]);
    out
}

/// Write each drawn wall's [`NOTE`] as its openings now are. A built set's
/// walls are its builder's: a word more on one would put its sheets out of
/// date.
pub fn note(model: &mut Model) {
    let mut by: BTreeMap<ThingId, Vec<Rough>> = BTreeMap::new();
    for t in &model.things {
        if let (Some(r), Some(p)) = (rough(t), &t.parent) {
            by.entry(p.clone()).or_default().push(r);
        }
    }
    let in_set: BTreeSet<ThingId> = model.things.iter().filter(|t| crate::scan::TAKEOFF_KIND == t.kind.as_str()).map(|t| t.id.clone()).collect();
    let theirs: BTreeSet<ThingId> = by.keys().filter(|w| in_set.iter().any(|s| model.within(w, s))).cloned().collect();
    for t in model.things.iter_mut().filter(|t| !theirs.contains(&t.id)) {
        let Some(mut all) = by.remove(&t.id) else {
            t.props.remove(NOTE);
            continue;
        };
        all.sort_by_key(|o| o.x[0]);
        let text: Vec<String> = all.iter().map(|o| format!("{} x {} at {}, sill {}", say(o.x[1] - o.x[0]), say(o.z[1] - o.z[0]), say(o.x[0]), say(o.z[0]))).collect();
        t.props.insert(NOTE.into(), text.join("; "));
    }
}

/// Why an opening `x` along a wall `long` with `others` in it cannot go there.
pub fn clash(x: [Length; 2], long: Length, others: &[Rough]) -> Option<String> {
    let zero = Length::ZERO;
    if x[1] - x[0] > long {
        return Some(format!("The opening is {} wide and the wall is {} long", say(x[1] - x[0]), say(long)));
    }
    if x[0] < zero || x[1] > long {
        return Some("The opening would run past the end of the wall".into());
    }
    let hit = others.iter().find(|o| x[0] < o.x[1] && o.x[0] < x[1])?;
    Some(format!("That would overlap {} at {}", hit.name, say(hit.x[0])))
}

/// Where an opening `width` wide goes when it is clicked at `along` (its
/// middle): there, or as near as keeps it in the wall with `pack` of
/// framing beside it.
pub fn settle(along: Length, width: Length, long: Length, pack: Length) -> Length {
    let room = long - width;
    let pack = if room >= pack + pack { pack } else { Length::ZERO };
    let left = along - Length::from_quanta(width.quanta() / 2);
    left.min(room - pack).max(pack)
}

/// A stud wall's members framed round `openings`: the studs in the way go
/// or are cut to cripples, and each opening gets its header, kings,
/// trimmers and, over a wall below it, its sill. Answers what does not fit.
///
/// The sole plate runs through a door, as it is built; the picture cuts it
/// out with the opening. A wall with no studs keeps its members, and is
/// only cut.
pub fn frame(made: &mut Vec<Made>, openings: &[(Rough, Framing)], long: Length) -> Vec<String> {
    let is_stud = |m: &Made| m.kind.as_str().starts_with("member/column/stud");
    let Some(first) = made.iter().find(|m| is_stud(m)).cloned() else { return Vec::new() };
    let Body::Section { shape, w: t, d: deep, length, .. } = first.body.clone() else { return Vec::new() };
    let (low, high) = (first.at[2], first.at[2] + length);
    let mut flags = Vec::new();
    let mut count: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut add: Vec<Made> = Vec::new();
    let mut put = |maker: &'static str, role: &str, kind: &str, at: [Length; 3], body: Body| {
        let n = count.entry(maker).or_default();
        add.push(Made { maker: maker.into(), role: role.into(), kind: kind.into(), index: *n, at, body, line: None });
        *n += 1;
    };
    let up = |x: Length, z: [Length; 2]| ([x, first.at[1], z[0]], Body::Section { shape: shape.clone(), w: t, d: deep, length: z[1] - z[0], along: 2 });
    let times = |n: usize| Length::from_quanta(t.quanta() * n as i64);
    // Each opening with its framing: what the studs keep clear of.
    let packs: Vec<[Length; 2]> = openings.iter().map(|(o, f)| [o.x[0] - times(f.kings + f.trimmers), o.x[1] + times(f.kings + f.trimmers)]).collect();
    let mut cripples: Vec<(Length, [Length; 2])> = Vec::new();
    for (k, (o, f)) in openings.iter().enumerate() {
        let name = format!("{} at {}", o.name, say(o.x[0]));
        let [from, to] = packs[k];
        if from < Length::ZERO || to > long {
            flags.push(format!("{name}: no room for its kings and trimmers before the end of the wall"));
        }
        if k > 0 && from < packs[k - 1][1] {
            flags.push(format!("{name}: its kings and trimmers run into those of the opening before it"));
        }
        if o.z[1] > high {
            flags.push(format!("{name}: its head is {} up and the plates start at {}", say(o.z[1]), say(high)));
        }
        let head = o.z[1].min(high);
        let (hw, hd) = match section_size(&f.header) {
            Some(s) => s,
            None => {
                flags.push(format!("{name}: header \"{}\" is not a size the drawing knows, so none is drawn", f.header));
                (Length::ZERO, Length::ZERO)
            }
        };
        if hd > high - head {
            flags.push(format!("{name}: its header is {} deep and there is {} between the head and the plates", say(hd), say(high - head)));
        }
        for i in 0..f.trimmers {
            for x in [o.x[0] - times(i + 1), o.x[1] + times(i)] {
                let (at, body) = up(x, [low, head]);
                put("trimmers", "$trimmer", "member/column/trimmer", at, body);
            }
        }
        for i in f.trimmers..f.trimmers + f.kings {
            for x in [o.x[0] - times(i + 1), o.x[1] + times(i)] {
                let (at, body) = up(x, [low, high]);
                put("kings", "$king", "member/column/king", at, body);
            }
        }
        // The header bears on the trimmers, in the middle of the studs.
        let (a, b) = (o.x[0] - times(f.trimmers), o.x[1] + times(f.trimmers));
        if hd > Length::ZERO {
            let y = first.at[1] + Length::from_quanta((deep.quanta() - hw.quanta()) / 2);
            put("headers", "$header", "member/beam/header", [a, y, head], Body::Section { shape: f.header.clone(), w: hw, d: hd, length: b - a, along: 0 });
        }
        // The studs in the way, cut to what is left over and under it.
        let mut left = vec![[head + hd, high]];
        if o.z[0] - t > low {
            let sill = o.z[0] - t;
            put("sills", "$plate", "member/plate", [o.x[0], first.at[1], sill], Body::Section { shape: shape.clone(), w: deep, d: t, length: o.x[1] - o.x[0], along: 0 });
            left.push([low, sill]);
            // The sill's two ends stand on cripples of their own.
            for x in [o.x[0], o.x[1] - t] {
                cripples.push((x, [low, sill]));
            }
        }
        for x in made.iter().filter(|m| is_stud(m)).map(|m| m.at[0]) {
            for z in &left {
                if x >= o.x[0] && x + t <= o.x[1] && z[1] - z[0] >= t && !cripples.iter().any(|(c, r)| r == z && x < *c + t && *c < x + t) {
                    cripples.push((x, *z));
                }
            }
        }
    }
    for (x, z) in cripples {
        let (at, body) = up(x, z);
        put("cripples", "$stud", "member/column/stud", at, body);
    }
    made.retain(|m| !is_stud(m) || !packs.iter().any(|p| m.at[0] < p[1] && p[0] < m.at[0] + t));
    made.extend(add);
    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inch(v: f64) -> Length {
        Length::from_in_f64(v)
    }

    /// A 12 ft wall's members with `openings` (x, width, sill, height).
    fn framed(openings: &[[f64; 4]]) -> (Vec<Made>, Vec<String>) {
        let protos = ses_system::builtin_protos().unwrap();
        let id = "wall/wood-2x6-16".into();
        let r = protos.resolve(&id).unwrap();
        let values = protos.values(&id, &BTreeMap::new()).unwrap();
        let host = Body::new_box(inch(144.0), inch(5.9375), inch(109.125));
        let (mut made, _) = super::super::members(&r, &values, &host);
        let f = Framing { header: "(2) 2x10".into(), kings: 1, trimmers: 1 };
        let all: Vec<_> = openings
            .iter()
            .map(|[x, w, sill, h]| (Rough { id: "o".into(), name: "Opening".into(), x: [inch(*x), inch(x + w)], z: [inch(*sill), inch(sill + h)] }, f.clone()))
            .collect();
        let flags = frame(&mut made, &all, inch(144.0));
        (made, flags)
    }

    /// Its members by maker, each as start along and up, and end, inches.
    fn of(made: &[Made], maker: &str) -> Vec<[f64; 4]> {
        let mut v: Vec<[f64; 4]> = made
            .iter()
            .filter(|m| m.maker == maker)
            .map(|m| {
                let s = m.body.sizes();
                [m.at[0], m.at[2], m.at[0] + s[0], m.at[2] + s[2]].map(|l| l.to_in_f64())
            })
            .collect();
        v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        v
    }

    #[test]
    fn a_window_is_framed_all_round() {
        let (made, flags) = framed(&[[48.0, 36.0, 34.5, 48.0]]);
        assert_eq!(flags, Vec::<String>::new());
        assert_eq!(of(&made, "trimmers"), [[46.5, 1.5, 48.0, 82.5], [84.0, 1.5, 85.5, 82.5]]);
        assert_eq!(of(&made, "kings"), [[45.0, 1.5, 46.5, 106.125], [85.5, 1.5, 87.0, 106.125]]);
        // It bears on both trimmers.
        assert_eq!(of(&made, "headers"), [[46.5, 82.5, 85.5, 91.75]]);
        assert_eq!(of(&made, "sills"), [[48.0, 33.0, 84.0, 34.5]]);
        // Studs at 48, 64 and 80 are cut; 82.5 is under the sill's far end.
        let c = of(&made, "cripples");
        assert_eq!(c.iter().filter(|c| c[1] == 91.75).map(|c| c[0]).collect::<Vec<_>>(), [48.0, 64.0, 80.0]);
        assert_eq!(c.iter().filter(|c| c[1] == 1.5).map(|c| c[0]).collect::<Vec<_>>(), [48.0, 64.0, 80.0, 82.5]);
        assert!(c.iter().all(|c| c[3] == 106.125 || c[3] == 33.0));
        assert_eq!(of(&made, "studs").iter().map(|s| s[0]).collect::<Vec<_>>(), [0.0, 16.0, 32.0, 96.0, 112.0, 128.0, 142.5]);
    }

    #[test]
    fn a_door_has_no_sill_and_says_what_does_not_fit() {
        let (made, flags) = framed(&[[48.0, 38.0, 0.0, 82.5]]);
        assert!(flags.is_empty() && of(&made, "sills").is_empty());
        assert!(of(&made, "cripples").iter().all(|c| c[1] == 91.75));
        let (_, flags) = framed(&[[1.0, 38.0, 0.0, 100.0], [42.0, 36.0, 0.0, 82.5]]);
        assert!(flags[0].contains("before the end of the wall"), "{flags:?}");
        assert!(flags[1].contains("header is 9 1/4\" deep"), "{flags:?}");
        assert!(flags[2].contains("the opening before it"), "{flags:?}");
    }

    #[test]
    fn a_click_near_the_end_leaves_room_for_the_framing() {
        let at = |x: f64| settle(inch(x), inch(36.0), inch(144.0), inch(3.0)).to_in_f64();
        assert_eq!((at(66.0), at(2.0), at(144.0)), (48.0, 3.0, 105.0));
        // No room to spare: in the wall at least.
        assert_eq!(settle(inch(9.0), inch(36.0), inch(40.0), inch(3.0)).to_in_f64(), 0.0);
        let o = Rough { id: "o".into(), name: "Door".into(), x: [inch(48.0), inch(84.0)], z: [inch(0.0), inch(80.0)] };
        let hit = |a: f64, b: f64| clash([inch(a), inch(b)], inch(144.0), std::slice::from_ref(&o));
        assert_eq!(hit(84.0, 120.0), None);
        assert!(hit(80.0, 116.0).unwrap().contains("overlap Door"));
        assert!(hit(120.0, 156.0).unwrap().contains("past the end"));
    }
}
