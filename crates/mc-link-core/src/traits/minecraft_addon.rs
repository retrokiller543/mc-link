use crate::traits::AddonInfo;
use std::future::Future;
use std::path::Path;

/// Trait for zero-sized Minecraft addon type definitions.
///
/// This trait is implemented by zero-sized types that define different kinds of Minecraft addons
/// (mods, resource packs, shader packs, etc.). Each implementation produces addon info that
/// implements the `AddonInfo` trait.
///
/// Zero-sized addon types enable type-safe scanning operations like `scan_addon::<Mods>()`
/// while keeping the addon type definition separate from the addon data.
pub trait MinecraftAddon: Send + Sync + 'static {
    /// The info type this addon type produces when scanned.
    /// Must implement the base `AddonInfo` trait for unified handling.
    type Info: AddonInfo + Send + Sync;

    /// The relative path from server root where this addon type is stored.
    const RELATIVE_PATH: &'static str;

    /// File extensions this addon type supports.
    const EXTENSIONS: &'static [&'static str];

    /// Returns the relative path as a static string slice.
    fn relative_path() -> &'static str {
        Self::RELATIVE_PATH
    }

    /// Scan a file to extract addon information.
    fn scan_file(file_path: &Path) -> impl Future<Output = crate::Result<Self::Info>> + Send;

    /// Check if a file is a valid addon of this type.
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
