//! What the engineer enters for wind, shared by the MWFRS and C&C sheets
//! (ADR 0167). Both read one `wind_building`, one site and one building, so
//! an answer typed on either sheet is the answer on both.
//!
//! The building is here too, as a table of its blocks: without one neither
//! sheet has anything to show, and it is the building on Building sizes.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_calc::sketch::View;
use ses_calc_ui::{SketchView, go_to_input};
use ses_criteria::geometry::{Axis, Block, RoofForm};
use ses_criteria::topo::Shape;
use ses_criteria::wind_input_views::{InputPictures, paths as p};
use ses_criteria::wind_inputs::{BlockWindEntry, Collects, Place, Topography, Torsion, WindComponent, WindEntered};
use ses_criteria::{DesignCriteria, WindExposure, WindMethod};
use ses_ui::{
    Button, CellKind, CellValue, Choice, Citation, Commands, EngineerInput, InputTable, InfoMore, Inputs, Pod, SLOPE_UNIT, TableCell, TableColumn, TableEdit,
    TableRow, Wide, bump_generation, input_id, project_path, use_project_scope,
};

use super::criteria_save::ProjectCriteriaSave;
use super::geometry_criteria::new_block;

/// The page's save and its redraw counter.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Entry {
    pub save: ProjectCriteriaSave,
    pub generation: Signal<u64>,
    /// The input in hand: its box and its place on the picture light up.
    lit: Signal<Option<String>>,
}

pub(super) fn use_entry(save: ProjectCriteriaSave, generation: Signal<u64>) -> Entry {
    Entry { save, generation, lit: use_signal(|| None) }
}

impl Entry {
    fn edit(self, f: impl FnOnce(&mut DesignCriteria)) {
        self.save.edit(f);
        bump_generation(self.generation);
    }

    /// A blank clears it; a number is kept when it is more than zero.
    fn above_zero(self, set: fn(&mut DesignCriteria, Option<f64>)) -> EventHandler<Option<f64>> {
        EventHandler::new(move |v: Option<f64>| self.edit(|c| set(c, v.filter(|v| *v > 0.0))))
    }
}

/// The box of the input at `path`: the pictures light the item that shows it.
#[component]
fn At(path: String, lit: Signal<Option<String>>, children: Element) -> Element {
    let on = lit.read().as_deref() == Some(path.as_str());
    let (enter, focus) = (path.clone(), path.clone());
    rsx! {
        div { id: input_id(&path), class: if on { "at lit" } else { "at" },
            onmouseenter: move |_| lit.set(Some(enter.clone())),
            onfocusin: move |_| lit.set(Some(focus.clone())),
            {children}
        }
    }
}

/// The pictures of a group of inputs, over its boxes. A click on a size goes
/// to its box.
#[component]
fn Figures(views: Vec<View>, lit: Signal<Option<String>>) -> Element {
    rsx! {
        Wide {
            div { class: "in-figs",
                for v in views {
                    figure { key: "{v.id}",
                        SketchView {
                            sketch: v.sketch,
                            highlight: lit(),
                            on_pick: move |path: String| {
                                lit.set(Some(path.clone()));
                                go_to_input(&path);
                            },
                            on_point: move |path: Option<String>| if path.is_some() { lit.set(path) },
                        }
                        figcaption { "{v.title}" }
                    }
                }
            }
        }
    }
}

/// The pictures of a group beside its boxes where the page has the width, and
/// over them where it has not. Beside, they stay in sight down a long list.
#[component]
fn Pictured(views: Vec<View>, lit: Signal<Option<String>>, children: Element) -> Element {
    rsx! {
        div { class: "in-pair",
            div { class: "in-row",
                Figures { views, lit }
                {children}
            }
        }
    }
}

/// The loaded building beside the sizes that make it, for a screen that has
/// no room for the results: every face's pressure, or every zone's.
pub(super) fn body_pod(e: Entry, pics: &InputPictures, mut part: Signal<String>, title: &str) -> Element {
    if pics.body.is_empty() {
        return rsx! {};
    }
    let parts: Vec<Choice> = pics.parts.iter().map(|(id, name)| Choice::new(id.clone(), name.clone())).collect();
    rsx! {
        Pod { collapsible: true, stack: true, title: title.to_string(),
            if parts.len() > 1 {
                Inputs {
                    EngineerInput { label: "Part shown", choice: Some(pics.part.clone()), choices: parts,
                        summary: "Which part of the building the drawing is of. It changes nothing in the calculation.",
                        on_choice: move |v: String| part.set(v) }
                }
            }
            Figures { views: pics.body.clone(), lit: e.lit }
        }
    }
}

fn asce(section: &str, title: &str) -> Vec<Citation> {
    vec![Citation::new("ASCE 7", section, title)]
}

fn exposures(blank: Option<&str>) -> Vec<Choice> {
    let own = [
        Choice::new("B", "B").about("Towns, suburbs and woods: many closely spaced obstructions the size of houses or larger."),
        Choice::new("C", "C").about("Open country with scattered obstructions, and anything that is not B or D."),
        Choice::new("D", "D").about("Flat open ground and water: lakes, salt flats, mud flats."),
    ];
    blank.map(|b| Choice::new("", b).about("The exposure on Site criteria.")).into_iter().chain(own).collect()
}

fn enclosures(c: &DesignCriteria) -> Vec<Choice> {
    c.frame().lookup_rows("ASCE 7", "GCpi").iter().map(|s| Choice::new(s.clone(), s.replace('_', " "))).collect()
}

fn num(e: &CellValue) -> Option<f64> {
    if let CellValue::Number(n) = e { *n } else { None }
}

fn words(e: CellValue) -> String {
    match e {
        CellValue::Text(s) | CellValue::Choice(s) => s,
        _ => String::new(),
    }
}

/// The columns `ids` of a table, in the order of `ids`, so a table wider
/// than the pane is shown as two and neither hides a column.
fn pick(columns: &[TableColumn], rows: &[TableRow], ids: &[&str]) -> (Vec<TableColumn>, Vec<TableRow>) {
    let at: Vec<usize> = ids.iter().filter_map(|id| columns.iter().position(|c| c.id == *id)).collect();
    let rows = rows.iter().map(|r| TableRow { cells: at.iter().map(|i| r.cells[*i].clone()).collect(), link: r.link.clone() }).collect();
    (at.iter().map(|i| columns[*i].clone()).collect(), rows)
}

