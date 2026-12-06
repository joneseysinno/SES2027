//! The office library that ships with SES: floors, a deck, a wall, a gable
//! roof, a built-up beam, a post, a footing and a few single parts. Company
//! items saved in the database sit beside these; a built-in is copied to
//! the company library to change it.

use super::item::{Category, Draw, Item, Level, Param, Piece, Role};

fn p(n: &str, v: &str, l: &str) -> Param {
    Param::new(n, v, l)
}

pub fn floor_tji() -> Item {
    Item {
        key: "floor-tji".into(),
        name: "Floor: 11-7/8\" I-joists @ 16\"".into(),
        level: Level::Assembly,
        category: Category::Floor,
        note: "Joists span y between the rims. Structural depth = joist + sheathing; flooring and ceiling are finishes and never add height.".into(),
        params: vec![
            p("L", "240", "Length along x, in"),
            p("W", "192", "Width along y (joist span), in"),
            p("joist_d", "11.875", "Joist depth, in"),
            p("joist_b", "1.75", "Joist flange width, in"),
            p("spacing", "16", "Joist spacing, in"),
            p("rim_b", "1.25", "Rim board thickness, in"),
            p("sheathing_t", "0.75", "Sheathing, in"),
            p("depth", "joist_d + sheathing_t", "Structural depth, in"),
            p("finish", "0", "Flooring on (1) or off (0)"),
            p("finish_t", "0.75", "Flooring, in"),
            p("ceiling", "0", "Ceiling below on (1) or off (0)"),
            p("ceiling_t", "0.625", "Ceiling, in"),
        ],
        pieces: vec![
            Piece::new("Rim S", Level::Element, ["0", "0", "0"], ["L", "rim_b", "joist_d"]).material("1-1/4\" LSL rim board"),
            Piece::new("Rim N", Level::Element, ["0", "W - rim_b", "0"], ["L", "rim_b", "joist_d"]).material("1-1/4\" LSL rim board"),
            Piece::new("Joists", Level::Element, ["min(i * spacing, L - joist_b)", "rim_b", "0"], ["joist_b", "W - 2 * rim_b", "joist_d"])
                .material("11-7/8\" I-joist")
                .repeat("ceil((L - joist_b) / spacing) + 1", ["0", "0", "0"])
                .draw(Draw::Dashed),
            Piece::new("Sheathing", Level::Element, ["0", "0", "joist_d"], ["L", "W", "sheathing_t"]).material("3/4\" T&G OSB").draw(Draw::Hidden),
            Piece::new("Flooring", Level::Element, ["0", "0", "depth"], ["L", "W", "finish_t"]).role(Role::Finish).when("finish").draw(Draw::Hidden),
            Piece::new("Ceiling", Level::Element, ["0", "0", "-ceiling_t"], ["L", "W", "ceiling_t"]).material("5/8\" gypsum").role(Role::Finish).when("ceiling").draw(Draw::Hidden),
        ],
    }
}

pub fn floor_2x10() -> Item {
    let mut f = floor_tji();
    f.key = "floor-2x10".into();
    f.name = "Floor: 2x10 @ 16\"".into();
    for (n, v) in [("joist_d", "9.25"), ("joist_b", "1.5"), ("rim_b", "1.5")] {
        if let Some(q) = f.params.iter_mut().find(|q| q.name == n) {
            q.value = v.into();
        }
    }
    f.pieces[0].material = "2x10 rim".into();
    f.pieces[1].material = "2x10 rim".into();
    f.pieces[2].material = "2x10 DF-L #2".into();
    f
}

