use async_trait::async_trait;
use deadpool::{managed, Runtime};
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
use tracing::{debug, warn, trace};
use mc_link_core::traits::minecraft_addon::Item;

/// FTP connection pool manager
pub struct FtpManager {
    config: Arc<FtpConnection>,
}

impl managed::Manager for FtpManager {
    type Type = AsyncFtpStream;
    type Error = suppaftp::FtpError;

    async fn create(&self) -> std::result::Result<Self::Type, Self::Error> {
        let mut stream = AsyncFtpStream::connect(format!("{}:{}", self.config.host, self.config.port)).await?;
        stream.login(&self.config.username, &self.config.password.as_ref().unwrap_or(&String::new())).await?;
        stream.transfer_type(suppaftp::types::FileType::Binary).await?;
        
        let base_str = PathBuf::from(&self.config.base_path).to_slash_lossy();
        stream.cwd(&base_str).await?;
        
        Ok(stream)
    }

    async fn recycle(&self, connection: &mut Self::Type, _metrics: &managed::Metrics) -> managed::RecycleResult<Self::Error> {
        match connection.noop().await {
            Ok(_) => Ok(()),
            Err(e) => {
                debug!("FTP connection recycle failed: {}", e);
                Err(managed::RecycleError::from(e))
            }
        }
    }
}

/// FTP connector for managing Minecraft servers over FTP protocol.
pub struct FtpConnector<S: ConnectionState = Disconnected> {
    /// Arc to FTP configuration
    config: Arc<FtpConnection>,
    /// Connection pool for FTP streams
    pool: Option<Arc<managed::Pool<FtpManager>>>,
    /// Phantom data for connection state
    _state: PhantomData<S>,
}

impl FtpConnector {
    /// Creates a new FTP connector with the specified connection details.
    pub fn new(config: &FtpConnection) -> Self {
        trace!(config = ?config, "Creating new FTP connector");
        
        Self {
            config: Arc::new(config.clone()),
            pool: None,
            _state: PhantomData,
        }
    }
}

#[async_trait]
impl ModSource for FtpConnector<Disconnected> {
    async fn connect(self: Box<Self>) -> Result<Box<dyn ConnectedModSource>> {
        // Create connection pool with configured settings
        let manager = FtpManager {
            config: self.config.clone(),
        };
        
        let pool = managed::Pool::builder(manager)
            .max_size(self.config.pool_max_size.max(1) as usize) // Ensure at least 1 connection
            .wait_timeout(Some(std::time::Duration::from_secs(self.config.pool_timeout_seconds)))
            .runtime(Runtime::Tokio1)
            .build()
            .map_err(|e| CoreError::ConnectionFailed {
                message: format!("Failed to create connection pool: {e}"),
            })?;

        // Test connection by getting one from pool
        let _conn = pool.get().await.map_err(|e| CoreError::ConnectionFailed {
            message: format!("Failed to connect to FTP server: {e}"),
        })?;

        Ok(Box::new(FtpConnector::<Connected> {
            config: self.config,
            pool: Some(Arc::new(pool)),
            _state: PhantomData,
        }))
    }
}

#[async_trait]
impl ConnectedModSource for FtpConnector<Connected> {
    async fn disconnect(self: Box<Self>) -> Result<Box<dyn ModSource>> {
        // Pool will be dropped and connections will be closed automatically
        Ok(Box::new(FtpConnector::<Disconnected> {
            config: self.config,
            pool: None,
            _state: PhantomData,
        }))
    }

    async fn is_connected(&self) -> bool {
        self.pool.is_some()
    }

