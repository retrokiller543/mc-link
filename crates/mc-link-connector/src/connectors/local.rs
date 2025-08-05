use mc_link_config::LocalConnection;
use mc_link_core::{
    CoreError, ModInfo, ProgressCallback, Result, ServerInfo,
    ServerStatus,
};
use mc_link_core::prelude::{
    ModSource, ConnectedModSource, FileBasedModSource, SourceInfo,
    Connected, Disconnected, ConnectionState, MinecraftAddon, Mods
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::warn;

/// Connector for managing Minecraft servers on the local filesystem.
///
/// This connector allows direct file system access to manage servers running
/// on the same machine as the management tool.
pub struct LocalConnector<S: ConnectionState = Disconnected> {
    server_path: PathBuf,
    _state: std::marker::PhantomData<S>,
}

/// Type alias for disconnected local connector
pub type DisconnectedLocalConnector = LocalConnector<Disconnected>;

/// Type alias for connected local connector  
pub type ConnectedLocalConnector = LocalConnector<Connected>;

impl<S: ConnectionState> LocalConnector<S> {
    /// Get the server.properties file path
    fn properties_file(&self) -> PathBuf {
        self.server_path.join("server.properties")
    }

    /// Get the mods directory path
    fn mods_dir(&self) -> PathBuf {
        self.server_path.join("mods")
    }
}

impl LocalConnector<Disconnected> {
    /// Creates a new local connector for the specified server directory.
    ///
    /// # Arguments
    ///
    /// * `config` - Local connection configuration
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use mc_link_config::LocalConnection;
    /// use mc_link_connector::LocalConnector;
    ///
    /// let config = LocalConnection { path: "/opt/minecraft/server1".to_string() };
    /// let connector = LocalConnector::new(&config);
    /// ```
    pub fn new(config: &LocalConnection) -> Self {
        Self {
            server_path: PathBuf::from(&config.path),
            _state: std::marker::PhantomData,
        }
    }
}

impl LocalConnector<Connected> {
    /// Parse server.properties file
    async fn parse_properties(&self) -> Result<HashMap<String, String>> {
        let properties_path = self.properties_file();

        if !properties_path.exists() {
            return Ok(HashMap::new());
        }

        let content = fs::read_to_string(&properties_path).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "read server.properties".to_string(),
                reason: e.to_string(),
            }
        })?;

        let mut properties = HashMap::new();
        for line in content.lines() {
            let line = line.trim();
            if line.starts_with('#') || line.is_empty() {
                continue;
            }

            if let Some((key, value)) = line.split_once('=') {
                properties.insert(key.trim().to_string(), value.trim().to_string());
            }
        }

        Ok(properties)
    }

    /// Scan mods directory for mod files
    async fn scan_mods(&self) -> Result<Vec<ModInfo>> {
        let mods_path = self.mods_dir();

        if !mods_path.exists() {
            return Ok(Vec::new());
        }

        let mut mods = Vec::new();
        let mut entries =
            fs::read_dir(&mods_path)
                .await
                .map_err(|e| CoreError::FileOperationFailed {
                    operation: "read mods directory".to_string(),
                    reason: e.to_string(),
                })?;

        while let Some(entry) =
            entries
                .next_entry()
                .await
                .map_err(|e| CoreError::FileOperationFailed {
                    operation: "read mods directory entry".to_string(),
                    reason: e.to_string(),
                })?
        {
            let path = entry.path();
            if let Some(extension) = path.extension()
                && extension == "jar"
            {
                let _name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("unknown")
                    .to_string();

                // Try to extract mod info from the JAR file
                match ModInfo::from_jar(&path) {
                    Ok(mod_info) => mods.push(mod_info),
                    Err(e) => {
                        warn!(
                            path = %path.display(),
                            error = %e,
                            "Failed to extract mod info from JAR file"
                        );
                        // Skip files we can't parse rather than creating invalid entries
                    }
                }
            }
        }

        Ok(mods)
    }
}

// Implement ModSource for disconnected state
impl ModSource<Disconnected> for LocalConnector<Disconnected> {
    type Connected = LocalConnector<Connected>;
    type Disconnected = LocalConnector<Disconnected>;

    async fn connect(self) -> Result<Self::Connected> {
        if !self.server_path.exists() {
            return Err(CoreError::ServerNotFound {
                server_id: self.server_path.display().to_string(),
            });
        }

        if !self.server_path.is_dir() {
            return Err(CoreError::InvalidConfiguration {
                details: "Server path is not a directory".to_string(),
            });
        }

        Ok(LocalConnector {
            server_path: self.server_path,
            _state: std::marker::PhantomData,
        })
    }
}

// Implement ModSource for connected state  
impl ModSource<Connected> for LocalConnector<Connected> {
    type Connected = LocalConnector<Connected>;
    type Disconnected = LocalConnector<Disconnected>;

    async fn connect(self) -> Result<Self::Connected> {
        // Already connected
        Ok(self)
    }
}

// Implement ConnectedModSource for connected state
impl ConnectedModSource for LocalConnector<Connected> {
    async fn disconnect(self) -> Result<Self::Disconnected> {
        Ok(LocalConnector {
            server_path: self.server_path,
            _state: std::marker::PhantomData,
        })
    }

    async fn is_connected(&self) -> bool {
        true
    }