/// The same name column, read only, for the second table.
fn name_locked(rows: &mut [TableRow]) {
    for r in rows {
        r.cells[0].locked = Some("Named in the table above".into());
    }
}

// ---- the building ----

fn block_columns() -> Vec<TableColumn> {
    let ft = |id: &str, label: &str, about: &str| TableColumn::new(id, label, CellKind::number()).unit("ft").about(about);
    vec![
        TableColumn::new("name", "Part", CellKind::Text).start("Block 1").about("One rectangle of the building with its own roof height: main house, garage, porch."),
        ft("length", "Length E-W", "Plan size along x, east-west.").start("40"),
        ft("width", "Width N-S", "Plan size along y, north-south.").start("30"),
        ft("eave", "Eave", "Eave height above grade.").start("10"),
        TableColumn::new("roof", "Roof", CellKind::Choice(RoofForm::ALL.iter().map(|r| Choice::new(r.id(), r.label())).collect())).start("Gable"),
        TableColumn::new("pitch", "Pitch", CellKind::number()).unit(SLOPE_UNIT).start("6").about("Rise in 12: 6:12, 6, or an angle like 26.57deg."),
        TableColumn::new("ridge", "Ridge runs", CellKind::Choice(vec![Choice::new("x", "E-W"), Choice::new("y", "N-S")])).start("E-W").about("Which way the ridge runs; for a single slope, its high edge."),
        ft("parapet", "Parapet", "Height of the parapet above the roof edge. 0: none.").start("0"),
        TableColumn::new("stories", "Stories", CellKind::Number { optional: false, integer: true, plain: true }).start("1"),
        ft("overhang", "Overhang", "Roof beyond the walls, the same on all four sides. Use Building sizes for sides that differ.").start("0"),
        ft("x", "West edge x", "Where the part stands: its west edge.").start("0"),
        ft("y", "South edge y", "Where the part stands: its south edge.").start("0"),
        TableColumn::new("porch", "Open porch", CellKind::Toggle).about("A roof with no walls under it. It gets net uplift, top and underside together."),
    ]
}

fn block_row(b: &Block) -> TableRow {
    let flat = b.roof == RoofForm::Flat;
    let sloped = |c: TableCell| if flat { TableCell::not_used() } else { c };
    TableRow {
        cells: vec![
            TableCell::text(b.name.clone()),
            TableCell::number(b.length),
            TableCell::number(b.width),
            TableCell::number(b.eave_ft),
            TableCell::choice(b.roof.id()),
            sloped(TableCell::number(b.pitch)),
            sloped(TableCell::choice(if b.ridge == Axis::X { "x" } else { "y" })),
            TableCell::number(b.parapet_ft),
            TableCell::number(b.stories as f64),
            TableCell::number(b.eave_overhang()),
            TableCell::number(b.x),
            TableCell::number(b.y),
            TableCell::new(CellValue::Toggle(b.porch)),
        ],
        link: None,
    }
}

fn set_block(b: &mut Block, col: &str, v: CellValue) {
    let n = num(&v);
    let size = n.filter(|v| *v > 0.0);
    match col {
        "name" => b.name = words(v),
        "length" => b.length = size.unwrap_or(b.length),
        "width" => b.width = size.unwrap_or(b.width),
        "eave" => b.eave_ft = size.unwrap_or(b.eave_ft),
        "roof" => {
            b.roof = RoofForm::from_id(&words(v));
            if b.roof != RoofForm::Flat && b.pitch <= 0.0 {
                b.pitch = 4.0;
            }
        }
        "pitch" => b.pitch = n.unwrap_or(b.pitch).max(0.0),
        "ridge" => b.ridge = if words(v) == "y" { Axis::Y } else { Axis::X },
        "parapet" => b.parapet_ft = n.unwrap_or(0.0).max(0.0),
        "stories" => b.stories = n.unwrap_or(1.0).max(1.0) as u32,
        "overhang" => {
            let o = n.unwrap_or(0.0).max(0.0);
            b.overhang = ses_criteria::parts::Overhangs { north: o, south: o, east: o, west: o };
        }
        "x" => b.x = n.unwrap_or(0.0),
        "y" => b.y = n.unwrap_or(0.0),
        "porch" => b.porch = matches!(v, CellValue::Toggle(true)),
        _ => {}
    }
}

/// A row changed in the building table. The blocks are the ones Building sizes
/// and every other sheet read.
fn edit_blocks(c: &mut DesignCriteria, edit: TableEdit) {
    match edit {
        TableEdit::Add { col, value, .. } => {
            let mut b = new_block(c);
            set_block(&mut b, &col, value);
            c.building.blocks.push(b);
        }
        TableEdit::Set { row, col, value } => {
            if let Some(b) = c.building.blocks.get_mut(row) {
                set_block(b, &col, value);
            }
        }
        TableEdit::Duplicate { row } => {
            if let Some(b) = c.building.blocks.get(row).cloned() {
                let id = new_block(c).id;
                let copy = Block { id, name: format!("{} copy", b.name), x: b.x + b.length, ..b };
                c.building.blocks.insert(row + 1, copy);
            }
        }
        TableEdit::Delete { row } => {
            if row < c.building.blocks.len() {
                c.building.blocks.remove(row);
            }
        }
        _ => return,
    }
    c.building.blocks_edited();
}

/// The building. A simple house is a list of boxes; one with several roof
/// heights is a table of its parts.
pub(super) fn building_pod(e: Entry, c: &DesignCriteria, code: &BTreeMap<String, f64>, pics: &InputPictures) -> Element {
    let project = use_project_scope().map(|s| s()).unwrap_or_default();
    let parts = project_path(&project, &format!("engineering/{}", ses_criteria::GEOMETRY_ID));
    // Heels and sides that differ live only in the parts; retyping blocks
    // would lose them (ADR 0013).
    let typed = c.building.block_editable();
    let simple = typed && c.building.blocks.len() <= 1;
    let one = c.building.blocks.first().cloned();
    let h = one.as_ref().and_then(|b| c.wind_building.blocks.get(&b.id)).and_then(|w| w.h_ft);
    let h_code = one.as_ref().and_then(|b| code.get(&format!("h/{}", b.id))).copied();
    let some = one.is_some();
    rsx! {
        Pod { collapsible: true, stack: true, title: "Building",
            if simple {
                Pictured { views: pics.building.clone(), lit: e.lit,
                    OnePart { e, block: one, h, h_code }
                }
            } else {
                Figures { views: pics.building.clone(), lit: e.lit }
                {parts_table(e, c, typed)}
            }
            if !typed {
                p { class: "muted", "Building sizes holds details this table can't show, so its sizes are changed there." }
            }
            Commands {
                if simple && some {
                    Button {
                        onclick: move |_| {
                            e.edit(|c| {
                                let b = new_block(c);
                                c.building.blocks.push(b);
                                c.building.blocks_edited();
                            });
                            e.save.save_now();
                        },
                        "Add a part with its own roof"
                    }
                }
                Button { onclick: move |_| { navigator().push(parts.clone()); }, if typed { "Type it part by part" } else { "Change it on Building sizes" } }
            }
        }
    }
}

