//! Server structure cache for storing scan results.
//!
//! This module provides caching for server directory structure and file
//! metadata to avoid expensive re-scanning operations.

use super::types::current_timestamp;
use crate::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Server-specific structure cache for storing scan results.
///
/// This cache stores the results of server directory scans, including
/// file lists, directory structure, and modification times. This allows
/// the system to quickly determine if a re-scan is necessary.
///
/// # Cache Validity
///
/// The cache includes modification times for files and directories,
/// allowing for intelligent cache invalidation when the server
/// structure changes.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::ServerStructureCache;
/// use std::collections::HashMap;
///
/// # fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let mut cache = ServerStructureCache::new("my_server".to_string());
/// 
/// // Update with scan results
/// let jar_hashes = vec!["mod1.jar".to_string(), "mod2.jar".to_string()];
/// let mut structure = HashMap::new();
/// structure.insert("mods".to_string(), true);
/// structure.insert("config".to_string(), true);
/// 
/// cache.update(jar_hashes, structure);
/// 
/// // Check if cache has expired
/// if cache.is_expired(24) {
///     println!("Cache needs refresh");
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerStructureCache {
    /// Server ID this cache belongs to
    ///
    /// This identifies which server configuration this cache corresponds to,
    /// allowing multiple server caches to coexist.
    pub server_id: String,
    
    /// List of JAR file hashes found on this server
    ///
    /// These correspond to filenames or content hashes of JAR files
    /// discovered during the last scan of the server's mod directories.
    pub jar_hashes: Vec<String>,
    
    /// Directory structure metadata
    ///
    /// Maps directory names to their existence status. This allows quick
    /// checks for whether directories like "mods", "config", "resourcepacks"
    /// exist without requiring a full directory listing.
    pub directory_structure: HashMap<String, bool>,
    
    /// When this structure was last scanned (seconds since Unix epoch)
    ///
    /// Used for TTL calculations to determine if the cache should be
    /// considered stale and require refreshing.
    pub last_scanned: u64,
    
    /// Remote file modification times for validation
    ///
    /// Maps file paths to their last modification times. This enables
    /// detection of file changes that would invalidate cached information
    /// even if the cache hasn't expired by TTL.
    pub file_mtimes: HashMap<String, u64>,
}

impl ServerStructureCache {
    /// Creates a new server structure cache.
    ///
    /// # Arguments
    ///
    /// * `server_id` - Unique identifier for the server this cache represents
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ServerStructureCache;
    /// let cache = ServerStructureCache::new("production_server".to_string());
    /// assert_eq!(cache.server_id, "production_server");
    /// assert!(cache.jar_hashes.is_empty());
    /// ```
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
    ///
    /// # Arguments
    ///
    /// * `ttl_hours` - Time-to-live in hours for the cache
    ///
    /// # Returns
    ///
    /// Returns `true` if the cache has exceeded its TTL and should be
    /// considered stale, `false` if it's still valid.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ServerStructureCache;
    /// # let cache = ServerStructureCache::new("test".to_string());
    /// if cache.is_expired(6) {
    ///     println!("Cache is older than 6 hours, needs refresh");
    /// }
    /// ```
    pub fn is_expired(&self, ttl_hours: u32) -> bool {
        let ttl_seconds = ttl_hours as u64 * 3600;
        let age = current_timestamp().saturating_sub(self.last_scanned);
        age > ttl_seconds
    }

    /// Updates the cache with new scan results.
    ///
    /// This method should be called after a successful server scan to
    /// store the results for future use. It automatically updates the
    /// last scanned timestamp.
    ///
    /// # Arguments
    ///
    /// * `jar_hashes` - List of JAR file identifiers found during scan
    /// * `directory_structure` - Map of directory names to existence status
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ServerStructureCache;
    /// # use std::collections::HashMap;
    /// let mut cache = ServerStructureCache::new("test".to_string());
    /// 
    /// let jars = vec!["example_mod.jar".to_string()];
    /// let mut dirs = HashMap::new();
    /// dirs.insert("mods".to_string(), true);
    /// dirs.insert("config".to_string(), false);
    /// 
    /// cache.update(jars, dirs);
    /// assert_eq!(cache.jar_hashes.len(), 1);
    /// ```
    pub fn update(&mut self, jar_hashes: Vec<String>, directory_structure: HashMap<String, bool>) {
        self.jar_hashes = jar_hashes;
        self.directory_structure = directory_structure;
        self.last_scanned = current_timestamp();
    }

