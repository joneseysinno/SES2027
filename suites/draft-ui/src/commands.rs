//! The 3D window's commands (ADR 0187): one list of what can be done, each
//! with the two letters that run it, and which of them are at hand while a
//! tree is open. The dock, the wheel, the search and the full list are all
//! this one list, so a command is added in one place. Only what works in
//! the window is here.

use suite_draft::dto::LevelWordsDto;

/// What the left side lists, and so what a click in the model picks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tree {
    Systems,
    Assemblies,
    Members,
    Sheets,
}

impl Tree {
    pub const ALL: [Tree; 4] = [Tree::Systems, Tree::Assemblies, Tree::Members, Tree::Sheets];

    pub fn name(self) -> &'static str {
        match self {
            Tree::Systems => "Systems",
            Tree::Assemblies => "Assemblies",
            Tree::Members => "Members",
            Tree::Sheets => "Drawing set",
        }
    }

    /// Its name in the words of the project's library.
    pub fn called(self, words: &LevelWordsDto) -> String {
        match self {
            Tree::Assemblies => words.assembly.clone(),
            Tree::Members => words.member.clone(),
            _ => self.name().into(),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Tree::Systems => "M12 3v5M5 16v-3h14v3M12 8v5M2 16h6v5H2zM9 3h6v5H9zM16 16h6v5h-6z",
            Tree::Assemblies => "M4 4h16v16H4zM9.300 4v16M14.700 4v16",
            Tree::Members => "M5 4h14v3h-5v10h5v3H5v-3h5V7H5z",
            Tree::Sheets => "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6",
        }
    }
}

/// The four places on the right. What each is called and holds goes with the
/// tree being worked in; its place does not.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    /// What the picked thing is.
    What,
    /// What can be put in.
    Add,
    Checks,
    /// How the model looks.
    Looks,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::What, Side::Add, Side::Checks, Side::Looks];

    pub fn name(self, tree: Option<Tree>) -> &'static str {
        match (self, tree) {
            (Side::What, None) => "Properties",
            (Side::What, Some(Tree::Systems)) => "Load path",
            (Side::What, Some(Tree::Assemblies)) => "Assembly",
            (Side::What, Some(Tree::Members)) => "Member",
            (Side::What, Some(Tree::Sheets)) => "Picked on the sheet",
            (Side::Add, None) => "Library",
            (Side::Add, Some(Tree::Systems)) => "Load path parts",
            (Side::Add, Some(Tree::Assemblies)) => "Assembly library",
            (Side::Add, Some(Tree::Members)) => "Profiles",
            (Side::Add, Some(Tree::Sheets)) => "Read a PDF",
            (Side::Checks, Some(Tree::Systems)) => "Loads and checks",
            (Side::Checks, Some(Tree::Sheets)) => "To check",
            (Side::Checks, _) => "Calc sheets",
            (Side::Looks, Some(Tree::Sheets)) => "Sheet views",
            (Side::Looks, _) => "Views",
        }
    }

    pub fn icon(self, tree: Option<Tree>) -> &'static str {
        match (self, tree) {
            (Side::What, Some(Tree::Systems)) => "M12 2v13M7 10l5 5 5-5M4 20h16",
            (Side::What, _) => "M4 7h9M17 7h3M15 5v4M4 12h3M11 12h9M9 10v4M4 17h9M17 17h3M15 15v4",
            (Side::Add, Some(Tree::Sheets)) => "M6 3h8l4 4v14H6zM14 3v4h4M12 10v7M9 14l3 3 3-3",
            (Side::Add, Some(Tree::Members)) => "M5 4h14v3h-5v10h5v3H5v-3h5V7H5z",
            (Side::Add, _) => "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM16.500 13v7M13 16.500h7",
            (Side::Checks, Some(Tree::Sheets)) => "M6 3h12v18H6zM9 8l1.500 1.500L13 7M9 14l1.500 1.500L13 13M15 9h.1M15 15h.1",
            (Side::Checks, _) => "M5 3h14v18H5zM8 6h8v3H8zM8 13h.1M12 13h.1M16 13h.1M8 17h.1M12 17h.1M16 17h.1",
            (Side::Looks, _) => "M2 12c5-7 15-7 20 0-5 7-15 7-20 0M12 9a3 3 0 1 0 .1 0",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Build,
    Draw,
    Edit,
    Analyze,
    Sheets,
    View,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Build, Tab::Draw, Tab::Edit, Tab::Analyze, Tab::Sheets, Tab::View];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Build => "Build",
            Tab::Draw => "Draw",
            Tab::Edit => "Edit",
            Tab::Analyze => "Analyze",
            Tab::Sheets => "Sheets",
            Tab::View => "View",
        }
    }
}