fn parts_table(e: Entry, c: &DesignCriteria, typed: bool) -> Element {
    let (columns, rows) = (block_columns(), c.building.blocks.iter().map(block_row).collect::<Vec<_>>());
    let (size_columns, sizes) = pick(&columns, &rows, &["name", "length", "width", "eave", "roof", "pitch", "ridge"]);
    let (more_columns, mut more) = pick(&columns, &rows, &["name", "stories", "overhang", "parapet", "porch", "x", "y"]);
    name_locked(&mut more);
    rsx! {
        Wide {
            InputTable {
                columns: size_columns,
                rows: sizes,
                path: "/building/blocks",
                disabled: !typed,
                fixed: !typed,
                on_edit: move |t: TableEdit| e.edit(|c| edit_blocks(c, t)),
            }
            InputTable {
                title: "Stories, edges and where each part stands",
                columns: more_columns, rows: more, fixed: true, disabled: !typed,
                on_edit: move |t: TableEdit| e.edit(|c| edit_blocks(c, t)),
            }
        }
    }
}

/// A box of the one-part building being typed: it joins the project once it
/// has a length, a width and an eave height, so no size is ever assumed.
/// Returns the finished block.
fn type_first(draft: &mut Block, col: &str, v: CellValue) -> Option<Block> {
    set_block(draft, col, v);
    (draft.length > 0.0 && draft.width > 0.0 && draft.eave_ft > 0.0).then(|| draft.clone())
}

/// Nothing typed yet.
fn unsized_block() -> Block {
    Block { length: 0.0, width: 0.0, eave_ft: 0.0, ..Block::new("", "House") }
}

/// The boxes are the same before and after the building exists, so the one
/// being typed in keeps the cursor when it comes to be.
#[component]
fn OnePart(e: Entry, block: Option<Block>, h: Option<f64>, h_code: Option<f64>) -> Element {
    let mut draft = use_signal(unsized_block);
    let exists = block.is_some();
    let b = block.unwrap_or_else(|| draft());
    let set = move |col: &'static str, v: CellValue| {
        if exists {
            e.edit(|c| edit_blocks(c, TableEdit::Set { row: 0, col: col.into(), value: v }));
        } else if let Some(done) = type_first(&mut draft.write(), col, v) {
            e.edit(|c| {
                let id = new_block(c).id;
                c.building.blocks.push(Block { id, ..done });
                c.building.blocks_edited();
            });
        }
    };
    let number = move |col: &'static str| {
        let mut set = set;
        EventHandler::new(move |v: Option<f64>| if v.is_some() { set(col, CellValue::Number(v)) })
    };
    let choice = move |col: &'static str| {
        let mut set = set;
        EventHandler::new(move |v: String| set(col, CellValue::Choice(v)))
    };
    let size = |v: f64| (v > 0.0).then_some(v);
    let flat = b.roof == RoofForm::Flat;
    rsx! {
        Inputs {
            At { path: "/building/blocks/0/length", lit: e.lit, EngineerInput { label: "Length, east-west", unit: "ft", value: size(b.length), placeholder: "needed", on_value: number("length") } }
            At { path: "/building/blocks/0/width", lit: e.lit, EngineerInput { label: "Width, north-south", unit: "ft", value: size(b.width), placeholder: "needed", on_value: number("width") } }
            At { path: "/building/blocks/0/eave_ft", lit: e.lit, EngineerInput { label: "Eave height", unit: "ft", value: size(b.eave_ft), placeholder: "needed", summary: "Above grade.", on_value: number("eave") } }
            EngineerInput { label: "Roof", choice: Some(b.roof.id().to_string()), choices: RoofForm::ALL.iter().map(|r| Choice::new(r.id(), r.label())).collect::<Vec<_>>(), on_choice: choice("roof") }
            if !flat {
                At { path: "/building/blocks/0/pitch", lit: e.lit, EngineerInput { label: "Pitch", unit: SLOPE_UNIT, value: Some(b.pitch), summary: "Rise in 12: 6:12, 6, or an angle like 26.57deg.", on_value: number("pitch") } }
                EngineerInput { label: "Ridge runs", choice: Some(if b.ridge == Axis::X { "x" } else { "y" }.to_string()), choices: vec![Choice::new("x", "East-west"), Choice::new("y", "North-south")], summary: "For a single slope, its high edge.", on_choice: choice("ridge") }
            }
            At { path: p::H, lit: e.lit, EngineerInput { label: "Mean roof height h", unit: "ft", value: h, optional: true, disabled: !exists,
                placeholder: h_code.map(shown).unwrap_or_else(|| "auto".into()),
                summary: "Blank: worked from the eave, pitch and span. Type one to use it instead.",
                refs: asce("26.2", "Mean roof height"),
                on_value: move |v: Option<f64>| e.edit(|c| set_block_wind(c, 0, "h", CellValue::Number(v))) } }
            At { path: "/building/blocks/0/stories", lit: e.lit, EngineerInput { label: "Stories", value: Some(b.stories as f64), integer: true, plain: true, on_value: number("stories") } }
            At { path: "/building/blocks/0/overhang", lit: e.lit, EngineerInput { label: "Roof overhang", unit: "ft", value: Some(b.eave_overhang()), summary: "The same on all sides here. Draw the building for sides that differ.", on_value: number("overhang") } }
            At { path: "/building/blocks/0/parapet_ft", lit: e.lit, EngineerInput { label: "Parapet height", unit: "ft", value: Some(b.parapet_ft), on_value: number("parapet") } }
        }
    }
}

/// A code value as a blank box shows it.
fn shown(v: f64) -> String {
    ses_ui::format_number((v * 1000.0).round() / 1000.0)
}

