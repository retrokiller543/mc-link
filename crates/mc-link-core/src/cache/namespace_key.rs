//! Namespace key types for unified cache key handling.
//!
//! This module provides `NamespaceKey` and `NamespaceKeyBuf` types that work similarly
//! to `Path` and `PathBuf`, but for cache namespace management. They handle parsing
//! keys with `/` delimiter and formatting with backend-specific delimiters.

use std::fmt;

/// A borrowed namespace key, similar to `Path`.
///
/// This type represents a namespace key that can be formatted
/// with different delimiters for different cache backends.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::NamespaceKey;
///
/// let key = NamespaceKey::new("mods/my_server/mod.jar");
/// assert_eq!(key.segments().collect::<Vec<_>>(), ["mods", "my_server", "mod.jar"]);
/// 
/// // Format for file backend (uses "/")
/// assert_eq!(key.to_string_with_delimiter("/"), "mods/my_server/mod.jar");
/// 
/// // Format for Redis backend (uses "::")
/// assert_eq!(key.to_string_with_delimiter("::"), "mods::my_server::mod.jar");
/// ```
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct NamespaceKey<'a> {
    key: &'a str,
}

impl<'a> NamespaceKey<'a> {
    /// Creates a new `NamespaceKey` from a string.
    ///
    /// # Arguments
    ///
    /// * `key` - The key string (e.g., "mods/my_server/mod.jar")
    ///
    /// # Returns
    ///
    /// Returns a `NamespaceKey` that references the input string.
    pub fn new(key: &'a str) -> Self {
        Self { key }
    }

    /// Returns an iterator over the segments of this namespace key.
    ///
    /// Segments are split by `/` delimiter.
    ///
    /// # Returns
    ///
    /// Returns an iterator over string slices representing each segment.
    pub fn segments(&self) -> std::str::Split<'_, char> {
        self.key.split('/')
    }

    /// Returns the segments as a vector.
    ///
    /// This is a convenience method for when you need owned segments.
    pub fn segments_vec(&self) -> Vec<&str> {
        if self.key.is_empty() {
            Vec::new()
        } else {
            self.key.split('/').collect()
        }
    }

    /// Returns the namespace portion (all segments except the last).
    ///
    /// # Returns
    ///
    /// Returns the namespace as a string slice, or empty string if no namespace.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mc_link_core::NamespaceKey;
    ///
    /// let key = NamespaceKey::new("mods/my_server/mod.jar");
    /// assert_eq!(key.namespace(), "mods/my_server");
    ///
    /// let key = NamespaceKey::new("mod.jar");
    /// assert_eq!(key.namespace(), "");
    /// ```
    pub fn namespace(&self) -> &str {
        self.key.rfind('/').map_or("", |pos| &self.key[..pos])
    }

    /// Returns the item key portion (the last segment).
    ///
    /// # Returns
    ///
    /// Returns the item key as a string slice.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mc_link_core::NamespaceKey;
    ///
    /// let key = NamespaceKey::new("mods/my_server/mod.jar");
    /// assert_eq!(key.item_key(), "mod.jar");
    ///
    /// let key = NamespaceKey::new("mod.jar");
    /// assert_eq!(key.item_key(), "mod.jar");
    /// ```
    pub fn item_key(&self) -> &str {
        self.key.rfind('/').map_or(self.key, |pos| &self.key[pos + 1..])
    }

    /// Formats this key using the specified delimiter.
    ///
    /// # Arguments
    ///
    /// * `delimiter` - The delimiter to use between segments
    ///
    /// # Returns
    ///
    /// Returns a formatted string with the specified delimiter.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mc_link_core::NamespaceKey;
    ///
    /// let key = NamespaceKey::new("mods/my_server/mod.jar");
    /// assert_eq!(key.to_string_with_delimiter("/"), "mods/my_server/mod.jar");
    /// assert_eq!(key.to_string_with_delimiter("::"), "mods::my_server::mod.jar");
    /// ```
    pub fn to_string_with_delimiter(&self, delimiter: &str) -> String {
        if delimiter == "/" {
            // Fast path for the common case
            self.key.to_string()
        } else {
            self.segments().collect::<Vec<_>>().join(delimiter)
        }
    }

    /// Returns the key as a string slice.
    ///
    /// # Returns
    ///
    /// Returns the original key string.
    pub fn as_str(&self) -> &str {
        self.key
    }

    /// Checks if this key is valid for caching.
    ///
    /// # Returns
    ///
    /// Returns `true` if the key is valid, `false` otherwise.
    ///
    /// # Validation Rules
    ///
    /// - Must not be empty
    /// - Must not contain invalid path characters (.. sequences)
    /// - Must not start or end with delimiter
    /// - Must have at least one non-empty segment
    pub fn is_valid(&self) -> bool {
        if self.key.is_empty() {
            return false;
        }
        
        if self.key.starts_with('/') || self.key.ends_with('/') {
            return false;
        }
        
        if self.key.contains("..") {
            return false;
        }
        
        // Must have at least one non-empty segment
        self.segments_vec().iter().all(|s| !s.is_empty())
    }
}

