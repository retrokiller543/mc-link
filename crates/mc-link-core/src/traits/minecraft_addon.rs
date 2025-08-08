use crate::traits::AddonInfo;
use std::future::Future;
use std::path::{Path, PathBuf};
use crate::register_minecraft_addon;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    path: PathBuf,
    hidden: bool,
    is_directory: bool,
    is_file: bool,
}

impl Item {
    /// Creates a new Item with the given metadata.
    pub fn new(path: PathBuf, hidden: bool, is_directory: bool, is_file: bool) -> Self {
        Self {
            path,
            hidden,
            is_directory,
            is_file,
        }
    }

    /// Returns the path of this item.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns true if this item is hidden.
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// Returns true if this item is a directory.
    pub fn is_directory(&self) -> bool {
        self.is_directory
    }

    /// Returns true if this item is a file.
    pub fn is_file(&self) -> bool {
        self.is_file
    }
}

/// Enum representing the supported items for Minecraft addons.
/// 
/// This enum defines the types of items that can be scanned or processed by the Minecraft addon system.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SupportedItems {
    File {
        hidden: bool,
        extension: &'static str,
    },
    Directory,
    All
}

impl SupportedItems {
    pub const fn file(hidden: bool, extension: &'static str) -> Self {
        Self::File {
            hidden,
            extension,
        }
    }
    
    pub const fn extension(extension: &'static str) -> Self {
        Self::file(false, extension)
    }
    
    pub const fn hidden_file(extension: &'static str) -> Self {
        Self::file(true, extension)
    }
    
    pub const fn directory() -> Self {
        Self::Directory
    }
    
    pub const fn all() -> Self {
        Self::All
    }
    
    pub fn is_valid(&self, item: &Item) -> bool {
        match self {
            Self::File { hidden, extension, .. } => {
                if !item.is_file {
                    return false;
                }
                
                if item.hidden != *hidden || !item.path.extension().map_or(false, |ext| ext.eq(*extension)) {
                    return false;
                }
                
                true
            },
            Self::Directory => item.is_directory,
            Self::All => true,
        }
    }
}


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
    const SUPPORTED_ITEMS: &'static [SupportedItems];

    /// The cache namespace for this addon type.
    /// 
    /// This defines the semantic namespace used for caching entries of this addon type.
    /// Examples: "mods", "config", "resource-packs", "worlds"
    const CACHE_NAMESPACE: &'static str;

    /// Returns the relative path as a static string slice.
    fn relative_path() -> &'static str {
        Self::RELATIVE_PATH
    }

    /// Scan a file to extract addon information.
    fn scan_item(file_path: &Item) -> impl Future<Output = crate::Result<Self::Info>> + Send;

    /// Check if a file is a valid addon of this type.
    fn is_valid_item(file_path: &Item) -> bool {
        Self::SUPPORTED_ITEMS.iter().any(|item| item.is_valid(file_path))
    }
    
    /// Get the TypeId of this addon type for runtime lookups.
    fn type_id() -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
    
    /// Get the TypeId of the info type this addon produces.
    fn info_type_id() -> std::any::TypeId {
        std::any::TypeId::of::<Self::Info>()
    }

    fn supports_info_type(info: &dyn AddonInfo) -> bool {
        info.get_type_id() == Self::info_type_id()
    }
}

/// Mods addon type
pub struct Mods;

impl MinecraftAddon for Mods {
    type Info = crate::ModInfo;
    const RELATIVE_PATH: &'static str = "mods";
    const SUPPORTED_ITEMS: &'static [SupportedItems] = &[SupportedItems::extension("jar")];
    const CACHE_NAMESPACE: &'static str = "mods";

    async fn scan_item(file_path: &Item) -> crate::Result<Self::Info> {
        crate::ModInfo::from_jar(file_path.path.as_path())
    }
}

register_minecraft_addon!(Mods);
