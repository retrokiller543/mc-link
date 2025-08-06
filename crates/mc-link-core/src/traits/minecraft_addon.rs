use std::path::Path;
use std::future::Future;

/// Trait defining different types of Minecraft addons (mods, resourcepacks, datapacks, etc.)
pub trait MinecraftAddon: Send + Sync + 'static {
    /// The info type this addon produces when scanned
    type Info: Send + Sync;
    
    /// The relative path from server root where this addon type is stored
    const RELATIVE_PATH: &'static str;
    
    /// File extensions this addon type supports
    const EXTENSIONS: &'static [&'static str];
    
    /// Returns the relative path as a static string slice.
    fn relative_path() -> &'static str {
        Self::RELATIVE_PATH
    }
    
    /// Scan a file to extract addon information
    fn scan_file(file_path: &Path) -> impl Future<Output = crate::Result<Self::Info>> + Send;
    
    /// Check if a file is a valid addon of this type
    fn is_valid_file(file_path: &Path) -> bool {
        if let Some(extension) = file_path.extension().and_then(|ext| ext.to_str()) {
            Self::EXTENSIONS.contains(&extension)
        } else {
            false
        }
    }
}

/// Mods addon type
pub struct Mods;

impl MinecraftAddon for Mods {
    type Info = crate::ModInfo;
    const RELATIVE_PATH: &'static str = "mods";
    const EXTENSIONS: &'static [&'static str] = &["jar"];
    
    async fn scan_file(file_path: &Path) -> crate::Result<Self::Info> {
        crate::ModInfo::from_jar(file_path)
    }
}