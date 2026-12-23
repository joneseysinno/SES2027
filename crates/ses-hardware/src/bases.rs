//! Post bases that hold a wood post off its concrete: what each holds down
//! and up, by the nominal size of the post it is made for. The numbers and
//! where each came from are in `data/README.md`.

use std::sync::OnceLock;

use crate::{num, read, text, whole};

pub const SOURCE: &str = "Simpson C-C-2026 p. 77 and ICC-ES ESR-1622 (January 2026), the lower of the two";

#[derive(Clone, Debug, PartialEq)]
pub struct PostBase {
    pub model: String,
    /// "ABA", "ABW" or "ABU".
    pub series: String,
    /// Nominal size of the post it is made for ("6x6").
    pub nominal: String,
    /// Across the strap, along it, and its height, inches.
    pub width: f64,
    pub length: f64,
    pub height: f64,
    /// Anchor bolt diameter, inches, and how many.
    pub anchor: f64,
    pub anchors: u32,
    pub nails: u32,
    pub nail: String,
    /// Allowable uplift nailed to DF-L or Southern Pine, lb, at the 1.6 of
    /// wind and earthquake (no further increase).
    pub uplift: f64,
    /// Allowable load down, lb. No increase for a short load.
    pub down: f64,
}

/// Every post base, by post size, the least it holds up first.
pub fn post_bases() -> &'static [PostBase] {
    static ALL: OnceLock<Vec<PostBase>> = OnceLock::new();
    ALL.get_or_init(|| {
        read(include_str!("../data/post_bases.csv"))
            .iter()
            .map(|r| PostBase {
                model: text(r, "model"),
                series: text(r, "series"),
                nominal: text(r, "nominal"),
                width: num(r, "w"),
                length: num(r, "l"),
                height: num(r, "h"),
                anchor: num(r, "anchor"),
                anchors: whole(r, "anchors"),
                nails: whole(r, "nails"),
                nail: text(r, "nail"),
                uplift: num(r, "uplift"),
                down: num(r, "down"),
            })
            .collect()
    })
}

impl PostBase {
    /// The larger of what it is asked over what it holds, down and up.
    pub fn ratio(&self, down: f64, up: f64) -> f64 {
        (down / self.down).max(up / self.uplift)
    }
}

/// The base for a post of `nominal` size under `down` and `up` lb: the model
/// asked for when it fits that post, else the one that holds least and still
/// holds these, else the strongest. None when the table has none for the size.
pub fn pick(nominal: &str, model: &str, down: f64, up: f64) -> Option<&'static PostBase> {
    let fits = || post_bases().iter().filter(|b| b.nominal == nominal);
    fits()
        .find(|b| b.model.eq_ignore_ascii_case(model.trim()))
        .or_else(|| fits().find(|b| b.ratio(down, up) <= 1.0))
        .or_else(|| fits().min_by(|a, b| a.ratio(down, up).total_cmp(&b.ratio(down, up))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_base_that_holds_is_picked() {
        assert_eq!(pick("6x6", "auto", 5_000.0, 500.0).unwrap().model, "ABA66Z");
        assert_eq!(pick("6x6", "auto", 5_000.0, 2_000.0).unwrap().model, "ABU66Z");
        // One asked for stays, and one made for another post does not.
        assert_eq!(pick("6x6", "ABU66Z", 100.0, 0.0).unwrap().model, "ABU66Z");
        assert_eq!(pick("4x4", "ABU66Z", 100.0, 0.0).unwrap().model, "ABA44Z");
        // Too much for all of them: the strongest, over 1.
        let b = pick("6x6", "auto", 40_000.0, 0.0).unwrap();
        assert_eq!(b.model, "ABU66Z");
        assert!(b.ratio(40_000.0, 0.0) > 1.0);
        assert!(pick("6x8", "auto", 0.0, 0.0).is_none());
    }

    #[test]
    fn each_size_is_listed_least_uplift_first() {
        for w in post_bases().windows(2).filter(|w| w[0].nominal == w[1].nominal) {
            assert!(w[0].uplift < w[1].uplift, "{} {}", w[0].model, w[1].model);
        }
    }
}
