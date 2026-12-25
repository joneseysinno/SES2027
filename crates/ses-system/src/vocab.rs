//! One meaning, one stored id. The label and the synonyms are data.
//!
//! A screen shows [`Meaning::word`]. Search and the command box accept
//! [`Meaning::word`] or any synonym ([`lookup`]). Two phrases name two
//! meanings on purpose (`sits on`, `rests on`, and `in`): the caller
//! lists them and says which one it uses. The graph stores [`Meaning::id`],
//! never the label.
//!
//! The core's meanings are the ones this crate works with (it places parts
//! by them). A library adds its own in a data file ([`declare`]): `rel.drives`. Those are stored, listed and followed like
//! any other, and place nothing.
//!
//! [`LEGACY`] is every relationship the older models store, and the one
//! meaning it is. `reversed` is set when that older word points backward
//! along the meaning (`held`: the other thing supports this one).

use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

macro_rules! meanings {
    ($($var:ident => $id:literal, $word:literal, [$($syn:literal),* $(,)?]);+ $(;)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Meaning {
            $($var,)+
            /// One a library's data file declares.
            Declared(&'static Word),
        }

        impl Meaning {
            /// The core's own.
            pub const ALL: &[Meaning] = &[$(Meaning::$var),+];

            pub const fn id(self) -> &'static str {
                match self {
                    $(Meaning::$var => $id,)+
                    Meaning::Declared(w) => w.id,
                }
            }

            /// The word a screen shows.
            pub const fn word(self) -> &'static str {
                match self {
                    $(Meaning::$var => $word,)+
                    Meaning::Declared(w) => w.word,
                }
            }

            pub fn synonyms(self) -> &'static [&'static str] {
                match self {
                    $(Meaning::$var => &[$($syn),*],)+
                    Meaning::Declared(_) => &[],
                }
            }
        }
    };
}

meanings! {
    Flush => "rel.flush", "Flush", ["coincident aligned", "planar align", "align"];
    Offset => "rel.offset", "Offset", ["distance", "gap"];
    UpTo => "rel.up_to", "Up to", ["extend to", "to"];
    Between => "rel.between", "Between", ["span between"];
    Centered => "rel.centered", "Centered", ["width", "symmetric", "center-plane", "symmetry", "centred"];
    Pattern => "rel.pattern", "Pattern", ["repeat", "array", "spacing"];
    Lock => "rel.lock", "Lock", ["fix", "ground", "pin"];
    PartOf => "rel.part_of", "Part of", ["member of", "in"];
    HostedIn => "rel.hosted_in", "Hosted in", ["opening in", "in"];
    Abuts => "rel.abuts", "Abuts", ["beside", "adjacent", "joins"];
    Mates => "rel.mates", "Mate", ["coincident", "sits on", "rests on"];
    BearsOn => "rel.bears_on", "Bears on", ["on", "sits on", "rests on"];
    Attached => "rel.attached", "Attached to", ["ledgered to", "attach", "attached to"];
    Supports => "rel.supports", "Supports", ["held by", "carried by", "holds", "supported by"];
    Braces => "rel.braces", "Braces", ["braced by", "lateral support", "resists"];
    Along => "rel.along", "Along", ["location line", "justification", "justify", "reference line"];
}

impl Meaning {
    pub fn from_id(id: &str) -> Option<Meaning> {
        Meaning::ALL.iter().copied().find(|m| m.id() == id).or_else(|| {
            declared().read().expect("meanings").iter().find(|w| w.id == id).map(|w| Meaning::Declared(w))
        })
    }

    /// The core's own, then every one a library declared.
    pub fn all() -> Vec<Meaning> {
        let own = declared().read().expect("meanings");
        Meaning::ALL.iter().copied().chain(own.iter().map(|w| Meaning::Declared(w))).collect()
    }

    /// What the thing at its other end says: what something bears on
    /// carries it.
    pub fn back(self) -> String {
        match self {
            Meaning::BearsOn => "Carries".into(),
            Meaning::UpTo => "Reached by".into(),
            Meaning::Declared(w) => w.back.into(),
            m => format!("{} (from)", m.word()),
        }
    }
}

impl Serialize for Meaning {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for Meaning {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let id = String::deserialize(d)?;
        Meaning::from_id(&id).ok_or_else(|| D::Error::custom(format!("no relationship {id}")))
    }
}

