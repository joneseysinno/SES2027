//! The one catalog of the building.
//!
//! Criteria is the site and the building specifics that determine the
//! forces (wind speed, exposure, seismic hazard, risk category, enclosure,
//! materials, the dead and live load of a surface). This crate is the
//! structure those forces act on. A wall is a [`Thing::Wall`] at
//! [`Rank::Assembly`] (ADR 0136). A header is a [`Thing::Header`] at [`Rank::Element`],
//! a member of that wall. A ply is a [`Thing::Ply`] at [`Rank::Part`].
//!
//! A sheet, a template, or a calculator names a [`Thing`] from here. It
//! does not declare a wall, a beam, a header, or an opening of its own.
//! Older stores still use their own enums (`PartKind`, the drafting
//! `Kind`, a framing `MemberKind`). Each of those maps onto a [`Thing`],
//! and the map is exhaustive, so a new variant cannot compile until it
//! names something in this catalog.

use serde::{Deserialize, Serialize};

/// Where a thing sits in the building: system, assembly, element, part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rank {
    /// The building, or a function its assemblies share: gravity, lateral.
    System,
    /// Elements that act together: a wall, a floor, a roof, a foundation.
    Assembly,
    /// One member: a beam, a column, a footing, a header, a joist, a stud.
    Element,
    /// One piece of an element: a ply, a single body.
    Part,
}

impl Rank {
    pub const ALL: [Rank; 4] = [Rank::System, Rank::Assembly, Rank::Element, Rank::Part];

    pub fn name(self) -> &'static str {
        match self {
            Rank::System => "system",
            Rank::Assembly => "assembly",
            Rank::Element => "element",
            Rank::Part => "part",
        }
    }
}

/// One kind of thing in the building. The rank is fixed here, so a wall
/// cannot be stored as a part on one sheet and as a system on another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thing {
    Foundation,
    Footing,
    Floor,
    Wall,
    Roof,
    /// A beam that is its own system in the load path (a porch beam, a girder).
    /// A header is [`Thing::Header`], not a beam.
    Beam,
    /// A line of posts, one system. One post is [`Thing::Post`].
    PostLine,
    Header,
    Trimmer,
    King,
    Joist,
    Rim,
    Blocking,
    Stud,
    Plate,
    Truss,
    Rafter,
    Post,
    /// A window or other hole that framing answers. A door is [`Thing::Door`].
    Opening,
    Door,
    Sheathing,
    Finish,
    Insulation,
    Ceiling,
    Ply,
}

impl Thing {
    pub const ALL: [Thing; 25] = [
        Thing::Foundation,
        Thing::Footing,
        Thing::Floor,
        Thing::Wall,
        Thing::Roof,
        Thing::Beam,
        Thing::PostLine,
        Thing::Header,
        Thing::Trimmer,
        Thing::King,
        Thing::Joist,
        Thing::Rim,
        Thing::Blocking,
        Thing::Stud,
        Thing::Plate,
        Thing::Truss,
        Thing::Rafter,
        Thing::Post,
        Thing::Opening,
        Thing::Door,
        Thing::Sheathing,
        Thing::Finish,
        Thing::Insulation,
        Thing::Ceiling,
        Thing::Ply,
    ];

    pub fn rank(self) -> Rank {
        match self {
            Thing::Foundation
            | Thing::Floor
            | Thing::Wall
            | Thing::Roof
            | Thing::PostLine => Rank::Assembly,
            Thing::Beam
            | Thing::Footing
            | Thing::Header
            | Thing::Trimmer
            | Thing::King
            | Thing::Joist
            | Thing::Rim
            | Thing::Blocking
            | Thing::Stud
            | Thing::Plate
            | Thing::Truss
            | Thing::Rafter
            | Thing::Post
            | Thing::Opening
            | Thing::Door
            | Thing::Sheathing
            | Thing::Finish
            | Thing::Insulation
            | Thing::Ceiling => Rank::Element,
            Thing::Ply => Rank::Part,
        }
    }

