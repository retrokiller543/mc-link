//! Global JAR cache implementation.
//!
//! This module provides a file-based cache for JAR file metadata with
//! content-based addressing, LRU eviction, and size management.

use super::types::{current_timestamp, CacheIndex, CacheIndexEntry, CacheStats, CachedJarInfo};
use crate::traits::CacheProvider;
use crate::{Addon, CoreError, ModInfo, Result};
use async_trait::async_trait;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tracing::trace;

/// Global JAR cache for storing mod metadata indexed by content hash.
///
/// This cache implementation provides persistent storage of JAR file metadata
/// with the following features:
///
/// - **Content-based addressing**: Files are indexed by their SHA-256 hash
/// - **LRU eviction**: Least recently used entries are evicted when space is needed
/// - **Size management**: Configurable maximum cache size with automatic cleanup
/// - **Persistent storage**: Cache survives application restarts
/// - **Fast lookups**: In-memory index for quick existence checks
///
/// # Cache Directory Structure
///
/// ```text
/// cache/
/// ├── jars/
/// │   ├── index.json           # Cache index for fast lookups
/// │   ├── abc123...def.json    # Individual cache entries
/// │   └── fed456...abc.json
/// └── structures/              # Server structure cache (separate)
/// ```
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::{GlobalJarCache, CacheProvider};
/// use std::path::PathBuf;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let cache_dir = PathBuf::from("./cache");
/// let mut cache = GlobalJarCache::new(cache_dir, 100)?; // 100 MB cache
///
/// // Check if an item exists
/// if cache.contains("my_mod.jar").await {
///     println!("Mod is cached");
/// }
///
/// // Get cache statistics
/// let stats = cache.stats();
/// println!("Cache usage: {:.1}%", stats.usage_percentage() * 100.0);
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct GlobalJarCache {
    /// Directory where cache files are stored
    cache_dir: PathBuf,
    
    /// In-memory index for fast lookups
    index: CacheIndex,
    
    /// Maximum cache size in bytes
    max_size_bytes: u64,
    
    /// Current cache size in bytes
    current_size_bytes: u64,
    
    /// Statistics for current session
    pub stats: CacheStats,
}

impl GlobalJarCache {
    /// Creates a new global JAR cache.
    ///
    /// This initializes the cache directory structure and loads any existing
    /// cache index from disk. If the cache directory doesn't exist, it will
    /// be created.
    ///
    /// # Arguments
    ///
    /// * `cache_dir` - Base directory for cache storage
    /// * `max_size_mb` - Maximum cache size in megabytes
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The cache directory cannot be created
    /// - Existing cache index cannot be read or parsed
    /// - File system permissions prevent cache operations
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::GlobalJarCache;
    /// # use std::path::PathBuf;
    /// # fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let cache = GlobalJarCache::new(PathBuf::from("./cache"), 50)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(cache_dir: PathBuf, max_size_mb: u32) -> Result<Self> {
        let jar_cache_dir = cache_dir.join("jars");
        std::fs::create_dir_all(&jar_cache_dir).map_err(|e| CoreError::FileOperationFailed {
            operation: "create jar cache directory".to_string(),
            reason: format!("Failed to create cache directory: {e}"),
        })?;

        let max_size_bytes = max_size_mb as u64 * 1024 * 1024;
        let mut cache = Self {
            cache_dir: jar_cache_dir,
            index: CacheIndex::default(),
            max_size_bytes,
            current_size_bytes: 0,
            stats: CacheStats {
                entry_count: 0,
                total_size_bytes: 0,
                max_size_bytes,
                hits: 0,
                misses: 0,
            },
        };

