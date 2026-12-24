//! Makers' connector tables (ADR 0135): holdowns, strap holdowns cast into
//! concrete, and straps across a floor. A product is found by its name, and
//! rated for the place it is used: what it holds there, or why it does not
//! fit. Nothing is interpolated or guessed: a place between two rows takes
//! the row that asks more of it, and a place past the table has no value.
//!
//! The numbers and where each came from are in `data/README.md`.

pub mod bases;
pub mod connectors;
pub mod roof;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use ses_units::{Format, Length, System};

/// The value of a detail that names its connector, and so which table it is
/// picked from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Table {
    /// Screwed to a post, held by an anchor bolt.
    Holdown,
    /// A strap cast into the concrete under the wall.
    CastStrap,
    /// The same with a rim joist between the wall and the concrete.
    RimStrap,
    /// A strap from the wall above to the wall below.
    FloorStrap,
}

impl Table {
    pub const ALL: [Table; 4] = [Table::Holdown, Table::CastStrap, Table::RimStrap, Table::FloorStrap];

    /// The detail's value that names the product.
    pub fn param(self) -> &'static str {
        match self {
            Table::Holdown => "holdown",
            Table::CastStrap => "cast_strap",
            Table::RimStrap => "rim_strap",
            Table::FloorStrap => "floor_strap",
        }
    }

    pub fn of_param(name: &str) -> Option<Table> {
        Table::ALL.into_iter().find(|t| t.param() == name)
    }

    /// The table a detail with these values picks from.
    pub fn of_values<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<Table> {
        names.into_iter().find_map(Table::of_param)
    }

    /// The other values that change what a product of this table holds.
    pub fn asks(self) -> &'static [&'static str] {
        match self {
            Table::Holdown => &["post", "species"],
            Table::CastStrap | Table::RimStrap => &["stem", "place", "loads", "concrete"],
            Table::FloorStrap => &["species"],
        }
    }

    pub fn source(self) -> &'static str {
        match self {
            Table::Holdown => "Simpson C-C-2026 (HDUE); C-C-2021 and ESR-2330 (HDU)",
            Table::CastStrap | Table::RimStrap => "Simpson C-C-2026 and ESR-2920",
            Table::FloorStrap => "Simpson C-C-2026 and ESR-2105",
        }
    }
}

/// The choices of a value that has only a few; empty for one typed freely.
pub fn choices(name: &str) -> &'static [&'static str] {
    match name {
        "post" => &["3\"", "3 1/2\"", "4 1/2\"", "5 1/2\"", "7 1/4\""],
        "species" => &["DF/SP", "SPF/HF"],
        "stem" => &["6\"", "8\""],
        "place" => &["end of wall", "corner", "midwall"],
        "loads" => &["SDC C-F", "wind or SDC A-B"],
        "concrete" => &["cracked", "uncracked"],
        _ => &[],
    }
}

/// What a site takes for a value its detail does not have: the choice that
/// holds least. None for a value that is not one of a connector's.
pub fn unsaid(name: &str) -> Option<&'static str> {
    Some(match name {
        "post" => "3\"",
        "species" => "SPF/HF",
        "stem" => "6\"",
        "place" => "end of wall",
        "loads" => "SDC C-F",
        "concrete" => "cracked",
        "uplift" => NOT_GIVEN,
        _ => return None,
    })
}

