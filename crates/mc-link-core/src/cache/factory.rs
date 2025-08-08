//! Cache backend factory for creating backend instances from configuration.
//!
//! This module provides factory functions to create appropriate cache backends
//! based on configuration settings, enabling runtime selection of different
//! backend implementations.

// TODO: update this to use global cache backend registry when that's implemented

use super::backend::CacheBackend;
use super::file_backend::FileCacheBackend;
use super::memory_backend::MemoryCacheBackend;
use crate::Result;

/// Creates a cache backend based on configuration.
///
/// This factory function creates the appropriate backend implementation
/// based on the backend name specified in the configuration.
///
/// # Arguments
///
/// * `backend_name` - Name of the backend to create ("file", "memory")
/// * `cache_dir` - Directory path for file-based backends (ignored for memory backend)
///
/// # Returns
///
/// Returns a boxed cache backend instance.
///
/// # Supported Backends
///
/// - **"file"** - File-based cache with persistent storage and hierarchical namespaces
/// - **"memory"** - In-memory cache for testing and development (non-persistent)
///
/// # Errors
///
/// Returns an error if:
/// - The backend name is not recognized
/// - Backend initialization fails (e.g., unable to create cache directory)
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::create_cache_backend;
/// use std::path::PathBuf;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Create file backend
/// let file_backend = create_cache_backend("file", PathBuf::from("./cache")).await?;
///
/// // Create memory backend (cache_dir is ignored)
/// let memory_backend = create_cache_backend("memory", PathBuf::new()).await?;
/// # Ok(())
/// # }
/// ```
pub async fn create_cache_backend(
    backend_name: &str,
    cache_dir: impl AsRef<std::path::Path>,
) -> Result<Box<dyn CacheBackend>> {
    let cache_dir = cache_dir.as_ref();
    
    match backend_name {
        "file" => {
            let backend = FileCacheBackend::new(cache_dir.to_path_buf()).await?;
            Ok(Box::new(backend))
        }
        "memory" => {
            let backend = MemoryCacheBackend::new();
            Ok(Box::new(backend))
        }
        _ => {
            // Default to file backend for unknown backend names
            tracing::warn!("Unknown cache backend '{}', defaulting to 'file'", backend_name);
            let backend = FileCacheBackend::new(cache_dir.to_path_buf()).await?;
            Ok(Box::new(backend))
        }
    }
}

/// Creates a cache backend from a cache configuration.
///
/// This is a convenience function that extracts backend configuration
/// from a `CacheConfig` struct and creates the appropriate backend.
///
/// # Arguments
///
/// * `config` - Cache configuration containing backend settings
///
/// # Returns
///
/// Returns a boxed cache backend instance.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::create_cache_backend_from_config;
/// use mc_link_config::CacheConfig;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let config = CacheConfig::default();
/// let backend = create_cache_backend_from_config(&config).await?;
/// # Ok(())
/// # }
/// ```
pub async fn create_cache_backend_from_config(
    config: &mc_link_config::cache::CacheConfig,
) -> Result<Box<dyn CacheBackend>> {
    create_cache_backend(
        config.default_backend.as_str(),
        &config.cache_dir,
    ).await
}

/// Validates that a backend name is supported.
///
/// # Arguments
///
/// * `backend_name` - The backend name to validate
///
/// # Returns
///
/// Returns `true` if the backend is supported, `false` otherwise.
///
/// # Examples
///
/// ```
/// use mc_link_core::is_supported_backend;
///
/// assert!(is_supported_backend("file"));
/// assert!(is_supported_backend("memory"));
/// assert!(!is_supported_backend("redis")); // Not implemented yet
/// ```
pub fn is_supported_backend(backend_name: &str) -> bool {
    matches!(backend_name, "file" | "memory")
}

/// Returns a list of all supported backend names.
///
/// # Returns
///
/// Returns a vector of supported backend name strings.
///
/// # Examples
///
/// ```
/// use mc_link_core::supported_backends;
///
/// let backends = supported_backends();
/// assert!(backends.contains(&"file"));
/// assert!(backends.contains(&"memory"));
/// ```
pub fn supported_backends() -> Vec<&'static str> {
    vec!["file", "memory"]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[tokio::test]
    async fn test_create_file_backend() {
        let backend = create_cache_backend("file", PathBuf::from("/tmp/test_cache")).await;
        assert!(backend.is_ok());
        
        let backend = backend.unwrap();
        assert_eq!(backend.namespace_delimiter(), "/");
    }

    #[tokio::test] 
    async fn test_create_memory_backend() {
        let backend = create_cache_backend("memory", PathBuf::new()).await;
        assert!(backend.is_ok());
        
        let backend = backend.unwrap();
        assert_eq!(backend.namespace_delimiter(), "/");
    }

    #[tokio::test]
    async fn test_unknown_backend_defaults_to_file() {
        let backend = create_cache_backend("redis", PathBuf::from("/tmp/test_cache")).await;
        assert!(backend.is_ok());
        
        // Should default to file backend
        let backend = backend.unwrap();
        assert_eq!(backend.namespace_delimiter(), "/");
    }

    #[test]
    fn test_backend_validation() {
        assert!(is_supported_backend("file"));
        assert!(is_supported_backend("memory"));
        assert!(!is_supported_backend("redis"));
        assert!(!is_supported_backend("unknown"));
    }

    #[test]
    fn test_supported_backends_list() {
        let backends = supported_backends();
        assert!(backends.contains(&"file"));
        assert!(backends.contains(&"memory"));
        assert_eq!(backends.len(), 2);
    }
}