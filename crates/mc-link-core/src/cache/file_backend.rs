//! File-based cache backend implementation with hierarchical namespace support.
//!
//! This backend stores cached addon data as JSON files in a nested directory structure,
//! with lazy loading and efficient hierarchical indexing for optimal performance.

use super::backend::{CacheBackend, CacheBackendError};
use crate::{Addon, Result, CoreError};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::trace;

/// Cache index entry metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexEntry {
    /// Timestamp when the entry was created
    pub created_at: u64,
    /// Timestamp when the entry was last accessed
    pub last_accessed: u64,
    /// Size of the cached entry in bytes
    pub size: u64,
}

/// Namespace index structure stored in each namespace's index.json.
///
/// This provides fast lookups for entries within a specific namespace
/// without loading individual cache entries or other namespace indices.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct NamespaceIndex {
    /// Map of cache key to metadata for this namespace
    pub entries: HashMap<String, IndexEntry>,
    /// List of direct sub-namespaces (directory names)
    pub sub_namespaces: Vec<String>,
    /// Index format version for future compatibility
    pub version: u32,
}

impl NamespaceIndex {
    const CURRENT_VERSION: u32 = 1;
    
    /// Creates a new empty namespace index.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            sub_namespaces: Vec::new(),
            version: Self::CURRENT_VERSION,
        }
    }
}

/// Root cache index that tracks top-level namespaces.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct RootIndex {
    /// List of top-level namespace directory names
    pub namespaces: Vec<String>,
    /// Index format version for future compatibility
    pub version: u32,
}

impl RootIndex {
    const CURRENT_VERSION: u32 = 1;
    
    /// Creates a new empty root index.
    pub fn new() -> Self {
        Self {
            namespaces: Vec::new(),
            version: Self::CURRENT_VERSION,
        }
    }
}

/// File-based cache backend with hierarchical namespace organization.
///
/// This backend interprets cache keys as hierarchical paths, using `/` as a 
/// namespace separator. The last component is the actual key, while all 
/// preceding components form the namespace path.
///
/// Examples:
/// - `"mods/my_mod.jar"` → namespace: `"mods"`, key: `"my_mod.jar"`
/// - `"crate/mods/my_mod.jar"` → namespace: `"crate/mods"`, key: `"my_mod.jar"`
/// - `"project/client/mods/my_mod.jar"` → namespace: `"project/client/mods"`, key: `"my_mod.jar"`
///
/// # Features
///
/// - **Hierarchical Namespaces**: Supports unlimited nesting depth
/// - **Lazy Loading**: Only loads namespace indices when first accessed
/// - **Directory Structure**: Organizes cache files in nested subdirectories
/// - **Efficient Indexing**: Fast existence checks within namespaces
/// - **LRU Tracking**: Tracks access times for future LRU eviction support
///
/// # Directory Layout
///
/// ```text
/// cache_dir/
/// ├── index.json              # Root index with top-level namespaces
/// ├── mods/
/// │   ├── index.json          # Namespace index for "mods"
/// │   ├── mod1.jar.json       # Cache entries
/// │   └── mod2.jar.json
/// ├── crate/
/// │   ├── index.json          # May list sub-namespaces: ["mods"]
/// │   └── mods/
/// │       ├── index.json      # Namespace index for "crate/mods"
/// │       └── some_mod.jar.json
/// └── project/
///     └── client/
///         └── mods/
///             ├── index.json  # Namespace index for "project/client/mods"
///             └── client_mod.jar.json
/// ```
pub struct FileCacheBackend {
    /// Root directory for cache storage
    cache_dir: PathBuf,
    /// Root index tracking top-level namespaces
    root_index: Arc<RwLock<RootIndex>>,
    /// Lazily loaded namespace indices
    namespace_indices: Arc<RwLock<HashMap<String, NamespaceIndex>>>,
}