    async fn get_source_info(&self) -> Result<SourceInfo> {
        let properties = self.parse_properties().await?;
        let mods = self.scan_mods().await?;

        let server_info = ServerInfo {
            version: None,
            properties,
            mods,
            status: ServerStatus::Unknown,
            last_seen: None,
        };

        Ok(SourceInfo::from(server_info))
    }

    async fn list_addon_files<T: MinecraftAddon>(&self) -> Result<Vec<PathBuf>> {
        let addon_path = self.server_path.join(T::RELATIVE_PATH);
        
        if !addon_path.exists() {
            return Ok(Vec::new());
        }

        let mut files = Vec::new();
        let mut entries = fs::read_dir(&addon_path)
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "read addon directory".to_string(),
                reason: e.to_string(),
            })?;

        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "read directory entry".to_string(),
                reason: e.to_string(),
            })?
        {
            let path = entry.path();
            if path.is_file() && T::is_valid_file(&path) {
                files.push(path);
            }
        }

        Ok(files)
    }

}

// Implement FileBasedModSource for connected state
impl FileBasedModSource for LocalConnector<Connected> {
    async fn upload_file(
        &self,
        local_path: &Path,
        remote_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()> {
        let full_remote_path = self.server_path.join(remote_path);

        if let Some(parent) = full_remote_path.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| CoreError::FileOperationFailed {
                    operation: "create directories".to_string(),
                    reason: e.to_string(),
                })?;
        }

        let mut source = fs::File::open(&local_path)
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "open source file".to_string(),
                reason: e.to_string(),
            })?;

        let mut dest = fs::File::create(&full_remote_path).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "create destination file".to_string(),
                reason: e.to_string(),
            }
        })?;

        let total_size = source
            .metadata()
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "get file metadata".to_string(),
                reason: e.to_string(),
            })?
            .len();

        let mut buffer = vec![0u8; 8192];
        let mut bytes_copied = 0u64;

        loop {
            let bytes_read = source
                .read(&mut buffer)
                .await
                .map_err(|e| CoreError::FileOperationFailed {
                    operation: "read from source".to_string(),
                    reason: e.to_string(),
                })?;

            if bytes_read == 0 {
                break;
            }

            dest.write_all(&buffer[..bytes_read]).await.map_err(|e| {
                CoreError::FileOperationFailed {
                    operation: "write to destination".to_string(),
                    reason: e.to_string(),
                }
            })?;

            bytes_copied += bytes_read as u64;

            if let Some(ref callback) = progress {
                callback(bytes_copied, total_size);
            }
        }

        Ok(())
    }

    async fn download_file(
        &self,
        remote_path: &Path,
        local_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()> {
        let full_remote_path = self.server_path.join(remote_path);

        if let Some(parent) = local_path.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| CoreError::FileOperationFailed {
                    operation: "create local directories".to_string(),
                    reason: e.to_string(),
                })?;
        }

        let mut source = fs::File::open(&full_remote_path).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "open remote file".to_string(),
                reason: e.to_string(),
            }
        })?;

        let mut dest = fs::File::create(&local_path).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "create local file".to_string(),
                reason: e.to_string(),
            }
        })?;

        let total_size = source
            .metadata()
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "get remote file metadata".to_string(),
                reason: e.to_string(),
            })?
            .len();

        let mut buffer = vec![0u8; 8192];
        let mut bytes_copied = 0u64;

        loop {
            let bytes_read = source
                .read(&mut buffer)
                .await
                .map_err(|e| CoreError::FileOperationFailed {
                    operation: "read from remote".to_string(),
                    reason: e.to_string(),
                })?;

            if bytes_read == 0 {
                break;
            }

            dest.write_all(&buffer[..bytes_read]).await.map_err(|e| {
                CoreError::FileOperationFailed {
                    operation: "write to local".to_string(),
                    reason: e.to_string(),
                }
            })?;

            bytes_copied += bytes_read as u64;

            if let Some(ref callback) = progress {
                callback(bytes_copied, total_size);
            }
        }

        Ok(())
    }

    async fn list_files(&self, remote_path: &Path) -> Result<Vec<PathBuf>> {
        let full_path = self.server_path.join(remote_path);

        if !full_path.exists() {
            return Ok(Vec::new());
        }

        let mut files = Vec::new();
        let mut entries = fs::read_dir(&full_path)
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "read directory".to_string(),
                reason: e.to_string(),
            })?;

        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "read directory entry".to_string(),
                reason: e.to_string(),
            })?
        {
            let path = entry.path();
            if let Ok(relative_path) = path.strip_prefix(&self.server_path) {
                files.push(relative_path.to_path_buf());
            }
        }

        Ok(files)
    }

    async fn delete_file(&self, remote_path: &Path) -> Result<()> {
        let full_path = self.server_path.join(remote_path);

        if full_path.is_dir() {
            fs::remove_dir_all(&full_path).await
        } else {
            fs::remove_file(&full_path).await
        }
        .map_err(|e| CoreError::FileOperationFailed {
            operation: "delete file".to_string(),
            reason: e.to_string(),
        })?;

        Ok(())
    }

    async fn create_directory(&self, remote_path: &Path) -> Result<()> {
        let full_path = self.server_path.join(remote_path);

        fs::create_dir_all(&full_path)
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "create directory".to_string(),
                reason: e.to_string(),
            })?;

        Ok(())
    }

    async fn execute_command(&self, _command: &str) -> Result<String> {
        Err(CoreError::ServerOperationFailed {
            operation: "execute command".to_string(),
            reason: "Command execution not supported for local connector".to_string(),
        })
    }
}