/// One product.
#[derive(Clone, Debug, PartialEq)]
pub struct Product {
    pub model: String,
    pub table: Table,
    /// What the maker sells in its place, when it is being replaced.
    pub replaced_by: Option<String>,
    pub gauge: u32,
    /// Across the wood, inches.
    pub width: f64,
    pub make: Make,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Make {
    Holdown { height: f64, base: f64, centerline: f64, anchor: f64, screws: u32, screw: String, rows: Vec<PostRow> },
    Cast { above: f64, embed: f64, deflection: f64, rows: Vec<CastRow> },
    /// Cut to a length at the plant. `post`: the least post its nails suit; 0
    /// where the maker says nothing.
    Strap { length: f64, nail: String, post: f64, rows: Vec<SpanRow> },
    /// Cut to length from a coil.
    Coil { nail: String, load: f64, df: (u32, f64), spf: (u32, f64) },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PostRow {
    /// The post's thickness (the way the screws go) and depth, at least.
    pub post: f64,
    pub depth: f64,
    pub df: f64,
    pub spf: f64,
    pub deflection: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CastRow {
    pub stem: f64,
    pub seismic: bool,
    pub nails: u32,
    /// Uncracked then cracked; midwall, corner, end of wall.
    pub loads: [[f64; 3]; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpanRow {
    pub clear: f64,
    pub nails: u32,
    pub df: f64,
    pub spf: f64,
}

/// Where a product is used. What is not said is taken as the worst the
/// tables list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Site {
    /// The end post's thickness along the wall and depth across it, inches.
    pub post: f64,
    pub depth: f64,
    /// Douglas fir-larch or southern pine, not spruce-pine-fir or hem-fir.
    pub dense: bool,
    /// The concrete's thickness, inches.
    pub stem: f64,
    /// 0 midwall, 1 corner, 2 end of wall.
    pub place: usize,
    pub seismic: bool,
    pub cracked: bool,
    /// The clear span across the floor, plates included, inches; measured
    /// off the model.
    pub clear: Option<f64>,
    /// The uplift to hold (allowable stress), pounds.
    pub uplift: Option<f64>,
}

impl Default for Site {
    fn default() -> Site {
        Site { post: 3.0, depth: 3.5, dense: false, stem: 6.0, place: 2, seismic: true, cracked: true, clear: None, uplift: None }
    }
}

fn inches(text: &str) -> Option<f64> {
    ses_units::parse(text.trim(), System::Imperial).ok().map(|l| l.to_in_f64()).filter(|v| *v > 0.0)
}

/// Pounds as typed: `4200`, `4,200 lb`, `4.2 kip`.
pub fn pounds(text: &str) -> Option<f64> {
    let t = text.trim().to_lowercase().replace(',', "");
    let end = t.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(t.len());
    let n: f64 = t[..end].parse().ok()?;
    let k = match t[end..].trim() {
        "" | "lb" | "lbs" | "lbf" | "#" => 1.0,
        "k" | "kip" | "kips" => 1000.0,
        _ => return None,
    };
    (n > 0.0).then_some(n * k)
}

impl Site {
    /// The site a detail's values describe. One that cannot be read is said.
    pub fn of<'a>(values: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Site, String> {
        let mut s = Site::default();
        for (name, text) in values {
            let text = text.trim();
            let one = |of: &str| {
                choices(of)
                    .iter()
                    .position(|c| c.eq_ignore_ascii_case(text))
                    .ok_or_else(|| format!("{of} is \"{text}\"; pick {}", choices(of).join(", ")))
            };
            match name {
                "post" => s.post = inches(text).ok_or_else(|| format!("The post's thickness \"{text}\" is not a length"))?,
                "stem" => s.stem = inches(text).ok_or_else(|| format!("The concrete's thickness \"{text}\" is not a length"))?,
                "species" => s.dense = one(name)? == 0,
                "place" => s.place = 2 - one(name)?,
                "loads" => s.seismic = one(name)? == 0,
                "concrete" => s.cracked = one(name)? == 0,
                "uplift" if !text.is_empty() && text != NOT_GIVEN => {
                    s.uplift = Some(pounds(text).ok_or_else(|| format!("The uplift \"{text}\" is not in pounds"))?);
                }
                _ => {}
            }
        }
        Ok(s)
    }
}

/// How a detail says its uplift is not known yet.
pub const NOT_GIVEN: &str = "not given";

/// What a product holds at a site.
#[derive(Clone, Debug, PartialEq)]
pub struct Rating {
    /// Allowable tension, pounds.
    pub allowable: f64,
    pub fasteners: String,
    /// The maker's deflection at that load, inches, when its table says.
    pub deflection: Option<f64>,
    /// A strap's whole length, inches.
    pub length: Option<f64>,
}

fn feet_inches(v: f64) -> String {
    Format::default_for(System::Imperial).format(Length::from_in_f64(v))
}

/// Slack when a measured length meets a table's: 1/64".
const NEAR: f64 = 1.0 / 64.0;

impl Product {
    /// What it holds at `s`, or why the table has no value for it there.
    pub fn rate(&self, s: &Site) -> Result<Rating, String> {
        match &self.make {
            Make::Holdown { screws, screw, rows, .. } => {
                let by = |r: &PostRow| if s.dense { r.df } else { r.spf };
                let row = rows
                    .iter()
                    .filter(|r| r.post <= s.post + NEAR && r.depth <= s.depth + NEAR)
                    .max_by(|a, b| by(a).total_cmp(&by(b)))
                    .ok_or_else(|| {
                        let least = rows.iter().map(|r| r.post).fold(f64::MAX, f64::min);
                        if s.post + NEAR < least {
                            format!("needs a post at least {} thick", feet_inches(least))
                        } else {
                            format!("needs a wall at least {} deep", feet_inches(rows.iter().map(|r| r.depth).fold(f64::MAX, f64::min)))
                        }
                    })?;
                Ok(Rating { allowable: by(row), fasteners: format!("({screws}) {screw}"), deflection: Some(row.deflection), length: None })
            }
            Make::Cast { deflection, rows, .. } => {
                if let Some(clear) = s.clear.filter(|_| self.table == Table::RimStrap)
                    && clear > RIM_CLEAR + NEAR
                {
                    return Err(format!("reaches across {} at most; the floor here is {}", feet_inches(RIM_CLEAR), feet_inches(clear)));
                }
                let row = rows
                    .iter()
                    .filter(|r| r.seismic == s.seismic && r.stem <= s.stem + NEAR)
                    .max_by(|a, b| a.stem.total_cmp(&b.stem))
                    .ok_or_else(|| "needs concrete at least 6\" thick".to_string())?;
                Ok(Rating {
                    allowable: row.loads[usize::from(s.cracked)][s.place.min(2)],
                    fasteners: format!("({}) 0.148 x 3 1/4 nails", row.nails),
                    deflection: Some(*deflection),
                    length: None,
                })
            }
            Make::Strap { length, nail, post, rows } => {
                if s.post + NEAR < *post {
                    return Err(format!("its nails can split a post under {} thick; Simpson reduces its load there", feet_inches(*post)));
                }
                let clear = s.clear.unwrap_or(0.0);
                let row = rows
                    .iter()
                    .filter(|r| r.clear + NEAR >= clear)
                    .min_by(|a, b| a.clear.total_cmp(&b.clear))
                    .ok_or_else(|| format!("too short to cross {}", feet_inches(clear)))?;
                Ok(Rating {
                    allowable: if s.dense { row.df } else { row.spf },
                    fasteners: format!("({}) {nail} nails", row.nails),
                    deflection: None,
                    length: Some(*length),
                })
            }
            Make::Coil { nail, load, df, spf } => {
                let (nails, end) = if s.dense { *df } else { *spf };
                Ok(Rating {
                    allowable: *load,
                    fasteners: format!("({nails}) {nail} nails"),
                    deflection: None,
                    length: Some(2.0 * end + s.clear.unwrap_or(0.0)),
                })
            }
        }
    }
}

/// The most a rim joist strap reaches across with all its nails (C-C-2026
/// p. 67), inches.
pub const RIM_CLEAR: f64 = 17.0;

type Row = BTreeMap<&'static str, &'static str>;

fn read(csv: &'static str) -> Vec<Row> {
    let mut lines = csv.lines().filter(|l| !l.trim().is_empty());
    let head: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
    lines.map(|l| head.iter().copied().zip(l.split(',')).collect()).collect()
}

/// A number of the tables; a hole in them stops the first use of the crate,
/// which every test makes.
fn num(r: &Row, name: &str) -> f64 {
    let t = r.get(name).copied().unwrap_or("");
    t.parse().unwrap_or_else(|_| panic!("connector table: {name} is \"{t}\" in {r:?}"))
}

fn text(r: &Row, name: &str) -> String {
    r.get(name).copied().unwrap_or("").to_string()
}

fn whole(r: &Row, name: &str) -> u32 {
    num(r, name) as u32
}

/// Every product, in the makers' order.
pub fn products() -> &'static [Product] {
    static ALL: OnceLock<Vec<Product>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out: Vec<Product> = Vec::new();
        for r in read(include_str!("../data/holdowns.csv")) {
            let row = PostRow { post: num(&r, "post"), depth: num(&r, "depth"), df: num(&r, "df"), spf: num(&r, "spf"), deflection: num(&r, "deflection") };
            let model = text(&r, "model");
            if let Some(Product { make: Make::Holdown { rows, .. }, .. }) = out.iter_mut().find(|p| p.model == model) {
                rows.push(row);
                continue;
            }
            out.push(Product {
                model,
                table: Table::Holdown,
                replaced_by: Some(text(&r, "replaced_by")).filter(|t| !t.is_empty()),
                gauge: whole(&r, "gauge"),
                width: num(&r, "w"),
                make: Make::Holdown {
                    height: num(&r, "h"),
                    base: num(&r, "b"),
                    centerline: num(&r, "cl"),
                    anchor: num(&r, "anchor"),
                    screws: whole(&r, "screws"),
                    screw: text(&r, "screw"),
                    rows: vec![row],
                },
            });
        }
        let loads = read(include_str!("../data/cast_strap_loads.csv"));
        for r in read(include_str!("../data/cast_straps.csv")) {
            let model = text(&r, "model");
            let base = model.trim_end_matches("RJ").to_string();
            let rows = loads
                .iter()
                .filter(|l| l["base"] == base)
                .map(|l| CastRow {
                    stem: num(l, "stem"),
                    seismic: l["design"] == "seismic",
                    nails: whole(l, "nails"),
                    loads: [["uncracked_mid", "uncracked_corner", "uncracked_end"], ["cracked_mid", "cracked_corner", "cracked_end"]].map(|c| c.map(|n| num(l, n))),
                })
                .collect();
            out.push(Product {
                model,
                table: if r["rim"] == "yes" { Table::RimStrap } else { Table::CastStrap },
                replaced_by: None,
                gauge: whole(&r, "gauge"),
                width: 3.0,
                // Over sheathing, the larger of the maker's two.
                make: Make::Cast { above: num(&r, "length"), embed: num(&r, "embed"), deflection: num(&r, "sheathed"), rows },
            });
        }
        let spans = read(include_str!("../data/strap_spans.csv"));
        for r in read(include_str!("../data/straps.csv")) {
            let model = text(&r, "model");
            let rows = spans
                .iter()
                .filter(|s| s["model"] == model)
                .map(|s| SpanRow { clear: num(s, "clear"), nails: whole(s, "nails"), df: num(s, "df"), spf: num(s, "spf") })
                .collect();
            out.push(Product {
                model,
                table: Table::FloorStrap,
                replaced_by: None,
                gauge: whole(&r, "gauge"),
                width: num(&r, "w"),
                make: Make::Strap { length: num(&r, "length"), nail: text(&r, "nail"), post: num(&r, "post"), rows },
            });
        }
        for r in read(include_str!("../data/coils.csv")) {
            out.push(Product {
                model: text(&r, "model"),
                table: Table::FloorStrap,
                replaced_by: None,
                gauge: whole(&r, "gauge"),
                width: num(&r, "w"),
                make: Make::Coil {
                    nail: text(&r, "nail"),
                    load: num(&r, "load"),
                    df: (whole(&r, "nails_df"), num(&r, "end_df")),
                    spf: (whole(&r, "nails_spf"), num(&r, "end_spf")),
                },
            });
        }
        out
    })
}

