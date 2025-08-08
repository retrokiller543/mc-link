//! Namespace-aware cache provider implementation.
//!
//! This module provides the `NamespaceCacheProvider` which implements the `CacheProvider`
//! trait with support for namespace separation, template expansion, and pluggable backends.

use super::backend::CacheBackend;
use super::namespace_key::{NamespaceKey, NamespaceKeyBuf};
use crate::traits::CacheProvider;
use crate::{Addon, Result, MinecraftAddonDescriptor};
use async_trait::async_trait;
use std::collections::HashMap;
use tracing::{debug, trace};

/// Template context for namespace expansion.
///
/// This type contains key-value pairs used for expanding template variables
/// in namespace strings. For example, `{server_id}` would be replaced with
/// the corresponding value from this context.
pub type TemplateContext = HashMap<String, String>;

/// A namespace-aware cache provider that wraps any `CacheBackend`.
///
/// This provider handles:
/// - Template expansion in namespace strings (e.g., `"mods/{server_id}"` → `"mods/my_server"`)
/// - Namespace separation using `NamespaceKey` types
/// - Backend-specific key formatting using appropriate delimiters
/// - Backward compatibility with the existing `CacheProvider` interface
///
/// # Architecture
///
/// The provider uses `/` as its standard delimiter for parsing namespace keys,
/// then formats them with the backend's preferred delimiter when making calls.
/// This allows the same namespace logic to work with file backends (`/`),
/// Redis backends (`::`, etc.) seamlessly.
///
/// # Template Expansion
///
/// Template variables use `{var_name}` syntax and are expanded from the
/// template context provided during provider creation. Common variables:
/// - `{server_id}` - Unique server identifier
/// - `{user_id}` - User identifier (future use)
/// - `{environment}` - Environment name (dev/staging/prod)
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::{NamespaceCacheProvider, FileCacheBackend, TemplateContext};
/// use std::path::PathBuf;
/// use std::collections::HashMap;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Create backend
/// let backend = FileCacheBackend::new(PathBuf::from("./cache")).await?;
///
/// // Setup template context
/// let mut context = TemplateContext::new();
/// context.insert("server_id".to_string(), "my_server".to_string());
///
/// // Create provider
/// let provider = NamespaceCacheProvider::new(Box::new(backend), context);
///
/// // Template "mods/{server_id}/mod.jar" becomes "mods/my_server/mod.jar"
/// // Then formatted as "mods/my_server/mod.jar" for file backend
/// # Ok(())
/// # }
/// ```
pub struct NamespaceCacheProvider {
    /// The underlying cache backend
    backend: Box<dyn CacheBackend>,
    /// Template context for variable expansion
    template_context: TemplateContext,
}

impl NamespaceCacheProvider {
    /// Creates a new namespace cache provider.
    ///
    /// # Arguments
    ///
    /// * `backend` - The cache backend to use for storage
    /// * `template_context` - Context for template variable expansion
    ///
    /// # Returns
    ///
    /// Returns a new `NamespaceCacheProvider` instance.
    pub fn new(backend: Box<dyn CacheBackend>, template_context: TemplateContext) -> Self {
        debug!(
            "Created NamespaceCacheProvider with backend delimiter: {}",
            backend.namespace_delimiter()
        );
        
        Self {
            backend,
            template_context,
        }
    }

    /// Resolves the namespace for a given addon using registered descriptors.
    ///
    /// This searches through all registered `MinecraftAddonDescriptor` instances
    /// to find one that supports the given addon type, then returns its cache namespace.
    ///
    /// # Arguments
    ///
    /// * `addon` - The addon to resolve namespace for
    ///
    /// # Returns
    ///
    /// Returns the namespace string, or "unknown" if no matching descriptor is found.
    fn resolve_namespace_for_addon(&self, addon: &Addon) -> &'static str {
        use crate::traits::AddonInfo;
        
        // Search through registered descriptors to find one that supports this addon
        for descriptor in inventory::iter::<MinecraftAddonDescriptor> {
            if (descriptor.supports_info_type)(addon as &dyn AddonInfo) {
                return descriptor.cache_namespace;
            }
        }
        
