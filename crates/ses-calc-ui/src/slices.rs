//! Result views on screen (ADR 0132): the page a [`Slice`] draws, and the
//! boxes that change what it shows.

use dioxus::prelude::*;
use ses_report::Slice;
use ses_report::slice::Kind;
use ses_ui::TextEntry;

/// Shrinks the paper to the room there is. On screen only: the printed
/// document is made without it.
const TO_WIDTH: &str = "<script>(function(){function f(){document.body.style.zoom=Math.min(1,window.innerWidth/(8.5*96+24));}f();window.addEventListener('resize',f);})();</script>";

/// A result page as it will print, inside the results page.
#[component]
pub fn SliceFrame(html: String, #[props(default)] title: String) -> Element {
    rsx! {
        iframe {
            class: "slice-frame",
            style: "width:100%;height:78vh;border:1px solid var(--line);border-radius:6px;background:#e9e9e9",
            title,
            srcdoc: "{html}{TO_WIDTH}",
        }
    }
}

/// The parts of a kind this sheet has that a view can leave out: stored
/// name and title.
pub type Parts = Vec<(Kind, Vec<(String, String)>)>;

/// Change what a view shows. Every tick is handed over whole; the caller
/// saves it.
#[component]
pub fn SliceEditor(slice: Slice, #[props(default)] parts: Parts, on_change: EventHandler<Slice>) -> Element {
    let change = {
        let slice = slice.clone();
        move |f: &dyn Fn(&mut Slice)| {
            let mut next = slice.clone();
            f(&mut next);
            on_change.call(next);
        }
    };
    let steps = slice.shows(Kind::Steps);
    let flags: [(&str, bool, bool, fn(&mut Slice, bool)); 5] = [
        ("Fit on one page", slice.one_page, true, |s, on| s.one_page = on),
        ("Everyday inputs only", slice.short_inputs, slice.shows(Kind::Inputs), |s, on| s.short_inputs = on),
        ("First picture only", slice.one_picture, slice.shows(Kind::Figures), |s, on| s.one_picture = on),
        ("Steps as answers, no equations", slice.answers_only, steps, |s, on| s.answers_only = on),
        ("Only steps that end in a check", slice.checks_only, steps, |s, on| s.checks_only = on),
    ];
    rsx! {
        TextEntry {
            label: "Name",
            text: slice.name.clone(),
            live: false,
            on_text: {
                let change = change.clone();
                move |t: String| change(&|s| s.name = t.clone())
            },
        }
        div { class: "slice-kinds", style: "display:grid;grid-template-columns:repeat(auto-fill,minmax(210px,1fr));gap:4px 14px;margin:8px 0",
            for k in Kind::ALL {
                div { key: "{k.id()}",
                    label { class: "inline-check",
                        input {
                            r#type: "checkbox",
                            checked: slice.shows(k),
                            onchange: {
                                let change = change.clone();
                                move |e| {
                                    let on = e.checked();
                                    change(&|s| {
                                        if on { s.show.insert(k); } else { s.show.remove(&k); }
                                    })
                                }
                            },
                        }
                        "{k.label()}"
                    }
                    if slice.shows(k) {
                        for (part , title) in parts.iter().filter(|p| p.0 == k).flat_map(|p| p.1.clone()) {
                            label { key: "{part}", class: "inline-check muted", style: "margin-left:20px;display:flex",
                                input {
                                    r#type: "checkbox",
                                    checked: !slice.hide.contains(&part),
                                    onchange: {
                                        let change = change.clone();
                                        move |e| {
                                            let on = e.checked();
                                            change(&|s| {
                                                if on { s.hide.remove(&part); } else { s.hide.insert(part.clone()); }
                                            })
                                        }
                                    },
                                }
                                "{title}"
                            }
                        }
                    }
                }
            }
        }
        div { style: "display:flex;flex-wrap:wrap;gap:4px 14px",
            for (label , checked , applies , set) in flags {
                label { key: "{label}", class: "inline-check",
                    input {
                        r#type: "checkbox",
                        checked,
                        disabled: !applies,
                        onchange: {
                            let change = change.clone();
                            move |e| {
                                let on = e.checked();
                                change(&|s| set(s, on))
                            }
                        },
                    }
                    "{label}"
                }
            }
        }
    }
}
