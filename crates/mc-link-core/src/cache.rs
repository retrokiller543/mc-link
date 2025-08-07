//! Caching infrastructure for Minecraft server management.

use crate::{Addon, CoreError, ModInfo, Result};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Generic trait for cache providers that store addon information.
///
/// This trait abstracts the caching mechanism, allowing different implementations
/// such as file-based caches, in-memory caches, or remote caches. All cache
/// providers work with the unified `Addon` enum.
#[async_trait]
pub trait CacheProvider: Send + Sync {
    /// Retrieves an addon from the cache using its unique key.
    ///
    /// The key is typically a filename or content hash that uniquely
    /// identifies the addon file.
    async fn get(&self, key: &str) -> Option<Addon>;

    /// Stores an addon in the cache with the specified key.
    ///
    /// This method should handle both static addon types and custom plugin types
    /// through the unified `Addon` enum.
    async fn put(&mut self, key: &str, item: &Addon) -> Result<()>;

    /// Checks if a key exists in the cache without retrieving the full item.
    ///
    /// This is useful for quick existence checks without the overhead of
    /// deserializing the full addon information.
    async fn contains(&self, key: &str) -> bool;

    /// Persists the cache state to storage, if necessary.
    ///
    /// Some cache implementations (like file-based caches) may need to save
    /// their state to disk. In-memory caches might implement this as a no-op.
    async fn save(&self) -> Result<()>;

    /// Clears all entries from the cache.
    async fn clear(&mut self) -> Result<()>;

    /// Removes expired entries from the cache.
    ///
    /// Returns the number of entries that were removed.
    async fn cleanup(&mut self, ttl_hours: u32) -> Result<u32>;
}

/// Represents cached JAR file metadata with content-based addressing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedJarInfo {
    /// SHA-256 hash of the JAR file contents
    pub hash: String,
    /// Original filename (for reference)
    pub filename: String,
    /// File size in bytes
    pub size: u64,
    /// Extracted mod information
    pub mod_info: ModInfo,
    /// When this entry was cached (seconds since Unix epoch)
    pub cached_at: u64,
    /// Last time this entry was accessed (for LRU eviction)
    pub last_accessed: u64,
}

impl CachedJarInfo {
    /// Creates a new cached JAR info entry.
    pub fn new(hash: String, filename: String, size: u64, mod_info: ModInfo) -> Self {
        let now = current_timestamp();
        Self {
            hash,
            filename,
            size,
            mod_info,
            cached_at: now,
            last_accessed: now,
        }
    }

    /// Updates the last accessed timestamp.
    pub fn touch(&mut self) {
        self.last_accessed = current_timestamp();
    }

    /// Returns the age of this cache entry in seconds.
    pub fn age_seconds(&self) -> u64 {
        current_timestamp().saturating_sub(self.cached_at)
    }

    /// Returns whether this cache entry has expired based on TTL.
    pub fn is_expired(&self, ttl_hours: u32) -> bool {
        let ttl_seconds = ttl_hours as u64 * 3600;
        self.age_seconds() > ttl_seconds
    }
}

/// Represents an entry in the cache index.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheIndexEntry {
    /// Original filename (for reference)
    pub filename: String,
    /// File size in bytes
    pub size: u64,
    /// When this entry was cached (seconds since Unix epoch)
    pub cached_at: u64,
    /// Last time this entry was accessed (for LRU eviction)
    pub last_accessed: u64,
}

/// Index for fast lookup of cached JAR files.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CacheIndex {
    pub entries: HashMap<String, CacheIndexEntry>,
}

/// Global JAR cache for storing mod metadata indexed by content hash.
#[derive(Debug)]
pub struct GlobalJarCache {
    cache_dir: PathBuf,
    index: CacheIndex,
    max_size_bytes: u64,
    current_size_bytes: u64,
    /// Statistics for current session
    pub stats: CacheStats,
}

impl GlobalJarCache {
    /// Creates a new global JAR cache.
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
    /// Returns a clone of the ModInfo to avoid borrowing issues.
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
    /// Returns a clone of the ModInfo to avoid borrowing issues.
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
    pub fn stats(&self) -> CacheStats {
        self.stats.clone()
    }

