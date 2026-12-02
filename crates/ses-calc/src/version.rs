use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Semantic version of a method, stored on every calculation as `"1.2.0"`.
///
/// * **major**: results or the meaning of an input change. Stored results
///   made by an older major are never recomputed silently; they are offered
///   as a reviewable upgrade.
/// * **minor**: new optional inputs or outputs. Old inputs give the same
///   numbers (the previous golden tests still pass).
/// * **patch**: fixes that change no numbers in the golden tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MethodVersion {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

impl MethodVersion {
    pub const fn new(major: u16, minor: u16, patch: u16) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// Runs saved before semver carried a bare `u32`; it becomes the major.
    pub fn legacy(version: u32) -> Self {
        Self::new(version.min(u16::MAX as u32) as u16, 0, 0)
    }

    /// Same major: a stored result is still the same calculation.
    pub fn compatible_with(&self, other: &MethodVersion) -> bool {
        self.major == other.major
    }
}

impl fmt::Display for MethodVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseVersionError(pub String);

impl fmt::Display for ParseVersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid method version '{}'", self.0)
    }
}

impl std::error::Error for ParseVersionError {}

impl FromStr for MethodVersion {
    type Err = ParseVersionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || ParseVersionError(s.to_string());
        let mut parts = s.trim().split('.');
        let mut next = || -> Result<u16, ParseVersionError> {
            match parts.next() {
                None => Ok(0),
                Some(p) => p.parse().map_err(|_| bad()),
            }
        };
        let v = MethodVersion::new(next()?, next()?, next()?);
        if parts.next().is_some() {
            return Err(bad());
        }
        Ok(v)
    }
}

impl Serialize for MethodVersion {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for MethodVersion {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_orders() {
        let v: MethodVersion = "3.1.4".parse().unwrap();
        assert_eq!(v.to_string(), "3.1.4");
        assert_eq!("2".parse::<MethodVersion>().unwrap(), MethodVersion::new(2, 0, 0));
        assert!(MethodVersion::new(1, 2, 0) < MethodVersion::new(1, 10, 0));
        assert!(MethodVersion::new(1, 9, 9).compatible_with(&MethodVersion::new(1, 0, 0)));
        assert!(!MethodVersion::new(2, 0, 0).compatible_with(&MethodVersion::new(1, 0, 0)));
        assert_eq!(MethodVersion::legacy(3), MethodVersion::new(3, 0, 0));
        assert!("1.x".parse::<MethodVersion>().is_err());
        let json = serde_json::to_string(&v).unwrap();
        assert_eq!(json, "\"3.1.4\"");
    }
}
