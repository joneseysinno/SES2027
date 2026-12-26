//! The usual CAD edits in the 3D window (ADR 0202): mirror, array, offset,
//! align, trim and extend. Each opens a bar over the model that says what to
//! click and holds the few choices there are; the window sends it.

use dioxus::prelude::*;
use suite_draft::dto::{Across, Edit, Stop, Way};
use ses_view::make::Made;

const EDITS: [&str; 6] = ["MI", "AR", "OF", "AL", "TR", "EX"];

pub fn is_edit(code: &str) -> bool {
    EDITS.contains(&code)
}

/// An edit that is being set up, on what was picked when it was asked for.
#[derive(Clone, PartialEq, Debug)]
pub struct Editing {
    pub code: &'static str,
    /// One, or several (ADR 0212).
    pub ids: Vec<String>,
    pub name: String,
    /// Mirror: move it instead of making a copy.
    pub moves: bool,
    /// Array: how many more. Text, as typed.
    pub copies: String,
    /// Array and offset: how far apart.
    pub apart: String,
    pub way: Way,
    /// Array and offset: toward the other side.
    pub other: bool,
    pub align: Stop,
    /// Align several: each by itself, or all as one.
    pub each: bool,
    pub stop: Option<Stop>,
    pub shorter: bool,
}

impl Editing {
    pub fn new(code: &'static str, ids: Vec<String>, name: String) -> Self {
        let apart = if code == "OF" { "1'" } else { "4'" };
        Editing { code, ids, name, moves: false, copies: "1".into(), apart: apart.into(), way: Way::Along, other: false, align: Stop::Near, each: true, stop: None, shorter: false }
    }

    fn several(&self) -> bool {
        self.ids.len() > 1
    }

    /// Whether it waits for a click on something else.
    pub fn by_click(&self) -> bool {
        !matches!(self.code, "AR" | "OF")
    }

    /// The edit once `to` was clicked.
    pub fn clicked(&self, to: String) -> Option<Edit> {
        Some(match self.code {
            "MI" => Edit::Mirror { across: Across::Thing(to), keep: !self.moves },
            "AL" => Edit::Align { to, by: self.align, each: self.each && self.several() },
            "TR" => Edit::Trim { to, stop: self.stop, shorter: self.shorter },
            "EX" => Edit::Extend { to, stop: self.stop },
            _ => return None,
        })
    }

    /// The edit as typed, or what is wrong with it.
    pub fn typed(&self) -> Result<Edit, String> {
        let apart = ses_units::parse(&self.apart, ses_units::System::Imperial).ok().map(|l| l.to_in_f64()).filter(|v| *v > 0.0);
        let spacing_in = apart.ok_or("Type a distance, like 4' or 300mm")? * if self.other { -1.0 } else { 1.0 };
        if self.code == "OF" {
            return Ok(Edit::Array { copies: 1, spacing_in, way: Way::Across });
        }
        let copies = self.copies.trim().parse::<u32>().ok().filter(|n| *n > 0).ok_or("Type how many copies, 1 or more")?;
        Ok(Edit::Array { copies, spacing_in, way: self.way })
    }

    /// The edit for a mirror line the window drew.
    pub fn drew(&self, json: &str) -> Option<Edit> {
        let Ok(Made::Path { plane, pts, .. }) = serde_json::from_str::<Made>(json) else { return None };
        let (a, b) = (pts.first()?, pts.last()?);
        let zero = [plane.zero.x, plane.zero.y].map(|l| l.to_in_f64());
        let at = |p: &[ses_units::Length; 2]| [0, 1].map(|k| zero[k] + plane.u[k] * p[0].to_in_f64() + plane.v[k] * p[1].to_in_f64());
        let (a, mut b) = (at(a), at(b));
        if (0..2).all(|k| (a[k] - b[k]).abs() < 1.0) {
            // Drawn straight up a wall: the mirror stands square to it there.
            let (u, v) = (plane.u, plane.v);
            let out = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2]];
            b = [0, 1].map(|k| a[k] + 12.0 * out[k]);
        }
        (self.code == "MI").then_some(Edit::Mirror { across: Across::Line([a, b]), keep: !self.moves })
    }

    fn title(&self) -> &'static str {
        crate::commands::cmd(self.code).map_or("Edit", |c| c.name)
    }

    fn ask(&self) -> &'static str {
        match self.code {
            "MI" if self.several() => "Click what they are mirrored across, or draw the line",
            "AL" if self.several() => "Click what to line them up with",
            "TR" if self.several() => "Click what cuts them",
            "EX" if self.several() => "Click what they go to",
            "OF" if self.several() => "A copy of each beside it, all the same way",
            "AR" if self.several() => "More of all of them, evenly apart",
            "MI" => "Click the wall or beam it is mirrored across, or draw the line",
            "AL" => "Click what to line it up with",
            "TR" => "Click what cuts it",
            "EX" => "Click what it goes to",
            "OF" => "A copy beside it, side to like side",
            _ => "More of it, evenly apart, side to like side",
        }
    }
}