        // Fallback for unknown addon types
        "unknown"
    }

    /// Expands template variables in a namespace string.
    ///
    /// This replaces `{var_name}` patterns with corresponding values from
    /// the template context.
    ///
    /// # Arguments
    ///
    /// * `namespace_template` - The namespace template (e.g., "mods/{server_id}")
    ///
    /// # Returns
    ///
    /// Returns the expanded namespace string.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::{NamespaceCacheProvider, TemplateContext};
    /// # let mut context = TemplateContext::new();
    /// # context.insert("server_id".to_string(), "my_server".to_string());
    /// # let provider = NamespaceCacheProvider::new(Box::new(/* backend */), context);
    /// let expanded = provider.expand_template("mods/{server_id}");
    /// assert_eq!(expanded, "mods/my_server");
    /// ```
    fn expand_template(&self, namespace_template: &str) -> String {
        let mut result = namespace_template.to_string();
        
        for (key, value) in &self.template_context {
            let pattern = format!("{{{}}}", key);
            result = result.replace(&pattern, value);
        }
        
        trace!("Expanded template '{}' to '{}'", namespace_template, result);
        result
    }

    /// Builds a complete cache key for the backend.
    ///
    /// This combines the namespace (with template expansion) and item key,
    /// then formats it using the backend's preferred delimiter.
    ///
    /// # Arguments
    ///
    /// * `namespace_template` - The namespace template from addon descriptor
    /// * `item_key` - The item key (typically filename)
    ///
    /// # Returns
    ///
    /// Returns a formatted cache key ready for the backend.
    fn build_cache_key(&self, namespace_template: &str, item_key: &str) -> String {
        // Expand template variables
        let expanded_namespace = self.expand_template(namespace_template);
        
        // Build the full key using standard `/` delimiter
        let full_key_buf = if expanded_namespace.is_empty() {
            NamespaceKeyBuf::from_str(item_key)
        } else {
            NamespaceKeyBuf::from_str(&format!("{}/{}", expanded_namespace, item_key))
        };
        
        // Format with backend's preferred delimiter
        let backend_key = full_key_buf.to_string_with_delimiter(self.backend.namespace_delimiter());
        
        trace!(
            "Built cache key: template='{}' item='{}' -> backend_key='{}'",
            namespace_template,
            item_key,
            backend_key
        );
        
        backend_key
    }

    /// Parses a cache key that was previously used with this provider.
    ///
    /// This is used for operations like listing keys where we need to
    /// reconstruct the namespace and item key from a backend key.
    ///
    /// # Arguments
    ///
    /// * `backend_key` - The key as stored in the backend
    ///
    /// # Returns
    ///
    /// Returns `Some((namespace, item_key))` if parseable, `None` otherwise.
    fn parse_backend_key(&self, backend_key: &str) -> Option<(String, String)> {
        // Convert backend key back to standard format
        let standard_key = if self.backend.namespace_delimiter() == "/" {
            // Already in standard format
            backend_key.to_string()
        } else {
            // Convert from backend delimiter to standard `/`
            backend_key.replace(self.backend.namespace_delimiter(), "/")
        };
        
        // Parse using NamespaceKey
        let key = NamespaceKey::new(&standard_key);
        if key.is_valid() {
            Some((key.namespace().to_string(), key.item_key().to_string()))
        } else {
            None
        }
    }

    /// Updates the template context with new values.
    ///
    /// This allows dynamic updates to template variables without recreating
    /// the provider. Useful for scenarios where context changes during runtime.
    ///
    /// # Arguments
    ///
    /// * `new_context` - New template context to use
    pub fn update_template_context(&mut self, new_context: TemplateContext) {
        debug!("Updated template context with {} variables", new_context.len());
        self.template_context = new_context;
    }

    /// Adds or updates a single template variable.
    ///
    /// # Arguments
    ///
    /// * `key` - Template variable name (without braces)
    /// * `value` - Value to substitute for the variable
    pub fn set_template_variable(&mut self, key: String, value: String) {
        self.template_context.insert(key, value);
    }

    /// Gets the current template context.
    ///
    /// # Returns
    ///
    /// Returns a reference to the current template context.
    pub fn template_context(&self) -> &TemplateContext {
        &self.template_context
    }

    /// Gets statistics about the underlying backend.
    ///
    /// This delegates to the backend's stats method if available.
    ///
    /// # Returns
    ///
    /// Returns backend-specific statistics as a string.
    pub async fn backend_stats(&self) -> String {
        // If the backend provides stats, we could call them here
        // For now, return basic info about the provider
        format!(
            "NamespaceCacheProvider with {} template variables, backend delimiter: '{}'",
            self.template_context.len(),
            self.backend.namespace_delimiter()
        )
    }
}

#[async_trait]
impl CacheProvider for NamespaceCacheProvider {
    async fn get(&self, key: &str) -> Option<Addon> {
        // For the CacheProvider interface, we assume the key is just the item key
        // and we need to resolve the namespace from the cached addon type.
        // This is a bit challenging since we need the addon type to determine the namespace,
        // but we're trying to retrieve the addon...
        
        // For now, we'll try to find the addon by searching all possible namespaces
        // This is not ideal but maintains backward compatibility
        
        for descriptor in inventory::iter::<MinecraftAddonDescriptor> {
            let cache_key = self.build_cache_key(descriptor.cache_namespace, key);
            
            match self.backend.get(&cache_key).await {
                Ok(Some(addon)) => {
                    trace!("Found addon in namespace: {}", descriptor.cache_namespace);
                    return Some(addon);
                }
                Ok(None) => continue, // Try next namespace
                Err(e) => {
                    debug!("Error checking namespace {}: {}", descriptor.cache_namespace, e);
                    continue;
                }
            }
        }
        
        trace!("Addon not found in any namespace for key: {}", key);
        None
    }

