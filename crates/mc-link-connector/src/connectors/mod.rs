pub mod ftp;
pub mod local;

pub use ftp::*;
pub use local::*;
use mc_link_core::{ProgressCallback, Result, ServerConnector, ServerInfo};
use std::path::{Path, PathBuf};

pub enum Connector {
    Local(LocalConnector),
    Ftp(FtpConnector),
}

impl Connector {
    pub fn connection_type(&self) -> &'static str {
        match self {
            Connector::Local(_) => "Local",
            Connector::Ftp(_) => "FTP",
        }
    }
}

impl From<LocalConnector> for Connector {
    fn from(connector: LocalConnector) -> Self {
        Connector::Local(connector)
    }
}

impl From<FtpConnector> for Connector {
    fn from(connector: FtpConnector) -> Self {
        Connector::Ftp(connector)
    }
}

impl ServerConnector for Connector {
    async fn connect(&mut self) -> Result<()> {
        match self {
            Connector::Local(connector) => connector.connect().await,
            Connector::Ftp(connector) => connector.connect().await,
        }
    }

    async fn disconnect(&mut self) -> Result<()> {
        match self {
            Connector::Local(connector) => connector.disconnect().await,
            Connector::Ftp(connector) => connector.disconnect().await,
        }
    }

    async fn is_connected(&self) -> bool {
        match self {
            Connector::Local(connector) => connector.is_connected().await,
            Connector::Ftp(connector) => connector.is_connected().await,
        }
    }

    async fn get_server_info(&self) -> Result<ServerInfo> {
        match self {
            Connector::Local(connector) => connector.get_server_info().await,
            Connector::Ftp(connector) => connector.get_server_info().await,
        }
    }

    async fn upload_file(
        &self,
        local_path: &Path,
        remote_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()> {
        match self {
            Connector::Local(connector) => {
                connector
                    .upload_file(local_path, remote_path, progress)
                    .await
            }
            Connector::Ftp(connector) => {
                connector
                    .upload_file(local_path, remote_path, progress)
                    .await
            }
        }
    }

    async fn download_file(
        &self,
        remote_path: &Path,
        local_path: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<()> {
        match self {
            Connector::Local(connector) => {
                connector
                    .download_file(remote_path, local_path, progress)
                    .await
            }
            Connector::Ftp(connector) => {
                connector
                    .download_file(remote_path, local_path, progress)
                    .await
            }
        }
    }

    async fn list_files(&self, remote_path: &Path) -> Result<Vec<PathBuf>> {
        match self {
            Connector::Local(connector) => connector.list_files(remote_path).await,
            Connector::Ftp(connector) => connector.list_files(remote_path).await,
        }
    }

    async fn delete_file(&self, remote_path: &Path) -> Result<()> {
        match self {
            Connector::Local(connector) => connector.delete_file(remote_path).await,
            Connector::Ftp(connector) => connector.delete_file(remote_path).await,
        }
    }

    async fn create_directory(&self, remote_path: &Path) -> Result<()> {
        match self {
            Connector::Local(connector) => connector.create_directory(remote_path).await,
            Connector::Ftp(connector) => connector.create_directory(remote_path).await,
        }
    }

    async fn execute_command(&self, command: &str) -> Result<String> {
        match self {
            Connector::Local(connector) => connector.execute_command(command).await,
            Connector::Ftp(connector) => connector.execute_command(command).await,
        }
    }
}
