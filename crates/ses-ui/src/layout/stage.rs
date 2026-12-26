//! Pages in a stage sit side by side when the stage is wide enough. When it
//! is not, one page fills the stage and every page has a tab on the right
//! edge (the open one marked), so the tabs toggle between them.
//!
//! The widths live in `ses.css` (`@container stage`). A page needs 520px
//! and each pair needs 16px between them: two pages from 1056px, three
//! from 1592px, four from 2128px.
//!
//! # Order is the order on the page, never the order things happened
//!
//! The inputs page is written first and the results page second, so the
//! inputs are on the left and open first on a narrow screen. Two things used
//! to break that (ADR 0062):
//!
//! * Pages registered themselves from an effect, and Dioxus runs effects by
//!   (component depth, scope id). Scope ids are reused slots, so after a few
//!   page changes the results page could register first: it then sat in the
//!   left column, and on a narrow screen it was the page that opened, with
//!   the inputs hidden behind a tab.
//! * The page a person chose on the rail was remembered by the page's id.
//!   A workbench that remounts (the first save of a new sheet moves it to
//!   its run's address) gets new ids, so the choice was lost and the stage
//!   jumped back to whichever page had registered first.
//!
//! Now each page takes a number when it is created (creation runs in the
//! order the page is written), the stage keeps its list sorted by that
//! number and then by where the pages really are in the document, and a
//! choice is remembered by the tab's label.

use dioxus::document;
use dioxus::prelude::*;

/// One page registered with the stage.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct PageSlot {
    /// Taken when the page is created: creation order is document order.
    pub id: u64,
    pub label: String,
}

/// Shared by [`Stage`] and [`super::page::Page`].
#[derive(Clone, Copy)]
pub(super) struct StageTabs {
    /// In document order.
    pub pages: Signal<Vec<PageSlot>>,
    /// The label of the tab a person chose; `None` until they choose one.
    /// A label, not a page id: a page that remounts keeps its label.
    pub chosen: Signal<Option<String>>,
}

/// Put `slot` in the list, keeping creation order.
pub(super) fn register(pages: &mut Vec<PageSlot>, slot: PageSlot) {
    if let Some(have) = pages.iter_mut().find(|p| p.id == slot.id) {
        have.label = slot.label;
        return;
    }
    let at = pages
        .iter()
        .position(|p| p.id > slot.id)
        .unwrap_or(pages.len());
    pages.insert(at, slot);
}

/// Reorder `pages` to the order their ids appear in the document. Ids the
/// document does not list (not drawn yet) keep their place after the ones
/// it does. Returns true when the order changed.
pub(super) fn follow_document(pages: &mut Vec<PageSlot>, in_document: &[u64]) -> bool {
    let rank = |id: u64| {
        in_document
            .iter()
            .position(|d| *d == id)
            .unwrap_or(usize::MAX)
    };
    let before: Vec<u64> = pages.iter().map(|p| p.id).collect();
    // Stable: pages the document does not list keep creation order.
    pages.sort_by_key(|p| rank(p.id));
    pages.iter().map(|p| p.id).collect::<Vec<_>>() != before
}

/// The page a narrow stage shows: the chosen tab's page, or the first page.
pub(super) fn shown_id(pages: &[PageSlot], chosen: Option<&str>) -> Option<u64> {
    chosen
        .and_then(|label| pages.iter().find(|p| p.label == label))
        .or_else(|| pages.first())
        .map(|p| p.id)
}

/// Whether this page is the one a narrow stage shows.
pub(super) fn page_is_open(pages: &[PageSlot], chosen: Option<&str>, id: u64) -> bool {
    shown_id(pages, chosen) == Some(id)
}