/// One row of choices; `now` is lit.
fn chips<T: Copy + PartialEq + 'static>(label: &'static str, l: &[(T, &'static str)], now: T, set: impl Fn(T) + Clone + 'static) -> Element {
    rsx! {
        div { class: "chips", role: "group", "aria-label": "{label}",
            span { "{label}" }
            for (v, word) in l.iter().copied() {
                button { key: "{word}", class: if v == now { "dw-chip on" } else { "dw-chip" }, "aria-pressed": if v == now { "true" } else { "false" },
                    onclick: { let set = set.clone(); move |_| set(v) }, "{word}"
                }
            }
        }
    }
}

#[component]
pub fn EditBar(edit: Editing, busy: bool, on_change: EventHandler<Editing>, on_make: EventHandler<()>, on_line: EventHandler<()>, on_close: EventHandler<()>) -> Element {
    let e = edit.clone();
    let put = move |f: &dyn Fn(&mut Editing)| {
        let mut e = e.clone();
        f(&mut e);
        on_change.call(e);
    };
    let several = edit.several();
    let ways = if several { [(Way::Along, "Along them"), (Way::Across, "Beside them"), (Way::Up, "Up")] } else { [(Way::Along, "Along it"), (Way::Across, "Beside it"), (Way::Up, "Up")] };
    let pieces = if several { [(false, "The longer side"), (true, "The shorter side")] } else { [(false, "The longer piece"), (true, "The shorter piece")] };
    let stops = [(None, "Best fit"), (Some(Stop::Near), "Near face"), (Some(Stop::Middle), "Middle"), (Some(Stop::Far), "Far face")];
    rsx! {
        div { class: "dk-follow gather", role: "group", "aria-label": "{edit.title()}",
            div { class: "line",
                div { class: "what", style: "text-align: left", "aria-live": "polite",
                    b { "{edit.title()}: {edit.name}" }
                    span { if busy { "Working…" } else { {edit.ask()} } }
                }
                if !edit.by_click() {
                    button { class: "make", disabled: busy, onclick: move |_| on_make.call(()), "Make" }
                }
                button { "aria-label": "Cancel", title: "Cancel (Esc)", onclick: move |_| on_close.call(()), "✕" }
            }
            if !edit.by_click() {
                div { class: "line",
                    if edit.code == "AR" {
                        label { "Copies "
                            ses_ui::EngineerInput { compact: true, text: edit.copies.clone(), on_text: { let put = put.clone(); move |t: String| put(&|e| e.copies = t.clone()) } }
                        }
                    }
                    label { style: "flex: 1", if edit.code == "AR" { "Apart " } else { "Distance " }
                        ses_ui::EngineerInput { compact: true, text: edit.apart.clone(), on_text: { let put = put.clone(); move |t: String| put(&|e| e.apart = t.clone()) } }
                    }
                }
            }
            match edit.code {
                "MI" => rsx! {
                    {chips("Then", &[(false, "Keep both"), (true, "Move it")], edit.moves, { let put = put.clone(); move |v| put(&|e| e.moves = v) })}
                    div { class: "chips", button { class: "dw-chip", onclick: move |_| on_line.call(()), "Draw the line" } }
                },
                "AR" => rsx! {
                    {chips("Goes", &ways, edit.way, { let put = put.clone(); move |v| put(&|e| e.way = v) })}
                    {chips("Toward", &[(false, "This way"), (true, "The other way")], edit.other, { let put = put.clone(); move |v| put(&|e| e.other = v) })}
                },
                "OF" => chips("Side", &[(false, "This side"), (true, "The other side")], edit.other, { let put = put.clone(); move |v| put(&|e| e.other = v) }),
                "AL" => chips("Line up", &[(Stop::Near, "Nearest sides"), (Stop::Middle, "Middles"), (Stop::Far, "Other sides")], edit.align, { let put = put.clone(); move |v| put(&|e| e.align = v) }),
                _ => chips("Stop at", &stops, edit.stop, { let put = put.clone(); move |v| put(&|e| e.stop = v) }),
            }
            if edit.code == "AL" && several {
                {chips("Go", &[(true, "Each by itself"), (false, "Together")], edit.each, { let put = put.clone(); move |v| put(&|e| e.each = v) })}
            }
            if edit.code == "TR" {
                {chips("Keep", &pieces, edit.shorter, { let put = put.clone(); move |v| put(&|e| e.shorter = v) })}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::cmd;

    #[test]
    fn a_bar_says_the_edit_it_is_for() {
        assert!(EDITS.iter().all(|c| cmd(c).is_some()));
        let mut e = Editing::new("AR", vec!["4:1".into()], "Wall".into());
        (e.copies, e.apart, e.other) = ("3".into(), "2' 6\"".into(), true);
        assert_eq!(e.typed(), Ok(Edit::Array { copies: 3, spacing_in: -30.0, way: Way::Along }));
        e.copies = "none".into();
        assert!(e.typed().is_err());
        e.code = "OF";
        assert_eq!(e.typed(), Ok(Edit::Array { copies: 1, spacing_in: -30.0, way: Way::Across }));
        e.apart = "0".into();
        assert!(e.typed().is_err() && e.clicked("4:2".into()).is_none());
        let t = Editing::new("TR", vec!["4:1".into()], "Wall".into());
        assert_eq!(t.clicked("4:2".into()), Some(Edit::Trim { to: "4:2".into(), stop: None, shorter: false }));
        // Each by itself is for several.
        let mut a = Editing::new("AL", vec!["4:1".into()], "Wall".into());
        let each = |a: &Editing| matches!(a.clicked("4:2".into()), Some(Edit::Align { each: true, .. }));
        assert!(!each(&a));
        a.ids.push("4:3".into());
        assert!(each(&a));
    }

    #[test]
    fn a_drawn_line_is_read_in_the_model() {
        use ses_units::Length;
        use ses_view::make::DrawPlane;
        let zero = ses_view::LVec3::new(Length::inches(10), Length::inches(20), Length::ZERO);
        // The plane's own directions are not the model's.
        let plane = DrawPlane { zero, u: [0.0, 1.0, 0.0], v: [-1.0, 0.0, 0.0] };
        let made = Made::Path { on: None, plane, pts: vec![[Length::ZERO; 2], [Length::inches(30), Length::inches(4)]] };
        let json = serde_json::to_string(&made).unwrap();
        let e = Editing::new("MI", vec!["4:1".into()], "Wall".into());
        assert_eq!(e.drew(&json), Some(Edit::Mirror { across: Across::Line([[10.0, 20.0], [6.0, 50.0]]), keep: true }));
        assert_eq!(Editing::new("TR", vec!["4:1".into()], "Wall".into()).drew(&json), None);

        // Up the front of a wall that runs along x.
        let plane = DrawPlane { zero, u: [1.0, 0.0, 0.0], v: [0.0, 0.0, 1.0] };
        let made = Made::Path { on: None, plane, pts: vec![[Length::inches(5), Length::ZERO], [Length::inches(5), Length::inches(90)]] };
        let json = serde_json::to_string(&made).unwrap();
        assert_eq!(e.drew(&json), Some(Edit::Mirror { across: Across::Line([[15.0, 20.0], [15.0, 8.0]]), keep: true }));
    }
}
