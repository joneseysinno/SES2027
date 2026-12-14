//! A group style measured from drawings that were read: how big the text
//! is, how heavy the pens are, what size the sheets are, and what the
//! layers are called. Read many sets from one group and the tallies add
//! up; [`StyleTally::usual`] says what is usual, so a writer can draw in
//! that group's own style, and [`likeness`] says how alike two tallies are
//! (which group a new set most likely came from).
//!
//! Sizes are paper inches. Bins: text heights in 1/256 in, pens in
//! 1/1000 in, so tallies stay small and compare exactly.

use serde::{Deserialize, Serialize};

/// What one or more sets look like, as counts. Stored as sorted pairs so
/// it encodes the same way every time.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct StyleTally {
    /// Sets measured.
    #[n(0)]
    pub sets: u32,
    /// (width x height in 1/8 in, sheets)
    #[n(1)]
    pub sheets: Vec<((u32, u32), u32)>,
    /// (text height bin, texts)
    #[n(2)]
    pub text: Vec<(u32, u32)>,
    /// (pen bin, length of line drawn with it, in)
    #[n(3)]
    pub pens: Vec<(u32, f64)>,
    /// (layer, length drawn on it in, length x pen bin summed)
    #[n(4)]
    pub layers: Vec<(String, f64, f64)>,
}

fn bump<K: Ord + Clone, V: Copy + std::ops::AddAssign>(v: &mut Vec<(K, V)>, k: K, by: V) {
    match v.binary_search_by(|(x, _)| x.cmp(&k)) {
        Ok(i) => v[i].1 += by,
        Err(i) => v.insert(i, (k, by)),
    }
}

impl StyleTally {
    pub fn add_sheet(&mut self, w_in: f64, h_in: f64) {
        if w_in > 0.0 && h_in > 0.0 {
            bump(&mut self.sheets, ((w_in * 8.0).round() as u32, (h_in * 8.0).round() as u32), 1);
        }
    }

    pub fn add_text(&mut self, height_in: f64) {
        if height_in > 0.01 && height_in < 2.0 {
            bump(&mut self.text, (height_in * 256.0).round() as u32, 1);
        }
    }

    /// A drawn line: its layer (empty if none), pen width and length.
    pub fn add_line(&mut self, layer: &str, pen_in: f64, length_in: f64) {
        if length_in.is_nan() || length_in <= 0.0 || !(0.0..=0.25).contains(&pen_in) {
            return;
        }
        let bin = (pen_in * 1000.0).round() as u32;
        bump(&mut self.pens, bin, length_in);
        if !layer.is_empty() {
            match self.layers.binary_search_by(|(x, _, _)| x.as_str().cmp(layer)) {
                Ok(i) => {
                    self.layers[i].1 += length_in;
                    self.layers[i].2 += length_in * f64::from(bin);
                }
                Err(i) => self.layers.insert(i, (layer.to_string(), length_in, length_in * f64::from(bin))),
            }
        }
    }