    async fn get_source_info(&self) -> Result<SourceInfo> {
        let mut metadata = std::collections::HashMap::new();
        metadata.insert("host".to_string(), self.config.host.clone());
        metadata.insert("port".to_string(), self.config.port.to_string());
        metadata.insert("base_path".to_string(), self.config.base_path.clone());

        Ok(SourceInfo {
            source_type: "FTP".to_string(),
            name: format!("FTP Server ({})", self.config.host),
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
    /// Helper method to get an FTP connection from the pool
    async fn get_connection(&self) -> Result<deadpool::managed::Object<FtpManager>> {
        let pool = self.pool.as_ref().ok_or_else(|| CoreError::ConnectionFailed {
            message: "Connection pool not initialized".to_string(),
        })?;
        
        let status = pool.status();
        trace!(
            "FTP pool status: size={}, available={}, waiting={}",
            status.size,
            status.available,
            status.waiting
        );
        
        // Add timeout warning for debugging deadlock issues
        let start_time = std::time::Instant::now();
        let conn_result = pool.get().await;
        let elapsed = start_time.elapsed();
        
        if elapsed > std::time::Duration::from_secs(5) {
            warn!(
                "FTP connection acquisition took {:.2}s (pool size: {}, available: {})",
                elapsed.as_secs_f64(),
                status.size,
                status.available
            );
        }
        
        conn_result.map_err(|e| {
            let pool_status = pool.status();
            CoreError::ConnectionFailed {
                message: format!(
                    "Failed to get connection from pool after {:.2}s: {} (pool size: {}, available: {}, waiting: {})",
                    elapsed.as_secs_f64(),
                    e,
                    pool_status.size,
                    pool_status.available,
                    pool_status.waiting
                ),
            }
        })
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

        // Get connection from pool with explicit scope
        {
            let mut conn = self.get_connection().await?;
            
            trace!("Starting upload of {} to {}", local_path.display(), remote_path.display());

            // Create parent directories if needed
            if let Some(parent) = remote_path.parent() {
                let parent_str = parent.to_slash_lossy();
                if !parent_str.is_empty() && parent_str != "." {
                    let _ = conn.mkdir(&parent_str).await;
                }
            }

            // Upload the file using put_file with a byte slice
            let mut buffer_slice = buffer.as_slice();
            conn
                .put_file(&remote_path.to_slash_lossy(), &mut buffer_slice)
                .await
                .map_err(|e| {
                    warn!("FTP upload failed for {}: {}", remote_path.display(), e);
                    CoreError::NetworkError {
                        message: format!("Failed to upload file {}: {}", remote_path.display(), e),
                    }
                })?;
            
            trace!("Successfully uploaded {} ({} bytes)", remote_path.display(), total_size);
            // Connection is automatically dropped here and returned to pool
        }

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

        // Get connection from pool with explicit scope to ensure it's dropped
        let buffer = {
            let mut conn = self.get_connection().await?;
            
            trace!("Starting download of {}", remote_path.display());
            
            // Use retr method with proper callback to download to a buffer
            let download_result = conn
                .retr(&remote_path.to_slash_lossy(), |mut data_stream| {
                    Box::pin(async move {
                        use futures_lite::io::AsyncReadExt;
                        let mut buffer = Vec::new();
                        match data_stream.read_to_end(&mut buffer).await {
                            Ok(_) => {
                                trace!("Successfully read {} bytes from data stream", buffer.len());
                                Ok((buffer, data_stream))
                            },
                            Err(e) => {
                                warn!("Failed to read from FTP data stream: {}", e);
                                Err(suppaftp::FtpError::ConnectionError(e))
                            }
                        }
                    })
                })
                .await;

            match download_result {
                Ok(buf) => {
                    trace!("Download completed for {}, {} bytes", remote_path.display(), buf.len());
                    buf
                },
                Err(e) => {
                    warn!("FTP download failed for {}: {}", remote_path.display(), e);
                    return Err(CoreError::NetworkError {
                        message: format!("Failed to download file {}: {}", remote_path.display(), e),
                    });
                }
            }
            // Connection is automatically dropped here and returned to pool
        };

        let total_size = buffer.len() as u64;
        trace!("Writing {} bytes to {}", total_size, local_path.display());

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

        trace!("Successfully downloaded {} ({} bytes)", remote_path.display(), total_size);
        Ok(())
    }

    async fn list_items(&self, remote_path: &Path) -> Result<Vec<Item>> {
        let items = {
            let mut conn = self.get_connection().await?;
            
            trace!("Listing directory: {}", remote_path.display());

            let entries = conn
                .list(Some(&remote_path.to_slash_lossy()))
                .await
                .map_err(|e| {
                    warn!("FTP list failed for {}: {}", remote_path.display(), e);
                    CoreError::NetworkError {
                        message: format!("Failed to list directory {}: {}", remote_path.display(), e),
                    }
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

            trace!("Listed {} items in {}", items.len(), remote_path.display());
            items
            // Connection is automatically dropped here and returned to pool
        };

        Ok(items)
    }

    async fn delete_file(&self, remote_path: &Path) -> Result<()> {
        let mut conn = self.get_connection().await?;
        
        trace!("Deleting: {}", remote_path.display());

        // Try to delete as file first, then as directory
        let path_str = remote_path.to_slash_lossy();
        let result = match conn.rm(&path_str).await {
            Ok(_) => {
                trace!("Successfully deleted file: {}", remote_path.display());
                Ok(())
            },
            Err(_) => {
                // Try as directory
                conn
                    .rmdir(&path_str)
                    .await
                    .map_err(|e| {
                        warn!("Failed to delete {}: {}", remote_path.display(), e);
                        CoreError::FileOperationFailed {
                            operation: "delete file/directory".to_string(),
                            reason: format!("Failed to delete {}: {}", remote_path.display(), e),
                        }
                    })
                    .map(|_| trace!("Successfully deleted directory: {}", remote_path.display()))
            }
        };
        
        result
    }

    async fn create_directory(&self, remote_path: &Path) -> Result<()> {
        let mut conn = self.get_connection().await?;
        
        trace!("Creating directory: {}", remote_path.display());

        let path_str = remote_path.to_slash_lossy();
        conn
            .mkdir(&path_str)
            .await
            .map_err(|e| {
                warn!("Failed to create directory {}: {}", remote_path.display(), e);
                CoreError::FileOperationFailed {
                    operation: "create directory".to_string(),
                    reason: format!("Failed to create directory {}: {}", remote_path.display(), e),
                }
            })
            .map(|_| trace!("Successfully created directory: {}", remote_path.display()))
    }

    async fn execute_command(&self, _command: &str) -> Result<String> {
        Err(CoreError::ServerOperationFailed {
            operation: "execute command".to_string(),
            reason: "Command execution not supported for FTP connector".to_string(),
        })
    }
}