// ---- the site ----

fn exposure_side(e: Entry, path: &'static str, label: &'static str, now: Option<WindExposure>, set: fn(&mut DesignCriteria, Option<WindExposure>)) -> Element {
    rsx! {
        At { path, lit: e.lit, EngineerInput {
            label, choice: Some(now.map(|x| x.id().to_string()).unwrap_or_default()), choices: exposures(Some("site's")),
            refs: asce("26.7.4", "Exposure requirements"),
            on_choice: move |v: String| e.edit(|c| set(c, (!v.is_empty()).then(|| WindExposure::from_id(&v)))),
        } }
    }
}

/// The site's wind values, the first part of Chapter 26: what is the same
/// for any building there. Site criteria and both wind sheets show this one
/// list, and it is one set of values. `elevation` is left out where the page
/// asks for it elsewhere.
pub(super) fn site_wind_pod(e: Entry, c: &DesignCriteria, code: &BTreeMap<String, f64>, pics: &InputPictures, elevation: bool) -> Element {
    let save = e.save;
    let hill = c.wind_building.topography;
    rsx! {
        Pod { collapsible: true, stack: true, title: "Wind at the site (ASCE 7 Ch. 26)",
            Pictured { views: pics.site.clone(), lit: e.lit,
                Inputs {
                    At { path: p::V, lit: e.lit, EngineerInput { label: "Basic wind speed V", unit: "mph", value: Some(c.wind_site.wind_speed_mph),
                        summary: "3-second gust at 33 ft for this Risk Category, from the adopted edition's map.",
                        refs: asce("26.5", "Basic wind speed"),
                        uses: save.uses("/wind_site/wind_speed_mph"),
                        on_value: move |v: Option<f64>| if let Some(v) = v { e.edit(|c| c.wind_site.wind_speed_mph = v) } } }
                    At { path: p::EXPOSURE, lit: e.lit, EngineerInput { label: "Exposure category",
                        choice: Some(c.wind_site.wind_exposure.id().to_string()), choices: exposures(None),
                        summary: "The ground roughness upwind of the site. Use the one that gives the highest wind loads, or give each direction its own below.",
                        refs: asce("26.7", "Exposure"),
                        uses: save.uses_choice("/wind_site/wind_exposure", &exposures(None)),
                        on_choice: move |v: String| e.edit(|c| c.wind_site.wind_exposure = WindExposure::from_id(&v)) } }
                    At { path: p::KZT, lit: e.lit, EngineerInput { label: "Topographic factor Kzt", value: Some(c.wind_site.kzt), disabled: hill.is_some(),
                        summary: "1.0 unless the site is on a hill, ridge or escarpment. A hill entered below is worked instead; Fill from coordinates on Site criteria proposes one from the terrain.",
                        refs: asce("26.8", "Topographic effects"),
                        uses: save.uses("/wind_site/kzt"),
                        on_value: move |v: Option<f64>| if let Some(v) = v { e.edit(|c| c.wind_site.kzt = v) } } }
                    if elevation {
                        At { path: p::ELEVATION, lit: e.lit, EngineerInput { label: "Ground elevation", unit: "ft", value: c.site.elevation_ft, optional: true, placeholder: "sea level",
                            summary: "Above sea level. Thinner air lowers the pressure through Ke.",
                            refs: asce("26.9", "Ground elevation factor"),
                            uses: save.uses("/site/elevation_ft"),
                            on_value: move |v: Option<f64>| e.edit(|c| c.site.elevation_ft = v) } }
                    }
                    {factor(e, c, code, "ke")}
                }
            }
        }
        {rare_site_pods(e, c, pics)}
    }
}

