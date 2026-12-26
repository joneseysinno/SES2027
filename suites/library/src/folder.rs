//! Folders of a project's files: `Vendor/Simpson`. There is no record of one.
//! It is there while a file is in it. Capitals make no difference, as on
//! Windows.

/// `a` and `b` name one folder.
pub fn same(a: &str, b: &str) -> bool {
    below(a, b) == Some("")
}

/// Where `folder` sits seen from `top`: blank for `top` itself, `None` when
/// it is somewhere else. Everything is below a blank `top`.
pub fn below<'a>(folder: &'a str, top: &str) -> Option<&'a str> {
    let mut rest = folder;
    for part in top.split('/').filter(|part| !part.is_empty()) {
        let (first, after) = rest.split_once('/').unwrap_or((rest, ""));
        if first.to_lowercase() != part.to_lowercase() {
            return None;
        }
        rest = after;
    }
    Some(rest)
}

/// `inner` seen from `top`, whole.
pub fn join(top: &str, inner: &str) -> String {
    [top, inner].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/")
}

/// The folders right inside `top`, by name, with how many files are in each
/// and below. `folders` has one for each file.
pub fn inside<'a>(folders: impl Iterator<Item = &'a str>, top: &str) -> Vec<(String, usize)> {
    let mut out = std::collections::BTreeMap::<String, (String, usize)>::new();
    for folder in folders {
        let Some(rest) = below(folder, top).filter(|rest| !rest.is_empty()) else { continue };
        let name = rest.split('/').next().unwrap_or(rest);
        out.entry(name.to_lowercase()).or_insert_with(|| (name.to_string(), 0)).1 += 1;
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_found_whatever_its_capitals() {
        assert!(same("Vendor/Simpson", "vendor/simpson"));
        assert!(!same("Vendor/Simpson", "Vendor"));
        assert_eq!(below("Vendor/Simpson/2024", "vendor"), Some("Simpson/2024"));
        assert_eq!(below("Vendors", "Vendor"), None);
        assert_eq!(below("", "Vendor"), None);
        assert_eq!(below("Vendor", ""), Some("Vendor"));
    }

    #[test]
    fn the_folders_inside_one_count_all_below_them() {
        let files = ["", "Calcs", "Vendor/Simpson", "vendor/Weyerhaeuser/2024", "Vendor"];
        let at = |top| inside(files.into_iter(), top);
        assert_eq!(at(""), [("Calcs".to_string(), 1), ("Vendor".to_string(), 3)]);
        assert_eq!(at("Vendor"), [("Simpson".to_string(), 1), ("Weyerhaeuser".to_string(), 1)]);
        assert!(at("Calcs").is_empty());
    }
}
