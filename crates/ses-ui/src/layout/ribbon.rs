use dioxus::prelude::*;

/// Which [`super::RibbonMenu`] is open. `0` means none, so opening one
/// category closes the others. Menus outside a ribbon keep their own signal.
#[derive(Clone, Copy)]
pub(crate) struct OpenRibbonMenu(pub Signal<u32>);

/// The suite's page switcher. Fill it with [`super::RibbonGroup`]s and
/// [`super::RibbonMenu`]s.
#[component]
pub fn Ribbon(children: Element) -> Element {
    let open = use_signal(|| 0u32);
    use_context_provider(|| OpenRibbonMenu(open));
    // While a menu is open the ribbon must not clip it, and it has to paint
    // over the stage underneath (ADR 0066).
    let class = if open() == 0 {
        "ribbon"
    } else {
        "ribbon ribbon-open"
    };
    rsx! { div { class: class, {children} } }
}
