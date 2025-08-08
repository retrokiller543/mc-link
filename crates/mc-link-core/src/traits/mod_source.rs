use crate::{ProgressCallback, Result, ServerInfo};
use crate::traits::minecraft_addon::Item;
use async_trait::async_trait;
use std::path::Path;

/// Trait to allow dynamic checking for file-based capabilities.
pub trait AsFileBasedModSource {
    /// Returns `Some(&dyn FileBasedModSource)` if the underlying source is file-based.
    fn as_file_based(self: &Box<Self>) -> Option<&dyn FileBasedModSource>;
}

/// Core trait for any source of mod information (servers, APIs, local files)
/// This represents a disconnected source.
#[async_trait]
pub trait ModSource: Send + Sync {
    /// Connect to the source
    async fn connect(self: Box<Self>) -> Result<Box<dyn ConnectedModSource>>;
}

/// Operations available on connected mod sources
/// 
/// A tip for implementers: if you need a internal mutable connection, try to avoid locking to help speed up operations when run in parallel!
/// The Manager will spawn futures for each operation and try to run them concurrently so locking will block that performance gain and possibly slow down the scans.
#[async_trait]
pub trait ConnectedModSource: Send + Sync {
    /// Disconnect from the source
    async fn disconnect(self: Box<Self>) -> Result<Box<dyn ModSource>>;

    /// Check if currently connected
    async fn is_connected(&self) -> bool;

    /// Get information about this mod source
    async fn get_source_info(&self) -> Result<SourceInfo>;

    /// Try to get file-based operations if this source supports them
    fn as_file_based(&self) -> Option<&dyn FileBasedModSource>;

    /// Try to get API-based operations if this source supports them
    fn as_api_based(&self) -> Option<&dyn ApiBasedModSource>;
}

/// Operations available on file-based mod sources (traditional servers)
#[async_trait]
pub trait FileBasedModSource: ConnectedModSource {
    /// Upload a file to the source
    async fn upload_file(
        &self,
        local_path: &Path,
        remote_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()>;

    /// Download a file from the source
    async fn download_file(
        &self,
        remote_path: &Path,
        local_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()>;

    /// List items in a directory with metadata
    async fn list_items(&self, remote_path: &Path) -> Result<Vec<Item>>;

    /// Delete a file
    async fn delete_file(&self, remote_path: &Path) -> Result<()>;

    /// Create a directory
    async fn create_directory(&self, remote_path: &Path) -> Result<()>;

    /// Execute a command (if supported)
    async fn execute_command(&self, command: &str) -> Result<String>;
}

#[async_trait::async_trait]
pub trait ApiBasedModSource: ConnectedModSource {
    async fn list_mods(&self) -> Result<Vec<String>>;
    async fn get_mod(&self, mod_id: &str) -> Result<()>; // TODO: Define a proper mod type based on what both APIs support
    async fn get_mod_version(&self, mod_id: &str, version_id: &str) -> Result<()>;
    async fn download_mod_file(
        &self,
        mod_id: &str,
        version_id: &str,
        file_name: &str, // TODO: investigate if this even is needed
        local_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()>;
}

/// Information about a mod source
#[derive(Debug, Clone)]
pub struct SourceInfo {
    /// Type of source (e.g., "Local", "FTP", "CurseForge", "Modrinth")
    pub source_type: String,
    /// Display name of the source
    pub name: String,
    /// Version information if available
    pub version: Option<String>,
    /// Additional metadata
    pub metadata: std::collections::HashMap<String, String>,
}

impl From<ServerInfo> for SourceInfo {
    fn from(server_info: ServerInfo) -> Self {
        let mut metadata = std::collections::HashMap::new();
        metadata.insert("status".to_string(), format!("{:?}", server_info.status));

        // Add properties as metadata
        for (key, value) in server_info.properties {
            metadata.insert(format!("property.{}", key), value);
        }

        Self {
            source_type: "Server".to_string(),
            name: "Minecraft Server".to_string(), // Default name since ServerInfo doesn't have one
            version: server_info.version,
            metadata,
        }
    }
}