    /// Validates and cleans up expired entries.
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
                let ttl_seconds = 24_u32 as u64 * 3600; // 24 hour TTL
                let age = current_timestamp().saturating_sub(entry.cached_at);
                if age <= ttl_seconds {
                    // Load from disk
                    if let Ok(cached_info) = self.load_cache_entry(&hash) {
                        return Some(Addon::from(cached_info.mod_info));
                    }
                }
            }
        }
        None
    }

    async fn put(&mut self, key: &str, item: &Addon) -> Result<()> {
        match item {
            Addon::Mod(mod_info) => {
                if let Some(file_path) = mod_info.file_path() {
                    let size = std::fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);

                    self.put_by_filename(key.to_string(), size, mod_info.clone())?;
                }
            }
            Addon::Custom(_) => {
                // For custom addon types, we don't have specific handling yet
                // In the future, we might serialize the trait object or handle it differently
            }
        }
        Ok(())
    }

    async fn contains(&self, key: &str) -> bool {
        self.index
            .entries
            .iter()
            .any(|(_, entry)| entry.filename.to_lowercase() == key.to_lowercase())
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

/// Cache statistics for monitoring and management.
#[derive(Debug, Clone)]
pub struct CacheStats {
    pub entry_count: usize,
    pub total_size_bytes: u64,
    pub max_size_bytes: u64,
    /// Number of cache hits in current session
    pub hits: u64,
    /// Number of cache misses in current session
    pub misses: u64,
}

impl CacheStats {
    /// Returns the cache usage as a percentage (0.0-1.0).
    pub fn usage_percentage(&self) -> f64 {
        if self.max_size_bytes == 0 {
            0.0
        } else {
            self.total_size_bytes as f64 / self.max_size_bytes as f64
        }
    }

    /// Returns the total size in a human-readable format.
    pub fn total_size_formatted(&self) -> String {
        format_bytes(self.total_size_bytes)
    }

    /// Returns the max size in a human-readable format.
    pub fn max_size_formatted(&self) -> String {
        format_bytes(self.max_size_bytes)
    }
}

/// Server-specific structure cache for storing scan results.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerStructureCache {
    /// Server ID this cache belongs to
    pub server_id: String,
    /// List of JAR file hashes found on this server
    pub jar_hashes: Vec<String>,
    /// Directory structure metadata
    pub directory_structure: HashMap<String, bool>,
    /// When this structure was last scanned
    pub last_scanned: u64,
    /// Remote file modification times for validation
    pub file_mtimes: HashMap<String, u64>,
}

impl ServerStructureCache {
    /// Creates a new server structure cache.
    pub fn new(server_id: String) -> Self {
        Self {
            server_id,
            jar_hashes: Vec::new(),
            directory_structure: HashMap::new(),
            last_scanned: current_timestamp(),
            file_mtimes: HashMap::new(),
        }
    }

    /// Checks if the cache is expired based on TTL.
    pub fn is_expired(&self, ttl_hours: u32) -> bool {
        let ttl_seconds = ttl_hours as u64 * 3600;
        let age = current_timestamp().saturating_sub(self.last_scanned);
        age > ttl_seconds
    }

    /// Updates the cache with new scan results.
    pub fn update(&mut self, jar_hashes: Vec<String>, directory_structure: HashMap<String, bool>) {
        self.jar_hashes = jar_hashes;
        self.directory_structure = directory_structure;
        self.last_scanned = current_timestamp();
    }

    /// Saves the structure cache to disk.
    pub fn save(&self, cache_dir: &Path) -> Result<()> {
        std::fs::create_dir_all(cache_dir)?;
        let cache_file = cache_dir.join(format!("structure_{}.json", self.server_id));
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&cache_file, json)?;
        Ok(())
    }

    /// Loads the structure cache from disk.
    pub fn load(server_id: String, cache_dir: &Path) -> Result<Self> {
        let cache_file = cache_dir.join(format!("structure_{server_id}.json"));
        if !cache_file.exists() {
            return Ok(Self::new(server_id));
        }

        let json = std::fs::read_to_string(&cache_file)?;
        let mut cache: Self = serde_json::from_str(&json)?;

        // Ensure server_id matches (in case file was moved/renamed)
        cache.server_id = server_id;
        Ok(cache)
    }
}

/// Helper function to get current timestamp in seconds since Unix epoch.
fn current_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs()
}

/// Helper function to format bytes in a human-readable way.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit_index = 0;

    while size >= 1024.0 && unit_index < UNITS.len() - 1 {
        size /= 1024.0;
        unit_index += 1;
    }

    if unit_index == 0 {
        format!("{} {}", bytes, UNITS[unit_index])
    } else {
        format!("{:.1} {}", size, UNITS[unit_index])
    }
}
