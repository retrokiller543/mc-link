pub mod ftp;
pub mod local;

pub use ftp::*;
pub use local::*;
use mc_link_core::{ProgressCallback, ServerInfo};
use std::path::{Path, PathBuf};

macro_rules! connector {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($(#[$variant_meta:meta])*$variant:ident($(#[$field_meta:meta])*$connector:ident)),* $(,)?
        }
    ) => {
        $(#[$meta])*
        $vis enum $name {
            $(
                $(#[$variant_meta])*
                $variant($(#[$field_meta])*$connector),
            )*
        }

        impl $name {
            pub fn connection_type(&self) -> &'static str {
                match self {
                    $(Self::$variant(_) => stringify!($variant),)*
                }
            }
        }

        $(impl From<$connector> for $name {
            fn from(connector: $connector) -> Self {
                Self::$variant(connector)
            }
        })*
        
        impl ::mc_link_core::prelude::ServerConnector for $name {
            async fn connect(&mut self) -> ::mc_link_core::Result<()> {
                match self {
                    $($name::$variant(connector) => connector.connect().await,)*
                }
            }
        
            async fn disconnect(&mut self) -> ::mc_link_core::Result<()> {
                match self {
                    $($name::$variant(connector) => connector.disconnect().await,)*
                }
            }
        
            async fn is_connected(&self) -> bool {
                match self {
                    $($name::$variant(connector) => connector.is_connected().await,)*
                }
            }
        
            async fn get_server_info(&self) -> ::mc_link_core::Result<ServerInfo> {
                match self {
                    $($name::$variant(connector) => connector.get_server_info().await,)*
                }
            }
        
            async fn upload_file(
                &self,
                local_path: &Path,
                remote_path: &Path,
                progress: Option<ProgressCallback>,
            ) -> ::mc_link_core::Result<()> {
                match self {
                    $($name::$variant(connector) => connector.upload_file(local_path, remote_path, progress).await,)*
                }
            }
        
            async fn download_file(
                &self,
                remote_path: &Path,
                local_path: &Path,
                progress: Option<ProgressCallback>,
            ) -> ::mc_link_core::Result<()> {
                match self {
                    $($name::$variant(connector) => connector.download_file(remote_path, local_path, progress).await,)*
                }
            }
        
            async fn list_files(&self, remote_path: &Path) -> ::mc_link_core::Result<Vec<PathBuf>> {
                match self {
                    $($name::$variant(connector) => connector.list_files(remote_path).await,)*
                }
            }
        
            async fn delete_file(&self, remote_path: &Path) -> ::mc_link_core::Result<()> {
                match self {
                    $($name::$variant(connector) => connector.delete_file(remote_path).await,)*
                }
            }
        
            async fn create_directory(&self, remote_path: &Path) -> ::mc_link_core::Result<()> {
                match self {
                    $($name::$variant(connector) => connector.create_directory(remote_path).await,)*
                }
            }
        
            async fn execute_command(&self, command: &str) -> ::mc_link_core::Result<String> {
                match self {
                    $($name::$variant(connector) => connector.execute_command(command).await,)*
                }
            }
        }
    };
}

connector! {
    /// Enum representing different types of server connectors.
    pub enum Connector {
        Local(LocalConnector),
        Ftp(FtpConnector),
    }
}

