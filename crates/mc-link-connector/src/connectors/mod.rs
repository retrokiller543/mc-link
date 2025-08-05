pub mod ftp;
pub mod local;

use std::marker::PhantomData;
pub use ftp::*;
pub use local::*;
use mc_link_core::{ProgressCallback};
use mc_link_core::prelude::{ModSource, ConnectedModSource, FileBasedModSource, SourceInfo, Connected, Disconnected};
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
                $variant($(#[$field_meta])*$connector<Disconnected>),
            )*
        }

        impl $name {
            #[inline(always)]
            pub fn connection_type(&self) -> &'static str {
                match self {
                    $(Self::$variant(_) => stringify!($variant),)*
                }
            }
        }

        $(impl From<$connector> for $name {
            #[inline(always)]
            fn from(connector: $connector) -> Self {
                Self::$variant(connector)
            }
        })*
        
        // Implement ModSource for disconnected state
        impl ModSource<Disconnected> for $name {
            type Connected = $name;
            type Disconnected = $name;

            #[inline(always)]
            async fn connect(self) -> ::mc_link_core::Result<Self::Connected> {
                match self {
                    $($name::$variant(connector) => {
                        let connected = connector.connect().await?;
                        Ok($name::$variant(connected))
                    },)*
                }
            }
        }

        // Implement ModSource for connected state
        impl ModSource<Connected> for $name {
            type Connected = $name;
            type Disconnected = $name;

            #[inline(always)]
            async fn connect(self) -> ::mc_link_core::Result<Self::Connected> {
                // Already connected
                Ok(self)
            }
        }

        // Implement ConnectedModSource
        impl ConnectedModSource for $name {
            #[inline(always)]
            async fn disconnect(self) -> ::mc_link_core::Result<Self::Disconnected> {
                match self {
                    $($name::$variant(connector) => {
                        let disconnected = connector.disconnect().await?;
                        Ok($name::$variant(disconnected))
                    },)*
                }
            }

            #[inline(always)]
            async fn is_connected(&self) -> bool {
                match self {
                    $($name::$variant(connector) => connector.is_connected().await,)*
                }
            }

            #[inline(always)]
            async fn get_source_info(&self) -> ::mc_link_core::Result<SourceInfo> {
                match self {
                    $($name::$variant(connector) => connector.get_source_info().await,)*
                }
            }

            #[inline(always)]
            async fn list_addon_files<T: ::mc_link_core::prelude::MinecraftAddon>(&self) -> ::mc_link_core::Result<Vec<PathBuf>> {
                match self {
                    $($name::$variant(connector) => connector.list_addon_files::<T>().await,)*
                }
            }
        }

        // Implement FileBasedModSource for connectors that support it
        impl FileBasedModSource for $name {
            #[inline(always)]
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

            #[inline(always)]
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

            #[inline(always)]
            async fn list_files(&self, remote_path: &Path) -> ::mc_link_core::Result<Vec<PathBuf>> {
                match self {
                    $($name::$variant(connector) => connector.list_files(remote_path).await,)*
                }
            }

            #[inline(always)]
            async fn delete_file(&self, remote_path: &Path) -> ::mc_link_core::Result<()> {
                match self {
                    $($name::$variant(connector) => connector.delete_file(remote_path).await,)*
                }
            }

            #[inline(always)]
            async fn create_directory(&self, remote_path: &Path) -> ::mc_link_core::Result<()> {
                match self {
                    $($name::$variant(connector) => connector.create_directory(remote_path).await,)*
                }
            }

            #[inline(always)]
            async fn execute_command(&self, command: &str) -> ::mc_link_core::Result<String> {
                match self {
                    $($name::$variant(connector) => connector.execute_command(command).await,)*
                }
            }
        }
    };
}

trait Cap {}

impl<T> Cap for T {}

struct Con<C: Cap = Box<dyn Cap>> {
    _data: PhantomData<C>
}

connector! {
    /// Enum representing different types of server connectors.
    pub enum Connector {
        Local(LocalConnector),
        Ftp(FtpConnector),
    }
}

