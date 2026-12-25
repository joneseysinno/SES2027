//! Which part of a file a request asks for (RFC 9110, one range at a time).

use std::ops::Range;

use axum::http::{HeaderMap, HeaderName, header};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Wanted {
    Whole,
    Part(Range<u64>),
    /// The caller has this very file.
    Unchanged,
    /// The part starts past the end.
    Nowhere,
}

pub(super) fn wanted(asked: &HeaderMap, tag: &str, size: u64) -> Wanted {
    let text = |name: HeaderName| asked.get(name).and_then(|v| v.to_str().ok()).map(str::trim);
    let same = |list: &str| {
        list.split(',').map(str::trim).any(|t| t == "*" || t.trim_start_matches("W/") == tag)
    };
    if text(header::IF_NONE_MATCH).is_some_and(same) {
        return Wanted::Unchanged;
    }
    // A part of an earlier file is no use to someone who holds the rest of it.
    if text(header::IF_RANGE).is_some_and(|t| t != tag) {
        return Wanted::Whole;
    }
    match text(header::RANGE).and_then(|r| part(r, size)) {
        // A server may answer a range it does not follow with the whole file.
        None => Wanted::Whole,
        Some(range) if range.is_empty() => Wanted::Nowhere,
        Some(range) => Wanted::Part(range),
    }
}

/// `None` when it cannot be read; empty when it lies past the end.
fn part(text: &str, size: u64) -> Option<Range<u64>> {
    let (from, to) = text.strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = (from.trim(), to.trim());
    if from.is_empty() {
        // The last so many bytes: where a PDF keeps its table of contents.
        let last: u64 = to.parse().ok()?;
        return Some(size.saturating_sub(last)..size);
    }
    let from: u64 = from.parse().ok()?;
    let to = if to.is_empty() { u64::MAX } else { to.parse().ok()? };
    if to < from {
        return None;
    }
    if from >= size {
        return Some(0..0);
    }
    Some(from..to.saturating_add(1).min(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_gets_the_part_it_names() {
        let ask = |pairs: &[(HeaderName, &str)]| {
            let mut map = HeaderMap::new();
            for (name, value) in pairs {
                map.insert(name.clone(), value.parse().unwrap());
            }
            wanted(&map, "\"a\"", 100)
        };
        let range = |text: &str| ask(&[(header::RANGE, text)]);
        assert_eq!(ask(&[]), Wanted::Whole);
        assert_eq!(range("bytes=0-0"), Wanted::Part(0..1));
        assert_eq!(range("bytes=90-"), Wanted::Part(90..100));
        assert_eq!(range("bytes=90-500"), Wanted::Part(90..100));
        assert_eq!(range("bytes=-10"), Wanted::Part(90..100));
        assert_eq!(range("bytes=-500"), Wanted::Part(0..100));
        assert_eq!(range("bytes=100-"), Wanted::Nowhere);
        assert_eq!(range("bytes=-0"), Wanted::Nowhere);
        for odd in ["bytes=5-2", "bytes=0-1,5-6", "pages=1-2", "bytes=x-y"] {
            assert_eq!(range(odd), Wanted::Whole, "{odd}");
        }
        assert_eq!(ask(&[(header::IF_NONE_MATCH, "\"b\", W/\"a\"")]), Wanted::Unchanged);
        let part = (header::RANGE, "bytes=1-2");
        assert_eq!(ask(&[part.clone(), (header::IF_RANGE, "\"a\"")]), Wanted::Part(1..3));
        assert_eq!(ask(&[part, (header::IF_RANGE, "\"b\"")]), Wanted::Whole);
    }
}
