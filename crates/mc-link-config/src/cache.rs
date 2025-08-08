//! Cache configuration types and utilities.

use std::path::PathBuf;
use config::ValueKind;
use serde::{Deserialize, Serialize, Deserializer};
use crate::{config_struct, PathBufExt, PROJECT_DIRS};

/// Cache backend name with future registry validation support.
///
/// This type uses a custom Deserialize implementation that currently accepts
/// any string but is designed to validate against a backend registry in the future.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CacheBackendName(String);

impl CacheBackendName {
    /// Creates a new cache backend name.
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// Returns the backend name as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the backend name as a string.
    pub fn into_string(self) -> String {
        self.0
    }
}

impl<'de> Deserialize<'de> for CacheBackendName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let name = String::deserialize(deserializer)?;
        
        // For now: accept any string
        // Future: validate against inventory registry
        // if !CACHE_BACKEND_REGISTRY.contains(&name) {
        //     return Err(serde::de::Error::custom(format!("Unknown cache backend: {}", name)));
        // }
        
        Ok(CacheBackendName(name))
    }
}

impl Default for CacheBackendName {
    fn default() -> Self {
        Self("file".to_string())
    }
}

impl From<&str> for CacheBackendName {
    fn from(name: &str) -> Self {
        Self(name.to_string())
    }
}

impl From<String> for CacheBackendName {
    fn from(name: String) -> Self {
        Self(name)
    }
}

impl From<CacheBackendName> for ValueKind {
    fn from(value: CacheBackendName) -> Self {
        ValueKind::String(value.0)
    }
}

config_struct! {
    /// Global cache configuration settings.
    ///
    /// This configuration controls the behavior of the caching system across
    /// all addon types and namespaces.
    pub struct CacheConfig {
        /// Default cache backend to use
        pub default_backend: CacheBackendName = CacheBackendName::default(),
        /// Maximum total cache size across all namespaces (MB)
        pub max_total_size_mb: u64 = 500,
        /// Cache cleanup interval (hours)
        pub cleanup_interval_hours: u32 = 24,
        /// Base directory for file-based caching (empty = use project dirs default)
        pub cache_dir: PathBufExt = PROJECT_DIRS.cache_dir().to_path_buf().into(),
        /// Enable in-memory hot cache
        pub enable_memory_cache: bool = true,
        /// Memory cache size (MB)
        pub memory_cache_size_mb: u64 = 50,
        /// Cache time-to-live in hours
        pub cache_ttl_hours: u32 = 24,
        /// Whether caching is enabled globally
        pub cache_enabled: bool = true,
        /// Whether to invalidate all caches on startup
        pub cache_invalidate_on_startup: bool = false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json;

    #[test]
    fn test_cache_backend_name_deserialize() {
        let json = r#""file""#;
        let backend: CacheBackendName = serde_json::from_str(json).unwrap();
        assert_eq!(backend.as_str(), "file");
    }

    #[test]
    fn test_cache_backend_name_serialize() {
        let backend = CacheBackendName::from("file");
        let json = serde_json::to_string(&backend).unwrap();
        assert_eq!(json, r#""file""#);
    }

    #[test]
    fn test_cache_config_default() {
        let config = CacheConfig::default();
        assert_eq!(config.default_backend.as_str(), "file");
        assert_eq!(config.max_total_size_mb, 500);
        assert_eq!(config.cleanup_interval_hours, 24);
        assert!(config.cache_enabled);
    }

    #[test]
    fn test_cache_config_deserialize() {
        let toml = r#"
        default_backend = "redis"
        max_total_size_mb = 1000
        cleanup_interval_hours = 12
        cache_dir = "/custom/cache"
        enable_memory_cache = false
        memory_cache_size_mb = 100
        "#;
        
        let config: CacheConfig = toml::from_str(toml).unwrap();
        assert_eq!(config.default_backend.as_str(), "redis");
        assert_eq!(config.max_total_size_mb, 1000);
        assert_eq!(config.cleanup_interval_hours, 12);
        assert_eq!(config.cache_dir, PathBufExt::from_path("/custom/cache"));
        assert!(!config.enable_memory_cache);
        assert_eq!(config.memory_cache_size_mb, 100);
    }
}