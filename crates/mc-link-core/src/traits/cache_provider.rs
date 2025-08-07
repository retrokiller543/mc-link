//! Cache provider trait and related utilities.
//!
//! This module defines the [`CacheProvider`] trait, which abstracts different
//! caching mechanisms for addon information storage and retrieval.

use crate::{Addon, Result};
use async_trait::async_trait;

/// Generic trait for cache providers that store addon information.
///
/// This trait abstracts the caching mechanism, enabling different implementations
/// such as file-based caches, in-memory caches, or remote caches. All cache
/// providers work with the unified [`Addon`] enum to support different addon types.
///
/// # Implementation Notes
///
/// Implementations should be thread-safe (`Send + Sync`) to enable concurrent
/// access from multiple tasks. The trait is designed to be object-safe, allowing
/// for dynamic dispatch when needed.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::{CacheProvider, Addon, ModInfo};
/// use async_trait::async_trait;
///
/// struct InMemoryCache;
///
/// #[async_trait]
/// impl CacheProvider for InMemoryCache {
///     async fn get(&self, key: &str) -> Option<Addon> {
///         // Implementation details...
///         None
///     }
///     
///     async fn put(&mut self, key: &str, item: &Addon) -> Result<(), Box<dyn std::error::Error>> {
///         // Implementation details...
///         Ok(())
///     }
///     
///     // ... other methods
/// }
/// ```
#[async_trait]
pub trait CacheProvider: Send + Sync {
    /// Retrieves an addon from the cache using its unique key.
    ///
    /// # Arguments
    ///
    /// * `key` - A unique identifier for the cached item, typically a filename
    ///   or content hash that uniquely identifies the addon file
    ///
    /// # Returns
    ///
    /// Returns `Some(Addon)` if the item exists in the cache and is valid,
    /// `None` if the item is not found or has expired.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::CacheProvider;
    /// # async fn example(cache: &dyn CacheProvider) {
    /// if let Some(addon) = cache.get("my_mod_v1.0.jar").await {
    ///     println!("Found cached addon: {}", addon.display_name());
    /// }
    /// # }
    /// ```
    async fn get(&self, key: &str) -> Option<Addon>;

    /// Stores an addon in the cache with the specified key.
    ///
    /// # Arguments
    ///
    /// * `key` - A unique identifier for the cached item
    /// * `item` - The addon to store in the cache
    ///
    /// # Errors
    ///
    /// This method may return an error if:
    /// - The cache storage backend fails (e.g., disk full, permission denied)
    /// - Serialization of the addon fails
    /// - The cache has reached its capacity and cannot evict items
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::{CacheProvider, Addon, ModInfo};
    /// # async fn example(cache: &mut dyn CacheProvider, mod_info: ModInfo) -> Result<(), Box<dyn std::error::Error>> {
    /// let addon = Addon::from(mod_info);
    /// cache.put("my_mod_v1.0.jar", &addon).await?;
    /// # Ok(())
    /// # }
    /// ```
    async fn put(&mut self, key: &str, item: &Addon) -> Result<()>;

    /// Checks if a key exists in the cache without retrieving the full item.
    ///
    /// This is useful for quick existence checks without the overhead of
    /// deserializing the full addon information. Implementations should
    /// optimize this operation for performance.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to check for existence
    ///
    /// # Returns
    ///
    /// Returns `true` if the key exists in the cache, `false` otherwise.
    /// Note that this may return `true` even if the item has expired,
    /// depending on the implementation's cleanup strategy.
    async fn contains(&self, key: &str) -> bool;

    /// Persists the cache state to storage, if necessary.
    ///
    /// Some cache implementations (like file-based caches) may need to save
    /// their state to disk or other persistent storage. In-memory caches
    /// might implement this as a no-op.
    ///
    /// # Errors
    ///
    /// This method may return an error if:
    /// - The storage backend is unavailable
    /// - Permission is denied for writing
    /// - The storage device is full
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::CacheProvider;
    /// # async fn example(cache: &dyn CacheProvider) -> Result<(), Box<dyn std::error::Error>> {
    /// // Ensure all cache changes are persisted
    /// cache.save().await?;
    /// # Ok(())
    /// # }
    /// ```
    async fn save(&self) -> Result<()>;

    /// Clears all entries from the cache.
    ///
    /// This operation removes all cached items and should be used with caution
    /// as it will force all subsequent cache lookups to miss until the cache
    /// is repopulated.
    ///
    /// # Errors
    ///
    /// This method may return an error if:
    /// - The storage backend fails during cleanup
    /// - Some cache entries cannot be removed due to locks or permissions
    async fn clear(&mut self) -> Result<()>;

    /// Removes expired entries from the cache.
    ///
    /// This method performs cache maintenance by removing entries that have
    /// exceeded their time-to-live (TTL). Implementations may choose to run
    /// this automatically in the background or only when explicitly called.
    ///
    /// # Arguments
    ///
    /// * `ttl_hours` - The maximum age in hours for cache entries.
    ///   Entries older than this will be considered expired and removed.
    ///
    /// # Returns
    ///
    /// Returns the number of entries that were removed from the cache.
    ///
    /// # Errors
    ///
    /// This method may return an error if:
    /// - The storage backend fails during cleanup
    /// - Some expired entries cannot be removed due to locks or permissions
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::CacheProvider;
    /// # async fn example(cache: &mut dyn CacheProvider) -> Result<(), Box<dyn std::error::Error>> {
    /// let removed_count = cache.cleanup(24).await?; // Remove entries older than 24 hours
    /// println!("Removed {} expired entries", removed_count);
    /// # Ok(())
    /// # }
    /// ```
    async fn cleanup(&mut self, ttl_hours: u32) -> Result<u32>;
}