#[derive(PartialEq, Debug)]
pub struct Cmd {
    /// The two letters that run it.
    pub code: &'static str,
    pub name: &'static str,
    /// An SVG path in a 24 by 24 box.
    pub icon: &'static str,
    pub tip: &'static str,
    pub tab: Tab,
}

const fn c(code: &'static str, name: &'static str, tab: Tab, icon: &'static str, tip: &'static str) -> Cmd {
    Cmd { code, name, icon, tip, tab }
}

pub const CMDS: [Cmd; 62] = [
    c("WA", "Wall", Tab::Build, "M4 8l12-4v13L4 21zM16 4l4 2v13l-4-2M8 7v13M12 5.500v13", "Click its corners; Enter finishes"),
    c("FL", "Floor", Tab::Build, "M2 13l10-5 10 5-10 5zM2 13v3l10 5 10-5v-3", "Click its corners; back on the first closes it"),
    c("RF", "Roof", Tab::Build, "M2 14L12 5l10 9M5 12v7h14v-7", "A gable roof on trusses: click the corners of its walls. Change type has the others"),
    c("AT", "Attic trusses", Tab::Build, "M2 19L12 4l10 15zM8 19v-6l2-2h4l2 2v6", "A gable roof with a room in it: click the corners of its walls"),
    c("BM", "Beam", Tab::Build, "M3 7h18M3 17h18M12 7v10M3 7v2h18V7M3 17v-2h18v2", "Click where it starts and where it ends"),
    c("CL", "Column", Tab::Build, "M8 3h8M8 21h8M10 3v18M14 3v18", "Click where it stands; it reaches up to what is above"),
    c("FT", "Footing", Tab::Build, "M9 4h6v10h6v6H3v-6h6z", "Click along it; Enter finishes"),
    c("DR", "Door", Tab::Build, "M6 21V3h12v18M3 21h18M15 12h.1", "Pick one in the library, then point at a wall"),
    c("WN", "Window", Tab::Build, "M4 4h16v16H4zM12 4v16M4 12h16", "Pick one in the library, then point at a wall"),
    c("DT", "Detail", Tab::Build, "M4 4h16v5H4zM9 9v11M15 9v11M7 6.500h.1M17 6.500h.1", "Join every place a detail fits"),
    c("MA", "New assembly", Tab::Build, "M4 4h10v10H4zM10 10h10v10H10zM15 12.500v5M12.500 15h5", "Click what goes in it. An assembly can hold others"),
    c("BR", "Bring in", Tab::Build, "M3 12h11M10 8l4 4-4 4M14 4h6v16h-6", "What was drawn or typed before the model held it: a building, a design, a loose drawing or a field assembly"),
    c("BL", "Block", Tab::Draw, "M4 8l8-4 8 4-8 4zM4 8v8l8 4 8-4V8M12 12v8", "A solid part on a face or the grid, by its size. It starts a new assembly, or goes in the picked one"),
    c("RO", "Rod", Tab::Draw, "M12 3a6 2.500 0 1 0 .1 0M6 5.500v13a6 2.500 0 0 0 12 0v-13", "A round part: how wide, how long"),
    c("SK", "Sketch", Tab::Draw, "M4 18L8 5l8 3 4 10zM4 18h.1M8 5h.1M16 8h.1M20 18h.1", "Draw a part's outline, then its depth"),
    c("ME", "Member", Tab::Draw, "M3 17L17 5l4 3L8 20zM3 17l5 3M17 5v0", "A W, HSS or 2x10 from one click to the next, in an assembly built part by part"),
    c("HO", "Hole", Tab::Draw, "M4 4h16v16H4zM12 8a4 4 0 1 0 .1 0", "Through a part of the picked assembly"),
    c("RE", "Relate", Tab::Draw, "M4 4h7v7H4zM13 13h7v7h-7zM11 7.500h5v5.500", "Keep a part's face flush with, up to or centered on another's"),
    c("PL", "Place", Tab::Draw, "M8 3h8v7H8zM12 10v6M9 13l3 3 3-3M3 20h18", "Move a part onto another face"),
    c("PU", "Pull", Tab::Draw, "M4 14l8-4 8 4-8 5zM12 12V3M9 6l3-3 3 3", "A point into a line, a line into a face, a face into a solid"),
    c("PT", "Point", Tab::Draw, "M12 8a4 4 0 1 0 .1 0M12 2v3M12 19v3M2 12h3M19 12h3", "Put a point on a face or the ground"),
    c("PF", "Profile", Tab::Draw, "M5 4h14v3h-5v10h5v3H5v-3h5V7H5z", "Pick an AISC or lumber shape and stand it"),
    c("UD", "Undo", Tab::Edit, "M9 6L4 11l5 5M4 11h10a5 5 0 0 1 0 10h-3", "Take back the last change (Ctrl+Z)"),
    c("RD", "Redo", Tab::Edit, "M15 6l5 5-5 5M20 11H10a5 5 0 0 0 0 10h3", "Put back what was undone (Ctrl+Y)"),
    c("SE", "Pick several", Tab::Edit, "M3 7l2 2 3-4M3 17l2 2 3-4M12 7h9M12 17h9", "Each click adds one, and a drag draws a box round more. Shift or Ctrl does the same without this"),
    c("SA", "All like it", Tab::Edit, "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z", "Pick every one of the same type and size. Again takes the type in any size, then all of that kind"),
    c("CT", "Change type", Tab::Edit, "M4 8h13M14 5l3 3-3 3M20 16H7M10 13l-3 3 3 3", "What it is made of, its size and its place"),
    c("MI", "Mirror", Tab::Edit, "M12 3v18M9 7L3 18h6zM15 7l6 11h-6z", "Its image across a wall, a beam or a line you draw: a copy, or moved"),
    c("AR", "Array", Tab::Edit, "M3 4h5v5H3zM10 4h5v5h-5zM17 4h4v5h-4M3 13h5v5H3zM10 13h5v5h-5zM17 13h4v5h-4", "Copies of it, evenly apart: along it, beside it or up"),
    c("OF", "Offset", Tab::Edit, "M4 20V8h10M9 20v-7h10M16 4l3 3-3 3", "A copy beside it, a set distance away"),
    c("AL", "Align", Tab::Edit, "M4 3v18M7 6h13v4H7zM7 14h8v4H7z", "Move it to line up with another: sides or middles"),
    c("TR", "Trim", Tab::Edit, "M14 3v18M3 12h11M17 12h1M20 12h1", "Cut a wall or beam back to another"),
    c("EX", "Extend", Tab::Edit, "M20 3v18M3 12h14M13 8l4 4-4 4", "Take a wall or beam on to another"),
    c("DE", "Delete", Tab::Edit, "M5 7h14M9 7V4h6v3M7 7l1 14h8l1-14", "Take what is picked out of the model (Delete key). Undo puts it back"),
    c("VE", "Verify", Tab::Analyze, "M12 2l8 4v6c0 5-4 8-8 10-4-2-8-5-8-10V6zM8 12l3 3 5-6", "It is right: start or link its calc sheet, which sizes it"),
    c("TB", "Take back", Tab::Analyze, "M9 7L4 12l5 5M4 12h11a5 5 0 0 1 0 9", "Not verified after all. Its sheets stay"),
    c("NX", "Next like it", Tab::Analyze, "M5 12h13M13 6l6 6-6 6", "The nearest one like it that is not verified yet. An arrow key goes to the one beside"),
    c("OC", "Open calc", Tab::Analyze, "M5 3h14v18H5zM8 6h8v3H8zM8 13h.1M12 13h.1M16 13h.1M8 17h.1M12 17h.1M16 17h.1", "Open the sheet that sizes it"),
    c("CS", "Change size", Tab::Analyze, "M4 20V10h5v10M9 20V6h5v14M14 20V3h5v17M2 20h20", "Pick another size its sheet says works"),
    c("BE", "Bearing", Tab::Analyze, "M12 2v13M7 10l5 5 5-5M4 20h16", "Put it in the bearing system, or take it out"),
    c("LA", "Lateral", Tab::Analyze, "M2 12h13M10 7l5 5-5 5M20 4v16", "Put it in the lateral system, or take it out"),
    c("FO", "Follow", Tab::Analyze, "M5 4a2 2 0 1 0 .1 0M7 5h9a4 4 0 0 1 0 8H8a4 4 0 0 0 0 8h8M14 18l3 3-3 3", "Walk a system one step at a time: bearing, then lateral"),
    c("NS", "New system", Tab::Analyze, "M9 3h6v5H9zM12 8v4M5 16v-4h14v4M2 16h6v5H2zM19 15v7M15.500 18.500h7", "Name one of your own, and say how it works"),
    c("RP", "Read a PDF", Tab::Sheets, "M6 3h8l4 4v14H6zM14 3v4h4M12 10v7M9 14l3 3 3-3", "Hang plan sheets in the model and propose what they show"),
    c("CK", "Check the PDF", Tab::Sheets, "M6 3h12v18H6zM9 8l1.500 1.500L13 7M9 14l1.500 1.500L13 13M15 9h.1M15 15h.1", "Go over what was read, sheet by sheet"),
    c("SS", "Structural sheets", Tab::Sheets, "M3 4h18v16H3zM16 4v16M16 15h5M6 8h7v8H6zM6 12h7", "The foundation, floor and roof sheets, drawn from the 3D model"),
    c("YE", "Right", Tab::Sheets, "M4 13l5 5L20 6", "What was proposed is there: keep it"),
    c("NO", "Not there", Tab::Sheets, "M5 5l14 14M19 5L5 19", "What was proposed is not there: take it out"),
    c("PR", "Print PDF", Tab::Sheets, "M7 8V3h10v5M4 8h16v8H4zM7 13h10v8H7z", "Sheet S1 of what is drawn, as a PDF"),
    c("ZF", "Fit all", Tab::View, "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5M9 9h6v6H9z", "All that is shown, in view"),
    c("VT", "Top", Tab::View, "M4 8l8-4 8 4-8 4zM4 8v8l8 4 8-4V8", "Look straight down at the work plane"),
    c("VO", "Flat or lens", Tab::View, "M3 6h18v12H3zM3 6l6 4h6l6-4M9 10v4h6v-4M3 18l6-4M21 18l-6-4", "Parallel lines stay parallel, or as the eye sees"),
    c("HI", "Hide the rest", Tab::View, "M3 3l18 18M2 12c5-7 15-7 20 0M9 18c5 1 10-2 13-6", "Only what is picked, or everything again"),
    c("GI", "Go inside", Tab::View, "M4 4h16v16H4zM12 8v8M9 13l3 3 3-3", "Only this assembly and its members"),
    c("GO", "Show all", Tab::View, "M4 4h16v16H4zM12 16V8M9 11l3-3 3 3", "Go back out: all of the model again"),
    c("BA", "Best angle", Tab::View, "M12 3l2.500 6 6.500.500-5 4 1.700 6.500L12 16.500 6.300 20 8 13.500l-5-4L9.500 9z", "Turn to where the picked joint shows best"),
    c("KV", "Keep view", Tab::View, "M4 7h4l2-3h4l2 3h4v12H4zM12 10a3 3 0 1 0 .1 0", "Keep what the window shows as a view"),
    c("SC", "Second camera", Tab::View, "M10 4a6 6 0 1 0 .1 0M14.500 14.500L21 21M10 7v6M7 10h6", "Closer, see through, square on"),
    c("ND", "Nodes", Tab::View, "M5 12a2.500 2.500 0 1 0 .1 0M18 4a2.500 2.500 0 1 0 .1 0M18 15a2.500 2.500 0 1 0 .1 0M7.500 13l8-5M7.500 15.500l8 2", "What holds what, with its names and links"),
    c("GD", "Work grid", Tab::View, "M3 3h18v18H3zM9 3v18M15 3v18M3 9h18M3 15h18", "Grid on or off"),
    c("LL", "Levels", Tab::View, "M3 17h18M3 11h12M3 5h6M18 14V5M15 8l3-3 3 3", "Draw on top of a level, or on a named height"),
    c("UN", "Units", Tab::View, "M3 9h18v6H3zM7 9v3M11 9v3M15 9v3M19 9v3", "Feet and inches, or metric"),
];

