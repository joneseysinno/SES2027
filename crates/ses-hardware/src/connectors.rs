//! Framing connectors: hangers, strap ties, framing angles, post bases and
//! post caps. Each table row is one model as the maker lists it; a model is
//! offered only for wood it fits, and one the table does not fit says why.
//!
//! The numbers and where each came from are in `data/README.md`.

use std::sync::OnceLock;

use crate::{Row, num, read, text, whole};

/// How long the shortest load of a combination lasts, as the makers' load
/// columns name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duration {
    /// Dead load alone: nine tenths of the floor column.
    Permanent,
    Floor,
    Snow,
    Roof,
    /// Wind or earthquake, the 160 column.
    Wind,
}

/// The maker's document every row here was read from.
pub const SOURCE: &str = "Simpson Strong-Tie C-C-2026";

/// Slack when a measured size meets a table's: 1/64".
const NEAR: f64 = 1.0 / 64.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Hanger {
    pub model: String,
    /// `Max` or `Min` where the maker lists two nail patterns.
    pub nailing: String,
    pub i_joist: bool,
    pub gauge: u32,
    /// Inside width and height, in.
    pub w: f64,
    pub h: f64,
    /// The tallest it is made, for a model listed with a range.
    pub h_max: f64,
    pub seat: f64,
    pub face_n: u32,
    pub face: String,
    pub joist_n: u32,
    pub joist: String,
    /// Uplift (160), then download at floor, snow and roof duration.
    pub df: [f64; 4],
    pub spf: [f64; 4],
    pub page: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StrapTie {
    pub model: String,
    pub gauge: u32,
    pub w: f64,
    pub length: f64,
    pub nails: u32,
    pub nail: String,
    /// Tension at 160, lb.
    pub df: f64,
    pub spf: f64,
    /// The least lumber thickness its nails suit; 0 where nothing is said.
    pub post: f64,
    pub page: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Angle {
    pub model: String,
    pub gauge: u32,
    pub nails: u32,
    pub nail: String,
    /// The maker's name of the direction: F1 and F2, or G and H.
    pub direction: String,
    /// Floor, roof and wind columns.
    pub df: [f64; 3],
    pub spf: [f64; 3],
    pub page: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PostBase {
    pub model: String,
    pub post: [f64; 2],
    pub rough: bool,
    pub anchors: u32,
    pub anchor: String,
    pub nails: u32,
    pub nail: String,
    pub bolts: u32,
    pub bolt: String,
    pub uplift_nails: f64,
    /// `None` where the model takes no bolts.
    pub uplift_bolts: Option<f64>,
    pub down: f64,
    pub page: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PostCap {
    pub model: String,
    /// For a beam that ends on the post.
    pub end: bool,
    /// Inside width for the beam, in.
    pub beam: f64,
    pub post: [f64; 2],
    pub fasteners: String,
    pub uplift: f64,
    /// `None` where the maker prints none: the beam then bears on the post.
    pub down: Option<f64>,
    pub lateral: Option<f64>,
    pub page: String,
}

fn list(r: &Row, names: [&str; 4]) -> [f64; 4] {
    names.map(|n| num(r, n))
}

pub fn hangers() -> &'static [Hanger] {
    static ALL: OnceLock<Vec<Hanger>> = OnceLock::new();
    ALL.get_or_init(|| {
        read(include_str!("../data/hangers.csv"))
            .iter()
            .map(|r| Hanger {
                model: text(r, "model"),
                nailing: text(r, "nailing"),
                i_joist: r["kind"] == "i_joist",
                gauge: whole(r, "gauge"),
                w: num(r, "w"),
                h: num(r, "h"),
                h_max: if r["h_max"].is_empty() { num(r, "h") } else { num(r, "h_max") },
                seat: num(r, "seat"),
                face_n: whole(r, "face_n"),
                face: text(r, "face"),
                joist_n: whole(r, "joist_n"),
                joist: text(r, "joist"),
                df: list(r, ["uplift_df", "floor_df", "snow_df", "roof_df"]),
                spf: list(r, ["uplift_spf", "floor_spf", "snow_spf", "roof_spf"]),
                page: text(r, "page"),
            })
            .collect()
    })
}

pub fn strap_ties() -> &'static [StrapTie] {
    static ALL: OnceLock<Vec<StrapTie>> = OnceLock::new();
    ALL.get_or_init(|| {
        read(include_str!("../data/strap_ties.csv"))
            .iter()
            .map(|r| StrapTie {
                model: text(r, "model"),
                gauge: whole(r, "gauge"),
                w: num(r, "w"),
                length: num(r, "length"),
                nails: whole(r, "nails"),
                nail: text(r, "nail"),
                df: num(r, "df"),
                spf: num(r, "spf"),
                post: num(r, "post"),
                page: text(r, "page"),
            })
            .collect()
    })
}

pub fn angles() -> &'static [Angle] {
    static ALL: OnceLock<Vec<Angle>> = OnceLock::new();
    ALL.get_or_init(|| {
        read(include_str!("../data/framing_angles.csv"))
            .iter()
            .map(|r| Angle {
                model: text(r, "model"),
                gauge: whole(r, "gauge"),
                nails: whole(r, "nails"),
                nail: text(r, "nail"),
                direction: text(r, "direction"),
                df: ["df_floor", "df_roof", "df_wind"].map(|n| num(r, n)),
                spf: ["spf_floor", "spf_roof", "spf_wind"].map(|n| num(r, n)),
                page: text(r, "page"),
            })
            .collect()
    })
}

pub fn post_bases() -> &'static [PostBase] {
    static ALL: OnceLock<Vec<PostBase>> = OnceLock::new();
    ALL.get_or_init(|| {
        read(include_str!("../data/catalog_post_bases.csv"))
            .iter()
            .map(|r| PostBase {
                model: text(r, "model"),
                post: [num(r, "post_w"), num(r, "post_d")],
                rough: r["rough"] == "yes",
                anchors: whole(r, "anchor_n"),
                anchor: text(r, "anchor"),
                nails: whole(r, "nails"),
                nail: text(r, "nail"),
                bolts: whole(r, "bolts"),
                bolt: text(r, "bolt"),
                uplift_nails: num(r, "uplift_nails"),
                uplift_bolts: (!r["uplift_bolts"].is_empty()).then(|| num(r, "uplift_bolts")),
                down: num(r, "down"),
                page: text(r, "page"),
            })
            .collect()
    })
}