    async fn put(&mut self, key: &str, item: &Addon) -> Result<()> {
        // Resolve the namespace for this addon type
        let namespace_template = self.resolve_namespace_for_addon(item);
        
        // Build the full cache key
        let cache_key = self.build_cache_key(namespace_template, key);
        
        // Store in backend
        self.backend.put(&cache_key, item).await?;
        
        trace!("Stored addon in cache: {}", cache_key);
        Ok(())
    }

    async fn contains(&self, key: &str) -> bool {
        // Similar to get(), we need to search across namespaces
        for descriptor in inventory::iter::<MinecraftAddonDescriptor> {
            let cache_key = self.build_cache_key(descriptor.cache_namespace, key);
            
            match self.backend.contains(&cache_key).await {
                Ok(true) => return true,
                Ok(false) => continue,
                Err(_) => continue, // Backend error, try next namespace
            }
        }
        
        false
    }

    async fn save(&self) -> Result<()> {
        // The backend interface doesn't have a save method,
        // so this is a no-op for most backends
        Ok(())
    }

    async fn clear(&mut self) -> Result<()> {
        // Clear the entire backend
        self.backend.clear().await
    }

    async fn cleanup(&mut self, ttl_hours: u32) -> Result<u32> {
        // For cleanup, we need to get all keys and check their ages
        // Since the backend doesn't have age information in the interface,
        // this is a simplified implementation
        
        let all_keys = self.backend.keys().await?;
        let mut removed_count = 0;
        
        // This is a simplistic approach - in a real implementation,
        // we'd need age tracking in the backend or metadata
        for backend_key in all_keys {
            // For now, we don't have a way to check age through the backend interface
            // A proper implementation would need the backend to support TTL queries
            // or maintain metadata about entry ages
        }
        
        trace!("Cleanup completed, removed {} entries", removed_count);
        Ok(removed_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemoryCacheBackend;
    use crate::ModInfo;
    use std::path::PathBuf;

    fn create_test_provider() -> NamespaceCacheProvider {
        let backend = Box::new(MemoryCacheBackend::new());
        let mut context = TemplateContext::new();
        context.insert("server_id".to_string(), "test_server".to_string());
        NamespaceCacheProvider::new(backend, context)
    }

    #[test]
    fn test_template_expansion() {
        let provider = create_test_provider();
        
        assert_eq!(
            provider.expand_template("mods/{server_id}"),
            "mods/test_server"
        );
        
        assert_eq!(
            provider.expand_template("config/{server_id}/world"),
            "config/test_server/world"
        );
        
        // No template variables
        assert_eq!(provider.expand_template("mods"), "mods");
    }

    #[test]
    fn test_cache_key_building() {
        let provider = create_test_provider();
        
        let key = provider.build_cache_key("mods/{server_id}", "my_mod.jar");
        assert_eq!(key, "mods/test_server/my_mod.jar");
        
        let key = provider.build_cache_key("mods", "my_mod.jar");
        assert_eq!(key, "mods/my_mod.jar");
    }

    #[test]
    fn test_backend_key_parsing() {
        let provider = create_test_provider();
        
        if let Some((namespace, item_key)) = provider.parse_backend_key("mods/test_server/my_mod.jar") {
            assert_eq!(namespace, "mods/test_server");
            assert_eq!(item_key, "my_mod.jar");
        } else {
            panic!("Failed to parse backend key");
        }
    }

    #[tokio::test]
    async fn test_cache_operations() {
        let mut provider = create_test_provider();
        
        // Create a test addon
        let mod_info = ModInfo::create_fallback("test_mod".to_string(), PathBuf::new());
        let addon = Addon::from(mod_info);
        
        // Store and retrieve
        provider.put("test_mod.jar", &addon).await.expect("Failed to put");
        
        let retrieved = provider.get("test_mod.jar").await;
        assert!(retrieved.is_some());
        
        // Check contains
        assert!(provider.contains("test_mod.jar").await);
        assert!(!provider.contains("nonexistent.jar").await);
    }

    #[test]
    fn test_template_context_updates() {
        let mut provider = create_test_provider();
        
        // Initial context
        assert_eq!(
            provider.expand_template("mods/{server_id}"),
            "mods/test_server"
        );
        
        // Update context
        let mut new_context = TemplateContext::new();
        new_context.insert("server_id".to_string(), "new_server".to_string());
        provider.update_template_context(new_context);
        
        assert_eq!(
            provider.expand_template("mods/{server_id}"),
            "mods/new_server"
        );
        
        // Set individual variable
        provider.set_template_variable("user_id".to_string(), "test_user".to_string());
        assert_eq!(
            provider.expand_template("user/{user_id}/mods"),
            "user/test_user/mods"
        );
    }
}