impl FileCacheBackend {
    /// Creates a new file-based cache backend.
    ///
    /// # Arguments
    ///
    /// * `cache_dir` - Root directory for cache storage
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The cache directory cannot be created
    /// - The existing index.json cannot be read or parsed
    /// - File system permissions prevent cache operations
    pub async fn new(cache_dir: PathBuf) -> Result<Self> {
        // Create cache directory if it doesn't exist
        tokio::fs::create_dir_all(&cache_dir).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "create cache directory".to_string(),
                reason: format!("Failed to create cache directory {}: {}", cache_dir.display(), e),
            }
        })?;

        let root_index_path = cache_dir.join("index.json");
        let root_index = Self::load_root_index(&root_index_path).await?;

        Ok(Self {
            cache_dir,
            root_index: Arc::new(RwLock::new(root_index)),
            namespace_indices: Arc::new(RwLock::new(HashMap::new())),
        })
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

    /// Gets the directory path for a namespace.
    fn namespace_dir(&self, namespace: &str) -> PathBuf {
        self.cache_dir.join(namespace)
    }

    /// Gets the index file path for a namespace.
    fn namespace_index_path(&self, namespace: &str) -> PathBuf {
        self.namespace_dir(namespace).join("index.json")
    }

    /// Gets the cache entry file path for a key within a namespace.
    fn entry_file_path(&self, namespace: &str, item_key: &str) -> PathBuf {
        self.namespace_dir(namespace).join(format!("{}.json", item_key))
    }

    /// Loads the root cache index from disk, or creates a new one if it doesn't exist.
    async fn load_root_index(index_path: &Path) -> Result<RootIndex> {
        if !index_path.exists() {
            trace!("No root index.json found, creating new cache index");
            return Ok(RootIndex::new());
        }

        let content = tokio::fs::read_to_string(index_path).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "read root cache index".to_string(),
                reason: format!("Failed to read index.json: {}", e),
            }
        })?;

        let index: RootIndex = serde_json::from_str(&content).map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "parse root cache index".to_string(),
                reason: format!("Failed to parse index.json: {}", e),
            }
        })?;

        trace!("Loaded root cache index with {} namespaces", index.namespaces.len());
        Ok(index)
    }

    /// Loads a namespace index from disk, or creates a new one if it doesn't exist.
    async fn load_namespace_index(&self, namespace: &str) -> Result<NamespaceIndex> {
        let index_path = self.namespace_index_path(namespace);
        
        if !index_path.exists() {
            trace!("No index.json found for namespace '{}', creating new", namespace);
            return Ok(NamespaceIndex::new());
        }

        let content = tokio::fs::read_to_string(&index_path).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "read namespace index".to_string(),
                reason: format!("Failed to read {}: {}", index_path.display(), e),
            }
        })?;

        let index: NamespaceIndex = serde_json::from_str(&content).map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "parse namespace index".to_string(),
                reason: format!("Failed to parse {}: {}", index_path.display(), e),
            }
        })?;

        trace!("Loaded namespace index for '{}' with {} entries", namespace, index.entries.len());
        Ok(index)
    }

    /// Ensures a namespace index is loaded in memory.
    async fn ensure_namespace_loaded(&self, namespace: &str) -> Result<()> {
        let needs_loading = {
            let indices = self.namespace_indices.read().await;
            !indices.contains_key(namespace)
        };

        if needs_loading {
            let index = self.load_namespace_index(namespace).await?;
            let mut indices = self.namespace_indices.write().await;
            indices.insert(namespace.to_string(), index);
        }

        Ok(())
    }

    /// Saves the root index to disk.
    async fn save_root_index(&self) -> Result<()> {
        let index = self.root_index.read().await;
        let content = serde_json::to_string_pretty(&*index).map_err(|e| {
            CacheBackendError::SerializationError {
                message: format!("Failed to serialize root index: {}", e),
            }
        })?;

        let index_path = self.cache_dir.join("index.json");
        tokio::fs::write(&index_path, content).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "write root index".to_string(),
                reason: format!("Failed to write index.json: {}", e),
            }
        })?;

        Ok(())
    }

    /// Saves a namespace index to disk.
    async fn save_namespace_index(&self, namespace: &str) -> Result<()> {
        let indices = self.namespace_indices.read().await;
        let index = indices.get(namespace).ok_or_else(|| {
            CoreError::CacheError { 
                reason: format!("Namespace '{}' not loaded", namespace) 
            }
        })?;

        let content = serde_json::to_string_pretty(index).map_err(|e| {
            CacheBackendError::SerializationError {
                message: format!("Failed to serialize namespace index for '{}': {}", namespace, e),
            }
        })?;

        let index_path = self.namespace_index_path(namespace);
        
        // Ensure the namespace directory exists
        if let Some(parent) = index_path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|e| {
                CoreError::FileOperationFailed {
                    operation: "create namespace directory".to_string(),
                    reason: format!("Failed to create directory {}: {}", parent.display(), e),
                }
            })?;
        }

        tokio::fs::write(&index_path, content).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "write namespace index".to_string(),
                reason: format!("Failed to write {}: {}", index_path.display(), e),
            }
        })?;

        Ok(())
    }

    /// Ensures a namespace is registered in the root index and parent namespaces.
    async fn ensure_namespace_registered(&self, namespace: &str) -> Result<()> {
        let parts: Vec<&str> = namespace.split('/').collect();
        
        // Register each level of the namespace hierarchy
        for i in 1..=parts.len() {
            let parent_namespace = if i == 1 {
                None
            } else {
                Some(parts[..i-1].join("/"))
            };
            
            if let Some(parent) = parent_namespace {
                // Update parent namespace to include this as a sub-namespace
                self.ensure_namespace_loaded(&parent).await?;
                let mut indices = self.namespace_indices.write().await;
                if let Some(parent_index) = indices.get_mut(&parent) {
                    let sub_namespace_name = parts[i-1].to_string();
                    if !parent_index.sub_namespaces.contains(&sub_namespace_name) {
                        parent_index.sub_namespaces.push(sub_namespace_name);
                    }
                }
                drop(indices);
                self.save_namespace_index(&parent).await?;
            } else {
                // Update root index to include top-level namespace
                let mut root_index = self.root_index.write().await;
                let top_level = parts[0].to_string();
                if !root_index.namespaces.contains(&top_level) {
                    root_index.namespaces.push(top_level);
                }
                drop(root_index);
                self.save_root_index().await?;
            }
        }
        
        Ok(())
    }

    /// Returns the current timestamp in seconds since Unix epoch.
    fn current_timestamp() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }

    /// Updates the last accessed time for a cache entry.
    async fn touch_entry(&self, namespace: &str, item_key: &str) -> Result<()> {
        let mut indices = self.namespace_indices.write().await;
        if let Some(index) = indices.get_mut(namespace) {
            if let Some(entry) = index.entries.get_mut(item_key) {
                entry.last_accessed = Self::current_timestamp();
                drop(indices);
                self.save_namespace_index(namespace).await?;
            }
        }
        Ok(())
    }
}