/// The product a value names by its first word (`HDU5-SDS2.5 with SSTB
/// anchor`), its screws left off or not (`HDU5`).
pub fn find(text: &str) -> Option<&'static Product> {
    let word = text.split_whitespace().next()?;
    let short = |m: &str| m.split('-').next().unwrap_or(m).to_string();
    products()
        .iter()
        .find(|p| p.model.eq_ignore_ascii_case(word))
        .or_else(|| products().iter().find(|p| !word.contains('-') && short(&p.model).eq_ignore_ascii_case(word)))
}

/// A strap nailed flat across the corner of an opening, half its nails each
/// side of the corner.
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningStrap {
    pub model: String,
    /// Allowable tension, pounds.
    pub allowable: f64,
    pub fasteners: String,
    /// The whole strap, inches; for a coil, the two nailed ends.
    pub length: f64,
    /// Cut to any length on site.
    pub coil: bool,
    pub width: f64,
}

/// The straps for the corners of an opening, the least they hold first:
/// MSTA straps (Douglas fir-larch or southern pine only, as ESR-2105 rates
/// them) and coils cut to length.
pub fn opening_straps(dense: bool) -> Vec<OpeningStrap> {
    let mut out: Vec<OpeningStrap> = Vec::new();
    if dense {
        out.extend(read(include_str!("../data/opening_straps.csv")).iter().map(|r| OpeningStrap {
            model: text(r, "model"),
            allowable: num(r, "load"),
            fasteners: format!("({}) {} nails", whole(r, "nails"), text(r, "nail")),
            length: num(r, "length"),
            coil: false,
            width: num(r, "w"),
        }));
    }
    out.extend(products().iter().filter_map(|p| match &p.make {
        Make::Coil { nail, load, df, spf } => {
            let (nails, end) = if dense { *df } else { *spf };
            Some(OpeningStrap { model: p.model.clone(), allowable: *load, fasteners: format!("({nails}) {nail} nails"), length: 2.0 * end, width: p.width, coil: true })
        }
        _ => None,
    }));
    out.sort_by(|a, b| a.allowable.total_cmp(&b.allowable));
    out
}

