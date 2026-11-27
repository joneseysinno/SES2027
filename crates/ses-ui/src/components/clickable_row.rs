use dioxus::prelude::*;

/// A table row that opens `to` when clicked. Give it `td` children.
#[component]
pub fn ClickableRow(to: String, children: Element) -> Element {
    let nav = navigator();
    rsx! {
        tr { class: "clickable", onclick: move |_| { nav.push(to.clone()); }, {children} }
    }
}