/// A relationship a library adds: its stored id, and what a screen says at
/// each end of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Word {
    pub id: &'static str,
    pub word: &'static str,
    pub back: &'static str,
}

/// The words every reader of stored things must know, so they are one list
/// for the program and each is kept for good.
fn declared() -> &'static RwLock<Vec<&'static Word>> {
    static WORDS: OnceLock<RwLock<Vec<&'static Word>>> = OnceLock::new();
    WORDS.get_or_init(Default::default)
}

/// Add a library's relationships, one a line:
///
/// ```text
/// # id        from its own end | from the other end
/// rel.drives  Drives | Driven by
/// ```
///
/// Declaring one again the same way changes nothing. Nothing is added when
/// any line is wrong.
pub fn declare(text: &str) -> Result<Vec<Meaning>, String> {
    let mut lines = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let at = n + 1;
        let read = line.split_once(char::is_whitespace).and_then(|(id, rest)| Some((id, rest.split_once('|')?)));
        let Some((id, (word, back))) = read.map(|(id, (w, b))| (id, (w.trim(), b.trim()))) else {
            return Err(format!("line {at}: a relationship is an id, a word, a | and the word from the other end"));
        };
        if !id.strip_prefix("rel.").is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_lowercase() || c == '_')) {
            return Err(format!("line {at}: an id is rel. and small letters, not {id}"));
        }
        if word.is_empty() || back.is_empty() {
            return Err(format!("line {at}: {id} has no word at one end"));
        }
        if Meaning::ALL.iter().any(|m| m.id() == id) {
            return Err(format!("line {at}: {id} is one of the core's own"));
        }
        lines.push((id, word, back));
    }
    let mut all = declared().write().expect("meanings");
    for (id, word, back) in &lines {
        if all.iter().any(|w| w.id == *id && (w.word, w.back) != (*word, *back)) {
            return Err(format!("{id} is declared already, with other words"));
        }
    }
    Ok(lines
        .into_iter()
        .map(|(id, word, back)| {
            if let Some(w) = all.iter().find(|w| w.id == id) {
                return Meaning::Declared(w);
            }
            let keep = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
            let w: &'static Word = Box::leak(Box::new(Word { id: keep(id), word: keep(word), back: keep(back) }));
            all.push(w);
            Meaning::Declared(w)
        })
        .collect())
}

/// An older stored relationship and the one core meaning it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Legacy {
    pub source: &'static str,
    pub meaning: Meaning,
    /// The older word names the far end of the meaning. `held` is the
    /// thing that is supported, so the other thing supports it.
    pub reversed: bool,
}

/// Every relationship stored by criteria parts, the tree, and the drafting
/// window, plus the two edge kinds that place a part and gather it into a
/// group. A new variant in those enums cannot compile until it names one
/// of these.
pub const LEGACY: &[Legacy] = &[
    Legacy {
        source: "criteria.on",
        meaning: Meaning::BearsOn,
        reversed: false,
    },
    Legacy {
        source: "criteria.attached",
        meaning: Meaning::Attached,
        reversed: false,
    },
    Legacy {
        source: "criteria.held",
        meaning: Meaning::Supports,
        reversed: true,
    },
    Legacy {
        source: "criteria.holds",
        meaning: Meaning::Supports,
        reversed: false,
    },
    Legacy {
        source: "criteria.beside",
        meaning: Meaning::Abuts,
        reversed: false,
    },
    Legacy {
        source: "tree.between",
        meaning: Meaning::Between,
        reversed: false,
    },
    Legacy {
        source: "tree.along",
        meaning: Meaning::Along,
        reversed: false,
    },
    Legacy {
        source: "tree.offset_from",
        meaning: Meaning::Offset,
        reversed: false,
    },
    Legacy {
        source: "tree.repeats",
        meaning: Meaning::Pattern,
        reversed: false,
    },
    Legacy {
        source: "tree.sits_on",
        meaning: Meaning::BearsOn,
        reversed: false,
    },
    Legacy {
        source: "tree.flush",
        meaning: Meaning::Flush,
        reversed: false,
    },
    Legacy {
        source: "design.flush",
        meaning: Meaning::Flush,
        reversed: false,
    },
    Legacy {
        source: "design.up_to",
        meaning: Meaning::UpTo,
        reversed: false,
    },
    Legacy {
        source: "design.centred",
        meaning: Meaning::Centered,
        reversed: false,
    },
    Legacy {
        source: "design.place",
        meaning: Meaning::Mates,
        reversed: false,
    },
    Legacy {
        source: "design.repeat",
        meaning: Meaning::Pattern,
        reversed: false,
    },
    Legacy {
        source: "draft.sits_on",
        meaning: Meaning::Mates,
        reversed: false,
    },
    Legacy {
        source: "draft.member_of",
        meaning: Meaning::PartOf,
        reversed: false,
    },
];