pub fn deck() -> Item {
    Item {
        key: "deck-2x8".into(),
        name: "Deck: 2x8 @ 16\", 5/4 decking".into(),
        level: Level::Assembly,
        category: Category::Deck,
        note: "Joists span y; decking boards run along x.".into(),
        params: vec![
            p("L", "144", "Length along x, in"),
            p("W", "96", "Width along y (joist span), in"),
            p("joist_d", "7.25", "Joist depth, in"),
            p("joist_b", "1.5", "Joist width, in"),
            p("spacing", "16", "Joist spacing, in"),
            p("decking_t", "1", "Decking, in"),
            p("board_w", "5.5", "Board width, in"),
            p("gap", "0.25", "Gap between boards, in"),
            p("depth", "joist_d + decking_t", "Structural depth, in"),
        ],
        pieces: vec![
            Piece::new(
                "Ledger",
                Level::Element,
                ["0", "0", "0"],
                ["L", "joist_b", "joist_d"],
            )
            .material("2x8 ledger"),
            Piece::new(
                "Rim",
                Level::Element,
                ["0", "W - joist_b", "0"],
                ["L", "joist_b", "joist_d"],
            )
            .material("2x8 rim"),
            Piece::new(
                "Joists",
                Level::Element,
                ["min(i * spacing, L - joist_b)", "joist_b", "0"],
                ["joist_b", "W - 2 * joist_b", "joist_d"],
            )
            .material("2x8 DF-L #2")
            .repeat("ceil((L - joist_b) / spacing) + 1", ["0", "0", "0"])
            .draw(Draw::Dashed),
            Piece::new(
                "Decking",
                Level::Element,
                ["0", "i * (board_w + gap)", "joist_d"],
                ["L", "min(board_w, W - i * (board_w + gap))", "decking_t"],
            )
            .material("5/4 deck board")
            .repeat("ceil(W / (board_w + gap))", ["0", "0", "0"])
            .draw(Draw::Hidden),
        ],
    }
}

pub fn wall() -> Item {
    Item {
        key: "wall-2x6".into(),
        name: "Wall: 2x6 @ 16\", 9' plate".into(),
        level: Level::Assembly,
        category: Category::Wall,
        note: "Runs along x; thickness along +y (the inside). The plate height drives the stud length.".into(),
        params: vec![
            p("L", "192", "Length along x, in"),
            p("plate_h", "108", "Plate height, in"),
            p("stud_b", "1.5", "Stud thickness, in"),
            p("stud_d", "5.5", "Stud depth (wall thickness), in"),
            p("spacing", "16", "Stud spacing, in"),
            p("plate_t", "1.5", "Plate thickness, in"),
            p("stud_l", "plate_h - 3 * plate_t", "Stud length (cut to suit), in"),
            p("sheathing", "1", "Sheathing on (1) or off (0)"),
            p("sheathing_t", "0.4375", "Sheathing, in"),
            p("drywall", "1", "Drywall on (1) or off (0)"),
            p("drywall_t", "0.5", "Drywall, in"),
        ],
        pieces: vec![
            Piece::new("Sole plate", Level::Element, ["0", "0", "0"], ["L", "stud_d", "plate_t"]).material("2x6 PT"),
            Piece::new("Studs", Level::Element, ["min(i * spacing, L - stud_b)", "0", "plate_t"], ["stud_b", "stud_d", "stud_l"])
                .material("2x6 SPF stud")
                .repeat("ceil((L - stud_b) / spacing) + 1", ["0", "0", "0"]),
            Piece::new("Top plates", Level::Element, ["0", "0", "plate_h - 2 * plate_t"], ["L", "stud_d", "2 * plate_t"]),
            Piece::new("Lower top plate", Level::Part, ["0", "0", "plate_h - 2 * plate_t"], ["L", "stud_d", "plate_t"]).material("2x6").of("Top plates"),
            Piece::new("Upper top plate", Level::Part, ["0", "0", "plate_h - plate_t"], ["L", "stud_d", "plate_t"]).material("2x6").of("Top plates"),
            Piece::new("Sheathing", Level::Element, ["0", "-sheathing_t", "0"], ["L", "sheathing_t", "plate_h"]).material("7/16\" OSB").when("sheathing"),
            Piece::new("Drywall", Level::Element, ["0", "stud_d", "0"], ["L", "drywall_t", "plate_h"]).material("1/2\" gypsum").role(Role::Finish).when("drywall"),
        ],
    }
}