pub fn cmd(code: &str) -> Option<&'static Cmd> {
    CMDS.iter().find(|c| c.code == code)
}

/// What is in hand, as far as the commands beside it care.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Held {
    Nothing,
    /// One of the model's things, or part of one.
    Thing,
    /// A thing proposed from a drawing set that nobody has checked.
    Proposed,
    /// A shape that was pulled.
    Pulled,
    /// An assembly someone made.
    Group,
    /// Several of these at once.
    Many,
}

/// The commands at hand, in the dock's order and round the wheel from the
/// top, clockwise. The hand learns places, so Verify is always up, Detail is
/// always down and the sheet that sizes it is lower left.
pub fn at_hand(tree: Option<Tree>, held: Held) -> [&'static str; 7] {
    match (held, tree) {
        (Held::Nothing, None) => ["RP", "WA", "BM", "CL", "DT", "PU", "ZF"],
        (Held::Nothing, Some(Tree::Systems)) => ["FO", "WA", "BM", "CL", "DT", "NS", "LL"],
        (Held::Nothing, Some(Tree::Assemblies)) => ["MA", "WA", "FL", "RF", "DT", "DR", "WN"],
        (Held::Nothing, Some(Tree::Members)) => ["PF", "BM", "CL", "FT", "DT", "PU", "PT"],
        (Held::Nothing, Some(Tree::Sheets)) => ["RP", "CK", "SS", "WA", "DT", "PR", "ZF"],
        (Held::Many, _) => ["VE", "BE", "CT", "HI", "DT", "MA", "DE"],
        (Held::Group, _) => ["FO", "BE", "LA", "HI", "DT", "MA", "DE"],
        (Held::Pulled, Some(Tree::Systems)) => ["FO", "BE", "LA", "HI", "DT", "DE", "PF"],
        (Held::Pulled, _) => ["PF", "HI", "PT", "BA", "DT", "DE", "KV"],
        // Right is to the right and Not there to the left.
        (Held::Proposed, _) => ["VE", "HI", "YE", "CT", "DT", "OC", "NO"],
        (Held::Thing, None) => ["VE", "BE", "CT", "HI", "DT", "OC", "DE"],
        (Held::Thing, Some(Tree::Systems)) => ["VE", "BE", "LA", "HI", "DT", "OC", "FO"],
        (Held::Thing, Some(Tree::Assemblies)) => ["VE", "GI", "CT", "DR", "DT", "OC", "HI"],
        (Held::Thing, Some(Tree::Members)) => ["VE", "CS", "CT", "HI", "DT", "OC", "DE"],
        (Held::Thing, Some(Tree::Sheets)) => ["VE", "HI", "CT", "CK", "DT", "OC", "PR"],
    }
}

