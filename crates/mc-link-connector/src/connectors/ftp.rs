use mc_link_config::FtpConnection;
use mc_link_core::traits::PathExt;
use mc_link_core::{CoreError, ProgressCallback, Result};
use mc_link_core::prelude::{
    ModSource, ConnectedModSource, FileBasedModSource, SourceInfo,
    Connected, Disconnected, ConnectionState, MinecraftAddon
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use suppaftp::AsyncFtpStream;
use suppaftp::list::File;
use tokio::sync::Mutex;
use tokio::io::{AsyncWriteExt, AsyncReadExt};

/// FTP connector for managing Minecraft servers over FTP protocol.
///
/// This connector provides file system access to manage servers via FTP,
/// supporting standard FTP operations without encryption.
pub struct FtpConnector<S: ConnectionState = Disconnected> {
    /// FTP server hostname
    host: String,
    /// FTP server port
    port: u16,
    /// Username for authentication
    username: String,
    /// Password for authentication
    password: String,
    /// Base path on the FTP server
    base_path: PathBuf,
    /// FTP connection stream wrapped in Arc<Mutex> for shared access
    ftp_stream: Arc<Mutex<Option<AsyncFtpStream>>>,
    /// Whether we're currently connected (for backward compatibility)
    connected: Arc<Mutex<bool>>,
    /// Connection state marker
    _state: std::marker::PhantomData<S>,
}

/// Type alias for disconnected FTP connector
pub type DisconnectedFtpConnector = FtpConnector<Disconnected>;

/// Type alias for connected FTP connector  
pub type ConnectedFtpConnector = FtpConnector<Connected>;

impl FtpConnector {
    /// Creates a new FTP connector with the specified connection details.
    ///
    /// # Arguments
    ///
    /// * `config` - FTP connection configuration
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use mc_link_config::FtpConnection;
    /// use mc_link_connector::FtpConnector;
    ///
    /// let config = FtpConnection {
    ///     host: "ftp.example.com".to_string(),
    ///     port: 21,
    ///     username: "username".to_string(),
    ///     password: Some("password".to_string()),
    ///     base_path: "/minecraft/server1".to_string(),
    ///     passive_mode: true,
    /// };
    /// let connector = FtpConnector::new(&config);
    /// ```
    pub fn new(config: &FtpConnection) -> FtpConnector<Disconnected> {
        FtpConnector {
            host: config.host.clone(),
            port: config.port,
            username: config.username.clone(),
            password: config.password.clone().unwrap_or_default(),
            base_path: PathBuf::from(&config.base_path),
            ftp_stream: Arc::new(Mutex::new(None)),
            connected: Arc::new(Mutex::new(false)),
            _state: std::marker::PhantomData,
        }
    }
}

impl FtpConnector<Disconnected> {
    /// Connect to the FTP server and return a connected instance
    #[tracing::instrument(skip(self), fields(host = %self.host, port = %self.port, username = %self.username, base_path = %self.base_path.to_slash_lossy()))]
    pub async fn connect_impl(self) -> Result<FtpConnector<Connected>> {
        // Connect to FTP server
        let mut ftp_stream_instance = AsyncFtpStream::connect(format!("{}:{}", self.host, self.port))
            .await
            .map_err(|e| CoreError::ConnectionFailed {
                message: format!("Failed to connect to FTP server: {e}"),
            })?;

        // Login with credentials
        ftp_stream_instance
            .login(&self.username, &self.password)
            .await
            .map_err(|e| CoreError::AuthenticationFailed {
                reason: format!("FTP login failed: {e}"),
            })?;

        // Set binary mode for file transfers
        ftp_stream_instance
            .transfer_type(suppaftp::types::FileType::Binary)
            .await
            .map_err(|e| CoreError::NetworkError {
                message: format!("Failed to set binary mode: {e}"),
            })?;

        // Try to change to base directory to verify it exists
        let base_str = self.base_path.to_slash_lossy();
        ftp_stream_instance
            .cwd(&base_str)
            .await
            .map_err(|_e| CoreError::ServerNotFound {
                server_id: base_str.to_string(),
            })?;

        // Set the stream and connected status
        *self.ftp_stream.lock().await = Some(ftp_stream_instance);
        *self.connected.lock().await = true;

        Ok(FtpConnector {
            host: self.host,
            port: self.port,
            username: self.username,
            password: self.password,
            base_path: self.base_path,
            ftp_stream: self.ftp_stream,
            connected: self.connected,
            _state: std::marker::PhantomData,
        })
    }
}

impl FtpConnector<Connected> {
    /// Disconnect from the FTP server and return a disconnected instance
    pub async fn disconnect_impl(self) -> Result<FtpConnector<Disconnected>> {
        // Disconnect the FTP stream
        {
            let mut stream_guard = self.ftp_stream.lock().await;
            if let Some(mut ftp_stream) = stream_guard.take() {
                let _ = ftp_stream.quit().await;
            }
        }
        
        // Update connected status
        *self.connected.lock().await = false;

        Ok(FtpConnector {
            host: self.host,
            port: self.port,
            username: self.username,
            password: self.password,
            base_path: self.base_path,
            ftp_stream: self.ftp_stream,
            connected: self.connected,
            _state: std::marker::PhantomData,
        })
    }
    
    pub async fn is_connected_impl(&self) -> bool {
        *self.connected.lock().await
    }
    
    pub async fn list_files_impl(&self, remote_path: &Path) -> Result<Vec<PathBuf>> {
        let mut stream_guard = self.ftp_stream.lock().await;
        let ftp_stream = stream_guard.as_mut().ok_or_else(|| CoreError::ServerOperationFailed {
            operation: "list files".to_string(),
            reason: "Not connected to FTP server".to_string(),
        })?;

        let path_str = self.base_path.join(remote_path).to_slash_lossy();
        
        let files = ftp_stream
            .list(Some(&path_str))
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "list files".to_string(),
                reason: e.to_string(),
            })?;

        let mut paths = Vec::new();
        for file in files {
            if let Ok(file_info) = file.parse::<File>() {
                paths.push(PathBuf::from(file_info.name()));
            }
        }

        Ok(paths)
    }

    pub async fn upload_file_impl(&self, local_path: &Path, remote_path: &Path, progress: Option<ProgressCallback>) -> Result<()> {
        let mut stream_guard = self.ftp_stream.lock().await;
        let ftp_stream = stream_guard.as_mut().ok_or_else(|| CoreError::ServerOperationFailed {
            operation: "upload file".to_string(),
            reason: "Not connected to FTP server".to_string(),
        })?;

        let full_remote_path = self.base_path.join(remote_path);
        let remote_path_str = full_remote_path.to_slash_lossy();

        // Read local file
        let file_data = tokio::fs::read(local_path).await.map_err(|e| CoreError::FileOperationFailed {
            operation: "read local file".to_string(),
            reason: e.to_string(),
        })?;

        // Upload file
        ftp_stream.put_file(&remote_path_str, &mut file_data.as_slice()).await.map_err(|e| CoreError::FileOperationFailed {
            operation: "upload file".to_string(),
            reason: e.to_string(),
        })?;

        // Report progress if callback provided
        if let Some(callback) = progress {
            callback(file_data.len() as u64, file_data.len() as u64);
        }

        Ok(())
    }

    pub async fn download_file_impl(&self, remote_path: &Path, local_path: &Path, progress: Option<ProgressCallback>) -> Result<()> {
        let mut stream_guard = self.ftp_stream.lock().await;
        let ftp_stream = stream_guard.as_mut().ok_or_else(|| CoreError::ServerOperationFailed {
            operation: "download file".to_string(),
            reason: "Not connected to FTP server".to_string(),
        })?;

        let full_remote_path = self.base_path.join(remote_path);
        let remote_path_str = full_remote_path.to_slash_lossy();

        // Download file
        let mut file_data = Vec::new();
        ftp_stream.retr(&remote_path_str, |stream| async move {
            let mut reader = stream;
            reader.read_to_end(&mut file_data).await
        }).await.map_err(|e| CoreError::FileOperationFailed {
            operation: "download file".to_string(),
            reason: e.to_string(),
        })?;

        // Create parent directories if needed
        if let Some(parent) = local_path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|e| CoreError::FileOperationFailed {
                operation: "create local directories".to_string(),
                reason: e.to_string(),
            })?;
        }

        // Write to local file
        tokio::fs::write(local_path, &file_data).await.map_err(|e| CoreError::FileOperationFailed {
            operation: "write local file".to_string(),
            reason: e.to_string(),
        })?;

        // Report progress if callback provided
        if let Some(callback) = progress {
            callback(file_data.len() as u64, file_data.len() as u64);
        }

        Ok(())
    }

    pub async fn delete_file_impl(&self, remote_path: &Path) -> Result<()> {
        let mut stream_guard = self.ftp_stream.lock().await;
        let ftp_stream = stream_guard.as_mut().ok_or_else(|| CoreError::ServerOperationFailed {
            operation: "delete file".to_string(),
            reason: "Not connected to FTP server".to_string(),
        })?;

        let full_remote_path = self.base_path.join(remote_path);
        let remote_path_str = full_remote_path.to_slash_lossy();

        ftp_stream.rm(&remote_path_str).await.map_err(|e| CoreError::FileOperationFailed {
            operation: "delete file".to_string(),
            reason: e.to_string(),
        })?;

        Ok(())
    }

    pub async fn create_directory_impl(&self, remote_path: &Path) -> Result<()> {
        let mut stream_guard = self.ftp_stream.lock().await;
        let ftp_stream = stream_guard.as_mut().ok_or_else(|| CoreError::ServerOperationFailed {
            operation: "create directory".to_string(),
            reason: "Not connected to FTP server".to_string(),
        })?;

        let full_remote_path = self.base_path.join(remote_path);
        let remote_path_str = full_remote_path.to_slash_lossy();

        ftp_stream.mkdir(&remote_path_str).await.map_err(|e| CoreError::FileOperationFailed {
            operation: "create directory".to_string(),
            reason: e.to_string(),
        })?;

        Ok(())
    }

    pub async fn execute_command_impl(&self, _command: &str) -> Result<String> {
        Err(CoreError::ServerOperationFailed {
            operation: "execute command".to_string(),
            reason: "Command execution not supported for FTP connector".to_string(),
        })
    }
}

