//! Which files say a word, and where on a page.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::{Bound, Range};

use ses_ports::blobs::BlobHash;
use ses_ports::readings::Reading;

/// Text around what was found, characters on each side.
const AROUND: usize = 60;

/// The words of a text in small letters, each with its place. Anything but
/// letters and digits parts them, so `LUS28-2` is `lus28` and `2`.
pub(super) fn words(text: &str) -> impl Iterator<Item = (Range<usize>, String)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let from = at + text[at..].find(char::is_alphanumeric)?;
        let to = text[from..].find(|c: char| !c.is_alphanumeric()).map_or(text.len(), |n| from + n);
        at = to;
        Some((from..to, text[from..to].to_lowercase()))
    })
}

/// Every word of every file, in memory. A word finds the words that begin
/// with it: `lus` finds `LUS28`.
#[derive(Default)]
pub(super) struct Index {
    words: BTreeMap<Box<str>, Vec<u32>>,
    numbers: HashMap<BlobHash, u32>,
}

impl Index {
    pub(super) fn add(&mut self, file: BlobHash, reading: &Reading) {
        let next = self.numbers.len() as u32;
        // A file never changes, so what is in stays right.
        if self.numbers.contains_key(&file) {
            return;
        }
        self.numbers.insert(file, next);
        let all: HashSet<String> = reading.words.iter().flat_map(|page| words(&page.words).map(|(_, w)| w)).collect();
        for word in all {
            match self.words.get_mut(word.as_str()) {
                Some(files) => files.push(next),
                None => {
                    self.words.insert(word.into(), vec![next]);
                }
            }
        }
    }

    /// The files that say all of `asked`, though maybe on different pages.
    pub(super) fn with(&self, asked: &[String]) -> HashSet<BlobHash> {
        let mut left: Option<HashSet<u32>> = None;
        for word in asked {
            let from = (Bound::Included(word.as_str()), Bound::Unbounded);
            let files: HashSet<u32> =
                self.words.range::<str, _>(from).take_while(|(w, _)| w.starts_with(word.as_str())).flat_map(|(_, files)| files).copied().collect();
            left = Some(match left {
                Some(left) => left.intersection(&files).copied().collect(),
                None => files,
            });
        }
        let left = left.unwrap_or_default();
        self.numbers.iter().filter(|(_, n)| left.contains(n)).map(|(file, _)| *file).collect()
    }
}

/// Where a page says all of the words asked for.
pub(super) struct Hit {
    /// They stand next to each other, in that order.
    pub(super) together: bool,
    pub(super) before: String,
    pub(super) hit: String,
    pub(super) after: String,
}

pub(super) fn find(page: &str, asked: &[String]) -> Option<Hit> {
    let all: Vec<(Range<usize>, String)> = words(page).collect();
    let first = asked.first()?;
    if !asked.iter().all(|a| all.iter().any(|(_, w)| w.starts_with(a.as_str()))) {
        return None;
    }
    let whole = all.windows(asked.len()).find(|run| run.iter().zip(asked).all(|((_, w), a)| w.starts_with(a.as_str())));
    let place = match whole {
        Some(run) => run[0].0.start..run[run.len() - 1].0.end,
        None => all.iter().find(|(_, w)| w.starts_with(first.as_str()))?.0.clone(),
    };
    let line = |s: &str| s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect::<String>();
    let before: Vec<char> = page[..place.start].chars().rev().take(AROUND).collect();
    let after: String = page[place.end..].chars().take(AROUND).collect();
    Some(Hit {
        together: whole.is_some(),
        before: line(&before.into_iter().rev().collect::<String>()),
        hit: line(&page[place]),
        after: line(&after),
    })
}

#[cfg(test)]
mod tests {
    use ses_ports::readings::PageWords;

    use super::*;

    fn asked(s: &str) -> Vec<String> {
        words(s).map(|(_, w)| w).collect()
    }

    fn reading(pages: &[&str]) -> Reading {
        Reading { words: pages.iter().map(|p| PageWords { name: String::new(), words: p.to_string() }).collect(), ..Default::default() }
    }

    #[test]
    fn a_word_is_found_by_how_it_begins() {
        let (a, b) = (BlobHash([1; 32]), BlobHash([2; 32]));
        let mut index = Index::default();
        index.add(a, &reading(&["LUS28-2 Hanger", "Übergröße"]));
        index.add(b, &reading(&["LUS210 strap"]));
        assert_eq!(index.with(&asked("lus")), HashSet::from([a, b]));
        assert_eq!(index.with(&asked("LUS28 hang")), HashSet::from([a]));
        assert_eq!(index.with(&asked("über")), HashSet::from([a]));
        assert_eq!(index.with(&asked("us28")), HashSet::new());
        assert_eq!(index.with(&[]), HashSet::new());
    }

    #[test]
    fn words_that_stand_together_are_shown_together() {
        let page = "Uplift is given.\nThe allowable\nuplift load of 1,165 lb";
        let hit = find(page, &asked("allowable uplift")).unwrap();
        assert!(hit.together);
        assert_eq!((hit.before.as_str(), hit.hit.as_str()), ("Uplift is given. The ", "allowable uplift"));
        let apart = find(page, &asked("load given")).unwrap();
        assert!(!apart.together);
        assert_eq!(apart.hit, "load");
        assert!(find(page, &asked("uplift shear")).is_none());
    }
}