pub fn post_caps() -> &'static [PostCap] {
    static ALL: OnceLock<Vec<PostCap>> = OnceLock::new();
    ALL.get_or_init(|| {
        let columns = read(include_str!("../data/column_caps.csv"));
        let nailed = read(include_str!("../data/post_caps.csv"));
        columns
            .iter()
            .map(|r| PostCap {
                model: text(r, "model"),
                end: r["end"] == "yes",
                beam: num(r, "beam"),
                // One post size is listed: the way the cap's straps go.
                post: [0.0, num(r, "w2")],
                fasteners: format!("({}) and ({}) 1/4 x 2 1/2 SDS screws, beam and post", whole(r, "screws_beam"), whole(r, "screws_post")),
                uplift: num(r, "uplift"),
                down: Some(num(r, "down")),
                lateral: None,
                page: text(r, "page"),
            })
            .chain(nailed.iter().map(|r| PostCap {
                model: text(r, "model"),
                end: r["end"] == "yes",
                beam: num(r, "beam"),
                post: [num(r, "post_w"), num(r, "post_d")],
                fasteners: format!("({}) and ({}) {} nails, beam and post", whole(r, "nails_beam"), whole(r, "nails_post"), text(r, "nail")),
                uplift: num(r, "uplift"),
                down: None,
                lateral: Some(num(r, "lateral")),
                page: text(r, "page"),
            }))
            .collect()
    })
}

impl Hanger {
    /// `HUS410 (Max)`: the model with the nail pattern its loads are for.
    pub fn label(&self) -> String {
        if self.nailing.is_empty() { self.model.clone() } else { format!("{} ({})", self.model, self.nailing) }
    }

    /// Why it does not fit a member `b` wide and `d` deep on a carrying
    /// member `carrier` thick, or `None` when it does.
    pub fn misfit(&self, b: f64, d: f64, i_joist: bool, carrier: f64) -> Option<String> {
        if self.i_joist != i_joist {
            return Some(if self.i_joist { "is listed for I-joists and SCL" } else { "is listed for solid sawn and glulam members" }.into());
        }
        let play = self.w - b;
        if !(-NEAR..=0.1875 + NEAR).contains(&play) {
            return Some(format!("is {:.3} in wide inside for a {b:.3} in member", self.w));
        }
        if self.h > d + 0.125 + NEAR {
            return Some(format!("is {:.2} in tall for a {d:.2} in member", self.h));
        }
        if self.h_max < 0.6 * d - NEAR {
            return Some(format!("is under 60% of the {d:.2} in depth, so the member can roll"));
        }
        if carrier < 3.0 - NEAR && self.thin_carrier().is_none() {
            return Some("has no published load on a single 2x carrying member".into());
        }
        None
    }

    /// The part of the load kept with shorter nails into a single 2x
    /// carrying member: double shear hangers only.
    pub fn thin_carrier(&self) -> Option<f64> {
        let double_shear = ["LUS", "HUS", "HHUS", "HGUS"].iter().any(|s| self.model.starts_with(s));
        double_shear.then(|| if self.face.starts_with("0.162") { 0.64 } else { 0.77 })
    }

    pub fn uplift(&self, dense: bool) -> f64 {
        if dense { self.df[0] } else { self.spf[0] }
    }