// Implement ModSource for disconnected state
impl ModSource<Disconnected> for FtpConnector<Disconnected> {
    type Connected = FtpConnector<Connected>;
    type Disconnected = FtpConnector<Disconnected>;

    async fn connect(self) -> Result<Self::Connected> {
        self.connect_impl().await
    }
}

// Implement ModSource for connected state  
impl ModSource<Connected> for FtpConnector<Connected> {
    type Connected = FtpConnector<Connected>;
    type Disconnected = FtpConnector<Disconnected>;

    async fn connect(self) -> Result<Self::Connected> {
        // Already connected
        Ok(self)
    }
}

// Implement ConnectedModSource for connected state
impl ConnectedModSource for FtpConnector<Connected> {
    async fn disconnect(self) -> Result<Self::Disconnected> {
        self.disconnect_impl().await
    }

    async fn is_connected(&self) -> bool {
        self.is_connected_impl().await
    }

    async fn get_source_info(&self) -> Result<SourceInfo> {
        // For now, return basic info - can be enhanced later
        let mut metadata = std::collections::HashMap::new();
        metadata.insert("host".to_string(), self.host.clone());
        metadata.insert("port".to_string(), self.port.to_string());
        metadata.insert("base_path".to_string(), self.base_path.to_slash_lossy());

        Ok(SourceInfo {
            source_type: "FTP".to_string(),
            name: format!("FTP Server ({})", self.host),
            version: None,
            metadata,
        })
    }