pub fn roof_gable() -> Item {
    let s_len = "(run - ridge_b / 2 + overhang) / cos(t)";
    Item {
        key: "roof-gable".into(),
        name: "Roof: gable, 2x10 rafters @ 24\"".into(),
        level: Level::Assembly,
        category: Category::Roof,
        note: "Ridge along x. Bears at z = 0 on the walls at y = 0 and y = W (outside faces)."
            .into(),
        params: vec![
            p("L", "240", "Length along the ridge (x), in"),
            p("W", "192", "Span, wall to wall (y), in"),
            p("pitch", "8", "Pitch, in per 12"),
            p("overhang", "12", "Eave overhang, in"),
            p("spacing", "24", "Rafter spacing, in"),
            p("raf_b", "1.5", "Rafter width, in"),
            p("raf_d", "9.25", "Rafter depth, in"),
            p("ridge_b", "1.5", "Ridge board width, in"),
            p("sheathing_t", "0.625", "Roof sheathing, in"),
            p("t", "atan(pitch / 12)", "Slope angle, radians"),
            p("run", "W / 2", "Run to the ridge, in"),
        ],
        pieces: vec![
            Piece::new(
                "Rafters S",
                Level::Element,
                [
                    "min(i * spacing, L - raf_b)",
                    "-overhang",
                    "-overhang * tan(t)",
                ],
                ["raf_b", s_len, "raf_d"],
            )
            .material("2x10 DF-L #2")
            .tilt("deg(t)")
            .repeat("ceil((L - raf_b) / spacing) + 1", ["0", "0", "0"])
            .draw(Draw::Dashed),
            Piece::new(
                "Rafters N",
                Level::Element,
                [
                    "min(i * spacing, L - raf_b)",
                    "run + ridge_b / 2",
                    "(run - ridge_b / 2) * tan(t)",
                ],
                ["raf_b", s_len, "raf_d"],
            )
            .material("2x10 DF-L #2")
            .tilt("-deg(t)")
            .repeat("ceil((L - raf_b) / spacing) + 1", ["0", "0", "0"])
            .draw(Draw::Dashed),
            Piece::new(
                "Ridge",
                Level::Element,
                ["0", "run - ridge_b / 2", "(run - ridge_b / 2) * tan(t)"],
                ["L", "ridge_b", "raf_d / cos(t) + 1.5"],
            )
            .material("2x12 ridge board"),
            Piece::new(
                "Sheathing S",
                Level::Element,
                [
                    "0",
                    "-overhang - raf_d * sin(t)",
                    "-overhang * tan(t) + raf_d * cos(t)",
                ],
                ["L", s_len, "sheathing_t"],
            )
            .material("5/8\" plywood")
            .tilt("deg(t)")
            .draw(Draw::Hidden),
            Piece::new(
                "Sheathing N",
                Level::Element,
                [
                    "0",
                    "run + ridge_b / 2 + raf_d * sin(t)",
                    "(run - ridge_b / 2) * tan(t) + raf_d * cos(t)",
                ],
                ["L", s_len, "sheathing_t"],
            )
            .material("5/8\" plywood")
            .tilt("-deg(t)")
            .draw(Draw::Hidden),
        ],
    }
}

pub fn beam_lvl() -> Item {
    Item {
        key: "beam-lvl".into(),
        name: "Beam: built-up 1-3/4\" LVL".into(),
        level: Level::Element,
        category: Category::Beam,
        note: "One element made of plies (parts).".into(),
        params: vec![
            p("L", "144", "Length, in"),
            p("plies", "3", "Plies"),
            p("ply_b", "1.75", "Ply thickness, in"),
            p("d", "11.875", "Depth, in"),
        ],
        pieces: vec![
            Piece::new(
                "Beam",
                Level::Element,
                ["0", "0", "0"],
                ["L", "plies * ply_b", "d"],
            )
            .draw(Draw::Shaded),
            Piece::new(
                "Ply",
                Level::Part,
                ["0", "i * ply_b", "0"],
                ["L", "ply_b", "d"],
            )
            .material("1-3/4\" LVL")
            .of("Beam")
            .repeat("plies", ["0", "0", "0"])
            .draw(Draw::Shaded),
        ],
    }
}

pub fn post() -> Item {
    Item {
        key: "post-6x6".into(),
        name: "Post: 6x6".into(),
        level: Level::Element,
        category: Category::Post,
        note: String::new(),
        params: vec![p("H", "96", "Height, in"), p("b", "5.5", "Size, in")],
        pieces: vec![
            Piece::new(
                "Post",
                Level::Element,
                ["-b / 2", "-b / 2", "0"],
                ["b", "b", "H"],
            )
            .material("6x6 DF-L #1")
            .draw(Draw::Shaded),
        ],
    }
}

pub fn footing() -> Item {
    Item {
        key: "footing-pad".into(),
        name: "Footing: square pad".into(),
        level: Level::Element,
        category: Category::Footing,
        note: "Centred on its point; its top is z = 0.".into(),
        params: vec![p("B", "24", "Width, in"), p("T", "12", "Thickness, in")],
        pieces: vec![
            Piece::new(
                "Pad",
                Level::Element,
                ["-B / 2", "-B / 2", "-T"],
                ["B", "B", "T"],
            )
            .material("Concrete, f'c 2500 psi"),
        ],
    }
}