#[async_trait]
impl CacheBackend for FileCacheBackend {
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
        let (namespace, item_key) = self.parse_key(key)?;

        // Ensure namespace index is loaded
        self.ensure_namespace_loaded(&namespace).await?;

        // Check if key exists in namespace index (fast path)
        {
            let indices = self.namespace_indices.read().await;
            if let Some(index) = indices.get(&namespace) {
                if !index.entries.contains_key(&item_key) {
                    return Ok(None);
                }
            } else {
                return Ok(None);
            }
        }

        // Load the actual cache entry
        let file_path = self.entry_file_path(&namespace, &item_key);
        if !file_path.exists() {
            // Index is out of sync, remove the stale entry
            let mut indices = self.namespace_indices.write().await;
            if let Some(index) = indices.get_mut(&namespace) {
                index.entries.remove(&item_key);
            }
            drop(indices);
            let _ = self.save_namespace_index(&namespace).await; // Best effort
            return Ok(None);
        }

        let content = tokio::fs::read_to_string(&file_path).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "read cache entry".to_string(),
                reason: format!("Failed to read {}: {}", file_path.display(), e),
            }
        })?;

        let addon: Addon = serde_json::from_str(&content).map_err(|e| {
            CacheBackendError::SerializationError {
                message: format!("Failed to deserialize cache entry {}: {}", key, e),
            }
        })?;

        // Update last accessed time
        let _ = self.touch_entry(&namespace, &item_key).await; // Non-fatal if this fails

        Ok(Some(addon))
    }

    async fn put(&self, key: &str, value: &Addon) -> Result<()> {
        self.validate_key(key)?;
        let (namespace, item_key) = self.parse_key(key)?;

        // Ensure namespace is registered and loaded
        self.ensure_namespace_registered(&namespace).await?;
        self.ensure_namespace_loaded(&namespace).await?;

        let file_path = self.entry_file_path(&namespace, &item_key);
        
        // Ensure the directory exists
        if let Some(parent) = file_path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|e| {
                CoreError::FileOperationFailed {
                    operation: "create namespace directory".to_string(),
                    reason: format!("Failed to create directory {}: {}", parent.display(), e),
                }
            })?;
        }

        // Serialize the addon
        let content = serde_json::to_string_pretty(value).map_err(|e| {
            CacheBackendError::SerializationError {
                message: format!("Failed to serialize addon for key {}: {}", key, e),
            }
        })?;

        // Write to file
        tokio::fs::write(&file_path, &content).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "write cache entry".to_string(),
                reason: format!("Failed to write {}: {}", file_path.display(), e),
            }
        })?;

        // Update namespace index
        let now = Self::current_timestamp();
        let entry = IndexEntry {
            created_at: now,
            last_accessed: now,
            size: content.len() as u64,
        };

        {
            let mut indices = self.namespace_indices.write().await;
            if let Some(index) = indices.get_mut(&namespace) {
                index.entries.insert(item_key, entry);
            }
        }

        // Save namespace index
        self.save_namespace_index(&namespace).await?;

        Ok(())
    }

    async fn contains(&self, key: &str) -> Result<bool> {
        self.validate_key(key)?;
        let (namespace, item_key) = self.parse_key(key)?;

        self.ensure_namespace_loaded(&namespace).await?;

        let indices = self.namespace_indices.read().await;
        if let Some(index) = indices.get(&namespace) {
            Ok(index.entries.contains_key(&item_key))
        } else {
            Ok(false)
        }
    }

    async fn remove(&self, key: &str) -> Result<()> {
        self.validate_key(key)?;
        let (namespace, item_key) = self.parse_key(key)?;

        self.ensure_namespace_loaded(&namespace).await?;

        // Remove from namespace index first
        let had_entry = {
            let mut indices = self.namespace_indices.write().await;
            if let Some(index) = indices.get_mut(&namespace) {
                index.entries.remove(&item_key).is_some()
            } else {
                false
            }
        };

        if had_entry {
            // Remove file
            let file_path = self.entry_file_path(&namespace, &item_key);
            if file_path.exists() {
                tokio::fs::remove_file(&file_path).await.map_err(|e| {
                    CoreError::FileOperationFailed {
                        operation: "remove cache entry".to_string(),
                        reason: format!("Failed to remove {}: {}", file_path.display(), e),
                    }
                })?;
            }

            // Save updated namespace index
            self.save_namespace_index(&namespace).await?;
        }

        Ok(())
    }

    async fn clear(&self) -> Result<()> {
        // Clear all loaded namespace indices
        {
            let mut indices = self.namespace_indices.write().await;
            for index in indices.values_mut() {
                index.entries.clear();
                index.sub_namespaces.clear();
            }
        }

        // Clear root index
        {
            let mut root_index = self.root_index.write().await;
            root_index.namespaces.clear();
        }

        // Remove all cache files and directories (but keep root index.json)
        if self.cache_dir.exists() {
            let mut entries = tokio::fs::read_dir(&self.cache_dir).await.map_err(|e| {
                CoreError::FileOperationFailed {
                    operation: "read cache directory".to_string(),
                    reason: format!("Failed to read cache directory: {}", e),
                }
            })?;

            while let Some(entry) = entries.next_entry().await.map_err(|e| {
                CoreError::FileOperationFailed {
                    operation: "read directory entry".to_string(),
                    reason: format!("Failed to read directory entry: {}", e),
                }
            })? {
                let path = entry.path();
                if path.is_dir() {
                    let _ = tokio::fs::remove_dir_all(&path).await; // Best effort
                } else if path.is_file() && path.file_name() != Some("index.json".as_ref()) {
                    let _ = tokio::fs::remove_file(&path).await; // Best effort
                }
            }
        }

        // Save empty root index
        self.save_root_index().await?;

        Ok(())
    }

    async fn keys(&self) -> Result<Vec<String>> {
        let mut all_keys = Vec::new();
        
        // Get all loaded namespace indices
        let indices = self.namespace_indices.read().await;
        for (namespace, index) in indices.iter() {
            for item_key in index.entries.keys() {
                all_keys.push(format!("{}/{}", namespace, item_key));
            }
        }
        
        Ok(all_keys)
    }
}