        cache.load_cache_index()?;
        Ok(cache)
    }

    /// Computes SHA-256 hash of file contents.
    ///
    /// This provides content-based addressing, ensuring that identical files
    /// are cached only once regardless of their filename or location.
    ///
    /// # Arguments
    ///
    /// * `file_path` - Path to the file to hash
    ///
    /// # Returns
    ///
    /// Returns the SHA-256 hash as a hexadecimal string.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::GlobalJarCache;
    /// # use std::path::Path;
    /// # fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let hash = GlobalJarCache::compute_file_hash(Path::new("mod.jar"))?;
    /// println!("File hash: {}", hash);
    /// # Ok(())
    /// # }
    /// ```
    pub fn compute_file_hash(file_path: &Path) -> Result<String> {
        let contents = std::fs::read(file_path).map_err(|e| CoreError::FileOperationFailed {
            operation: "read file for hashing".to_string(),
            reason: format!("Failed to read file {}: {}", file_path.display(), e),
        })?;

        let mut hasher = Sha256::new();
        hasher.update(&contents);
        Ok(format!("{:x}", hasher.finalize()))
    }

    /// Checks if a JAR with the given filename is cached and valid.
    ///
    /// This method performs filename-based lookup, which is less efficient
    /// than hash-based lookup but more convenient when you only have the filename.
    ///
    /// # Arguments
    ///
    /// * `filename` - The filename to look up (case-insensitive)
    /// * `ttl_hours` - Time-to-live in hours for cache validity
    ///
    /// # Returns
    ///
    /// Returns `Some(ModInfo)` if found and valid, `None` otherwise.
    /// The returned `ModInfo` is cloned to avoid borrowing issues.
    pub fn get_by_filename(&mut self, filename: &str, ttl_hours: u32) -> Option<ModInfo> {
        let filename_lower = filename.to_lowercase();
        let cache_key = self
            .index
            .entries
            .iter()
            .find(|(_, entry)| entry.filename.to_lowercase() == filename_lower)
            .map(|(key, _)| key.clone());

        if let Some(key) = cache_key {
            return self.get(&key, ttl_hours);
        }

        self.stats.misses += 1;
        None
    }

    /// Checks if a JAR with the given hash is cached and valid.
    ///
    /// This is the primary cache lookup method, using content hash for
    /// efficient and accurate retrieval.
    ///
    /// # Arguments
    ///
    /// * `hash` - SHA-256 hash of the file content
    /// * `ttl_hours` - Time-to-live in hours for cache validity
    ///
    /// # Returns
    ///
    /// Returns `Some(ModInfo)` if found and valid, `None` otherwise.
    /// The returned `ModInfo` is cloned to avoid borrowing issues.
    pub fn get(&mut self, hash: &str, ttl_hours: u32) -> Option<ModInfo> {
        let index_entry_opt = self.index.entries.get(hash);

        let is_expired = index_entry_opt
            .map(|entry| {
                let ttl_seconds = ttl_hours as u64 * 3600;
                let age = current_timestamp().saturating_sub(entry.cached_at);
                age > ttl_seconds
            })
            .unwrap_or(true);

        if !is_expired {
            // Entry is valid, load it from disk
            if let Ok(mut cached_info) = self.load_cache_entry(hash) {
                cached_info.touch();

                // Update the full entry on disk
                if self.save_cache_entry(hash, &cached_info).is_ok() {
                    // Update the in-memory index
                    if let Some(entry) = self.index.entries.get_mut(hash) {
                        entry.last_accessed = cached_info.last_accessed;
                    }
                    self.stats.hits += 1;
                    return Some(cached_info.mod_info);
                }
            }
        }

        if self.index.entries.contains_key(hash) {
            // Entry has expired, remove it
            if let Some(entry) = self.index.entries.remove(hash) {
                self.current_size_bytes = self.current_size_bytes.saturating_sub(entry.size);
                let _ = self.remove_cache_file(hash);
                self.stats.entry_count = self.index.entries.len();
                self.stats.total_size_bytes = self.current_size_bytes;
            }
        }

        self.stats.misses += 1;
        None
    }

    /// Adds a new JAR to the cache using filename as key.
    ///
    /// This is a convenience method that uses the filename as the hash key.
    /// For proper content-based addressing, prefer using `put()` with a
    /// computed hash.
    ///
    /// # Arguments
    ///
    /// * `filename` - Name of the file (used as lowercase key)
    /// * `size` - Size of the file in bytes
    /// * `mod_info` - Parsed mod information to cache
    ///
    /// # Errors
    ///
    /// Returns an error if the cache entry cannot be written to disk.
    pub fn put_by_filename(
        &mut self,
        filename: String,
        size: u64,
        mod_info: ModInfo,
    ) -> Result<()> {
        // Use filename as the hash/key
        let key = filename.to_lowercase();
        self.put(key, filename, size, mod_info)
    }

    /// Adds a new JAR to the cache.
    ///
    /// This method handles cache size management, including eviction of
    /// least recently used entries when necessary to make space.
    ///
    /// # Arguments
    ///
    /// * `hash` - Content hash or unique key for the entry
    /// * `filename` - Original filename for reference
    /// * `size` - Size of the file in bytes
    /// * `mod_info` - Parsed mod information to cache
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The cache entry cannot be written to disk
    /// - LRU eviction fails
    /// - The file is larger than the total cache capacity
    pub fn put(
        &mut self,
        hash: String,
        filename: String,
        size: u64,
        mod_info: ModInfo,
    ) -> Result<()> {
        // Check if we need to evict entries to make space
        while self.current_size_bytes + size > self.max_size_bytes && !self.index.entries.is_empty()
        {
            self.evict_lru()?;
        }

        let cached_info = CachedJarInfo::new(hash.clone(), filename.clone(), size, mod_info);

        // Save to disk
        self.save_cache_entry(&hash, &cached_info)?;

        // Update in-memory index
        let index_entry = CacheIndexEntry {
            filename,
            size,
            cached_at: cached_info.cached_at,
            last_accessed: cached_info.last_accessed,
        };
        self.index.entries.insert(hash, index_entry);
        self.current_size_bytes += size;

        // Update stats
        self.stats.entry_count = self.index.entries.len();
        self.stats.total_size_bytes = self.current_size_bytes;

        Ok(())
    }

    /// Removes the least recently used entry.
    ///
    /// This is called automatically during cache eviction when space is needed
    /// for new entries. The LRU policy helps maintain cache efficiency by
    /// keeping frequently accessed items.
    ///
    /// # Errors
    ///
    /// Returns an error if the cache file cannot be removed from disk.
    fn evict_lru(&mut self) -> Result<()> {
        let oldest_hash = self
            .index
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.last_accessed)
            .map(|(hash, _)| hash.clone());

        if let Some(hash) = oldest_hash
            && let Some(entry) = self.index.entries.remove(&hash)
        {
            self.current_size_bytes = self.current_size_bytes.saturating_sub(entry.size);
            self.remove_cache_file(&hash)?;
        }

        Ok(())
    }

    /// Clears all cached entries.
    ///
    /// This removes all cache files from disk and resets the in-memory index.
    /// Use with caution as this will force all subsequent lookups to miss
    /// until the cache is repopulated.
    ///
    /// # Errors
    ///
    /// Returns an error if some cache files cannot be removed.
    pub fn clear(&mut self) -> Result<()> {
        let hashes: Vec<String> = self.index.entries.keys().cloned().collect();
        for hash in hashes {
            let _ = self.remove_cache_file(&hash);
        }
        self.index.entries.clear();
        self.current_size_bytes = 0;
        self.stats.entry_count = 0;
        self.stats.total_size_bytes = 0;
        Ok(())
    }

    /// Returns cache statistics.
    ///
    /// The returned statistics include current cache size, hit/miss ratios,
    /// and other performance metrics useful for monitoring and debugging.
    pub fn stats(&self) -> CacheStats {
        self.stats.clone()
    }

    /// Validates and cleans up expired entries.
    ///
    /// This method scans the cache for entries that exceed the specified TTL
    /// and removes them from both disk and memory. It's recommended to call
    /// this periodically to prevent the cache from growing indefinitely.
    ///
    /// # Arguments
    ///
    /// * `ttl_hours` - Time-to-live in hours; entries older than this are removed
    ///
    /// # Returns
    ///
    /// Returns the number of expired entries that were removed.
    ///
    /// # Errors
    ///
    /// Returns an error if some cache files cannot be removed.
    pub fn cleanup(&mut self, ttl_hours: u32) -> Result<u32> {
        let mut removed_count = 0;
        let ttl_seconds = ttl_hours as u64 * 3600;
        let expired_hashes: Vec<String> = self
            .index
            .entries
            .iter()
            .filter(|(_, entry)| {
                let age = current_timestamp().saturating_sub(entry.cached_at);
                age > ttl_seconds
            })
            .map(|(hash, _)| hash.clone())
            .collect();

        for hash in expired_hashes {
            if let Some(entry) = self.index.entries.remove(&hash) {
                self.current_size_bytes = self.current_size_bytes.saturating_sub(entry.size);
                let _ = self.remove_cache_file(&hash);
                removed_count += 1;
            }
        }

        if removed_count > 0 {
            self.stats.entry_count = self.index.entries.len();
            self.stats.total_size_bytes = self.current_size_bytes;
        }

        Ok(removed_count)
    }

    /// Loads the cache index from disk.
    ///
    /// This is called during cache initialization to restore the in-memory
    /// index from persistent storage. If no index file exists, an empty
    /// index is used.
    fn load_cache_index(&mut self) -> Result<()> {
        let index_file = self.cache_dir.join("index.json");
        if !index_file.exists() {
            return Ok(());
        }

        let content =
            std::fs::read_to_string(&index_file).map_err(|e| CoreError::FileOperationFailed {
                operation: "read cache index".to_string(),
                reason: format!("Failed to read cache index: {e}"),
            })?;

        let index: CacheIndex =
            serde_json::from_str(&content).map_err(|e| CoreError::FileOperationFailed {
                operation: "parse cache index".to_string(),
                reason: format!("Failed to parse cache index: {e}"),
            })?;

        self.current_size_bytes = index.entries.values().map(|e| e.size).sum();
        self.stats.entry_count = index.entries.len();
        self.stats.total_size_bytes = self.current_size_bytes;
        self.index = index;

        Ok(())
    }

    /// Saves the cache index to disk.
    ///
    /// This persists the current in-memory index to disk, ensuring that
    /// cache state survives application restarts.
    ///
    /// # Errors
    ///
    /// Returns an error if the index file cannot be written.
    pub fn save_cache_index(&self) -> Result<()> {
        let index_file = self.cache_dir.join("index.json");
        let content = serde_json::to_string_pretty(&self.index).map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "serialize cache index".to_string(),
                reason: format!("Failed to serialize cache index: {e}"),
            }
        })?;

        std::fs::write(&index_file, content).map_err(|e| CoreError::FileOperationFailed {
            operation: "write cache index".to_string(),
            reason: format!("Failed to write cache index: {e}"),
        })?;

        Ok(())
    }

    /// Loads a single cache entry from disk.
    fn load_cache_entry(&self, hash: &str) -> Result<CachedJarInfo> {
        let entry_file = self.cache_dir.join(format!("{hash}.json"));
        let content =
            std::fs::read_to_string(&entry_file).map_err(|e| CoreError::FileOperationFailed {
                operation: "read cache entry".to_string(),
                reason: format!("Failed to read cache entry {}: {}", entry_file.display(), e),
            })?;

        serde_json::from_str(&content).map_err(|e| CoreError::FileOperationFailed {
            operation: "parse cache entry".to_string(),
            reason: format!(
                "Failed to parse cache entry {}: {}",
                entry_file.display(),
                e
            ),
        })
    }

    /// Saves a single cache entry to disk.
    fn save_cache_entry(&self, hash: &str, entry: &CachedJarInfo) -> Result<()> {
        let entry_file = self.cache_dir.join(format!("{hash}.json"));
        let content =
            serde_json::to_string_pretty(entry).map_err(|e| CoreError::FileOperationFailed {
                operation: "serialize cache entry".to_string(),
                reason: format!("Failed to serialize cache entry: {e}"),
            })?;

        std::fs::write(&entry_file, content).map_err(|e| CoreError::FileOperationFailed {
            operation: "write cache entry".to_string(),
            reason: format!("Failed to write cache entry: {e}"),
        })?;

        Ok(())
    }

    /// Removes a cache file from disk.
    fn remove_cache_file(&self, hash: &str) -> Result<()> {
        let entry_file = self.cache_dir.join(format!("{hash}.json"));
        if entry_file.exists() {
            std::fs::remove_file(&entry_file).map_err(|e| CoreError::FileOperationFailed {
                operation: "remove cache file".to_string(),
                reason: format!("Failed to remove cache file: {e}"),
            })?;
        }
        Ok(())
    }
}

