//! Pages in a stage sit side by side when the stage is wide enough. When it
//! is not, the page you are not looking at is a tab on the right edge.
//!
//! The widths live in `ses.css` (`@container stage`). A page needs 520px
//! and each pair needs 16px between them: two pages from 1056px, three
//! from 1592px, four from 2128px.

use dioxus::prelude::*;

/// One page registered with the stage, in the order it mounted.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct PageSlot {
    pub id: u64,
    pub label: String,
}

/// Shared by [`Stage`] and [`super::page::Page`]. The open page is `active`
/// when the user has chosen a tab; otherwise the first page stays open.
#[derive(Clone, Copy)]
pub(super) struct StageTabs {
    pub pages: Signal<Vec<PageSlot>>,
    pub active: Signal<Option<u64>>,
}

/// The page a narrow stage shows. A choice that has left the stage falls
/// back to the first page.
pub(super) fn shown_id(pages: &[PageSlot], active: Option<u64>) -> Option<u64> {
    match active {
        Some(id) if pages.iter().any(|p| p.id == id) => Some(id),
        _ => pages.first().map(|p| p.id),
    }
}

/// Whether this page is the one a narrow stage shows.
pub(super) fn page_is_open(pages: &[PageSlot], active: Option<u64>, id: u64) -> bool {
    shown_id(pages, active) == Some(id)
}

/// The area that holds one or more pages. Pages sit side by side when the
/// stage is wide enough for each of them. When it is not, one page fills
/// the stage and the others are tabs on the right edge (ADR 0055).
#[component]
pub fn Stage(
    /// Compact type and spacing for analysis sheets: more of a calculation
    /// on screen, less scrolling.
    #[props(default)]
    dense: bool,
    children: Element,
) -> Element {
    let pages = use_signal(Vec::new);
    let mut active = use_signal(|| None::<u64>);
    use_context_provider(|| StageTabs { pages, active });

    let listed = pages.read().clone();
    let shown = shown_id(&listed, active());
    let tabs: Vec<(u64, String)> = listed
        .iter()
        .filter(|p| Some(p.id) != shown)
        .map(|p| (p.id, p.label.clone()))
        .collect();
    let class = if dense { "stage dense" } else { "stage" };
    let n = listed.len();

    rsx! {
        div { class: "stage-slot",
            div { class: "{class}", "data-pages": "{n}",
                {children}
                if n >= 2 {
                    div {
                        class: "stage-rail",
                        role: "tablist",
                        "aria-orientation": "vertical",
                        "aria-label": "Pages",
                        for (id, label) in tabs {
                            {
                                let id = id;
                                let label = label.clone();
                                rsx! {
                                    button {
                                        key: "{id}",
                                        class: "stage-tab",
                                        r#type: "button",
                                        role: "tab",
                                        title: "{label}",
                                        onclick: move |_| active.set(Some(id)),
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE_MIN_PX: u32 = 520;
    const PAGE_GAP_PX: u32 = 16;

    fn side_by_side_px(pages: usize) -> u32 {
        if pages <= 1 {
            return 0;
        }
        let n = pages as u32;
        n * PAGE_MIN_PX + (n - 1) * PAGE_GAP_PX
    }

    fn slot(id: u64, label: &str) -> PageSlot {
        PageSlot {
            id,
            label: label.to_string(),
        }
    }

    #[test]
    fn narrow_stage_opens_the_first_page_until_a_tab_is_chosen() {
        let pages = vec![slot(1, "Inputs"), slot(2, "Results")];
        assert_eq!(shown_id(&pages, None), Some(1));
        assert!(page_is_open(&pages, None, 1));
        assert!(!page_is_open(&pages, None, 2));
        assert_eq!(shown_id(&pages, Some(2)), Some(2));
        assert!(page_is_open(&pages, Some(2), 2));
    }

    #[test]
    fn a_tab_for_a_page_that_left_falls_back_to_the_first() {
        let pages = vec![slot(1, "Inputs"), slot(2, "Results")];
        assert_eq!(shown_id(&pages, Some(9)), Some(1));
        assert_eq!(shown_id(&[], Some(2)), None);
    }

    #[test]
    fn side_by_side_widths_match_the_stylesheet() {
        assert_eq!(side_by_side_px(1), 0);
        assert_eq!(side_by_side_px(2), 1056);
        assert_eq!(side_by_side_px(3), 1592);
        assert_eq!(side_by_side_px(4), 2128);
        let css = include_str!("../../assets/ses.css");
        assert!(
            css.contains("@container stage (min-width: 1056px)"),
            "two pages"
        );
        assert!(
            css.contains("@container stage (min-width: 1592px)"),
            "three pages"
        );
        assert!(
            css.contains("@container stage (min-width: 2128px)"),
            "four pages"
        );
        assert!(
            !css.contains("minmax(560px"),
            "the old auto-fit columns stacked and overlapped"
        );
    }
}
