//! Core cache data types and structures.
//!
//! This module defines the fundamental data structures used throughout the
//! caching system, including cache entries, indices, and statistics.

use crate::ModInfo;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Represents cached JAR file metadata with content-based addressing.
///
/// This structure stores complete information about a cached JAR file,
/// including its content hash, metadata, and timing information for
/// cache management purposes.
///
/// # Examples
///
/// ```no_run
/// # use mc_link_core::{CachedJarInfo, ModInfo};
/// # fn example(mod_info: ModInfo) {
/// let cached_info = CachedJarInfo::new(
///     "abc123".to_string(),
///     "my_mod_v1.0.jar".to_string(),
///     1024,
///     mod_info
/// );
/// 
/// println!("Cached at: {}", cached_info.cached_at);
/// println!("File size: {} bytes", cached_info.size);
/// # }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedJarInfo {
    /// SHA-256 hash of the JAR file contents
    ///
    /// This provides content-based addressing, ensuring that identical
    /// files are cached only once regardless of their filename.
    pub hash: String,
    
    /// Original filename (for reference)
    ///
    /// This is stored for display purposes and to maintain association
    /// with the original file, even though the hash is used for addressing.
    pub filename: String,
    
    /// File size in bytes
    ///
    /// Used for cache size management and verification that the cached
    /// information corresponds to the expected file.
    pub size: u64,
    
    /// Extracted mod information
    ///
    /// The actual parsed metadata from the JAR file, including mod ID,
    /// version, dependencies, and other mod-specific information.
    pub mod_info: ModInfo,
    
    /// When this entry was cached (seconds since Unix epoch)
    ///
    /// Used for TTL calculations and cache aging policies.
    pub cached_at: u64,
    
    /// Last time this entry was accessed (for LRU eviction)
    ///
    /// Updated each time the entry is retrieved from the cache,
    /// enabling Least Recently Used eviction strategies.
    pub last_accessed: u64,
}

impl CachedJarInfo {
    /// Creates a new cached JAR info entry.
    ///
    /// # Arguments
    ///
    /// * `hash` - SHA-256 hash of the JAR file contents
    /// * `filename` - Original filename of the JAR file
    /// * `size` - Size of the JAR file in bytes  
    /// * `mod_info` - Parsed mod information from the JAR file
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::{CachedJarInfo, ModInfo};
    /// # fn example(mod_info: ModInfo) {
    /// let entry = CachedJarInfo::new(
    ///     "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_string(),
    ///     "example_mod.jar".to_string(),
    ///     2048,
    ///     mod_info
    /// );
    /// # }
    /// ```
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
    ///
    /// This method should be called whenever the cache entry is retrieved
    /// to maintain accurate LRU information for eviction policies.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::CachedJarInfo;
    /// # fn example(mut entry: CachedJarInfo) {
    /// // Update access time when retrieving from cache
    /// entry.touch();
    /// # }
    /// ```
    pub fn touch(&mut self) {
        self.last_accessed = current_timestamp();
    }

    /// Returns the age of this cache entry in seconds.
    ///
    /// # Returns
    ///
    /// The number of seconds since this entry was first cached.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::CachedJarInfo;
    /// # fn example(entry: &CachedJarInfo) {
    /// let age = entry.age_seconds();
    /// if age > 3600 {
    ///     println!("Entry is over an hour old");
    /// }
    /// # }
    /// ```
    pub fn age_seconds(&self) -> u64 {
        current_timestamp().saturating_sub(self.cached_at)
    }

    /// Returns whether this cache entry has expired based on TTL.
    ///
    /// # Arguments
    ///
    /// * `ttl_hours` - The time-to-live in hours for cache entries
    ///
    /// # Returns
    ///
    /// `true` if the entry has exceeded the TTL, `false` otherwise.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::CachedJarInfo;
    /// # fn example(entry: &CachedJarInfo) {
    /// if entry.is_expired(24) {
    ///     println!("Entry has expired (older than 24 hours)");
    /// }
    /// # }
    /// ```
    pub fn is_expired(&self, ttl_hours: u32) -> bool {
        let ttl_seconds = ttl_hours as u64 * 3600;
        self.age_seconds() > ttl_seconds
    }
}