/// One line of a table as it is offered at a site.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub product: &'static Product,
    pub rating: Result<Rating, String>,
    /// It holds the uplift asked for (true when none is given).
    pub enough: bool,
    /// The lightest-loaded one still sold that holds the uplift.
    pub best: bool,
}

/// Every product of `table` at `s`, the least it holds first; those that do
/// not fit last.
pub fn offers(table: Table, s: &Site) -> Vec<Offer> {
    let mut out: Vec<Offer> = products()
        .iter()
        .filter(|p| p.table == table)
        .map(|product| {
            let rating = product.rate(s);
            let enough = rating.as_ref().is_ok_and(|r| s.uplift.is_none_or(|u| r.allowable >= u));
            Offer { product, rating, enough, best: false }
        })
        .collect();
    let load = |o: &Offer| o.rating.as_ref().map_or(f64::MAX, |r| r.allowable);
    out.sort_by(|a, b| load(a).total_cmp(&load(b)));
    if s.uplift.is_some()
        && let Some(o) = out.iter_mut().find(|o| o.enough && o.product.replaced_by.is_none())
    {
        o.best = true;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds(model: &str, s: &Site) -> f64 {
        find(model).unwrap().rate(s).unwrap().allowable
    }

    #[test]
    fn every_product_reads_and_has_rows() {
        for p in products() {
            let n = match &p.make {
                Make::Holdown { rows, .. } => rows.len(),
                Make::Cast { rows, .. } => {
                    assert_eq!(rows.len(), 4, "{}", p.model);
                    rows.len()
                }
                Make::Strap { rows, .. } => rows.len(),
                Make::Coil { .. } => 1,
            };
            assert!(n > 0, "{}", p.model);
            assert_eq!(find(&p.model).map(|f| &f.model), Some(&p.model));
        }
        assert_eq!(products().len(), 12 + 6 + 10 + 8);
    }

    #[test]
    fn opening_straps_are_in_order_and_msta_needs_dense_wood() {
        let df = opening_straps(true);
        assert!(df.windows(2).all(|w| w[0].allowable <= w[1].allowable));
        let first = |need: f64| df.iter().find(|s| s.allowable >= need).unwrap().model.clone();
        assert_eq!((first(1600.0), first(2000.0), first(3000.0)), ("MSTA24".to_string(), "MSTA30".to_string(), "CMSTC16".to_string()));
        assert!(opening_straps(false).iter().all(|s| !s.model.starts_with("MSTA")));
    }

    /// What must be so of any such table, to catch a slip of the pen.
    #[test]
    fn the_tables_agree_with_themselves() {
        for p in products() {
            match &p.make {
                Make::Holdown { rows, .. } => assert!(rows.iter().all(|r| r.spf < r.df), "{}", p.model),
                Make::Cast { rows, .. } => {
                    for r in rows {
                        for [mid, corner, end] in r.loads {
                            assert!(mid >= corner && corner >= end, "{} {r:?}", p.model);
                        }
                        assert!((0..3).all(|k| r.loads[0][k] >= r.loads[1][k]), "{} {r:?}", p.model);
                    }
                }
                Make::Strap { rows, .. } => {
                    for w in rows.windows(2) {
                        assert!(w[0].clear < w[1].clear && w[0].nails >= w[1].nails && w[0].df >= w[1].df && w[0].spf >= w[1].spf, "{} {w:?}", p.model);
                    }
                    assert!(rows.iter().all(|r| r.spf <= r.df), "{}", p.model);
                }
                Make::Coil { df, spf, .. } => assert!(df.0 <= spf.0 && df.1 <= spf.1, "{}", p.model),
            }
        }
    }

    #[test]
    fn a_holdown_is_rated_by_its_post_and_wood() {
        let s = Site { dense: true, ..Site::default() };
        assert_eq!(holds("HDU5", &s), 5645.0);
        assert_eq!(holds("HDU5-SDS2.5 with SSTB anchor", &Site::default()), 4340.0);
        assert_eq!(holds("HDU8", &Site { post: 5.5, ..s.clone() }), 7870.0);
        let no = find("HDU14").unwrap().rate(&s).unwrap_err();
        assert!(no.contains("5 1/2\""), "{no}");
        // A 6x6 post holds more than two 2x4s of the same thickness.
        assert_eq!(holds("HDU14", &Site { post: 5.5, depth: 5.5, ..s }), 14445.0);
        assert!(find("HDU7").is_none() && find("").is_none());
    }

    #[test]
    fn a_cast_strap_is_rated_by_its_concrete() {
        assert_eq!(holds("STHD14", &Site::default()), 2685.0);
        let good = Site { stem: 8.0, place: 0, seismic: false, cracked: false, ..Site::default() };
        assert_eq!(holds("STHD14", &good), 5285.0);
        assert_eq!(holds("STHD14RJ", &good), 5285.0);
        // Ten inches of concrete is not in the table; eight's row is.
        assert_eq!(holds("STHD10", &Site { stem: 10.0, ..good.clone() }), 4755.0);
        let far = Site { clear: Some(18.0), ..good.clone() };
        assert!(find("STHD14RJ").unwrap().rate(&far).is_err());
        assert!(find("STHD14").unwrap().rate(&Site { stem: 5.0, ..good }).is_err());
    }

    #[test]
    fn a_strap_takes_the_next_longer_clear_span() {
        let s = |clear| Site { dense: true, clear: Some(clear), ..Site::default() };
        assert_eq!(holds("MSTC52", &s(16.0)), 4610.0);
        assert_eq!(holds("MSTC52", &s(17.1)), 4225.0);
        assert!(find("MSTC52").unwrap().rate(&s(25.0)).is_err());
        // An MST's nails can split a post under 3 1/2".
        assert!(find("MST48").unwrap().rate(&s(16.0)).unwrap_err().contains("split"));
        assert_eq!(holds("MST48", &Site { post: 3.5, ..s(16.0) }), 4200.0);
        assert_eq!(holds("MSTA49", &s(18.0)), 2020.0);
        // A coil is cut to suit: both ends and the span.
        let r = find("CS16").unwrap().rate(&s(17.0)).unwrap();
        assert_eq!((r.allowable, r.length), (1705.0, Some(39.0)));
    }

    #[test]
    fn the_smallest_that_holds_it_is_marked_and_not_one_being_replaced() {
        let s = Site::of([("post", "3 1/2\""), ("species", "DF/SP"), ("uplift", "4,200 lb")]).unwrap();
        let o = offers(Table::Holdown, &s);
        let best: Vec<_> = o.iter().filter(|o| o.best).map(|o| o.product.model.as_str()).collect();
        assert_eq!(best, ["HDUE5-SDS3"]);
        assert!(o.iter().any(|o| o.product.model == "HDU4-SDS2.5" && o.enough));
        assert!(!offers(Table::Holdown, &Site::default()).iter().any(|o| o.best));
    }

    #[test]
    fn values_are_read_or_refused() {
        assert_eq!(pounds("4.2 kip"), Some(4200.0));
        assert_eq!(pounds("4200 plf"), None);
        assert_eq!(Site::of([("uplift", NOT_GIVEN)]).unwrap(), Site::default());
        assert!(Site::of([("species", "oak")]).unwrap_err().contains("DF/SP"));
        for t in Table::ALL {
            // What is not said is what the site starts from.
            let said: Vec<_> = t.asks().iter().chain(&["post", "uplift"]).map(|a| (*a, unsaid(a).unwrap())).collect();
            assert_eq!(Site::of(said).unwrap(), Site::default());
            for a in t.asks() {
                for c in choices(a) {
                    Site::of([(*a, *c)]).unwrap();
                }
            }
        }
        assert_eq!(Site::of([("place", "midwall")]).unwrap().place, 0);
        assert_eq!(Site::of([("place", "end of wall")]).unwrap().place, 2);
    }
}
