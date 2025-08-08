//! Caching infrastructure for Minecraft server management.
//!
//! This module provides comprehensive caching capabilities for addon metadata,
//! server structure information, and other frequently accessed data. The caching
//! system is designed to improve performance by avoiding expensive operations
//! like file system scans and JAR analysis.
//!
//! # Architecture
//!
//! The caching system consists of several layers:
//!
//! - **[`CacheProvider`]** - Generic trait for different cache implementations
//! - **[`GlobalJarCache`]** - File-based cache for JAR metadata with LRU eviction
//! - **[`ServerStructureCache`]** - Cache for server directory structure
//! - **Cache Types** - Data structures and utilities used throughout the system
//!
//! # Cache Types
//!
//! ## JAR Cache
//!
//! The JAR cache stores parsed metadata from mod JAR files, indexed by content
//! hash to enable deduplication. This cache is persistent and survives application
//! restarts.
//!
//! ## Structure Cache
//!
//! The structure cache stores information about server directory layouts,
//! file listings, and modification times. This allows the system to quickly
//! determine if a rescan is necessary.
//!
//! # Usage Examples
//!
//! ## Using the Global JAR Cache
//!
//! ```no_run
//! use mc_link_core::{GlobalJarCache, CacheProvider, Addon, ModInfo};
//! use std::path::PathBuf;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! // Create a new cache with 100MB capacity
//! let mut cache = GlobalJarCache::new(
//!     PathBuf::from("./cache"),
//!     100
//! )?;
//!
//! // Store an addon in the cache
//! # let mod_info = ModInfo::create_fallback("test".to_string(), PathBuf::new());
//! let addon = Addon::from(mod_info);
//! cache.put("my_mod.jar", &addon).await?;
//!
//! // Retrieve from cache
//! if let Some(cached_addon) = cache.get("my_mod.jar").await {
//!     println!("Found in cache: {}", cached_addon.display_name());
//! }
//!
//! // Get cache statistics
//! let stats = cache.stats();
//! println!("Cache usage: {:.1}%", stats.usage_percentage() * 100.0);
//! # Ok(())
//! # }
//! ```
//!
//! ## Using the Server Structure Cache
//!
//! ```no_run
//! use mc_link_core::ServerStructureCache;
//! use std::collections::HashMap;
//! use std::path::Path;
//!
//! # fn example() -> Result<(), Box<dyn std::error::Error>> {
//! // Create or load existing cache
//! let cache_dir = Path::new("./cache");
//! let mut cache = ServerStructureCache::load(
//!     "my_server".to_string(),
//!     cache_dir
//! )?;
//!
//! // Check if cache is still valid
//! if cache.is_expired(6) {
//!     println!("Cache expired, need to rescan");
//!     
//!     // Update with new scan results
//!     let jar_files = vec!["mod1.jar".to_string(), "mod2.jar".to_string()];
//!     let mut directories = HashMap::new();
//!     directories.insert("mods".to_string(), true);
//!     directories.insert("config".to_string(), true);
//!     
//!     cache.update(jar_files, directories);
//!     cache.save(cache_dir)?;
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # Cache Management
//!
//! ## Automatic Cleanup
//!
//! Caches automatically handle cleanup through several mechanisms:
//!
//! - **TTL Expiration**: Entries older than their time-to-live are considered stale
//! - **LRU Eviction**: Least recently used entries are evicted when space is needed
//! - **Size Limits**: Caches respect configured maximum sizes
//!
//! ## Manual Maintenance
//!
//! For optimal performance, consider periodic maintenance:
//!
//! ```no_run
//! # use mc_link_core::GlobalJarCache;
//! # use std::path::PathBuf;
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! # let mut cache = GlobalJarCache::new(PathBuf::from("./cache"), 100)?;
//! // Clean up expired entries (older than 24 hours)
//! let removed = cache.cleanup(24).await?;
//! println!("Removed {} expired entries", removed);
//!
//! // Save cache state
//! cache.save().await?;
//! # Ok(())
//! # }
//! ```
//!
//! # Performance Considerations
//!
//! - Cache lookups are optimized with in-memory indices
//! - Content-based addressing prevents duplicate storage
//! - Lazy loading minimizes startup time
//! - Asynchronous operations prevent blocking
//!
//! [`CacheProvider`]: crate::traits::CacheProvider

pub mod backend;
pub mod file_backend;
pub mod memory_backend;
pub mod namespace_key;
pub mod namespace_provider;
pub mod factory;
pub mod global_jar_cache;
pub mod server_structure_cache;
pub mod types;

pub use backend::{CacheBackend, CacheBackendError};
pub use file_backend::FileCacheBackend;
pub use memory_backend::{MemoryCacheBackend, CacheStats as MemoryCacheStats};
pub use namespace_key::{NamespaceKey, NamespaceKeyBuf};
pub use namespace_provider::{NamespaceCacheProvider, TemplateContext};
pub use factory::{create_cache_backend, create_cache_backend_from_config, is_supported_backend, supported_backends};
pub use global_jar_cache::GlobalJarCache;
pub use server_structure_cache::ServerStructureCache;
pub use types::{CacheIndex, CacheIndexEntry, CacheStats, CachedJarInfo, format_bytes};