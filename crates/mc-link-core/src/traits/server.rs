use std::path::{Path, PathBuf};
use std::future::Future;
use crate::{ProgressCallback, ServerInfo};

/// Core trait for managing connections to Minecraft servers.
///
/// This trait defines the interface for connecting to and managing Minecraft servers
/// across different platforms and connection methods (local filesystem, FTP, SSH, etc.).
pub trait ServerConnector: Send + Sync {
    /// Connect to the server with the given connection details
    fn connect(&mut self) -> impl Future<Output = crate::Result<()>> + Send;

    /// Disconnect from the server
    fn disconnect(&mut self) -> impl Future<Output = crate::Result<()>> + Send;

    /// Check if currently connected to the server
    fn is_connected(&self) -> impl Future<Output = bool> + Send;

    /// Get server information (version, properties, mods, etc.)
    fn get_server_info(&self) -> impl Future<Output = crate::Result<ServerInfo>> + Send;

    /// Upload a file to the server
    fn upload_file(
        &self,
        local_path: &Path,
        remote_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> impl Future<Output = crate::Result<()>> + Send;

    /// Download a file from the server
    fn download_file(
        &self,
        remote_path: &Path,
        local_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> impl Future<Output = crate::Result<()>> + Send;

    /// List files in a remote directory
    fn list_files(&self, remote_path: &Path) -> impl Future<Output = crate::Result<Vec<PathBuf>>> + Send;

    /// Delete a file on the server
    fn delete_file(&self, remote_path: &Path) -> impl Future<Output = crate::Result<()>> + Send;

    /// Create a directory on the server
    fn create_directory(&self, remote_path: &Path) -> impl Future<Output = crate::Result<()>> + Send;

    /// Execute a server command (if supported)
    fn execute_command(&self, command: &str) -> impl Future<Output = crate::Result<String>> + Send;
}