impl Drop for GlobalJarCache {
    /// Ensures the cache index is saved when the cache is dropped.
    ///
    /// This provides a safety net to persist cache state even if
    /// `save_cache_index()` isn't called explicitly.
    fn drop(&mut self) {
        let _ = self.save_cache_index();
    }
}

#[async_trait]
impl CacheProvider for GlobalJarCache {
    async fn get(&self, key: &str) -> Option<Addon> {
        // Check if the key exists in the index
        let filename_lower = key.to_lowercase();
        let cache_key = self
            .index
            .entries
            .iter()
            .find(|(_, entry)| entry.filename.to_lowercase() == filename_lower)
            .map(|(hash, _)| hash.clone());

        if let Some(hash) = cache_key {
            // Check if expired
            if let Some(entry) = self.index.entries.get(&hash) {
                let ttl_seconds = 24_u32 as u64 * 3600;
                let age = current_timestamp().saturating_sub(entry.cached_at);
                if age <= ttl_seconds {
                    if let Ok(cached_info) = self.load_cache_entry(&hash) {
                        return Some(Addon::from(cached_info.mod_info));
                    }
                }
            }
        }
        None
    }

    async fn put(&mut self, key: &str, item: &Addon) -> Result<()> {
        match item { // TODO: Do we need to handle it like this? Addons should be Serializable meaning we can serialize them directly and use things like display name to generate the key
            Addon::Mod(mod_info) => {
                trace!("Adding mod to cache: {:?}", mod_info.display_name());
                if let Some(file_path) = mod_info.file_path() {
                    let size = std::fs::metadata(file_path)
                        .map(|m| m.len())
                        .unwrap_or(0);
                    
                    self.put_by_filename(
                        key.to_string(),
                        size,
                        mod_info.clone(),
                    )?;
                }
            }
            Addon::Custom(info) => {
                trace!("Adding custom addon to cache: {:?}", info.display_name());
                // For custom addon types, we don't have specific handling yet
                // In the future, we might serialize the trait object or handle it differently
            }
        }
        
        Ok(())
    }

    async fn contains(&self, key: &str) -> bool {
        self.index.entries.iter().any(|(_, entry)| {
            entry.filename.to_lowercase() == key.to_lowercase()
        })
    }

    async fn save(&self) -> Result<()> {
        self.save_cache_index()
    }

    async fn clear(&mut self) -> Result<()> {
        self.clear()
    }

    async fn cleanup(&mut self, ttl_hours: u32) -> Result<u32> {
        self.cleanup(ttl_hours)
    }
}