/// The end of Chapter 26, which is about the building: how it is shaped,
/// how stiff it is and how open. `factors` are the ones this sheet uses.
pub(super) fn building_wind_pod(e: Entry, c: &DesignCriteria, code: &BTreeMap<String, f64>, pics: &InputPictures, factors: &[&'static str]) -> Element {
    let save = e.save;
    let wb = &c.wind_building;
    let kinds = enclosures(c);
    rsx! {
        Pod { collapsible: true, stack: true, title: "Building wind factors (end of Ch. 26)",
            p { class: "muted", "Grey values come from the code. Type over any of them." }
            Pictured { views: pics.inside.clone(), lit: e.lit,
                Inputs {
                    At { path: p::ENCLOSURE, lit: e.lit, EngineerInput { label: "Enclosure", choice: Some(wb.enclosure.clone()), choices: kinds.clone(),
                        summary: "How open the building's walls are. It sets the internal pressure coefficient GCpi on both wind sheets.",
                        refs: vec![Citation::new("ASCE 7", "26.12", "Enclosure classification"), Citation::new("ASCE 7", "Table 26.13-1", "Internal pressure coefficient")],
                        uses: save.uses_choice("/wind_building/enclosure", &kinds),
                        on_choice: move |v: String| e.edit(|c| c.wind_building.enclosure = v) } }
                    if wb.enclosure == "partially_enclosed" {
                        EngineerInput { label: "Total area of openings Aog", unit: "ft²", value: wb.openings_ft2, optional: true, placeholder: "not used",
                            summary: "All openings in walls and roof. With the volume it lowers GCpi for one large open space.",
                            refs: asce("26.13.1", "Reduction factor for large-volume buildings"),
                            on_value: e.above_zero(|c, v| c.wind_building.openings_ft2 = v) }
                        EngineerInput { label: "Unpartitioned volume Vi", unit: "ft³", value: wb.volume_ft3, optional: true, placeholder: "not used",
                            summary: "The one open space inside.",
                            refs: asce("26.13.1", "Reduction factor for large-volume buildings"),
                            on_value: e.above_zero(|c, v| c.wind_building.volume_ft3 = v) }
                    }
                    for f in factors.iter().copied() {
                        {factor(e, c, code, f)}
                    }
                }
            }
        }
    }
}

/// One factor: the code's value until another is typed, then a box for why.
fn factor(e: Entry, c: &DesignCriteria, code: &BTreeMap<String, f64>, field: &'static str) -> Element {
    let now = &c.wind_building.entered;
    let label = WindEntered::FIELDS.iter().find(|(f, _)| *f == field).map_or(field, |(_, l)| *l);
    let (section, title) = match field {
        "gcpi" => ("Table 26.13-1", "Internal pressure coefficient"),
        "kd" | "kd_cc" => ("Table 26.6-1", "Wind directionality factor"),
        "gust" => ("26.11", "Gust effects"),
        "ke" => ("Table 26.9-1", "Ground elevation factor"),
        _ => ("Fig. 28.3-1", "Edge zone width a"),
    };
    let own = code.get(field).copied().map(shown);
    let typed = now.get(field);
    let why = now.why.get(field).cloned().unwrap_or_default();
    let blank = own.clone().map(|v| format!("{v}, worked from the code.")).unwrap_or_default();
    rsx! {
        At { key: "{field}", path: format!("/wind_building/entered/{field}"), lit: e.lit, EngineerInput { label: label.to_string(), unit: if field == "edge_a_ft" { "ft" } else { "" }, value: typed, optional: true,
            placeholder: own.clone().unwrap_or_else(|| "auto".into()),
            refs: asce(section, title),
            more: InfoMore { blank, ..Default::default() },
            on_value: move |v: Option<f64>| e.edit(|c| c.wind_building.entered.set(field, v)) } }
        if typed.is_some() {
            EngineerInput { key: "{field}-why", label: "Reason", text: why,
                placeholder: own.map(|v| format!("why not the code's {v}?")).unwrap_or_else(|| "say why".into()),
                summary: "Prints beside the value for whoever checks the calculation.",
                on_text: move |v: String| e.edit(|c| c.wind_building.entered.set_why(field, v)) }
        }
    }
}

/// Site conditions few projects have, folded until one is used.
fn rare_site_pods(e: Entry, c: &DesignCriteria, pics: &InputPictures) -> Element {
    let from = c.wind_building.exposure_from;
    let hill = c.wind_building.topography;
    let t = hill.unwrap_or_default();
    let shapes: Vec<Choice> = std::iter::once(Choice::new("", "None: use Kzt above"))
        .chain([Shape::Ridge2d, Shape::Escarpment2d, Shape::Hill3d].map(|s| Choice::new(s.id(), s.label())))
        .collect();
    let on_hill = move |set: fn(&mut Topography, f64)| {
        EventHandler::new(move |v: Option<f64>| e.edit(|c| if let Some(t) = &mut c.wind_building.topography { set(t, v.unwrap_or(0.0).max(0.0)) }))
    };
    rsx! {
        Pod { collapsible: true, stack: true, closed: from.is_blank(), title: "Exposure by direction",
            p { class: "muted", "For a site with a lake or a field on one side only. The directional method uses the worse side along each wind direction; the envelope method and C&C use the worst of all four." }
            Pictured { views: pics.sides.clone(), lit: e.lit,
                Inputs {
                    {exposure_side(e, p::FROM[0], "Wind from the north", from.north, |c, v| c.wind_building.exposure_from.north = v)}
                    {exposure_side(e, p::FROM[1], "Wind from the south", from.south, |c, v| c.wind_building.exposure_from.south = v)}
                    {exposure_side(e, p::FROM[2], "Wind from the east", from.east, |c, v| c.wind_building.exposure_from.east = v)}
                    {exposure_side(e, p::FROM[3], "Wind from the west", from.west, |c, v| c.wind_building.exposure_from.west = v)}
                }
            }
        }
        Pod { collapsible: true, stack: true, closed: hill.is_none(), title: "Hill, ridge or escarpment",
            Pictured { views: pics.hill.clone(), lit: e.lit,
                Inputs {
                    EngineerInput { label: "Shape", choice: Some(hill.map(|t| t.shape.id().to_string()).unwrap_or_default()), choices: shapes,
                        summary: "Pick one and give its sizes to have Kzt worked from K1, K2 and K3. A hill too low or too gentle to count gives 1.0.",
                        refs: asce("Fig. 26.8-1", "Topographic factor"),
                        on_choice: move |v: String| e.edit(|c| {
                            let shape = [Shape::Ridge2d, Shape::Escarpment2d, Shape::Hill3d].into_iter().find(|s| s.id() == v);
                            let old = c.wind_building.topography.unwrap_or_default();
                            c.wind_building.topography = shape.map(|shape| Topography { shape, ..old });
                        }) }
                    if hill.is_some() {
                        At { path: p::HILL_H, lit: e.lit, EngineerInput { label: "Height H", unit: "ft", value: Some(t.height_ft), summary: "Height of the hill above the ground upwind.", on_value: on_hill(|t, v| t.height_ft = v) } }
                        At { path: p::HILL_LH, lit: e.lit, EngineerInput { label: "Half length Lh", unit: "ft", value: Some(t.half_length_ft), summary: "From the crest upwind to where the ground is half the hill's height.", on_value: on_hill(|t, v| t.half_length_ft = v) } }
                        At { path: p::HILL_X, lit: e.lit, EngineerInput { label: "Distance from the crest x", unit: "ft", value: Some(t.crest_ft), summary: "0 at the crest, the worst place.", on_value: on_hill(|t, v| t.crest_ft = v) } }
                        EngineerInput { label: "Side of the crest", choice: Some(if t.downwind { "down" } else { "up" }.to_string()),
                            choices: vec![Choice::new("up", "Upwind"), Choice::new("down", "Downwind")],
                            on_choice: move |v: String| e.edit(|c| if let Some(t) = &mut c.wind_building.topography { t.downwind = v == "down" }) }
                    }
                }
            }
        }
    }
}

// ---- enclosure, method and factors ----

pub(super) fn method_inputs(e: Entry, c: &DesignCriteria, code: &BTreeMap<String, f64>, pics: &InputPictures) -> Element {
    let save = e.save;
    let wb = &c.wind_building;
    let methods = vec![
        Choice::new("auto", "By the code").about("Ch. 28 for low-rise blocks (mean roof height ≤ 60 ft and not over the least width) ; Ch. 27, the directional procedure, for others."),
        Choice::new("directional", "Directional everywhere").about("Ch. 27 for every block, low-rise or not."),
    ];
    let torsions = vec![
        Choice::new("auto", "Follow the code").about("Left out where the code lets it be, with the reason; otherwise shown."),
        Choice::new("include", "Always show").about("The torsional cases are worked for every block."),
        Choice::new("exempt", "Exempt").about("You have judged the building exempt."),
    ];
    let now = match wb.torsion {
        Torsion::Auto => "auto",
        Torsion::Include => "include",
        Torsion::Exempt => "exempt",
    };
    rsx! {
        Pod { collapsible: true, stack: true, title: "Procedure (Ch. 27 and 28)",
            Pictured { views: pics.edges.clone(), lit: e.lit,
                Inputs {
                    EngineerInput { label: "MWFRS method", choice: Some(if wb.method == WindMethod::Directional { "directional" } else { "auto" }.to_string()), choices: methods.clone(),
                        uses: save.uses_choice("/wind_building/method", &methods),
                        on_choice: move |v: String| e.edit(|c| c.wind_building.method = if v == "directional" { WindMethod::Directional } else { WindMethod::Auto }) }
                    EngineerInput { label: "Torsional load cases", choice: Some(now.to_string()), choices: torsions,
                        summary: "Wind that pushes harder on one end of the building than the other.",
                        refs: vec![Citation::new("ASCE 7", "27.3.5", "Design wind load cases"), Citation::new("ASCE 7", "Fig. 28.3-1", "Envelope load cases")],
                        on_choice: move |v: String| e.edit(|c| c.wind_building.torsion = match v.as_str() {
                            "include" => Torsion::Include,
                            "exempt" => Torsion::Exempt,
                            _ => Torsion::Auto,
                        }) }
                    {factor(e, c, code, "edge_a_ft")}
                    {least_dimension(e, c, code)}
                }
            }
        }
    }
}

/// What a blank box stands for when every part of the house gives the same
/// number; "auto" when they differ.
fn one_value(values: impl Iterator<Item = f64>) -> String {
    let all: Vec<String> = values.map(shown).collect();
    match all.first() {
        Some(v) if all.iter().all(|x| x == v) => v.clone(),
        _ => "auto".into(),
    }
}

fn least_dimension(e: Entry, c: &DesignCriteria, code: &BTreeMap<String, f64>) -> Element {
    let own = one_value(code.iter().filter(|(k, _)| k.starts_with("lmin/")).map(|(_, v)| *v));
    rsx! {
        At { path: p::LEAST, lit: e.lit, EngineerInput { label: "Least horizontal dimension", unit: "ft", value: c.wind_building.least_dimension_ft, optional: true, placeholder: own,
            summary: "The whole building's, not one wing's. It decides low-rise and the width a of the edge zones on both wind sheets. Leave blank for the smaller side of the rectangle around the blocks that stand together.",
            refs: asce("26.2", "Low-rise building"),
            uses: e.save.uses("/wind_building/least_dimension_ft"),
            on_value: e.above_zero(|c, v| c.wind_building.least_dimension_ft = v) } }
    }
}

/// One block's own height, enclosure and across-ridge coefficients.
pub(super) fn blocks_pod(e: Entry, c: &DesignCriteria, mwfrs: bool) -> Element {
    if c.building.blocks.is_empty() {
        return rsx! {};
    }
    let kinds: Vec<Choice> = std::iter::once(Choice::new("", "building's")).chain(enclosures(c)).collect();
    let mut columns = vec![
        TableColumn::new("name", "Part", CellKind::Text),
        TableColumn::new("h", "Mean roof height h", CellKind::optional()).unit("ft").about("Blank: worked from the eave, pitch and span."),
        TableColumn::new("enclosure", "Enclosure", CellKind::Choice(kinds)).about("For a part unlike the rest, such as a carport or a barn bay."),
    ];
    if mwfrs {
        columns.push(TableColumn::new("cpw", "Roof Cp, windward", CellKind::optional()).about("Directional method, wind across a ridge at 10° or more. Blank: read from Fig. 27.3-1 for a gable or hip. A single slope needs yours. Positive pushes down, negative lifts."));
        columns.push(TableColumn::new("cpl", "Roof Cp, leeward", CellKind::optional()).about("The same figure's leeward slope, usually negative."));
    }
    let blank = BlockWindEntry::default();
    let rows = c.building.blocks.iter().map(|b| {
        let w = c.wind_building.blocks.get(&b.id).unwrap_or(&blank);
        let mut cells = vec![
            TableCell::text(b.name.clone()).locked(Some("Named in the Building table".into())),
            TableCell::number(w.h_ft),
            TableCell::choice(w.enclosure.clone().unwrap_or_default()),
        ];
        if mwfrs {
            cells.push(TableCell::number(w.cp_windward));
            cells.push(TableCell::number(w.cp_leeward));
        }
        TableRow { cells, link: None }
    }).collect::<Vec<_>>();
    rsx! {
        Pod { collapsible: true, stack: true, closed: c.wind_building.blocks.is_empty(), title: "Part by part",
            p { class: "muted", "Only for a part that differs from the building. Blank cells take the building's value." }
            Wide {
                InputTable { columns, rows, fixed: true,
                    on_edit: move |t: TableEdit| if let TableEdit::Set { row, col, value } = t {
                        e.edit(|c| set_block_wind(c, row, &col, value));
                    },
                }
            }
        }
    }
}

fn set_block_wind(c: &mut DesignCriteria, row: usize, col: &str, v: CellValue) {
    let Some(id) = c.building.blocks.get(row).map(|b| b.id.clone()) else { return };
    let mut w = c.wind_building.blocks.remove(&id).unwrap_or_default();
    match col {
        "h" => w.h_ft = num(&v).filter(|v| *v > 0.0),
        "enclosure" => w.enclosure = Some(words(v)).filter(|s| !s.is_empty()),
        "cpw" => w.cp_windward = num(&v),
        "cpl" => w.cp_leeward = num(&v),
        _ => {}
    }
    if !w.is_blank() {
        c.wind_building.blocks.insert(id, w);
    }
}

// ---- components and cladding ----

pub(super) fn areas_pod(e: Entry, c: &DesignCriteria, code: &BTreeMap<String, f64>, pics: &InputPictures, pods: &[ses_criteria::SheetPod]) -> Element {
    let area = |group: &str| {
        let end = format!("/{group}/ae");
        one_value(pods.iter().flat_map(|p| &p.lines).filter(|l| l.key.ends_with(&end)).filter_map(|l| l.value))
    };
    let (wall_own, roof_own) = (area("wall_framing"), area("roof_framing"));
    let save = e.save;
    let wb = &c.wind_building;
    let refs = || asce("26.2", "Effective wind area");
    rsx! {
        Pod { collapsible: true, stack: true, title: "Framing and cladding (Ch. 30)",
            p { class: "muted", "Walls, roof and overhangs are worked for every part in every zone. These set the areas they are averaged over." }
            Pictured { views: pics.areas.iter().chain(&pics.edges).cloned().collect::<Vec<_>>(), lit: e.lit,
                Inputs {
                    At { path: p::CLADDING, lit: e.lit, EngineerInput { label: "Cladding effective wind area", unit: "ft²", value: Some(wb.cc_area_ft2),
                        summary: "Sheathing, siding, roofing and their fasteners. 10 ft² (the smallest the figures read) gives the highest pressure.",
                        refs: refs(), uses: save.uses("/wind_building/cc_area_ft2"),
                        on_value: move |v: Option<f64>| if let Some(v) = v { e.edit(|c| c.wind_building.cc_area_ft2 = v.max(1.0)) } } }
                    At { path: p::STUDS, lit: e.lit, EngineerInput { label: "Stud spacing", unit: "in", value: wb.stud_spacing_in, optional: true, placeholder: "16",
                        refs: refs(), on_value: e.above_zero(|c, v| c.wind_building.stud_spacing_in = v) } }
                    At { path: p::WALL_AREA, lit: e.lit, EngineerInput { label: "Wall framing effective wind area", unit: "ft²", value: wb.wall_framing_ft2, optional: true, placeholder: wall_own,
                        summary: "One stud's area. Leave blank for span × the larger of its spacing and span/3, from the tallest story of wall.",
                        refs: refs(), uses: save.uses("/wind_building/wall_framing_ft2"),
                        on_value: e.above_zero(|c, v| c.wind_building.wall_framing_ft2 = v.map(|v| v.max(1.0))) } }
                    At { path: p::TRUSSES, lit: e.lit, EngineerInput { label: "Truss or rafter spacing", unit: "in", value: wb.roof_spacing_in, optional: true, placeholder: "24",
                        refs: refs(), on_value: e.above_zero(|c, v| c.wind_building.roof_spacing_in = v) } }
                    At { path: p::ROOF_AREA, lit: e.lit, EngineerInput { label: "Roof framing effective wind area", unit: "ft²", value: wb.roof_framing_ft2, optional: true, placeholder: roof_own,
                        summary: "One truss or rafter's area. Leave blank for span × the larger of its spacing and span/3, the span following the Roof framing pick on Building criteria.",
                        refs: refs(), uses: save.uses("/wind_building/roof_framing_ft2"),
                        on_value: e.above_zero(|c, v| c.wind_building.roof_framing_ft2 = v.map(|v| v.max(1.0))) } }
                    EngineerInput { label: "Wall pressure where the roof is 10° or less", choice: Some(if wb.wall_reduction { "cut" } else { "full" }.to_string()),
                        choices: vec![Choice::new("full", "Full").about("Conservative."), Choice::new("cut", "10% lower").about("The wall figure's note for roofs of 10° or less.")],
                        refs: asce("Fig. 30.3-1", "Walls, h ≤ 60 ft"),
                        on_choice: move |v: String| e.edit(|c| c.wind_building.wall_reduction = v == "cut") }
                    {factor(e, c, code, "edge_a_ft")}
                    {least_dimension(e, c, code)}
                }
            }
        }
    }
}

fn component_columns(c: &DesignCriteria) -> Vec<TableColumn> {
    let blocks = std::iter::once(Choice::new("", "worst")).chain(c.building.blocks.iter().map(|b| Choice::new(b.id.clone(), b.name.clone()))).collect();
    let ft = |id: &str, label: &str, about: &str| TableColumn::new(id, label, CellKind::number()).unit("ft").about(about);
    vec![
        TableColumn::new("name", "Component", CellKind::Text).start("Front door").about("What it is, or its mark on the door and window schedule."),
        TableColumn::new("on", "On", CellKind::Choice(blocks)).start("worst").about("The part of the building it is on. Worst: safe wherever it goes."),
        TableColumn::new("place", "Where", CellKind::Choice(Place::ALL.iter().map(|p| Choice::new(p.id(), p.label())).collect())).start(Place::default().label()).about("Zone 5 is the strip of width a at each corner and pulls hardest; zone 4 is the rest of the wall."),
        TableColumn::new("collects", "Kind", CellKind::Choice(vec![
            Choice::new("unit", "Unit").about("A door, a window, a panel: width × height."),
            Choice::new("member", "Member").about("A mullion, a girt, a post: span × the larger of its spacing and span/3."),
        ])).start("Unit"),
        ft("width", "Width or spacing", "Width of a unit; spacing of a member.").start("3"),
        ft("height", "Height or span", "Height of a unit; span of a member.").start("6.667"),
        TableColumn::new("area", "My area", CellKind::optional()).unit("ft²").about("An effective wind area typed over the worked one."),
        TableColumn::new("gcp_in", "My GCp in", CellKind::optional()).about("Only for a shape the sheet has no figure for. The sign is set for you."),
        TableColumn::new("gcp_out", "My GCp out", CellKind::optional()).about("Only for a shape the sheet has no figure for. The sign is set for you."),
    ]
}

fn component_row(k: &WindComponent) -> TableRow {
    TableRow {
        cells: vec![
            TableCell::text(k.name.clone()).placeholder(k.title()),
            TableCell::choice(k.block.clone().unwrap_or_default()),
            TableCell::choice(k.place.id()),
            TableCell::choice(if k.collects == Collects::Member { "member" } else { "unit" }),
            TableCell::number(k.width_ft),
            TableCell::number(k.height_ft),
            TableCell::number(k.area_ft2),
            TableCell::number(k.gcp_in),
            TableCell::number(k.gcp_out),
        ],
        link: None,
    }
}

fn set_component(k: &mut WindComponent, col: &str, v: CellValue) {
    let n = num(&v);
    match col {
        "name" => k.name = words(v),
        "on" => k.block = Some(words(v)).filter(|s| !s.is_empty()),
        "place" => k.place = Place::from_id(&words(v)),
        "collects" => k.collects = if words(v) == "member" { Collects::Member } else { Collects::Unit },
        "width" => k.width_ft = n.unwrap_or(0.0).max(0.0),
        "height" => k.height_ft = n.unwrap_or(0.0).max(0.0),
        "area" => k.area_ft2 = n.filter(|v| *v > 0.0),
        "gcp_in" => k.gcp_in = n,
        "gcp_out" => k.gcp_out = n,
        _ => {}
    }
}

fn edit_components(list: &mut Vec<WindComponent>, edit: TableEdit) {
    match edit {
        TableEdit::Add { col, value, .. } => {
            let mut k = WindComponent::new(list);
            set_component(&mut k, &col, value);
            list.push(k);
        }
        TableEdit::Set { row, col, value } => {
            if let Some(k) = list.get_mut(row) {
                set_component(k, &col, value);
            }
        }
        TableEdit::Duplicate { row } => {
            if let Some(k) = list.get(row).cloned() {
                let id = WindComponent::new(list).id;
                list.insert(row + 1, WindComponent { id, ..k });
            }
        }
        TableEdit::Delete { row } if row < list.len() => {
            list.remove(row);
        }
        _ => {}
    }
}

/// Sizes most houses have, to start a list from.
const USUAL: [(&str, f64, f64); 5] = [
    ("Entry door", 3.0, 80.0 / 12.0),
    ("Patio door", 6.0, 80.0 / 12.0),
    ("Window", 3.0, 5.0),
    ("Garage door, one car", 9.0, 7.0),
    ("Garage door, two cars", 16.0, 7.0),
];

pub(super) fn components_pod(e: Entry, c: &DesignCriteria, pics: &InputPictures) -> Element {
    let list = &c.wind_building.components;
    let empty = list.is_empty();
    let own_used = list.iter().any(|k| k.area_ft2.is_some() || k.gcp_in.is_some() || k.gcp_out.is_some());
    let (columns, rows) = (component_columns(c), list.iter().map(component_row).collect::<Vec<_>>());
    let (main_columns, main) = pick(&columns, &rows, &["name", "on", "place", "collects", "width", "height"]);
    let (own_columns, mut own) = pick(&columns, &rows, &["name", "area", "gcp_in", "gcp_out"]);
    name_locked(&mut own);
    rsx! {
        Pod { collapsible: true, stack: true, title: "Doors, windows and other components",
            p { class: "muted", "Type anything that has to be ordered or checked for wind. Each gets its inward and outward pressure, at strength level and at the ASD level its design pressure (DP) rating is given in." }
            Wide {
                InputTable {
                    columns: main_columns,
                    rows: main,
                    path: "/wind_building/components",
                    on_edit: move |t: TableEdit| e.edit(|c| edit_components(&mut c.wind_building.components, t)),
                }
            }
            if !pics.components.is_empty() {
                Figures { views: pics.components.clone(), lit: e.lit }
            }
            if empty {
                Commands {
                    Button {
                        onclick: move |_| {
                            e.edit(|c| for (name, w, h) in USUAL {
                                let k = WindComponent::sized(&c.wind_building.components, name, w, h);
                                c.wind_building.components.push(k);
                            });
                            e.save.save_now();
                        },
                        "Start with usual doors and windows"
                    }
                }
            }
        }
        if !empty {
            Pod { collapsible: true, stack: true, closed: !own_used, title: "Your own area or coefficient",
                Wide {
                    InputTable {
                        columns: own_columns, rows: own, fixed: true,
                        on_edit: move |t: TableEdit| e.edit(|c| edit_components(&mut c.wind_building.components, t)),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(row: usize, col: &str, value: CellValue) -> TableEdit {
        TableEdit::Set { row, col: col.into(), value }
    }

    #[test]
    fn a_building_typed_on_the_wind_sheet_gives_wind() {
        let mut c = DesignCriteria::default();
        edit_blocks(&mut c, TableEdit::Add { col: "name".into(), value: CellValue::Text("House".into()), expr: None });
        edit_blocks(&mut c, set(0, "length", CellValue::Number(Some(50.0))));
        edit_blocks(&mut c, set(0, "overhang", CellValue::Number(Some(2.0))));
        assert_eq!((c.building.blocks[0].name.as_str(), c.building.blocks[0].length), ("House", 50.0));
        assert!(!c.building.parts.is_empty(), "Building sizes has it too");
        assert!(!ses_criteria::evaluate_wind_building(&c).unwrap().pods.is_empty());
        assert!(!ses_criteria::evaluate_wind_cc(&c).unwrap().pods.is_empty());
        // What was typed is still typeable, so no column locks the table.
        assert!(c.building.block_editable());
        for (col, v) in [("porch", CellValue::Toggle(true)), ("parapet", CellValue::Number(Some(3.0)))] {
            let mut c = c.clone();
            edit_blocks(&mut c, set(0, col, v));
            assert!(c.building.block_editable(), "{col} locks the table");
            // The server keeps the parts and makes the blocks from them.
            let saved = ses_criteria::BuildingGeometry::from_parts(c.building.parts.clone());
            assert_eq!(saved.blocks, c.building.blocks, "{col} is lost on save");
        }
    }

    #[test]
    fn a_blank_cell_clears_a_parts_own_wind() {
        let mut c = DesignCriteria::default();
        edit_blocks(&mut c, TableEdit::Add { col: "name".into(), value: CellValue::Text("House".into()), expr: None });
        set_block_wind(&mut c, 0, "h", CellValue::Number(Some(22.0)));
        assert_eq!(c.wind_building.blocks.values().next().unwrap().h_ft, Some(22.0));
        set_block_wind(&mut c, 0, "h", CellValue::Number(None));
        assert!(c.wind_building.blocks.is_empty());
    }

    #[test]
    fn a_copied_component_has_its_own_id() {
        let mut l = Vec::new();
        edit_components(&mut l, TableEdit::Add { col: "name".into(), value: CellValue::Text("A".into()), expr: None });
        edit_components(&mut l, TableEdit::Duplicate { row: 0 });
        edit_components(&mut l, set(1, "width", CellValue::Number(Some(8.0))));
        assert_eq!((l[0].id.as_str(), l[1].id.as_str(), l[1].width_ft), ("c1", "c2", 8.0));
        edit_components(&mut l, TableEdit::Delete { row: 0 });
        assert_eq!(l[0].id, "c2");
    }

    #[test]
    fn no_size_is_assumed_for_a_building_being_typed() {
        let mut b = unsized_block();
        assert!(type_first(&mut b, "length", CellValue::Number(Some(48.0))).is_none());
        assert!(type_first(&mut b, "roof", CellValue::Choice("hip".into())).is_none());
        assert!(type_first(&mut b, "width", CellValue::Number(Some(32.0))).is_none());
        let done = type_first(&mut b, "eave", CellValue::Number(Some(9.0))).unwrap();
        assert_eq!((done.length, done.width, done.eave_ft, done.roof), (48.0, 32.0, 9.0, RoofForm::Hip));
    }
}
