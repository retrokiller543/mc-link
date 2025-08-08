//! In-memory cache backend implementation for testing and development.
//!
//! This backend stores cached addon data entirely in memory using HashMaps,
//! providing fast operations for testing and development scenarios.

use super::backend::{CacheBackend, CacheBackendError};
use crate::{Addon, Result};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::trace;

/// Entry metadata for in-memory cache entries.
#[derive(Debug)]
pub struct MemoryCacheEntry {
    /// The cached addon data (serialized as JSON for storage)
    pub addon_json: String,
    /// Timestamp when the entry was created
    pub created_at: u64,
    /// Timestamp when the entry was last accessed
    pub last_accessed: u64,
}

impl MemoryCacheEntry {
    /// Creates a new memory cache entry.
    pub fn new(addon: &Addon) -> Result<Self> {
        let addon_json = serde_json::to_string(addon).map_err(|e| {
            CacheBackendError::SerializationError {
                message: format!("Failed to serialize addon for memory cache: {}", e),
            }
        })?;
        
        let now = Self::current_timestamp();
        Ok(Self {
            addon_json,
            created_at: now,
            last_accessed: now,
        })
    }

    /// Deserializes the addon from JSON.
    pub fn get_addon(&self) -> Result<Addon> {
        serde_json::from_str(&self.addon_json).map_err(|e| {
            CacheBackendError::SerializationError {
                message: format!("Failed to deserialize addon from memory cache: {}", e),
            }.into()
        })
    }

    /// Updates the last accessed timestamp.
    pub fn touch(&mut self) {
        self.last_accessed = Self::current_timestamp();
    }

    /// Returns the current timestamp in seconds since Unix epoch.
    fn current_timestamp() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }
}

/// In-memory cache backend for testing and development.
///
/// This backend stores all cached addon data in memory using a HashMap,
/// supporting the same hierarchical key format as the file backend for
/// consistency. Data is lost when the backend is dropped.
///
/// # Key Format
///
/// Uses the same hierarchical key format as other backends:
/// - `"mods/my_mod.jar"` → namespace: `"mods"`, key: `"my_mod.jar"`
/// - `"crate/mods/my_mod.jar"` → namespace: `"crate/mods"`, key: `"my_mod.jar"`
/// - `"project/client/mods/my_mod.jar"` → namespace: `"project/client/mods"`, key: `"my_mod.jar"`
///
/// # Features
///
/// - **Fast Operations**: All data stored in memory for maximum performance
/// - **Hierarchical Keys**: Supports unlimited namespace nesting depth
/// - **Testing Focused**: Ideal for unit tests and development
/// - **No Persistence**: Data is ephemeral and lost on restart
/// - **LRU Tracking**: Tracks access times for testing LRU scenarios
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::{MemoryCacheBackend, CacheBackend, Addon, ModInfo};
/// 
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let backend = MemoryCacheBackend::new();
/// 
/// // Store a mod in the "mods" namespace
/// let mod_info = ModInfo::create_fallback("test_mod".to_string(), std::path::PathBuf::new());
/// let addon = Addon::from(mod_info);
/// backend.put("mods/test_mod.jar", &addon).await?;
///
/// // Retrieve it back
/// if let Some(cached_addon) = backend.get("mods/test_mod.jar").await? {
///     println!("Found cached mod: {}", cached_addon.display_name());
/// }
/// # Ok(())
/// # }
/// ```
pub struct MemoryCacheBackend {
    /// In-memory storage of cache entries by full key
    entries: Arc<RwLock<HashMap<String, MemoryCacheEntry>>>,
}