/// The same places once `verified`, or with `part` of the model shown.
/// Verify gives its place to the next one like it, so a run of walls is
/// verified without moving the hand (ADR 0200), and to Take back when there
/// is no `next`. What hides the rest gives its place to what shows it.
pub fn as_it_stands(mut codes: [&'static str; 7], held: Held, verified: bool, next: bool, part: bool) -> [&'static str; 7] {
    if let Some(c) = codes.iter_mut().find(|c| verified && **c == "VE") {
        *c = if next { "NX" } else { "TB" };
    }
    if part && held == Held::Nothing {
        let at = codes.iter().position(|c| matches!(*c, "LL" | "ZF")).unwrap_or(6);
        codes[at] = "GO";
    } else if let Some(c) = codes.iter_mut().find(|c| part && **c == "GI") {
        *c = "GO";
    }
    codes
}

/// Commands for what was typed, best first: its letters, then names that
/// start so, then any that say it.
pub fn find(typed: &str) -> Vec<&'static Cmd> {
    let t = typed.trim().to_lowercase();
    let mut hits: Vec<(u8, &Cmd)> = CMDS
        .iter()
        .filter_map(|c| {
            let name = c.name.to_lowercase();
            let rank = if t.is_empty() {
                4
            } else if c.code.to_lowercase() == t {
                0
            } else if name.starts_with(&t) {
                1
            } else if name.split(' ').any(|w| w.starts_with(&t)) {
                2
            } else if name.contains(&t) || c.tip.to_lowercase().contains(&t) {
                3
            } else {
                return None;
            };
            Some((rank, c))
        })
        .collect();
    hits.sort_by_key(|(r, _)| *r);
    hits.into_iter().map(|(_, c)| c).collect()
}