    /// Add another tally (another set) to this one.
    pub fn merge(&mut self, other: &StyleTally) {
        self.sets += other.sets;
        for (k, v) in &other.sheets {
            bump(&mut self.sheets, *k, *v);
        }
        for (k, v) in &other.text {
            bump(&mut self.text, *k, *v);
        }
        for (k, v) in &other.pens {
            bump(&mut self.pens, *k, *v);
        }
        for (name, len, pen) in &other.layers {
            match self.layers.binary_search_by(|(x, _, _)| x.cmp(name)) {
                Ok(i) => {
                    self.layers[i].1 += len;
                    self.layers[i].2 += pen;
                }
                Err(i) => self.layers.insert(i, (name.clone(), *len, *pen)),
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.pens.is_empty()
    }

    /// What is usual.
    pub fn usual(&self) -> GroupStyle {
        // Text: peaks of the height histogram (a bin with its neighbours),
        // the most used first, then sorted small to large.
        let count = |b: u32| self.text.iter().filter(|(k, _)| k.abs_diff(b) <= 1).map(|(_, v)| *v).sum::<u32>();
        let mut peaks: Vec<(u32, u32)> = self.text.iter().map(|(k, _)| (*k, count(*k))).collect();
        peaks.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut picked: Vec<u32> = Vec::new();
        for (k, _) in peaks {
            // Distinct sizes: at least 15 % apart.
            if picked.iter().all(|p| (f64::from(k) / f64::from(*p) - 1.0).abs() > 0.15) {
                picked.push(k);
            }
            if picked.len() == 4 {
                break;
            }
        }
        picked.sort_unstable();
        let text_in: Vec<f64> = picked.iter().map(|k| f64::from(*k) / 256.0).collect();

        // Pens: length-weighted quantiles.
        let total: f64 = self.pens.iter().map(|(_, v)| *v).sum();
        let q = |f: f64| -> Option<f64> {
            let mut run = 0.0;
            for (k, v) in &self.pens {
                run += v;
                if run >= f * total {
                    return Some(f64::from(*k) / 1000.0);
                }
            }
            None
        };
        let pens_in = if total > 0.0 { [q(0.2), q(0.6), q(0.95)].map(|p| p.unwrap_or(0.0)) } else { [0.0; 3] };

        let sheet_in = self.sheets.iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|((w, h), _)| [f64::from(*w) / 8.0, f64::from(*h) / 8.0]);

        let mut layers: Vec<(String, f64)> = self.layers.iter().filter(|(_, len, _)| *len > 0.0).map(|(n, len, pen)| (n.clone(), pen / len / 1000.0)).collect();
        layers.sort_by(|a, b| {
            let la = self.layers.iter().find(|x| x.0 == a.0).map(|x| x.1).unwrap_or(0.0);
            let lb = self.layers.iter().find(|x| x.0 == b.0).map(|x| x.1).unwrap_or(0.0);
            lb.total_cmp(&la).then(a.0.cmp(&b.0))
        });
        layers.truncate(40);
        GroupStyle { sets: self.sets, sheet_in, text_in, pens_in, layers }
    }
}

/// What a group's drawings usually look like.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct GroupStyle {
    pub sets: u32,
    /// The usual sheet, in (width, height).
    pub sheet_in: Option<[f64; 2]>,
    /// The usual text heights, small to large (notes, labels, titles).
    pub text_in: Vec<f64>,
    /// Light, medium and heavy pens, in (0 when nothing was measured).
    pub pens_in: [f64; 3],
    /// The most used layers and their usual pen, in, most used first.
    pub layers: Vec<(String, f64)>,
}

impl GroupStyle {
    /// The text height nearest to `want`, in.
    pub fn text_near(&self, want: f64) -> Option<f64> {
        self.text_in.iter().copied().min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()))
    }
}

/// Overlap of two histograms, 0 to 1 (sum of the smaller share per bin).
fn overlap<K: Ord>(a: &[(K, f64)], b: &[(K, f64)]) -> Option<f64> {
    let ta: f64 = a.iter().map(|(_, v)| *v).sum();
    let tb: f64 = b.iter().map(|(_, v)| *v).sum();
    if ta <= 0.0 || tb <= 0.0 {
        return None;
    }
    let mut s = 0.0;
    for (k, v) in a {
        if let Some((_, w)) = b.iter().find(|(x, _)| x == k) {
            s += (v / ta).min(w / tb);
        }
    }
    Some(s)
}

/// How alike two tallies look, 0 to 1, or `None` when either has nothing
/// to compare (a scanned set has no layers or pens). Layer names count
/// most: an office's names are its fingerprint.
pub fn likeness(a: &StyleTally, b: &StyleTally) -> Option<f64> {
    let layers = overlap(&a.layers.iter().map(|(n, l, _)| (n.to_ascii_uppercase(), *l)).collect::<Vec<_>>(), &b.layers.iter().map(|(n, l, _)| (n.to_ascii_uppercase(), *l)).collect::<Vec<_>>());
    let text = overlap(&a.text.iter().map(|(k, v)| (*k, f64::from(*v))).collect::<Vec<_>>(), &b.text.iter().map(|(k, v)| (*k, f64::from(*v))).collect::<Vec<_>>());
    let pens = overlap(&a.pens, &b.pens);
    let parts: Vec<(f64, f64)> = [(layers, 0.6), (text, 0.2), (pens, 0.2)].into_iter().filter_map(|(v, w)| v.map(|v| (v, w))).collect();
    let wsum: f64 = parts.iter().map(|(_, w)| w).sum();
    (wsum > 0.0).then(|| parts.iter().map(|(v, w)| v * w).sum::<f64>() / wsum)
}