    /// The kind-library path for this catalog entry. The library file is
    /// the definition; this is the typed name code uses to find it.
    pub fn kind_path(self) -> &'static str {
        match self {
            Thing::Foundation => "foundation",
            Thing::Footing => "support/footing",
            Thing::Floor => "floor",
            Thing::Wall => "wall",
            Thing::Roof => "roof",
            Thing::Beam => "system/beam",
            Thing::PostLine => "system/post-line",
            Thing::Header => "member/beam/header",
            Thing::Trimmer => "member/column/trimmer",
            Thing::King => "member/column/king",
            Thing::Joist => "member/beam/joist",
            Thing::Rim => "member/beam/rim",
            Thing::Blocking => "member/blocking",
            Thing::Stud => "member/column/stud",
            Thing::Plate => "member/plate",
            Thing::Truss => "member/truss",
            Thing::Rafter => "member/beam/rafter",
            Thing::Post => "member/column/post",
            Thing::Opening => "void/opening",
            Thing::Door => "filler/door",
            Thing::Sheathing => "plate/sheathing",
            Thing::Finish => "covering/finish",
            Thing::Insulation => "covering/insulation",
            Thing::Ceiling => "covering/ceiling",
            Thing::Ply => "plate/ply",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Thing::Foundation => "Foundation",
            Thing::Footing => "Footing",
            Thing::Floor => "Floor",
            Thing::Wall => "Wall",
            Thing::Roof => "Roof",
            Thing::Beam => "Beam",
            Thing::PostLine => "Post line",
            Thing::Header => "Header",
            Thing::Trimmer => "Trimmer",
            Thing::King => "King stud",
            Thing::Joist => "Joist",
            Thing::Rim => "Rim",
            Thing::Blocking => "Blocking",
            Thing::Stud => "Stud",
            Thing::Plate => "Plate",
            Thing::Truss => "Truss",
            Thing::Rafter => "Rafter",
            Thing::Post => "Post",
            Thing::Opening => "Opening",
            Thing::Door => "Door",
            Thing::Sheathing => "Sheathing",
            Thing::Finish => "Finish",
            Thing::Insulation => "Insulation",
            Thing::Ceiling => "Ceiling",
            Thing::Ply => "Ply",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_thing_has_one_rank_and_the_wall_is_an_assembly() {
        assert_eq!(Thing::ALL.len(), 25);
        assert_eq!(Thing::Wall.rank(), Rank::Assembly);
        assert_eq!(Thing::Beam.rank(), Rank::Element);
        assert_eq!(Thing::Header.rank(), Rank::Element);
        assert_eq!(Thing::King.rank(), Rank::Element);
        assert_eq!(Thing::Trimmer.rank(), Rank::Element);
        assert_eq!(Thing::Opening.rank(), Rank::Element);
        assert_eq!(Thing::Ply.rank(), Rank::Part);
        for thing in Thing::ALL {
            let _ = thing.rank();
            assert!(!thing.label().is_empty());
        }
    }

    #[test]
    fn kind_paths_are_unique() {
        let mut paths: Vec<_> = Thing::ALL.iter().map(|t| t.kind_path()).collect();
        assert!(paths.iter().all(|p| !p.is_empty() && !p.contains(' ')));
        paths.sort_unstable();
        paths.dedup();
        assert_eq!(paths.len(), Thing::ALL.len());
        assert_eq!(Thing::Header.kind_path(), "member/beam/header");
        assert_eq!(Thing::Beam.kind_path(), "system/beam");
        assert_eq!(Thing::Plate.kind_path(), "member/plate");
        assert_ne!(Thing::Sheathing.kind_path(), Thing::Plate.kind_path());
    }

    #[test]
    fn labels_are_unique() {
        let mut labels: Vec<_> = Thing::ALL.iter().map(|t| t.label()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), Thing::ALL.len());
    }
}
