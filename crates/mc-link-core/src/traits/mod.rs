use std::path::{Path, PathBuf};

pub mod connection_state;
pub mod extract_jar;
pub mod minecraft_addon;
pub mod mod_source;
pub mod server;

pub use connection_state::{ConnectionState, Connected, Disconnected};
pub use extract_jar::ExtractJar;
pub use minecraft_addon::{MinecraftAddon, Mods};
pub use mod_source::{ModSource, ConnectedModSource, FileBasedModSource, SourceInfo};

pub trait PathExt {
    fn to_slash_lossy(&self) -> String;
}

impl PathExt for Path {
    fn to_slash_lossy(&self) -> String {
        self.to_string_lossy().replace('\\', "/")
    }
}

impl PathExt for PathBuf {
    fn to_slash_lossy(&self) -> String {
        self.as_path().to_slash_lossy()
    }
}
