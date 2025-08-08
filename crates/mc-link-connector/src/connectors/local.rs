use async_trait::async_trait;
use mc_link_config::LocalConnection;
use mc_link_core::prelude::{
    Connected, ConnectedModSource, ConnectionState, Disconnected, FileBasedModSource, ModSource,
    SourceInfo,
};
use mc_link_core::traits::mod_source::ApiBasedModSource;
use mc_link_core::traits::minecraft_addon::Item;
use mc_link_core::{CoreError, ModInfo, ProgressCallback, Result, ServerInfo, ServerStatus};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::warn;

/// Connector for managing Minecraft servers on the local filesystem.
pub struct LocalConnector<S: ConnectionState = Disconnected> {
    server_path: PathBuf,
    _state: PhantomData<S>,
}

impl LocalConnector {
    /// Creates a new local connector for the specified server directory.
    pub fn new(config: &LocalConnection) -> Self {
        Self {
            server_path: PathBuf::from(&config.path),
            _state: PhantomData,
        }
    }
}

#[async_trait]
impl ModSource for LocalConnector<Disconnected> {
    async fn connect(self: Box<Self>) -> Result<Box<dyn ConnectedModSource>> {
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

        Ok(Box::new(LocalConnector::<Connected> {
            server_path: self.server_path,
            _state: PhantomData,
        }))
    }
}

impl LocalConnector<Connected> {
    /// Parse server.properties file
    async fn parse_properties(&self) -> Result<HashMap<String, String>> {
        let properties_path = self.server_path.join("server.properties");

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
        let mods_path = self.server_path.join("mods");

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
                match ModInfo::from_jar(&path) {
                    Ok(mod_info) => mods.push(mod_info),
                    Err(e) => {
                        warn!(
                            path = %path.display(),
                            error = %e,
                            "Failed to extract mod info from JAR file"
                        );
                    }
                }
            }
        }

        Ok(mods)
    }
}

#[async_trait]
impl ConnectedModSource for LocalConnector<Connected> {
    async fn disconnect(self: Box<Self>) -> Result<Box<dyn ModSource>> {
        Ok(Box::new(LocalConnector::<Disconnected> {
            server_path: self.server_path,
            _state: PhantomData,
        }))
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

    fn as_file_based(&self) -> Option<&dyn FileBasedModSource> {
        Some(self)
    }

    fn as_api_based(&self) -> Option<&dyn ApiBasedModSource> {
        None
    }
}

#[async_trait]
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

        let mut source =
            fs::File::open(&local_path)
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
            let bytes_read =
                source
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

        let mut dest =
            fs::File::create(&local_path)
                .await
                .map_err(|e| CoreError::FileOperationFailed {
                    operation: "create local file".to_string(),
                    reason: e.to_string(),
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
            let bytes_read =
                source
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

    async fn list_items(&self, remote_path: &Path) -> Result<Vec<Item>> {
        let full_path = self.server_path.join(remote_path);

        if !full_path.exists() {
            return Ok(Vec::new());
        }

        let mut items = Vec::new();
        let mut entries =
            fs::read_dir(&full_path)
                .await
                .map_err(|e| CoreError::FileOperationFailed {
                    operation: "read directory".to_string(),
                    reason: e.to_string(),
                })?;

        while let Some(entry) =
            entries
                .next_entry()
                .await
                .map_err(|e| CoreError::FileOperationFailed {
                    operation: "read directory entry".to_string(),
                    reason: e.to_string(),
                })?
        {
            let path = entry.path();
            if let Ok(relative_path) = path.strip_prefix(&self.server_path) {
                let metadata = entry.metadata().await.map_err(|e| {
                    CoreError::FileOperationFailed {
                        operation: "read file metadata".to_string(),
                        reason: e.to_string(),
                    }
                })?;

                let is_directory = metadata.is_dir();
                let is_file = metadata.is_file();
                
                // Check if file is hidden (starts with '.' on Unix-like systems)
                let hidden = entry.file_name()
                    .to_str()
                    .map(|name| name.starts_with('.'))
                    .unwrap_or(false);

                items.push(Item::new(relative_path.to_path_buf(), hidden, is_directory, is_file));
            }
        }

        Ok(items)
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