impl<'a> fmt::Display for NamespaceKey<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.key)
    }
}

impl<'a> AsRef<str> for NamespaceKey<'a> {
    fn as_ref(&self) -> &str {
        self.key
    }
}

/// An owned namespace key, similar to `PathBuf`.
///
/// This type owns the namespace key data and can be modified.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::NamespaceKeyBuf;
///
/// let mut key = NamespaceKeyBuf::new();
/// key.push("mods");
/// key.push("my_server");
/// key.push("mod.jar");
///
/// assert_eq!(key.to_string_with_delimiter("::"), "mods::my_server::mod.jar");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct NamespaceKeyBuf {
    key: String,
}

impl NamespaceKeyBuf {
    /// Creates a new empty `NamespaceKeyBuf`.
    pub fn new() -> Self {
        Self {
            key: String::new(),
        }
    }

    /// Creates a new `NamespaceKeyBuf` from a string.
    ///
    /// # Arguments
    ///
    /// * `key` - The key string to store
    ///
    /// # Returns
    ///
    /// Returns a new `NamespaceKeyBuf` containing the key.
    pub fn from_str(key: &str) -> Self {
        Self {
            key: key.to_string(),
        }
    }

    /// Adds a segment to this key.
    ///
    /// # Arguments
    ///
    /// * `segment` - The segment to add
    pub fn push(&mut self, segment: &str) {
        if !self.key.is_empty() {
            self.key.push('/');
        }
        self.key.push_str(segment);
    }

    /// Removes the last segment from this key.
    ///
    /// # Returns
    ///
    /// Returns the removed segment, or `None` if the key was empty.
    pub fn pop(&mut self) -> Option<String> {
        if let Some(pos) = self.key.rfind('/') {
            let popped = self.key[pos + 1..].to_string();
            self.key.truncate(pos);
            Some(popped)
        } else if !self.key.is_empty() {
            let popped = self.key.clone();
            self.key.clear();
            Some(popped)
        } else {
            None
        }
    }

    /// Clears all segments from this key.
    pub fn clear(&mut self) {
        self.key.clear();
    }

    /// Returns an iterator over the segments of this namespace key.
    pub fn segments(&self) -> std::str::Split<'_, char> {
        self.key.split('/')
    }

    /// Returns the segments as a vector.
    pub fn segments_vec(&self) -> Vec<&str> {
        if self.key.is_empty() {
            Vec::new()
        } else {
            self.key.split('/').collect()
        }
    }

    /// Returns the namespace portion (all segments except the last).
    pub fn namespace(&self) -> &str {
        self.key.rfind('/').map_or("", |pos| &self.key[..pos])
    }

    /// Returns the item key portion (the last segment).
    pub fn item_key(&self) -> &str {
        self.key.rfind('/').map_or(&self.key, |pos| &self.key[pos + 1..])
    }

    /// Formats this key using the specified delimiter.
    pub fn to_string_with_delimiter(&self, delimiter: &str) -> String {
        if delimiter == "/" {
            self.key.clone()
        } else {
            self.segments_vec().join(delimiter)
        }
    }

    /// Checks if this key is valid for caching.
    pub fn is_valid(&self) -> bool {
        if self.key.is_empty() {
            return false;
        }
        
        if self.key.starts_with('/') || self.key.ends_with('/') {
            return false;
        }
        
        if self.key.contains("..") {
            return false;
        }
        
        // Must have at least one non-empty segment
        self.segments_vec().iter().all(|s| !s.is_empty())
    }

    /// Converts this `NamespaceKeyBuf` into a string.
    pub fn into_string(self) -> String {
        self.key
    }

    /// Returns the key as a string slice.
    pub fn as_str(&self) -> &str {
        &self.key
    }

    /// Returns a `NamespaceKey` that borrows from this buffer.
    pub fn as_namespace_key(&self) -> NamespaceKey<'_> {
        NamespaceKey::new(&self.key)
    }
}

impl fmt::Display for NamespaceKeyBuf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.key)
    }
}

// Note: We can't implement Deref safely due to lifetime issues
// Users should use .as_namespace_key() instead

impl AsRef<str> for NamespaceKeyBuf {
    fn as_ref(&self) -> &str {
        &self.key
    }
}