    async fn list_addon_files<T: MinecraftAddon>(&self) -> Result<Vec<PathBuf>> {
        let addon_path = Path::new(T::RELATIVE_PATH);
        let files = self.list_files_impl(addon_path).await?;
        
        // Filter to only return files that match the addon type
        let filtered_files: Vec<PathBuf> = files
            .into_iter()
            .filter(|path| T::is_valid_file(path))
            .collect();
            
        Ok(filtered_files)
    }

}

// Implement FileBasedModSource for connected state
impl FileBasedModSource for FtpConnector<Connected> {
    async fn upload_file(
        &self,
        local_path: &Path,
        remote_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()> {
        self.upload_file_impl(local_path, remote_path, progress).await
    }

    async fn download_file(
        &self,
        remote_path: &Path,
        local_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()> {
        self.download_file_impl(remote_path, local_path, progress).await
    }

    async fn list_files(&self, remote_path: &Path) -> Result<Vec<PathBuf>> {
        self.list_files_impl(remote_path).await
    }

    async fn delete_file(&self, remote_path: &Path) -> Result<()> {
        self.delete_file_impl(remote_path).await
    }

    async fn create_directory(&self, remote_path: &Path) -> Result<()> {
        self.create_directory_impl(remote_path).await
    }

    async fn execute_command(&self, command: &str) -> Result<String> {
        self.execute_command_impl(command).await
    }
}