/// Represents an entry in the cache index.
///
/// The cache index provides fast lookup capabilities without requiring
/// deserialization of the full cached content. This is particularly
/// useful for existence checks and cache management operations.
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
///
/// The cache index maintains metadata about all cached entries without
/// requiring full deserialization, enabling efficient cache operations
/// such as existence checks, size calculations, and eviction decisions.
///
/// # Examples
///
/// ```no_run
/// # use mc_link_core::CacheIndex;
/// let mut index = CacheIndex::default();
/// // Index operations...
/// println!("Cache contains {} entries", index.entries.len());
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CacheIndex {
    /// Map from content hash to cache index entry
    ///
    /// The key is the SHA-256 hash of the file content, providing
    /// content-based addressing for efficient deduplication.
    pub entries: HashMap<String, CacheIndexEntry>,
}

/// Cache statistics for monitoring and management.
///
/// These statistics provide insight into cache performance and can be
/// used for monitoring, debugging, and optimization purposes.
///
/// # Examples
///
/// ```no_run
/// # use mc_link_core::CacheStats;
/// # fn example(stats: &CacheStats) {
/// println!("Cache usage: {:.1}%", stats.usage_percentage() * 100.0);
/// println!("Hit rate: {:.1}%", 
///     if stats.hits + stats.misses > 0 {
///         (stats.hits as f64 / (stats.hits + stats.misses) as f64) * 100.0
///     } else {
///         0.0
///     }
/// );
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct CacheStats {
    /// Number of entries currently in the cache
    pub entry_count: usize,
    
    /// Total size of cached data in bytes
    pub total_size_bytes: u64,
    
    /// Maximum cache size in bytes
    pub max_size_bytes: u64,
    
    /// Number of cache hits in current session
    ///
    /// A cache hit occurs when a requested item is found in the cache
    /// and is still valid (not expired).
    pub hits: u64,
    
    /// Number of cache misses in current session
    ///
    /// A cache miss occurs when a requested item is not found in the
    /// cache or has expired.
    pub misses: u64,
}

impl CacheStats {
    /// Returns the cache usage as a percentage (0.0-1.0).
    ///
    /// This represents how much of the maximum cache capacity is currently
    /// being used by cached data.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::CacheStats;
    /// # fn example(stats: &CacheStats) {
    /// let usage = stats.usage_percentage();
    /// if usage > 0.9 {
    ///     println!("Warning: Cache is over 90% full");
    /// }
    /// # }
    /// ```
    pub fn usage_percentage(&self) -> f64 {
        if self.max_size_bytes == 0 {
            0.0
        } else {
            self.total_size_bytes as f64 / self.max_size_bytes as f64
        }
    }

    /// Returns the total cache size in a human-readable format.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::CacheStats;
    /// # fn example(stats: &CacheStats) {
    /// println!("Cache size: {}", stats.total_size_formatted());
    /// // Output: "Cache size: 15.2 MB"
    /// # }
    /// ```
    pub fn total_size_formatted(&self) -> String {
        format_bytes(self.total_size_bytes)
    }

    /// Returns the maximum cache size in a human-readable format.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::CacheStats;
    /// # fn example(stats: &CacheStats) {
    /// println!("Max cache size: {}", stats.max_size_formatted());
    /// // Output: "Max cache size: 100.0 MB"
    /// # }
    /// ```
    pub fn max_size_formatted(&self) -> String {
        format_bytes(self.max_size_bytes)
    }
}

/// Helper function to get current timestamp in seconds since Unix epoch.
///
/// This function provides a consistent way to get timestamps throughout
/// the cache system, with graceful handling of potential system clock issues.
///
/// # Panics
///
/// This function should not panic under normal circumstances. If the system
/// clock is set to a time before the Unix epoch, it returns 0.
pub(crate) fn current_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs()
}

/// Helper function to format bytes in a human-readable way.
///
/// Converts byte counts to appropriate units (B, KB, MB, GB, TB) for
/// human-readable display.
///
/// # Arguments
///
/// * `bytes` - The number of bytes to format
///
/// # Examples
///
/// ```no_run
/// # use mc_link_core::cache::types::format_bytes;
/// assert_eq!(format_bytes(1024), "1.0 KB");
/// assert_eq!(format_bytes(1536), "1.5 KB");
/// assert_eq!(format_bytes(1048576), "1.0 MB");
/// ```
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