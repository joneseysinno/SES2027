//! A small picture of every detail in the library, so one is picked by eye.
//! Schematic, not to scale: wood is tan (an X is a cut end), steel blue,
//! concrete grey, foam pale, fasteners dark.

/// Pictures are this wide and high.
pub const ART: &str = "0 0 80 64";

pub const ART_CSS: &str = r#"
.lib-art { width: 80px; height: 64px; flex: none; border-radius: 4px; background: #f4f6f8; }
.lib-art * { vector-effect: non-scaling-stroke; }
.lib-art .w { fill: #e2bd8c; stroke: #8d6334; stroke-width: 1; }
.lib-art .x { fill: none; stroke: #b58a55; stroke-width: 0.8; }
.lib-art .p { fill: #f0d9b5; stroke: #8d6334; stroke-width: 1; }
.lib-art .c { fill: #c3c7cc; stroke: #6b7178; stroke-width: 1; }
.lib-art .f { fill: #e8f1f8; stroke: #9db4c6; stroke-width: 1; }
.lib-art .s { fill: #6f93bd; stroke: #2f4b6b; stroke-width: 1; }
.lib-art .o { fill: #f4f6f8; stroke: #6b7178; stroke-width: 1; }
.lib-art .n { fill: none; stroke: #1f2933; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
"#;

#[derive(Default)]
struct Art(String);

impl Art {
    fn rect(mut self, class: &str, [x, y, w, h]: [i32; 4]) -> Art {
        self.0 += &format!(r#"<rect class="{class}" x="{x}" y="{y}" width="{w}" height="{h}"/>"#);
        self
    }
    fn path(mut self, class: &str, d: &str) -> Art {
        self.0 += &format!(r#"<path class="{class}" d="{d}"/>"#);
        self
    }
    /// Lumber seen from the side.
    fn wood(self, r: [i32; 4]) -> Art {
        self.rect("w", r)
    }
    /// Lumber cut across.
    fn cut(self, r: [i32; 4]) -> Art {
        let [x, y, w, h] = r;
        self.rect("w", r).path("x", &format!("M{x} {y}l{w} {h}M{} {y}l-{w} {h}", x + w))
    }
    fn ply(self, r: [i32; 4]) -> Art {
        self.rect("p", r)
    }
    fn concrete(self, r: [i32; 4]) -> Art {
        self.rect("c", r)
    }
    fn steel(self, r: [i32; 4]) -> Art {
        self.rect("s", r)
    }
    /// An ICF wall cut across: foam, concrete, foam.
    fn icf(self, [x, y, w, h]: [i32; 4]) -> Art {
        self.rect("f", [x, y, 6, h]).concrete([x + 6, y, w - 12, h]).rect("f", [x + w - 6, y, 6, h])
    }
    /// An I-joist from the side.
    fn i_joist(self, [x, y, w, h]: [i32; 4]) -> Art {
        self.ply([x, y, w, h]).wood([x, y, w, 5]).wood([x, y + h - 5, w, 5])
    }
    /// Two top plates and a stud under them.
    fn wall(self, x: i32, y: i32, w: i32) -> Art {
        self.cut([x, y, w, 5]).cut([x, y + 5, w, 5]).wood([x, y + 10, w, 60 - y - 10])
    }
    /// Nails or bolts down from `y`, one at each `x`.
    fn down(self, xs: &[i32], y: i32, long: i32) -> Art {
        let d: String = xs.iter().map(|x| format!("M{} {y}h6m-3 0v{long}", x - 3)).collect();
        self.path("n", &d)
    }
    /// Nails or bolts to the right from `x`, one at each `y`.
    fn across(self, ys: &[i32], x: i32, long: i32) -> Art {
        let d: String = ys.iter().map(|y| format!("M{x} {}v6m0 -3h{long}", y - 3)).collect();
        self.path("n", &d)
    }
    /// Nail heads seen from above.
    fn heads(self, at: &[[i32; 2]]) -> Art {
        let d: String = at.iter().map(|[x, y]| format!("M{x} {y}h0.1")).collect();
        self.path("n", &d)
    }
}

/// The picture of a detail, by the last part of its id; the project's own
/// copies are asked for by what they were copied or varied from.
fn drawn(id: &str) -> Option<String> {
    let a = Art::default;
    let hung = || a().cut([8, 10, 14, 40]).wood([22, 14, 54, 30]);
    let hanger = |x: Art| x.path("s", "M22 20H27V44H44V48H22Z");
    let ledger = || {
        a().ply([4, 10, 44, 4]).wood([4, 14, 34, 22]).cut([38, 14, 9, 22]).ply([47, 4, 4, 56]).cut([51, 14, 9, 22]).wood([60, 14, 16, 22])
    };
    let on_footing = || {
        a().concrete([10, 42, 60, 18]).cut([30, 36, 20, 6]).wood([30, 4, 20, 32]).path("n", "M37 33h6M40 33v20h5")
    };
    let top = || {
        a().wall(30, 32, 20).wood([4, 14, 72, 18]).cut([30, 14, 20, 18]).ply([4, 10, 72, 4]).down(&[36, 44], 9, 12)
    };
    let sheet = |every: i32| {
        let mut at = Vec::new();
        for x in [12, 40, 68] {
            let gap = if x == 40 { every * 2 } else { every };
            at.extend((10..=54).step_by(gap as usize).map(|y| [x, y]));
        }
        a().ply([6, 5, 68, 54]).path("x", "M8 5V59M16 5V59M36 5V59M44 5V59M64 5V59M72 5V59").heads(&at)
    };
    let art = match id.rsplit('/').next().unwrap_or(id) {
        "beam-on-wood-wall" => a()
            .wood([4, 30, 72, 5]).wood([4, 35, 72, 5]).wood([8, 40, 5, 20]).wood([35, 40, 5, 20]).wood([40, 40, 5, 20]).wood([67, 40, 5, 20])
            .cut([32, 6, 16, 24]).steel([44, 14, 4, 38]),
        "beam-pocket-icf" => a().icf([32, 4, 36, 56]).rect("o", [32, 18, 22, 22]).steel([38, 37, 16, 3]).wood([4, 20, 46, 17]),
        "deck-ledger" => ledger().across(&[20, 30], 35, 24),
        "deck-ledger-lateral" => ledger().across(&[18], 35, 24).steel([18, 27, 8, 6]).path("n", "M22 30H72M72 27v6"),
        "floor-on-icf-top" => a()
            .icf([22, 36, 36, 24]).cut([28, 31, 24, 5]).cut([28, 13, 7, 18]).wood([35, 13, 41, 18]).ply([26, 9, 50, 4]).path("n", "M41 28h6M44 28v22h5"),
        "floor-to-icf-ledger" => a()
            .icf([4, 4, 34, 56]).cut([38, 20, 9, 22]).wood([47, 20, 29, 22]).ply([38, 16, 38, 4]).path("n", "M50 28v6M50 31H20v5").steel([18, 13, 44, 3]),
        "floor-to-wall-top" => top().path("s", "M50 20h4v16h-4z"),
        "floor-to-wall-top-ltp4" => top().steel([49, 21, 6, 19]).heads(&[[52, 25], [52, 30], [52, 36]]),
        "icf-on-footing" => a().concrete([8, 44, 64, 16]).icf([22, 4, 36, 40]).path("n", "M36 16V54h-8M44 16V54h8"),
        "slab-on-icf" => a().icf([10, 24, 36, 36]).concrete([10, 10, 66, 14]).path("n", "M28 50V16H60"),
        "wall-on-floor" => a().wood([4, 44, 72, 16]).ply([4, 40, 72, 4]).cut([30, 34, 20, 6]).wood([30, 4, 20, 30]).down(&[35, 45], 33, 18),
        "wall-on-footing" => on_footing(),
        "wall-on-footing-holdowns" => on_footing().path("s", "M50 12h4v14h8v5H50z").path("n", "M55 24h6M58 24v30h5"),
        // A holdown strap up the wall's face from inside the concrete.
        "wall-on-footing-straps" => a()
            .concrete([4, 38, 72, 22]).wood([4, 33, 72, 5]).wood([10, 4, 14, 29]).wood([50, 4, 8, 29]).steel([13, 8, 8, 30])
            .path("n", "M13 39v14h8V39").heads(&[[17, 13], [17, 19], [17, 25]]),
        "wall-on-floor-rim-straps" => a()
            .concrete([4, 46, 72, 14]).wood([4, 28, 72, 18]).wood([4, 23, 72, 5]).wood([10, 2, 14, 21]).wood([50, 2, 8, 21]).steel([13, 5, 8, 41])
            .path("n", "M13 47v9h8v-9").heads(&[[17, 9], [17, 14], [17, 19]]),
        "wall-on-floor-straps" => a()
            .wood([10, 2, 14, 16]).wood([50, 2, 8, 16]).wood([4, 18, 72, 4]).wood([4, 22, 72, 16]).wood([4, 38, 72, 6]).wood([10, 44, 14, 18]).wood([50, 44, 8, 18])
            .steel([13, 5, 8, 54]).heads(&[[17, 9], [17, 14], [17, 49], [17, 54]]),
        "anchors" => a().concrete([4, 36, 72, 22]).wood([4, 28, 72, 8]).down(&[16, 40, 64], 26, 24),
        "clip" => a().wood([4, 40, 72, 16]).cut([28, 10, 14, 30]).path("s", "M42 22h4v18h14v4H42z").heads(&[[44, 27], [44, 34], [55, 42]]),
        "a35-each-block" => a()
            .concrete([4, 44, 72, 16]).wood([4, 36, 72, 8]).wood([12, 12, 56, 24]).steel([33, 24, 14, 19]).heads(&[[37, 28], [43, 28], [37, 40], [43, 40]]),
        "bearing-ijoist-1.75" => a().wall(6, 38, 22).i_joist([17, 10, 59, 28]).down(&[21], 31, 11).path("n", "M17 5h11M17 3v4M28 3v4"),
        "bearing-ijoist-3.5" => a().wall(6, 38, 22).i_joist([6, 10, 70, 28]).down(&[13, 21], 31, 11).path("n", "M6 5h22M6 3v4M28 3v4"),
        "bearing-sawn-1.5" => a().wall(6, 38, 22).wood([17, 12, 59, 26]).path("n", "M27 28L20 44M17 7h11M17 5v4M28 5v4"),
        "blocking-10d-4" => a().wood([10, 24, 60, 24]).ply([4, 19, 72, 5]).down(&[16, 24, 32, 40, 48, 56, 64], 17, 14),
        "hanger-face-mount" => hanger(hung()).heads(&[[24, 25], [24, 31], [24, 37], [35, 46]]),
        "top-flange-hanger" => hanger(hung()).steel([8, 6, 19, 4]).steel([22, 10, 5, 12]).heads(&[[13, 8], [18, 8]]),
        "header-face-nail-16d" => hung().cut([8, 50, 14, 10]).across(&[20, 29, 38], 5, 28),
        "header-hanger" => hanger(a().cut([4, 6, 9, 54]).cut([13, 6, 9, 54]).wood([22, 14, 54, 30])).heads(&[[24, 25], [24, 34]]),
        "ply-16d-12" => a().cut([22, 10, 12, 44]).cut([34, 10, 12, 44]).cut([46, 10, 12, 44]).across(&[20, 44], 19, 24).path("n", "M61 29v6M61 32H37"),
        "ply-ijoist-filler" => a()
            .ply([22, 10, 4, 44]).ply([54, 10, 4, 44]).cut([28, 17, 24, 30])
            .cut([14, 8, 20, 8]).cut([14, 48, 20, 8]).cut([46, 8, 20, 8]).cut([46, 48, 20, 8]).across(&[25, 39], 19, 40),
        "rim-end-nail-16d" => a().cut([10, 14, 9, 32]).wood([19, 14, 57, 32]).across(&[21, 30, 39], 7, 27),
        "rim-ijoist-10d" => a().cut([10, 14, 9, 32]).i_joist([19, 14, 57, 32]).across(&[17, 43], 7, 27),
        "rim-toenail-8d-6" => a().concrete([10, 48, 44, 12]).cut([10, 40, 44, 8]).cut([14, 8, 10, 32]).wood([24, 8, 52, 32]).path("n", "M27 30L16 46M24 28l5 3"),
        "sheathing-8d-6-12" => sheet(11),
        "sheathing-10d-6-12" => sheet(7),
        "joist-on-beam" => a()
            .wood([4, 36, 72, 22]).cut([10, 10, 9, 26]).cut([36, 10, 9, 26]).cut([62, 10, 9, 26])
            .path("s", "M19 26h3v10h7v3H19zM45 26h3v10h7v3H45z"),
        "nailing" => a().wood([4, 34, 72, 18]).wood([4, 24, 72, 10]).down(&[12, 26, 40, 54, 68], 21, 24),
        "post-base" => a().concrete([8, 42, 64, 18]).wood([31, 4, 18, 32]).path("s", "M27 20h4v16h18V20h4v20H27z").path("n", "M40 38v16h6M26 28h28"),
        "post-cap" => a().wood([31, 32, 18, 28]).wood([4, 10, 72, 20]).path("s", "M22 14h36v18h-9v10H31V32h-9z").heads(&[[28, 20], [40, 20], [52, 20], [36, 37], [44, 37]]),
        "straps" => a().wood([4, 6, 72, 22]).wood([4, 36, 72, 22]).steel([14, 12, 6, 40]).steel([37, 12, 6, 40]).steel([60, 12, 6, 40]).heads(&[[17, 17], [17, 47], [40, 17], [40, 47], [63, 17], [63, 47]]),
        "cap-plate" => a()
            .steel([31, 38, 18, 24]).steel([18, 34, 44, 4]).steel([4, 30, 72, 4]).steel([4, 8, 72, 22]).steel([4, 4, 72, 4]).down(&[24, 56], 27, 15),
        _ => return None,
    };
    Some(art.0)
}

/// The picture for the first of `ids` that has one, else two faces and a
/// question of what joins them.
pub fn art<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    ids.into_iter().find_map(drawn).unwrap_or_else(|| {
        Art::default()
            .rect("o", [6, 34, 68, 22])
            .rect("o", [26, 8, 28, 26])
            .path("n", "M26 34h28")
            .0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every detail the library comes with has a picture of its own.
    #[test]
    fn every_detail_has_its_picture() {
        let mut seen = std::collections::BTreeMap::new();
        for file in [
            include_str!("../../../crates/ses-system/kinds/building.protos"),
            include_str!("../../../crates/ses-system/kinds/framing.protos"),
        ] {
            for id in file.lines().filter_map(|l| l.strip_prefix("proto ")?.split_whitespace().next()) {
                if !id.starts_with("connection/") {
                    continue;
                }
                let d = drawn(id).unwrap_or_else(|| panic!("{id} has no picture"));
                if let Some(other) = seen.insert(d, id) {
                    panic!("{id} looks the same as {other}");
                }
            }
        }
        assert!(seen.len() > 30, "{}", seen.len());
        // A project's own variation shows what it came from.
        assert_eq!(art(["connection/mine", "connection/post-cap"]), drawn("post-cap").unwrap());
        assert!(art(["connection/mine"]).contains("rect"));
    }
}