pub fn part_lvl_ply() -> Item {
    Item {
        key: "part-lvl-ply".into(),
        name: "Part: 1-3/4\" LVL ply".into(),
        level: Level::Part,
        category: Category::Beam,
        note: String::new(),
        params: vec![p("L", "144", "Length, in"), p("d", "11.875", "Depth, in")],
        pieces: vec![
            Piece::new("Ply", Level::Part, ["0", "0", "0"], ["L", "1.75", "d"])
                .material("1-3/4\" LVL")
                .draw(Draw::Shaded),
        ],
    }
}

pub fn part_board() -> Item {
    Item {
        key: "part-2x".into(),
        name: "Part: dimension board".into(),
        level: Level::Part,
        category: Category::Other,
        note: "A single 2x piece lying flat along x.".into(),
        params: vec![
            p("L", "96", "Length, in"),
            p("b", "1.5", "Thickness, in"),
            p("d", "5.5", "Width, in"),
        ],
        pieces: vec![
            Piece::new("Board", Level::Part, ["0", "0", "0"], ["L", "d", "b"])
                .material("2x lumber"),
        ],
    }
}

/// Every built-in item, in palette order.
pub fn all() -> Vec<Item> {
    vec![
        floor_tji(),
        floor_2x10(),
        deck(),
        wall(),
        roof_gable(),
        beam_lvl(),
        post(),
        footing(),
        part_lvl_ply(),
        part_board(),
    ]
}

pub fn find(key: &str) -> Option<Item> {
    all().into_iter().find(|i| i.key == key)
}

/// A two-storey box with a deck on a beam and posts: the starter drawing
/// and the shape the tests read.
pub fn sample_drawing() -> super::model::Drawing {
    use super::model::{Drawing, Placed};
    let mut d = Drawing {
        name: "Two-storey starter".into(),
        items: Vec::new(),
    };
    let mut put = |p: Placed, key: &str| {
        let mut p = p;
        p.source = format!("builtin:{key}");
        d.items.push(p);
    };
    put(
        Placed::new("a1", floor_tji()).named("Main floor"),
        "floor-tji",
    );
    let _ = &mut put;
    let mut d2 = d;
    let w = wall();
    d2.walls_around("a1", &w).expect("walls");
    let lower: Vec<String> = d2.items.iter().skip(1).map(|p| p.id.clone()).collect();
    let id = d2.next_id();
    let mut f2 = Placed::new(&id, floor_tji()).named("Upper floor");
    f2.on = lower.clone();
    f2.source = "builtin:floor-tji".into();
    d2.items.push(f2);
    d2.walls_around(&id, &w).expect("walls");
    let upper: Vec<String> = d2.items.iter().skip(6).map(|p| p.id.clone()).collect();
    let rid = d2.next_id();
    let mut roof = Placed::new(&rid, roof_gable()).named("Main roof");
    roof.on = upper;
    roof.source = "builtin:roof-gable".into();
    d2.items.push(roof);
    // A deck off the south side: footings, posts, a beam, the deck, its
    // top level with the main floor.
    for (fid, x) in [("f1", 12.0), ("f2", 132.0)] {
        let mut f = Placed::new(fid, footing())
            .named(&format!(
                "Deck footing {}",
                if x < 50.0 { "W" } else { "E" }
            ))
            .at(x, -84.0);
        f.z = -36.0;
        f.source = "builtin:footing-pad".into();
        d2.items.push(f);
    }
    for (id, name, x, f) in [
        ("p1", "Deck post W", 12.0, "f1"),
        ("p2", "Deck post E", 132.0, "f2"),
    ] {
        let mut p = Placed::new(id, post())
            .named(name)
            .at(x, -84.0)
            .on(&[f])
            .set("H", "33.125");
        p.source = "builtin:post-6x6".into();
        d2.items.push(p);
    }
    let mut beam = Placed::new("b1", beam_lvl())
        .named("Deck beam")
        .at(0.0, -87.0)
        .on(&["p1", "p2"]);
    beam.set.insert("d".into(), "7.25".into());
    beam.source = "builtin:beam-lvl".into();
    d2.items.push(beam);
    let mut deck = Placed::new("d1", super::builtins::deck())
        .named("Deck")
        .at(0.0, -84.0)
        .on(&["b1"]);
    deck.set.insert("W".into(), "84".into());
    deck.source = "builtin:deck-2x8".into();
    d2.items.push(deck);
    d2
}
