//! A drawing sheet: the paper, the views on it and their line work. What
//! goes on one comes from [`crate::scan::sheets`]; a sheet stores nothing.
//!
//! A [`View`] is drawn in world feet (y up). A [`Page`] places views on a
//! 36" x 24" sheet at 1/4" = 1'-0"; [`svg`] writes it.

use serde::Serialize;

pub mod svg;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Path {
    pub pts: Vec<[f64; 2]>,
    pub class: String,
    pub closed: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Text {
    pub at: [f64; 2],
    pub text: String,
    /// Height on paper, inches.
    pub size: f64,
    /// Degrees, counter-clockwise.
    pub rotate: f64,
    /// "start", "middle", "end".
    pub anchor: &'static str,
    pub class: String,
}

/// What is drawn for one node (or "" for notes and dimensions).
#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct Group {
    pub node: String,
    pub paths: Vec<Path>,
    pub texts: Vec<Text>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct View {
    pub title: String,
    pub scale: String,
    pub groups: Vec<Group>,
}

impl View {
    /// World bounds [x0, y0, x1, y1], ft.
    pub fn bounds(&self) -> [f64; 4] {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut take = |p: &[f64; 2]| {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        };
        for g in &self.groups {
            g.paths.iter().flat_map(|p| &p.pts).for_each(&mut take);
            g.texts.iter().map(|t| &t.at).for_each(&mut take);
        }
        if !b[0].is_finite() {
            return [0.0, 0.0, 10.0, 10.0];
        }
        b
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct Page {
    /// "S-1".
    pub number: String,
    /// "FRAMING PLANS".
    pub title: String,
    pub project: String,
    pub subtitle: String,
    /// Paper size, inches.
    pub size: [f64; 2],
    /// Feet of world per inch of paper (48 at 1/4" = 1'-0").
    pub scale: f64,
    /// Views and the paper cell each sits in: [x, y, w, h], inches from the
    /// top left.
    pub views: Vec<(View, [f64; 4])>,
}

pub(crate) fn page(number: &str, title: &str, project: &str, views: Vec<View>, grid: (usize, usize)) -> Page {
    let (w, h) = (36.0, 24.0);
    let usable = (w - 0.5 - 3.4, h - 1.0);
    let (cols, rows) = grid;
    let cw = usable.0 / cols as f64;
    let ch = usable.1 / rows as f64;
    let views = views
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            let (c, rr) = (i % cols, i / cols);
            (v, [0.5 + c as f64 * cw, 0.5 + rr as f64 * ch, cw, ch])
        })
        .collect();
    Page {
        number: number.into(),
        title: title.into(),
        project: project.into(),
        subtitle: String::new(),
        size: [w, h],
        scale: 4.0,
        views,
    }
}
