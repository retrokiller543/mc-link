use std::path::{Path, PathBuf};
use std::future::Future;
use crate::{ProgressCallback, ServerInfo, ModInfo};
use super::connection_state::{ConnectionState, Disconnected, Connected};

/// Core trait for any source of mod information (servers, APIs, local files)
///
/// This trait unifies access to mod information from different sources:
/// - Traditional servers (FTP, local, SSH)
/// - API sources (CurseForge, Modrinth modpacks)
/// - Local modpack files (manifest files, zip files)
pub trait ModSource<S: ConnectionState = Disconnected>: Send + Sync {
    /// The type this becomes when connected
    type Connected: ModSource<Connected>;
    /// The type this becomes when disconnected  
    type Disconnected: ModSource<Disconnected>;

    /// Connect to the source
    fn connect(self) -> impl Future<Output = crate::Result<Self::Connected>> + Send;
}

/// Operations available on connected mod sources
pub trait ConnectedModSource: ModSource<Connected> {
    /// Disconnect from the source
    fn disconnect(self) -> impl Future<Output = crate::Result<Self::Disconnected>> + Send;

    /// Check if currently connected
    fn is_connected(&self) -> impl Future<Output = bool> + Send;

    /// Get information about this mod source
    fn get_source_info(&self) -> impl Future<Output = crate::Result<SourceInfo>> + Send;

    /// List files in an addon directory (e.g., mods, resourcepacks)
    fn list_addon_files<T: super::minecraft_addon::MinecraftAddon>(&self) -> impl Future<Output = crate::Result<Vec<PathBuf>>> + Send;
}

/// Operations available on file-based mod sources (traditional servers)
pub trait FileBasedModSource: ConnectedModSource {
    /// Upload a file to the source
    fn upload_file(
        &self,
        local_path: &Path,
        remote_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> impl Future<Output = crate::Result<()>> + Send;

    /// Download a file from the source
    fn download_file(
        &self,
        remote_path: &Path,
        local_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> impl Future<Output = crate::Result<()>> + Send;

    /// List files in a directory
    fn list_files(&self, remote_path: &Path) -> impl Future<Output = crate::Result<Vec<PathBuf>>> + Send;

    /// Delete a file
    fn delete_file(&self, remote_path: &Path) -> impl Future<Output = crate::Result<()>> + Send;

    /// Create a directory
    fn create_directory(&self, remote_path: &Path) -> impl Future<Output = crate::Result<()>> + Send;

    /// Execute a command (if supported)
    fn execute_command(&self, command: &str) -> impl Future<Output = crate::Result<String>> + Send;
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