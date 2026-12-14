//! How a project's file list is narrowed. Shared by the server and the screen.

/// Every word of `query` appears in `haystack`, ignoring case.
/// An empty query matches everything.
pub fn query_matches(haystack: &str, query: &str) -> bool {
    let hay = haystack.to_lowercase();
    query
        .split_whitespace()
        .all(|word| hay.contains(&word.to_lowercase()))
}

/// Every tag in `need` is one of `have`, ignoring case. An empty `need` matches.
pub fn tags_match(have: &[String], need: &[String]) -> bool {
    need.iter().all(|wanted| {
        let wanted = wanted.trim().to_lowercase();
        !wanted.is_empty() && have.iter().any(|tag| tag.to_lowercase() == wanted)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_narrow_the_list_and_a_blank_query_does_not() {
        let hay = "TJI 230 joists Weyerhaeuser hanger";
        assert!(query_matches(hay, ""));
        assert!(query_matches(hay, "  "));
        assert!(query_matches(hay, "tji hanger"));
        assert!(!query_matches(hay, "tji bolt"));
    }

    #[test]
    fn tags_are_exact_and_case_insensitive() {
        let have = vec!["Simpson".into(), "hanger".into()];
        assert!(tags_match(&have, &[]));
        assert!(tags_match(&have, &["HANGER".into()]));
        assert!(!tags_match(&have, &["hanger".into(), "bolt".into()]));
    }
}