fn next_stage() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The area that holds one or more pages. Pages sit side by side, in the
/// order they are written, when the stage is wide enough for each of them.
/// When it is not, one page fills the stage and the pages are tabs on the
/// right edge (ADR 0055, ADR 0062).
#[component]
pub fn Stage(
    /// Compact type and spacing for analysis sheets: more of a calculation
    /// on screen, less scrolling.
    #[props(default)]
    dense: bool,
    children: Element,
) -> Element {
    let pages = use_signal(Vec::new);
    let mut chosen = use_signal(|| None::<String>);
    let stage = use_hook(next_stage);
    use_context_provider(|| StageTabs { pages, chosen });

    // After the pages change, read their order from the document and follow
    // it. Creation order is right almost always; this covers a page that
    // was created again (a loading state that became the page) while the
    // page after it stayed.
    use_effect(move || {
        let n = pages.read().len();
        if n < 2 {
            return;
        }
        let mut pages = pages;
        spawn(async move {
            let js = format!(
                r#"const s = document.querySelector('[data-stage-id="{stage}"]');
                const ids = s ? Array.from(s.querySelectorAll(':scope > .page[data-page-id]'))
                    .map(p => Number(p.dataset.pageId.slice(1))) : [];
                dioxus.send(ids);"#
            );
            let mut eval = document::eval(&js);
            let Ok(ids) = eval.recv::<Vec<u64>>().await else {
                return;
            };
            let mut list = pages.peek().clone();
            if follow_document(&mut list, &ids) {
                pages.set(list);
            }
        });
    });

    let listed = pages.read().clone();
    let open = chosen.read().clone();
    let shown = shown_id(&listed, open.as_deref());
    let tabs: Vec<(u64, String, bool)> = listed
        .iter()
        .map(|p| (p.id, p.label.clone(), Some(p.id) == shown))
        .collect();
    let class = if dense { "stage dense" } else { "stage" };
    let n = listed.len();

    rsx! {
        div { class: "stage-slot",
            div { class: "{class}", "data-pages": "{n}", "data-stage-id": "{stage}",
                {children}
                if n >= 2 {
                    div {
                        class: "stage-rail",
                        role: "tablist",
                        "aria-orientation": "vertical",
                        "aria-label": "Pages",
                        for (id, label, on) in tabs {
                            {
                                let pick = label.clone();
                                rsx! {
                                    button {
                                        key: "{id}",
                                        class: if on { "stage-tab on" } else { "stage-tab" },
                                        r#type: "button",
                                        role: "tab",
                                        "aria-selected": if on { "true" } else { "false" },
                                        title: if on { format!("{label} (open)") } else { format!("Open {label}") },
                                        onclick: move |_| chosen.set(Some(pick.clone())),
                                        span { "{label}" }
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
        assert_eq!(shown_id(&pages, Some("Results")), Some(2));
        assert!(page_is_open(&pages, Some("Results"), 2));
    }

    #[test]
    fn a_tab_for_a_page_that_left_falls_back_to_the_first() {
        let pages = vec![slot(1, "Inputs"), slot(2, "Results")];
        assert_eq!(shown_id(&pages, Some("Sheet")), Some(1));
        assert_eq!(shown_id(&[], Some("Results")), None);
    }

    #[test]
    fn registering_late_does_not_put_the_results_first() {
        // Effects run by scope id, so the results page (created second)
        // may register first. The list still reads inputs, results.
        let mut pages = Vec::new();
        register(&mut pages, slot(8, "Results"));
        register(&mut pages, slot(7, "Inputs"));
        assert_eq!(pages, vec![slot(7, "Inputs"), slot(8, "Results")]);
        assert_eq!(shown_id(&pages, None), Some(7));
        // A label change keeps the place.
        register(&mut pages, slot(7, "Site criteria"));
        assert_eq!(pages[0], slot(7, "Site criteria"));
    }

    #[test]
    fn a_remounted_workbench_keeps_the_chosen_tab() {
        // The person opened Results; the workbench remounted with new ids.
        let mut pages = Vec::new();
        register(&mut pages, slot(21, "Inputs"));
        register(&mut pages, slot(22, "Results"));
        assert_eq!(shown_id(&pages, Some("Results")), Some(22));
    }

    #[test]
    fn the_document_order_wins_over_creation_order() {
        // The inputs page was created again after the results page.
        let mut pages = vec![slot(3, "Results"), slot(5, "Inputs")];
        assert!(follow_document(&mut pages, &[5, 3]));
        assert_eq!(pages, vec![slot(5, "Inputs"), slot(3, "Results")]);
        assert!(!follow_document(&mut pages, &[5, 3]));
        // A page not drawn yet stays after the drawn ones.
        let mut pages = vec![slot(1, "A"), slot(2, "B"), slot(3, "C")];
        follow_document(&mut pages, &[3, 1]);
        assert_eq!(
            pages.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![3, 1, 2]
        );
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
        assert!(
            !css.contains(".page[data-index="),
            "columns follow document order, not registration order"
        );
    }
}