impl From<&str> for NamespaceKeyBuf {
    fn from(s: &str) -> Self {
        Self::from_str(s)
    }
}

impl From<String> for NamespaceKeyBuf {
    fn from(s: String) -> Self {
        Self { key: s }
    }
}

impl<'a> From<&NamespaceKey<'a>> for NamespaceKeyBuf {
    fn from(key: &NamespaceKey<'a>) -> Self {
        Self::from_str(key.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_namespace_key_segments() {
        let key = NamespaceKey::new("mods/my_server/mod.jar");
        assert_eq!(key.segments_vec(), vec!["mods", "my_server", "mod.jar"]);
        
        let key = NamespaceKey::new("mod.jar");
        assert_eq!(key.segments_vec(), vec!["mod.jar"]);
        
        let key = NamespaceKey::new("");
        assert_eq!(key.segments_vec(), Vec::<&str>::new());
    }

    #[test]
    fn test_namespace_key_parts() {
        let key = NamespaceKey::new("mods/my_server/mod.jar");
        assert_eq!(key.namespace(), "mods/my_server");
        assert_eq!(key.item_key(), "mod.jar");
        
        let key = NamespaceKey::new("mod.jar");
        assert_eq!(key.namespace(), "");
        assert_eq!(key.item_key(), "mod.jar");

        let key = NamespaceKey::new("");
        assert_eq!(key.namespace(), "");
        assert_eq!(key.item_key(), "");
    }

    #[test]
    fn test_namespace_key_delimiter_formatting() {
        let key = NamespaceKey::new("mods/my_server/mod.jar");
        assert_eq!(key.to_string_with_delimiter("/"), "mods/my_server/mod.jar");
        assert_eq!(key.to_string_with_delimiter("::"), "mods::my_server::mod.jar");
        assert_eq!(key.to_string_with_delimiter("."), "mods.my_server.mod.jar");
    }

    #[test]
    fn test_namespace_key_validation() {
        assert!(NamespaceKey::new("mods/mod.jar").is_valid());
        assert!(NamespaceKey::new("mods/my_server/mod.jar").is_valid());
        
        assert!(!NamespaceKey::new("").is_valid());
        assert!(!NamespaceKey::new("/mods/mod.jar").is_valid());
        assert!(!NamespaceKey::new("mods/mod.jar/").is_valid());
        assert!(!NamespaceKey::new("mods/../mod.jar").is_valid());
        assert!(!NamespaceKey::new("mods//mod.jar").is_valid()); // empty segment
    }

    #[test]
    fn test_namespace_key_buf_basic() {
        let mut key = NamespaceKeyBuf::new();
        key.push("mods");
        key.push("my_server");
        key.push("mod.jar");
        
        assert_eq!(key.segments_vec(), ["mods", "my_server", "mod.jar"]);
        assert_eq!(key.namespace(), "mods/my_server");
        assert_eq!(key.item_key(), "mod.jar");
        assert_eq!(key.as_str(), "mods/my_server/mod.jar");
    }

    #[test]
    fn test_namespace_key_buf_from_str() {
        let key = NamespaceKeyBuf::from_str("mods/my_server/mod.jar");
        assert_eq!(key.segments_vec(), ["mods", "my_server", "mod.jar"]);
        
        let key = NamespaceKeyBuf::from_str("");
        assert_eq!(key.segments_vec(), Vec::<&str>::new());
    }

    #[test]
    fn test_namespace_key_buf_pop() {
        let mut key = NamespaceKeyBuf::from_str("mods/my_server/mod.jar");
        
        assert_eq!(key.pop(), Some("mod.jar".to_string()));
        assert_eq!(key.as_str(), "mods/my_server");
        
        assert_eq!(key.pop(), Some("my_server".to_string()));
        assert_eq!(key.as_str(), "mods");
        
        assert_eq!(key.pop(), Some("mods".to_string()));
        assert_eq!(key.as_str(), "");
        
        assert_eq!(key.pop(), None);
    }

    #[test]
    fn test_namespace_key_buf_delimiter_formatting() {
        let key = NamespaceKeyBuf::from_str("mods/my_server/mod.jar");
        assert_eq!(key.to_string_with_delimiter("/"), "mods/my_server/mod.jar");
        assert_eq!(key.to_string_with_delimiter("::"), "mods::my_server::mod.jar");
    }

    #[test]
    fn test_namespace_key_buf_validation() {
        let key = NamespaceKeyBuf::from_str("mods/mod.jar");
        assert!(key.is_valid());
        
        let key = NamespaceKeyBuf::from_str("");
        assert!(!key.is_valid());
        
        let mut key = NamespaceKeyBuf::new();
        key.push("");
        assert!(!key.is_valid());
    }
}