/// What a letter typed over the window comes to.
#[derive(Clone, PartialEq, Debug)]
pub enum Typed {
    /// The first of two.
    Wait(char),
    Run(&'static str),
    /// No command starts, or ends, so.
    Nothing,
}

pub fn letter(first: Option<char>, now: char) -> Typed {
    let now = now.to_ascii_uppercase();
    if let Some(f) = first {
        let code = format!("{f}{now}");
        if let Some(c) = cmd(&code) {
            return Typed::Run(c.code);
        }
    }
    if CMDS.iter().any(|c| c.code.starts_with(now)) { Typed::Wait(now) } else { Typed::Nothing }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_done_gives_its_place_to_what_takes_it_back() {
        let wall = at_hand(Some(Tree::Assemblies), Held::Thing);
        assert_eq!(as_it_stands(wall, Held::Thing, false, true, false), wall);
        let done = as_it_stands(wall, Held::Thing, true, false, true);
        assert_eq!((done[0], done[1]), ("TB", "GO"));
        assert_eq!(as_it_stands(wall, Held::Thing, true, true, false)[0], "NX");
        for tree in [None, Some(Tree::Systems), Some(Tree::Assemblies), Some(Tree::Members), Some(Tree::Sheets)] {
            let l = as_it_stands(at_hand(tree, Held::Nothing), Held::Nothing, false, false, true);
            assert!(l.contains(&"GO"), "no way back out in {tree:?}");
        }
    }

    #[test]
    fn every_code_is_two_of_its_own() {
        for (i, c) in CMDS.iter().enumerate() {
            assert_eq!(c.code.len(), 2, "{}", c.name);
            // No digits: they type a length.
            assert!(c.code.chars().all(|c| c.is_ascii_uppercase()), "{}", c.name);
            assert!(CMDS[..i].iter().all(|o| o.code != c.code && o.name != c.name), "{} is used twice", c.code);
        }
    }

    #[test]
    fn what_is_at_hand_exists_once_and_keeps_its_place() {
        for tree in [None].into_iter().chain(Tree::ALL.map(Some)) {
            for held in [Held::Nothing, Held::Thing, Held::Proposed, Held::Pulled, Held::Group, Held::Many] {
                let l = at_hand(tree, held);
                for (i, code) in l.iter().enumerate() {
                    assert!(cmd(code).is_some(), "{code}");
                    assert!(!l[..i].contains(code), "{code} is twice in {tree:?} {held:?}");
                }
                assert_eq!(l[4], "DT");
                if matches!(held, Held::Thing | Held::Proposed) {
                    assert_eq!((l[0], l[5]), ("VE", "OC"));
                }
            }
        }
    }

    #[test]
    fn a_command_is_found_by_its_letters_its_name_or_what_it_does() {
        let first = |t: &str| find(t).first().map(|c| c.name);
        assert_eq!(first("wa"), Some("Wall"));
        assert_eq!(first("pdf"), Some("Read a PDF"));
        assert_eq!(first("calc"), Some("Open calc"));
        assert_eq!(first("lumber"), Some("Profile"));
        assert_eq!(first("nonsense"), None);
        assert_eq!(find("").len(), CMDS.len());
    }

    #[test]
    fn two_letters_run_a_command_and_a_slip_starts_again() {
        assert_eq!(letter(None, 'w'), Typed::Wait('W'));
        assert_eq!(letter(Some('W'), 'a'), Typed::Run("WA"));
        // W then V: no such command, so V is the first of the next.
        assert_eq!(letter(Some('W'), 'v'), Typed::Wait('V'));
        assert_eq!(letter(Some('V'), 'e'), Typed::Run("VE"));
        assert_eq!(letter(Some('S'), 'c'), Typed::Run("SC"));
        assert_eq!(letter(None, 'q'), Typed::Nothing);
    }
}