impl MemoryCacheBackend {
    /// Creates a new in-memory cache backend.
    ///
    /// The backend starts empty and all operations are performed in memory.
    pub fn new() -> Self {
        trace!("Created new memory cache backend");
        Self {
            entries: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Parses a cache key into namespace path and item key.
    ///
    /// # Arguments
    ///
    /// * `key` - The full cache key (e.g., "crate/mods/my_mod.jar")
    ///
    /// # Returns
    ///
    /// Returns (namespace_path, item_key) where:
    /// - namespace_path: "crate/mods" 
    /// - item_key: "my_mod.jar"
    ///
    /// # Errors
    ///
    /// Returns an error if the key format is invalid.
    fn parse_key(&self, key: &str) -> Result<(String, String)> {
        let parts: Vec<&str> = key.split('/').collect();
        
        if parts.len() < 2 {
            return Err(CacheBackendError::InvalidKeyFormat {
                key: key.to_string(),
                expected_format: self.key_format_description().to_string(),
            }.into());
        }

        let item_key = parts.last().unwrap().to_string();
        let namespace_path = parts[..parts.len()-1].join("/");
        
        Ok((namespace_path, item_key))
    }

    /// Gets all keys that belong to a specific namespace.
    ///
    /// This is useful for namespace-specific operations like clearing
    /// or listing keys within a namespace.
    pub async fn keys_in_namespace(&self, namespace: &str) -> Result<Vec<String>> {
        let entries = self.entries.read().await;
        let mut matching_keys = Vec::new();
        
        let namespace_prefix = format!("{}/", namespace);
        
        for key in entries.keys() {
            if key.starts_with(&namespace_prefix) {
                matching_keys.push(key.clone());
            }
        }
        
        Ok(matching_keys)
    }

    /// Gets all unique namespaces currently in the cache.
    ///
    /// This extracts the namespace portion from all cached keys.
    pub async fn namespaces(&self) -> Result<Vec<String>> {
        let entries = self.entries.read().await;
        let mut namespaces = std::collections::HashSet::new();
        
        for key in entries.keys() {
            if let Ok((namespace, _)) = self.parse_key(key) {
                namespaces.insert(namespace);
            }
        }
        
        Ok(namespaces.into_iter().collect())
    }

    /// Returns cache statistics.
    ///
    /// Provides information about the current state of the in-memory cache.
    pub async fn stats(&self) -> CacheStats {
        let entries = self.entries.read().await;
        let entry_count = entries.len();
        let total_size = entries.values()
            .map(|entry| entry.addon_json.len())
            .sum::<usize>();
        
        CacheStats {
            entry_count,
            total_size_bytes: total_size as u64,
            namespaces: self.namespaces().await.unwrap_or_default(),
        }
    }
}

impl Default for MemoryCacheBackend {
    fn default() -> Self {
        Self::new()
    }
}

/// Statistics about the in-memory cache state.
#[derive(Debug, Clone)]
pub struct CacheStats {
    /// Number of entries in the cache
    pub entry_count: usize,
    /// Total size of cached data in bytes (approximate)
    pub total_size_bytes: u64,
    /// List of unique namespaces in the cache
    pub namespaces: Vec<String>,
}

impl CacheStats {
    /// Returns a human-readable string representation of the stats.
    pub fn to_string(&self) -> String {
        format!(
            "MemoryCache: {} entries, ~{} bytes across {} namespaces", 
            self.entry_count, 
            self.total_size_bytes,
            self.namespaces.len()
        )
    }
}

#[async_trait]
impl CacheBackend for MemoryCacheBackend {
    fn key_format_description(&self) -> &'static str {
        "namespace[/sub-namespace...]/key (hierarchical namespaces separated by /)"
    }

    fn namespace_delimiter(&self) -> &'static str {
        "/"
    }

    fn validate_key(&self, key: &str) -> Result<()> {
        // Check for invalid path characters
        if key.contains("..") || key.starts_with('/') || key.ends_with('/') {
            return Err(CacheBackendError::InvalidKeyFormat {
                key: key.to_string(),
                expected_format: self.key_format_description().to_string(),
            }.into());
        }
        
        // Ensure the key contains at least one separator (namespace/key format)
        if !key.contains('/') {
            return Err(CacheBackendError::InvalidKeyFormat {
                key: key.to_string(),
                expected_format: self.key_format_description().to_string(),
            }.into());
        }

        Ok(())
    }

    async fn get(&self, key: &str) -> Result<Option<Addon>> {
        self.validate_key(key)?;

        let mut entries = self.entries.write().await;
        if let Some(entry) = entries.get_mut(key) {
            entry.touch(); // Update last accessed time
            let addon = entry.get_addon()?;
            Ok(Some(addon))
        } else {
            Ok(None)
        }
    }

    async fn put(&self, key: &str, value: &Addon) -> Result<()> {
        self.validate_key(key)?;

        let entry = MemoryCacheEntry::new(value)?;
        let mut entries = self.entries.write().await;
        entries.insert(key.to_string(), entry);
        
        trace!("Stored entry in memory cache: {}", key);
        Ok(())
    }

    async fn contains(&self, key: &str) -> Result<bool> {
        self.validate_key(key)?;
        
        let entries = self.entries.read().await;
        Ok(entries.contains_key(key))
    }

    async fn remove(&self, key: &str) -> Result<()> {
        self.validate_key(key)?;

        let mut entries = self.entries.write().await;
        let removed = entries.remove(key).is_some();
        
        if removed {
            trace!("Removed entry from memory cache: {}", key);
        }
        
        Ok(())
    }

    async fn clear(&self) -> Result<()> {
        let mut entries = self.entries.write().await;
        let count = entries.len();
        entries.clear();
        
        trace!("Cleared {} entries from memory cache", count);
        Ok(())
    }

    async fn keys(&self) -> Result<Vec<String>> {
        let entries = self.entries.read().await;
        Ok(entries.keys().cloned().collect())
    }
}