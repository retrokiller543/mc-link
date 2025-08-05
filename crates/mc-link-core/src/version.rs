#![allow(dead_code)]

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Version {
    Semver(semver::Version),
    String(String),
}

impl Version {
    /// Parse a version string, trying semver first, then falling back to string
    pub fn parse(version_str: &str) -> Self {
        let normalized = Self::normalize_version_string(version_str);
        
        if let Ok(version) = semver::Version::parse(&normalized) {
            return Version::Semver(version);
        }
        
        if let Some(semver_like) = Self::try_semver_like(&normalized) {
            if let Ok(version) = semver::Version::parse(&semver_like) {
                return Version::Semver(version);
            }
        }
        
        Version::String(version_str.to_string())
    }

    /// Normalize common version string patterns
    fn normalize_version_string(version: &str) -> String {
        let mut normalized = version.trim().to_string();
        
        if normalized.starts_with('v') || normalized.starts_with('V') {
            normalized = normalized[1..].to_string();
        }
        
        if normalized.ends_with(".jar") {
            normalized = normalized[..normalized.len() - 4].to_string();
        }

        normalized
    }

    /// Try to convert semver-like patterns to valid semver
    fn try_semver_like(version: &str) -> Option<String> {
        if let Some(caps) = regex::Regex::new(r"^(\d+)\.(\d+)$").ok()?.captures(version) {
            return Some(format!("{}.{}.0", &caps[1], &caps[2]));
        }
        
        if let Some(caps) = regex::Regex::new(r"^(\d+)$").ok()?.captures(version) {
            return Some(format!("{}.0.0", &caps[1]));
        }
        
        if regex::Regex::new(r"^\d+\.\d+\.\d+-.+$").ok()?.is_match(version) {
            return Some(version.to_string());
        }

        None
    }

    /// Check if this version is a semantic version
    pub fn is_semver(&self) -> bool {
        matches!(self, Version::Semver(_))
    }

    /// Get the raw version string
    pub fn as_string(&self) -> String {
        match self {
            Version::Semver(v) => v.to_string(),
            Version::String(s) => s.clone(),
        }
    }

    /// Get semver if available, None otherwise
    pub fn as_semver(&self) -> Option<&semver::Version> {
        match self {
            Version::Semver(v) => Some(v),
            Version::String(_) => None,
        }
    }
}

impl FromStr for Version {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self::parse(s))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Version::Semver(v) => write!(f, "{}", v),
            Version::String(s) => write!(f, "{}", s),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            // Both semver: use semver comparison
            (Version::Semver(a), Version::Semver(b)) => a.cmp(b),

            // Semver vs String: semver is "greater" (more structured)
            (Version::Semver(_), Version::String(_)) => Ordering::Greater,
            (Version::String(_), Version::Semver(_)) => Ordering::Less,

            // Both strings: lexicographic comparison
            (Version::String(a), Version::String(b)) => a.cmp(b),
        }
    }
}

impl Serialize for Version {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Version::Semver(v) => v.to_string().serialize(serializer),
            Version::String(s) => serializer.serialize_str(s),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Version {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Ok(Self::parse(&s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_parsing() {
        let version = Version::parse("1.2.3");
        assert!(version.is_semver());
        assert_eq!(version.as_string(), "1.2.3");
    }

    #[test]
    fn test_semver_like_parsing() {
        let version = Version::parse("1.2");
        assert!(version.is_semver());
        assert_eq!(version.as_string(), "1.2.0");

        let version = Version::parse("v2.1.0");
        assert!(version.is_semver());
        assert_eq!(version.as_string(), "2.1.0");
    }

    #[test]
    fn test_string_fallback() {
        let version = Version::parse("2024.01.15");
        assert!(!version.is_semver());
        assert_eq!(version.as_string(), "2024.01.15");

        let version = Version::parse("Release_1_Final");
        assert!(!version.is_semver());
        assert_eq!(version.as_string(), "Release_1_Final");
    }

    #[test]
    fn test_comparison() {
        let v1 = Version::parse("1.2.3");
        let v2 = Version::parse("1.3.0");
        let v3 = Version::parse("custom-version");

        assert!(v1 < v2); // Semver comparison
        assert!(v1 > v3); // Semver > String
        assert!(v2 > v3); // Semver > String
    }

    #[test]
    fn test_prerelease() {
        let version = Version::parse("1.0.0-alpha.1");
        assert!(version.is_semver());

        let version = Version::parse("2.1.0-SNAPSHOT");
        assert!(version.is_semver());
    }
}