mod curseforge;
pub mod ftp;
pub mod local;

pub use ftp::*;
pub use local::*;
use mc_link_config::ConnectionType;
use mc_link_core::prelude::ModSource;

pub fn to_source(config: &ConnectionType) -> Box<dyn ModSource> {
    match config {
        ConnectionType::Local(config) => Box::new(LocalConnector::new(config)),
        ConnectionType::Ftp(config) => Box::new(FtpConnector::new(config)),
        ConnectionType::Ssh(_) => unimplemented!("SSH connector not implemented yet"),
        ConnectionType::Sftp(_) => unimplemented!("SFTP connector not implemented yet"),
    }
}