    /// Updates file modification times for change detection.
    ///
    /// This method allows the cache to track file modification times
    /// for more intelligent cache invalidation beyond simple TTL.
    ///
    /// # Arguments
    ///
    /// * `file_mtimes` - Map of file paths to their modification times
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ServerStructureCache;
    /// # use std::collections::HashMap;
    /// let mut cache = ServerStructureCache::new("test".to_string());
    /// 
    /// let mut mtimes = HashMap::new();
    /// mtimes.insert("mods/example.jar".to_string(), 1640995200); // Unix timestamp
    /// 
    /// cache.update_file_mtimes(mtimes);
    /// ```
    pub fn update_file_mtimes(&mut self, file_mtimes: HashMap<String, u64>) {
        self.file_mtimes = file_mtimes;
    }

    /// Checks if a specific file has changed based on modification time.
    ///
    /// # Arguments
    ///
    /// * `file_path` - Path to the file to check
    /// * `current_mtime` - Current modification time of the file
    ///
    /// # Returns
    ///
    /// Returns `true` if the file has been modified since it was cached,
    /// `false` if it hasn't changed or isn't tracked.
    pub fn file_has_changed(&self, file_path: &str, current_mtime: u64) -> bool {
        self.file_mtimes
            .get(file_path)
            .map(|&cached_mtime| cached_mtime != current_mtime)
            .unwrap_or(true) // Assume changed if not in cache
    }

    /// Saves the structure cache to disk.
    ///
    /// # Arguments
    ///
    /// * `cache_dir` - Directory where cache files should be stored
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The cache directory cannot be created
    /// - The cache file cannot be written
    /// - Serialization fails
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ServerStructureCache;
    /// # use std::path::Path;
    /// # fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let cache = ServerStructureCache::new("test".to_string());
    /// let cache_dir = Path::new("./cache");
    /// cache.save(cache_dir)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn save(&self, cache_dir: &Path) -> Result<()> {
        std::fs::create_dir_all(cache_dir).map_err(|e| CoreError::FileOperationFailed {
            operation: "create cache directory".to_string(),
            reason: format!("Failed to create cache directory: {e}"),
        })?;

        let cache_file = cache_dir.join(format!("structure_{}.json", self.server_id));
        let json = serde_json::to_string_pretty(self).map_err(|e| CoreError::FileOperationFailed {
            operation: "serialize structure cache".to_string(),
            reason: format!("Failed to serialize cache: {e}"),
        })?;

        std::fs::write(&cache_file, json).map_err(|e| CoreError::FileOperationFailed {
            operation: "write structure cache".to_string(),
            reason: format!("Failed to write cache file: {e}"),
        })?;

        Ok(())
    }

    /// Loads the structure cache from disk.
    ///
    /// If no cache file exists for the given server ID, a new empty
    /// cache is created instead of returning an error.
    ///
    /// # Arguments
    ///
    /// * `server_id` - ID of the server to load cache for
    /// * `cache_dir` - Directory where cache files are stored
    ///
    /// # Returns
    ///
    /// Returns the loaded cache, or a new empty cache if no file exists.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The cache file exists but cannot be read
    /// - The cache file contains invalid JSON
    /// - Deserialization fails
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ServerStructureCache;
    /// # use std::path::Path;
    /// # fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let cache_dir = Path::new("./cache");
    /// let cache = ServerStructureCache::load("my_server".to_string(), cache_dir)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn load(server_id: String, cache_dir: &Path) -> Result<Self> {
        let cache_file = cache_dir.join(format!("structure_{server_id}.json"));
        if !cache_file.exists() {
            return Ok(Self::new(server_id));
        }

        let json = std::fs::read_to_string(&cache_file).map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "read structure cache".to_string(),
                reason: format!("Failed to read cache file: {e}"),
            }
        })?;

        let mut cache: Self = serde_json::from_str(&json).map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "deserialize structure cache".to_string(),
                reason: format!("Failed to parse cache file: {e}"),
            }
        })?;

        // Ensure server_id matches (in case file was moved/renamed)
        cache.server_id = server_id;
        Ok(cache)
    }

    /// Returns the age of this cache in seconds.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ServerStructureCache;
    /// # let cache = ServerStructureCache::new("test".to_string());
    /// let age = cache.age_seconds();
    /// if age > 3600 {
    ///     println!("Cache is over an hour old");
    /// }
    /// ```
    pub fn age_seconds(&self) -> u64 {
        current_timestamp().saturating_sub(self.last_scanned)
    }

    /// Returns a summary of the cached directory structure.
    ///
    /// # Returns
    ///
    /// Returns a formatted string describing which directories exist
    /// on the server according to the cache.
    pub fn structure_summary(&self) -> String {
        let existing_dirs: Vec<&String> = self
            .directory_structure
            .iter()
            .filter_map(|(dir, &exists)| if exists { Some(dir) } else { None })
            .collect();

        if existing_dirs.is_empty() {
            "No directories found".to_string()
        } else {
            format!("Directories: {}", existing_dirs.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))
        }
    }
}