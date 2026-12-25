//! Pictures beside a group of inputs (ADR 0197), the same on every criteria
//! page: beside the boxes where the page has the width and over them where
//! it has not; the box in hand lights its place on the picture; a click on
//! a size goes to its box. The styles are in `SHEET_CSS`.

use dioxus::prelude::*;
use ses_calc::sketch::View;
use ses_calc_ui::{SketchView, go_to_input};
use ses_ui::{Wide, input_id};

/// The path of the input in hand, shared by a page's boxes and pictures.
pub(super) type Lit = Signal<Option<String>>;

/// The box of the input at `path`: the pictures light the item that shows it.
#[component]
pub(super) fn At(path: String, lit: Lit, children: Element) -> Element {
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
pub(super) fn Figures(views: Vec<View>, lit: Lit) -> Element {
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
pub(super) fn Pictured(views: Vec<View>, lit: Lit, children: Element) -> Element {
    rsx! {
        div { class: "in-pair",
            div { class: "in-row",
                Figures { views, lit }
                {children}
            }
        }
    }
}
