use async_trait::async_trait;
use mc_link_config::FtpConnection;
use mc_link_core::prelude::{
    Connected, ConnectedModSource, ConnectionState, Disconnected, FileBasedModSource, ModSource,
    SourceInfo,
};
use mc_link_core::traits::PathExt;
use mc_link_core::traits::mod_source::ApiBasedModSource;
use mc_link_core::{CoreError, ProgressCallback, Result};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use suppaftp::AsyncFtpStream;
use suppaftp::list::File;
use tokio::io::AsyncReadExt;
use tokio::sync::Mutex;
use tracing::debug;
use mc_link_core::traits::minecraft_addon::Item;

/// FTP connector for managing Minecraft servers over FTP protocol.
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
    /// Phantom data for connection state
    _state: PhantomData<S>,
}

impl FtpConnector {
    /// Creates a new FTP connector with the specified connection details.
    pub fn new(config: &FtpConnection) -> Self {
        Self {
            host: config.host.clone(),
            port: config.port,
            username: config.username.clone(),
            password: config.password.clone().unwrap_or_default(),
            base_path: PathBuf::from(&config.base_path),
            ftp_stream: Arc::new(Mutex::new(None)),
            _state: PhantomData,
        }
    }
}

#[async_trait]
impl ModSource for FtpConnector<Disconnected> {
    async fn connect(self: Box<Self>) -> Result<Box<dyn ConnectedModSource>> {
        // Connect to FTP server
        let mut ftp_stream_instance =
            AsyncFtpStream::connect(format!("{}:{}", self.host, self.port))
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

        // Create connected version with the stream
        *self.ftp_stream.lock().await = Some(ftp_stream_instance);

        Ok(Box::new(FtpConnector::<Connected> {
            host: self.host,
            port: self.port,
            username: self.username,
            password: self.password,
            base_path: self.base_path,
            ftp_stream: self.ftp_stream,
            _state: PhantomData,
        }))
    }
}

#[async_trait]
impl ConnectedModSource for FtpConnector<Connected> {
    async fn disconnect(self: Box<Self>) -> Result<Box<dyn ModSource>> {
        if let Some(mut stream) = self.ftp_stream.lock().await.take() {
            let _ = stream.quit().await;
        }

        Ok(Box::new(FtpConnector::<Disconnected> {
            host: self.host,
            port: self.port,
            username: self.username,
            password: self.password,
            base_path: self.base_path,
            ftp_stream: Arc::new(Mutex::new(None)),
            _state: PhantomData,
        }))
    }

    async fn is_connected(&self) -> bool {
        self.ftp_stream.lock().await.is_some()
    }

    async fn get_source_info(&self) -> Result<SourceInfo> {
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

    fn as_file_based(&self) -> Option<&dyn FileBasedModSource> {
        Some(self)
    }

    fn as_api_based(&self) -> Option<&dyn ApiBasedModSource> {
        None
    }
}

impl FtpConnector<Connected> {
    /// Helper method to get the FTP stream, returning an error if not connected
    async fn get_ftp_stream(&self) -> Result<tokio::sync::MutexGuard<'_, Option<AsyncFtpStream>>> {
        let guard = self.ftp_stream.lock().await;
        if guard.is_none() {
            return Err(CoreError::ConnectionFailed {
                message: "FTP stream is not initialized".to_string(),
            });
        }
        Ok(guard)
    }
}