    /// Download at a load duration. The table has no wind column, so wind
    /// takes the roof one.
    pub fn down(&self, dense: bool, t: Duration) -> f64 {
        let v = if dense { &self.df } else { &self.spf };
        match t {
            Duration::Permanent => 0.9 * v[1],
            Duration::Floor => v[1],
            Duration::Snow => v[2],
            Duration::Roof | Duration::Wind => v[3],
        }
    }
}

impl StrapTie {
    pub fn tension(&self, dense: bool) -> f64 {
        if dense { self.df } else { self.spf }
    }
}

impl Angle {
    /// The snow column is not printed, so snow takes the floor one.
    pub fn load(&self, dense: bool, t: Duration) -> f64 {
        let v = if dense { &self.df } else { &self.spf };
        match t {
            Duration::Permanent => 0.9 * v[0],
            Duration::Floor | Duration::Snow => v[0],
            Duration::Roof => v[1],
            Duration::Wind => v[2],
        }
    }
}

/// Either way round, within 1/16".
fn same_post(a: [f64; 2], b: [f64; 2]) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= 1.0 / 16.0 + 1e-9;
    (near(a[0], b[0]) && near(a[1], b[1])) || (near(a[0], b[1]) && near(a[1], b[0]))
}

impl PostBase {
    pub fn misfit(&self, post: [f64; 2]) -> Option<String> {
        (!same_post(self.post, post)).then(|| format!("is for a {} x {} in post", self.post[0], self.post[1]))
    }
}

impl PostCap {
    /// `beam` wide, `post` across the beam then along it, the beam ending on
    /// the post or not.
    pub fn misfit(&self, beam: f64, post: [f64; 2], end: bool) -> Option<String> {
        if self.end != end {
            return Some(if self.end { "is for a beam that ends on the post" } else { "is for a beam that runs over the post" }.into());
        }
        if !(-NEAR..=0.1875 + NEAR).contains(&(self.beam - beam)) {
            return Some(format!("is {:.3} in wide inside for a {beam:.3} in beam", self.beam));
        }
        let fits = if self.post[0] == 0.0 { post.iter().any(|p| (-NEAR..=0.1875 + NEAR).contains(&(self.post[1] - p))) } else { same_post(self.post, post) };
        (!fits).then(|| format!("does not fit a {} x {} in post", post[0], post[1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_table_reads_and_names_each_row_once() {
        let mut seen = BTreeSet::new();
        for h in hangers() {
            assert!(seen.insert((h.label(), h.i_joist, h.w.to_bits(), h.h.to_bits())), "{} twice", h.label());
            for v in [h.df, h.spf] {
                // Load goes up as the duration gets shorter.
                assert!(v[1] <= v[2] && v[2] <= v[3] && v[1] > 0.0, "{} {v:?}", h.label());
            }
            assert!((0..4).all(|k| h.spf[k] <= h.df[k]), "{}", h.label());
            assert!(h.h > 1.0 && h.h <= h.h_max && h.w > 1.0 && h.w < 12.0, "{}", h.label());
        }
        assert_eq!(hangers().len(), 258);
        let names: BTreeSet<_> = strap_ties().iter().map(|s| &s.model).collect();
        assert_eq!((names.len(), strap_ties().len()), (48, 48));
        assert!(strap_ties().iter().all(|s| s.spf <= s.df && s.length >= 6.0));
        assert!(angles().iter().all(|a| (0..3).all(|k| a.spf[k] <= a.df[k])));
        assert_eq!(post_bases().len(), 29);
        assert_eq!(post_caps().len(), 80);
        let caps: BTreeSet<_> = post_caps().iter().filter(|c| c.lateral.is_some()).map(|c| c.model.as_str()).collect();
        assert_eq!(caps.into_iter().collect::<Vec<_>>(), ["EPC4Z", "EPC6Z", "EPC8Z", "PC4Z", "PC6Z", "PC8Z"]);
    }

    #[test]
    fn a_hanger_fits_by_width_and_by_six_tenths_of_the_depth() {
        let lus28 = hangers().iter().find(|h| h.model == "LUS28").unwrap();
        assert_eq!(lus28.misfit(1.5, 9.25, false, 3.0), None);
        assert!(lus28.misfit(1.5, 11.875, false, 3.0).unwrap().contains("60%"));
        assert!(lus28.misfit(3.0, 9.25, false, 3.0).unwrap().contains("wide"));
        assert_eq!(lus28.misfit(1.5, 9.25, false, 1.5), None);
        let u = hangers().iter().find(|h| h.model == "U210").unwrap();
        assert!(u.misfit(1.5, 9.25, false, 1.5).unwrap().contains("single 2x"));
    }

    #[test]
    fn a_post_fits_either_way_round() {
        let b = post_bases().iter().find(|b| b.model == "ABU46Z").unwrap();
        assert_eq!(b.misfit([5.5, 3.5]), None);
        assert!(b.misfit([5.5, 5.5]).is_some());
    }
}