pub fn legacy(source: &str) -> Option<&'static Legacy> {
    LEGACY.iter().find(|row| row.source == source)
}

fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Every meaning whose word or synonym is `text`. Order follows [`Meaning::ALL`].
pub fn lookup(text: &str) -> Vec<Meaning> {
    let q = normalize(text);
    if q.is_empty() {
        return Vec::new();
    }
    Meaning::all()
        .into_iter()
        .filter(|m| {
            normalize(m.id()) == q
                || normalize(m.word()) == q
                || m.synonyms().iter().any(|s| normalize(s) == q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_meaning_has_one_id_and_its_word_finds_it() {
        let mut ids = BTreeSet::new();
        for m in Meaning::ALL {
            assert!(ids.insert(m.id()), "duplicate id {}", m.id());
            assert!(m.id().starts_with("rel."));
            assert_eq!(Meaning::from_id(m.id()), Some(*m));
            assert_eq!(lookup(m.word()), vec![*m]);
            let json = serde_json::to_string(m).unwrap();
            assert_eq!(json, format!("\"{}\"", m.id()));
            assert_eq!(serde_json::from_str::<Meaning>(&json).unwrap(), *m);
        }
        assert_eq!(Meaning::ALL.len(), 16);
    }

    #[test]
    fn shared_phrases_name_both_meanings_and_the_rest_name_one() {
        assert_eq!(lookup("sits on"), vec![Meaning::Mates, Meaning::BearsOn]);
        assert_eq!(lookup("rests on"), vec![Meaning::Mates, Meaning::BearsOn]);
        assert_eq!(lookup("in"), vec![Meaning::PartOf, Meaning::HostedIn]);
        assert_eq!(lookup("  Coincident   Aligned "), vec![Meaning::Flush]);
        assert_eq!(lookup("centred"), vec![Meaning::Centered]);
        assert_eq!(lookup("coincident"), vec![Meaning::Mates]);
        assert!(lookup("not a word").is_empty());

        let shared = ["sits on", "rests on", "in"];
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for m in Meaning::ALL {
            for syn in m.synonyms() {
                let n = normalize(syn);
                if shared.contains(&n.as_str()) {
                    continue;
                }
                assert!(
                    seen.insert(*syn),
                    "{syn} is a synonym of more than one meaning"
                );
                assert_eq!(lookup(syn), vec![*m]);
            }
        }
    }

    #[test]
    fn every_legacy_source_is_one_meaning() {
        let mut sources = BTreeSet::new();
        for row in LEGACY {
            assert!(sources.insert(row.source), "duplicate {}", row.source);
            assert_eq!(legacy(row.source).unwrap().meaning, row.meaning);
        }
        assert!(legacy("criteria.held").unwrap().reversed);
        assert!(!legacy("criteria.holds").unwrap().reversed);
        assert_eq!(legacy("criteria.held").unwrap().meaning, Meaning::Supports);
        assert_eq!(legacy("criteria.holds").unwrap().meaning, Meaning::Supports);
    }

    #[test]
    fn a_library_adds_a_relationship_once_and_not_one_of_the_cores() {
        let m = declare("# a test\nrel.vocab_test  Turns | Turned by\n").unwrap();
        assert_eq!(declare("rel.vocab_test Turns | Turned by").unwrap(), m);
        assert_eq!((m[0].word(), m[0].back()), ("Turns", "Turned by".to_string()));
        assert_eq!(serde_json::from_str::<Meaning>("\"rel.vocab_test\"").unwrap(), m[0]);
        assert!(serde_json::from_str::<Meaning>("\"rel.nobody_said\"").is_err());
        for (wrong, why) in [("rel.vocab_test Spins | Spun by", "other words"), ("rel.bears_on Bears | Borne", "core's own"), ("rel.x Turns", "line 1"), ("drives A | B", "small letters")] {
            assert!(declare(wrong).unwrap_err().contains(why), "{wrong}");
        }
    }
}
