//! "Where is this input used?" A small graph under an input: the input, the
//! worked steps whose equations use it, the checks it moves, the clauses
//! that govern it and the pictures that draw it. Below the graph, each step
//! shows its equations with the numbers in, so the reader sees *how* the
//! value is used, not only where.
//!
//! The page computes the usage (a calculator form knows its method); this
//! module only draws it, so it knows no domain.
//!
//! [`UsedByPanel`] is the other half: where the value goes *across the
//! project*, read along graph links (shared value, the calcs linked to it,
//! what those feed and check). Every input that sets a graph value shows
//! it under the same button (ADR 0062).

use dioxus::prelude::*;
use ses_ports::describe::Tone;
pub use ses_ports::describe::UseNode;

/// Where one input goes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InputUse {
    /// "Wall height, hw".
    pub name: String,
    /// The pod it sits in.
    pub group: String,
    pub steps: Vec<UseStep>,
    pub checks: Vec<UseCheck>,
    pub clauses: Vec<String>,
    pub pictures: Vec<String>,
}

impl InputUse {
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
            && self.checks.is_empty()
            && self.clauses.is_empty()
            && self.pictures.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct UseStep {
    pub n: String,
    pub title: String,
    /// The step's equations, typeset (trusted HTML from the page).
    pub html: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct UseCheck {
    pub label: String,
    /// Demand / capacity, when the sheet has one now.
    pub ratio: Option<f64>,
    pub ok: bool,
}

/// The round button beside the info button.
#[component]
pub fn UsageButton(on: bool, onclick: EventHandler<()>) -> Element {
    rsx! {
        button {
            class: if on { "eng-graph on" } else { "eng-graph" },
            r#type: "button",
            title: "Where this input is used",
            // Tab goes from box to box (F1 in the box opens its info).
            tabindex: "-1",
            aria_label: "Where this input is used",
            onclick: move |_| onclick.call(()),
            svg { view_box: "0 0 12 12", fill: "none", stroke: "currentColor", stroke_width: "1.3",
                circle { cx: "2.2", cy: "6", r: "1.6" }
                circle { cx: "9.8", cy: "2.4", r: "1.6" }
                circle { cx: "9.8", cy: "9.6", r: "1.6" }
                path { d: "M3.7 5.3 L8.3 3.1 M3.7 6.7 L8.3 8.9" }
            }
        }
    }
}

/// Text cut to fit a node.
fn fit(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

fn pct(r: f64) -> String {
    if r.is_finite() && r < 1e98 {
        format!("{:.0}%", r * 100.0)
    } else {
        "—".into()
    }
}

/// The graph and, under it, each step's equations.
#[component]
pub fn UsagePanel(usage: InputUse) -> Element {
    let mut picked = use_signal(|| None::<usize>);
    if usage.is_empty() {
        return rsx! {
            div { class: "use-panel",
                p { class: "use-empty",
                    "No worked step names this input's symbol, and it drives no listed check. It may still be used in a way the sheet does not print (a choice of method, a table lookup)."
                }
            }
        };
    }
    const MAX_STEPS: usize = 12;
    // Columns: the input; what kind of use; the items.
    let (x0, w0) = (4.0, 118.0);
    let (x1, w1) = (150.0, 92.0);
    let (x2, w2) = (272.0, 300.0);
    let row = 21.0;
    let h = 17.0;
    struct Lane {
        name: &'static str,
        class: &'static str,
        items: Vec<(String, String, Option<usize>)>,
    }
    let mut steps: Vec<(String, String, Option<usize>)> = usage
        .steps
        .iter()
        .enumerate()
        .take(MAX_STEPS)
        .map(|(k, s)| {
            (
                fit(&format!("{} {}", s.n, s.title), 52),
                String::new(),
                Some(k),
            )
        })
        .collect();
    if usage.steps.len() > MAX_STEPS {
        steps.push((
            format!("and {} more steps", usage.steps.len() - MAX_STEPS),
            String::new(),
            None,
        ));
    }
    let lanes: Vec<Lane> = vec![
        Lane {
            name: "Steps",
            class: "step",
            items: steps,
        },
        Lane {
            name: "Checks",
            class: "check",
            items: usage
                .checks
                .iter()
                .map(|c| {
                    let r = c.ratio.map(pct).unwrap_or_else(|| "—".into());
                    (
                        fit(&format!("{}  {r}", c.label), 52),
                        if c.ok { String::new() } else { " bad".into() },
                        None,
                    )
                })
                .collect(),
        },
        Lane {
            name: "Code",
            class: "ref",
            items: usage
                .clauses
                .iter()
                .map(|c| (fit(c, 52), String::new(), None))
                .collect(),
        },
        Lane {
            name: "Pictures",
            class: "pic",
            items: usage
                .pictures
                .iter()
                .map(|c| (fit(c, 52), String::new(), None))
                .collect(),
        },
    ]
    .into_iter()
    .filter(|l| !l.items.is_empty())
    .collect();
    let total: usize = lanes.iter().map(|l| l.items.len()).sum();
    let height = 16.0 + total as f64 * row + 4.0;
    let iy = 16.0 + (total as f64 * row - h) / 2.0;
    let mid = |y: f64| y + h / 2.0;
    let curve = |ax: f64, ay: f64, bx: f64, by: f64| {
        let c = (bx - ax) * 0.5;
        format!(
            "M{ax:.1},{ay:.1} C{:.1},{ay:.1} {:.1},{by:.1} {bx:.1},{by:.1}",
            ax + c,
            bx - c
        )
    };

    let mut nodes: Vec<Element> = Vec::new();
    let mut edges: Vec<String> = Vec::new();
    let mut y = 16.0;
    for (li, lane) in lanes.iter().enumerate() {
        let n = lane.items.len() as f64;
        let ly = y + (n * row - h) / 2.0;
        edges.push(curve(x0 + w0, mid(iy), x1, mid(ly)));
        let label = format!("{} ({})", lane.name, lane.items.len());
        nodes.push(rsx! {
            g { key: "lane{li}", class: "n",
                rect { x: "{x1}", y: "{ly:.1}", width: "{w1}", height: "{h}", rx: "3" }
                text { x: "{x1 + 6.0}", y: "{mid(ly):.1}", dominant_baseline: "middle", "{label}" }
            }
        });
        for (k, (text, extra, step)) in lane.items.iter().enumerate() {
            let ny = y + k as f64 * row;
            edges.push(curve(x1 + w1, mid(ly), x2, mid(ny)));
            let cls = format!(
                "n {}{}{}",
                lane.class,
                extra,
                if step.is_some() { " pick" } else { "" }
            );
            let step = *step;
            nodes.push(rsx! {
                g {
                    key: "it{li}-{k}",
                    class: cls,
                    onclick: move |_| {
                        if let Some(s) = step {
                            picked.set(if picked() == Some(s) { None } else { Some(s) });
                        }
                    },
                    rect { x: "{x2}", y: "{ny:.1}", width: "{w2}", height: "{h}", rx: "3" }
                    text { x: "{x2 + 6.0}", y: "{mid(ny):.1}", dominant_baseline: "middle", "{text}" }
                }
            });
        }
        y += n * row;
    }
    let name = fit(&usage.name, 21);
    let where_head = if usage.group.is_empty() {
        "Where".to_string()
    } else {
        format!("Where (input in the {} pod)", usage.group)
    };
    let width = x2 + w2 + 4.0;
    let shown: Vec<(usize, UseStep)> = match picked() {
        Some(k) => usage
            .steps
            .get(k)
            .cloned()
            .map(|s| vec![(k, s)])
            .unwrap_or_default(),
        None => usage
            .steps
            .iter()
            .cloned()
            .enumerate()
            .take(MAX_STEPS)
            .collect(),
    };

    rsx! {
        div { class: "use-panel",
            svg { class: "use-graph", view_box: "0 0 {width} {height:.1}", role: "img",
                text { class: "col", x: "{x0}", y: "9", "Input" }
                text { class: "col", x: "{x1}", y: "9", "Used in" }
                text { class: "col", x: "{x2}", y: "9", "{where_head}" }
                for (k , d) in edges.iter().enumerate() {
                    path { key: "e{k}", class: "e", d: "{d}" }
                }
                g { class: "n input",
                    title { "{usage.name}" }
                    rect { x: "{x0}", y: "{iy:.1}", width: "{w0}", height: "{h}", rx: "3" }
                    text { x: "{x0 + 6.0}", y: "{mid(iy):.1}", dominant_baseline: "middle", "{name}" }
                }
                for n in nodes {
                    {n}
                }
            }
            if !shown.is_empty() {
                ul { class: "use-list",
                    for (k , s) in shown {
                        li { key: "{k}", class: if picked() == Some(k) { "on" } else { "" },
                            div { class: "t", "Step {s.n}: {s.title}" }
                            div { class: "eq", dangerous_inner_html: "{s.html}" }
                        }
                    }
                }
                if picked().is_some() {
                    button { class: "btn small", r#type: "button", onclick: move |_| picked.set(None), "Show every step" }
                }
            }
        }
    }
}

/// Where a value goes across the project, read along graph links (ADR
/// 0062): fetched from `url`, which answers a [`UseNode`] tree. The page
/// builds the address (it knows its suite); this only draws the tree.
#[component]
pub fn UsedByPanel(url: String) -> Element {
    let at = use_signal(|| url.clone());
    let mut at = at;
    if *at.peek() != url {
        at.set(url.clone());
    }
    let tree = crate::use_get::<UseNode>(move || at());
    let body = match &*tree.read() {
        None => rsx! { p { class: "use-empty", "Reading the graph…" } },
        Some(Err(e)) => rsx! { p { class: "use-empty", "Could not read where it is used: {e}" } },
        Some(Ok(root)) => {
            let readers = root.count() - 1;
            if root.children.is_empty() {
                rsx! {
                    p { class: "use-empty",
                        "Nothing in the project reads this yet. A sheet whose input is linked to it shows here, with what that sheet feeds and checks."
                    }
                }
            } else {
                rsx! {
                    p { class: "use-sum", "{readers} on the graph, read along its links:" }
                    ul { class: "use-tree",
                        for (k , n) in root.children.iter().enumerate() {
                            UseBranch { key: "{k}", node: n.clone() }
                        }
                    }
                }
            }
        }
    };
    rsx! {
        div { class: "use-panel graph",
            {body}
        }
    }
}

/// One node of the tree and, under it, what reads it.
#[component]
fn UseBranch(node: UseNode) -> Element {
    let tone = match node.tone {
        Tone::Good => " good",
        Tone::Warn => " warn",
        Tone::Bad => " bad",
        _ => "",
    };
    rsx! {
        li { class: "use-node{tone}",
            if !node.via.is_empty() {
                span { class: "via", "{node.via}" }
            }
            span { class: "what",
                if let Some(path) = node.open.clone() {
                    button {
                        class: "title open",
                        r#type: "button",
                        title: "Open it",
                        onclick: move |_| {
                            navigator().push(path.clone());
                        },
                        "{node.title}"
                    }
                } else {
                    span { class: "title", "{node.title}" }
                }
                if !node.kind.is_empty() {
                    span { class: "kind", "{node.kind}" }
                }
                if !node.detail.is_empty() {
                    span { class: "detail", "{node.detail}" }
                }
            }
            if !node.children.is_empty() {
                ul {
                    for (k , c) in node.children.iter().enumerate() {
                        UseBranch { key: "{k}", node: c.clone() }
                    }
                }
            }
        }
    }
}