#[async_trait]
impl FileBasedModSource for FtpConnector<Connected> {
    async fn upload_file(
        &self,
        local_path: &Path,
        remote_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()> {
        // Read local file
        let mut file = tokio::fs::File::open(&local_path).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "open local file".to_string(),
                reason: e.to_string(),
            }
        })?;

        let mut buffer = Vec::new();
        file.read_to_end(&mut buffer)
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "read local file".to_string(),
                reason: e.to_string(),
            })?;

        let total_size = buffer.len() as u64;

        // Upload file
        let mut ftp_guard = self.get_ftp_stream().await?;
        let stream = ftp_guard.as_mut().unwrap(); // Safe because get_ftp_stream checks

        // Create parent directories if needed
        if let Some(parent) = remote_path.parent() {
            let parent_str = parent.to_slash_lossy();
            if !parent_str.is_empty() && parent_str != "." {
                let _ = stream.mkdir(&parent_str).await;
            }
        }

        // Upload the file using put_file with a byte slice
        let mut buffer_slice = buffer.as_slice();
        stream
            .put_file(&remote_path.to_slash_lossy(), &mut buffer_slice)
            .await
            .map_err(|e| CoreError::NetworkError {
                message: format!("Failed to upload file: {e}"),
            })?;

        if let Some(callback) = progress {
            callback(total_size, total_size);
        }

        Ok(())
    }

    async fn download_file(
        &self,
        remote_path: &Path,
        local_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()> {
        // Create parent directories for local file if needed
        if let Some(parent) = local_path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|e| {
                CoreError::FileOperationFailed {
                    operation: "create local directories".to_string(),
                    reason: e.to_string(),
                }
            })?;
        }

        // Download file
        let mut ftp_guard = self.get_ftp_stream().await?;
        let stream = ftp_guard.as_mut().unwrap(); // Safe because get_ftp_stream checks

        // Use retr method with proper callback to download to a buffer
        let buffer = stream
            .retr(&remote_path.to_slash_lossy(), |mut data_stream| {
                Box::pin(async move {
                    use futures_lite::io::AsyncReadExt;
                    let mut buffer = Vec::new();
                    match data_stream.read_to_end(&mut buffer).await {
                        Ok(_) => Ok((buffer, data_stream)),
                        Err(e) => Err(suppaftp::FtpError::ConnectionError(e)),
                    }
                })
            })
            .await
            .map_err(|e| CoreError::NetworkError {
                message: format!("Failed to download file: {e}"),
            })?;

        let total_size = buffer.len() as u64;

        // Write to local file
        tokio::fs::write(&local_path, &buffer).await.map_err(|e| {
            CoreError::FileOperationFailed {
                operation: "write local file".to_string(),
                reason: e.to_string(),
            }
        })?;

        if let Some(callback) = progress {
            callback(total_size, total_size);
        }

        Ok(())
    }

    async fn list_items(&self, remote_path: &Path) -> Result<Vec<Item>> {
        let mut ftp_guard = self.get_ftp_stream().await?;
        let stream = ftp_guard.as_mut().unwrap(); // Safe because get_ftp_stream checks

        let entries = stream
            .list(Some(&remote_path.to_slash_lossy()))
            .await
            .map_err(|e| CoreError::NetworkError {
                message: format!("Failed to list directory: {e}"),
            })?;

        let items: Vec<Item> = entries
            .iter()
            .filter_map(|entry| {
                if let Ok(file) = File::try_from(entry.as_str()) {
                    let item_path = remote_path.join(file.name());
                    let is_directory = file.is_directory();
                    let is_file = !is_directory;
                    
                    // FTP doesn't provide hidden file info directly, so we check if filename starts with '.'
                    let hidden = file.name().starts_with('.');
                    
                    debug!(
                        "Listed FTP item: {} (dir: {}, file: {}, hidden: {})", 
                        item_path.display(), is_directory, is_file, hidden
                    );
                    
                    Some(Item::new(item_path, hidden, is_directory, is_file))
                } else {
                    debug!("Failed to parse FTP entry: {}", entry);
                    None
                }
            })
            .collect();

        Ok(items)
    }

    async fn delete_file(&self, remote_path: &Path) -> Result<()> {
        let mut ftp_guard = self.get_ftp_stream().await?;
        let stream = ftp_guard.as_mut().unwrap(); // Safe because get_ftp_stream checks

        // Try to delete as file first, then as directory
        let path_str = remote_path.to_slash_lossy();
        match stream.rm(&path_str).await {
            Ok(_) => Ok(()),
            Err(_) => {
                // Try as directory
                stream
                    .rmdir(&path_str)
                    .await
                    .map_err(|e| CoreError::FileOperationFailed {
                        operation: "delete file/directory".to_string(),
                        reason: format!("Failed to delete: {e}"),
                    })
            }
        }
    }

    async fn create_directory(&self, remote_path: &Path) -> Result<()> {
        let mut ftp_guard = self.get_ftp_stream().await?;
        let stream = ftp_guard.as_mut().unwrap(); // Safe because get_ftp_stream checks

        let path_str = remote_path.to_slash_lossy();
        stream
            .mkdir(&path_str)
            .await
            .map_err(|e| CoreError::FileOperationFailed {
                operation: "create directory".to_string(),
                reason: format!("Failed to create directory: {e}"),
            })?;

        Ok(())
    }

    async fn execute_command(&self, _command: &str) -> Result<String> {
        Err(CoreError::ServerOperationFailed {
            operation: "execute command".to_string(),
            reason: "Command execution not supported for FTP connector".to_string(),
        })
    }
}
