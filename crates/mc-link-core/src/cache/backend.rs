//! Cache backend trait and implementations.
//!
//! This module defines the pluggable backend system for cache storage.
//! Backends handle the actual storage and retrieval of cached addon data
//! without any knowledge of namespaces or higher-level concepts.

use crate::{Addon, Result, CoreError};
use async_trait::async_trait;
use thiserror::Error;

/// Errors specific to cache backend operations.
#[derive(Debug, Error)]
pub enum CacheBackendError {
    /// The key format is not supported by this backend.
    #[error("Invalid key format for backend: {key}. Expected format: {expected_format}")]
    InvalidKeyFormat {
        key: String,
        expected_format: String,
    },
    
    /// Backend-specific storage error.
    #[error("Backend storage error: {message}")]
    StorageError { message: String },
    
    /// Serialization/deserialization failed.
    #[error("Serialization error: {message}")]
    SerializationError { message: String },
}

impl From<CacheBackendError> for CoreError {
    fn from(err: CacheBackendError) -> Self {
        CoreError::CacheError { reason: err.to_string() }
    }
}

/// Pluggable backend trait for cache storage.
///
/// This trait abstracts different storage mechanisms (file-based, in-memory, Redis, etc.)
/// as simple key-value stores. The backend is completely agnostic to namespaces,
/// addon types, or any other higher-level concepts - it just stores and retrieves
/// [`Addon`] values by string keys.
///
/// The trait is object-safe to enable dynamic dispatch via `Box<dyn CacheBackend>`,
/// allowing runtime selection of different backend implementations and third-party plugins.
///
/// # Key Format Requirements
///
/// Each backend implementation may have specific key format requirements:
/// - **File Backend**: Uses `/` as directory separator (e.g., `"mods/my_mod.jar"`)
/// - **Memory Backend**: Accepts any string format
/// - **Redis Backend**: May prefer `::` as namespace separator (e.g., `"mods::my_mod.jar"`)
///
/// Backends should validate key formats and return [`CacheBackendError::InvalidKeyFormat`]
/// for unsupported formats.
///
/// # Lazy Loading Design
///
/// Backends should implement lazy loading - only load cache metadata (like indices) on startup,
/// and load individual entries on-demand when accessed. This prevents memory bloat and 
/// improves startup performance.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::{CacheBackend, Addon, ModInfo};
/// 
/// # async fn example(backend: &dyn CacheBackend) -> Result<(), Box<dyn std::error::Error>> {
/// // Backend just stores by key - no namespace knowledge
/// let mod_info = ModInfo::create_fallback("test_mod".to_string(), std::path::PathBuf::new());
/// let addon = Addon::from(mod_info);
/// backend.put("mods/test_mod.jar", &addon).await?;
///
/// // Retrieve by the same key
/// if let Some(cached_addon) = backend.get("mods/test_mod.jar").await? {
///     println!("Found cached addon: {}", cached_addon.display_name());
/// }
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait CacheBackend: Send + Sync {
    /// Returns the expected key format for this backend.
    ///
    /// This is used for error messages and documentation. Examples:
    /// - `"namespace/key"` for file backends
    /// - `"namespace::key"` for Redis backends
    /// - `"any string"` for memory backends
    fn key_format_description(&self) -> &'static str;

    /// Returns the delimiter this backend prefers for namespace separation.
    ///
    /// This delimiter is used when converting NamespaceKey instances to strings
    /// for this specific backend. Examples:
    /// - `"/"` for file backends (directory separation)
    /// - `"::"` for Redis backends (key namespace separation)
    /// - `"/"` for memory backends (default)
    fn namespace_delimiter(&self) -> &'static str;

    /// Retrieves a cached addon by key.
    ///
    /// This method should only load the specific requested entry, not all cache data.
    /// Use lazy loading to keep memory usage minimal.
    ///
    /// # Arguments
    ///
    /// * `key` - The unique identifier for the cached item
    ///
    /// # Returns
    ///
    /// Returns `Ok(Some(Addon))` if found, `Ok(None)` if not found.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The key format is invalid for this backend
    /// - The backend fails to access storage
    /// - Deserialization fails
    async fn get(&self, key: &str) -> Result<Option<Addon>>;

    /// Stores an addon with the given key.
    ///
    /// # Arguments
    ///
    /// * `key` - The unique identifier for the cached item  
    /// * `value` - The addon to cache
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The key format is invalid for this backend
    /// - The backend fails to write to storage
    /// - Serialization fails
    /// - The cache is full and eviction fails
    async fn put(&self, key: &str, value: &Addon) -> Result<()>;

    /// Checks if a key exists in the cache.
    ///
    /// This should be a lightweight operation that only checks the cache index,
    /// not load the full entry data.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to check for
    ///
    /// # Returns
    ///
    /// Returns `true` if the key exists, `false` otherwise.
    ///
    /// # Errors
    ///
    /// Returns an error if the key format is invalid for this backend.
    async fn contains(&self, key: &str) -> Result<bool>;

    /// Removes a specific key from the cache.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to remove
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The key format is invalid for this backend
    /// - The key cannot be removed from storage
    async fn remove(&self, key: &str) -> Result<()>;

    /// Removes all entries from the cache.
    ///
    /// # Errors
    ///
    /// Returns an error if some entries cannot be removed.
    async fn clear(&self) -> Result<()>;

    /// Lists all keys in the cache.
    ///
    /// This method should return keys from the cache index without loading
    /// the full entry data. Used by higher-level components for operations 
    /// like TTL enforcement and namespace-based operations.
    ///
    /// # Returns
    ///
    /// Returns a vector of all keys currently stored in the cache.
    async fn keys(&self) -> Result<Vec<String>>;

    /// Validates that a key conforms to this backend's expected format.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to validate
    ///
    /// # Errors
    ///
    /// Returns [`CacheBackendError::InvalidKeyFormat`] if the key format is invalid.
    fn validate_key(&self, key: &str) -> Result<()> {
        // Default implementation accepts any key
        // Backends with specific requirements should override this
        let _ = key;
        Ok(())
    }
}