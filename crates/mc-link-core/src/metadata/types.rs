//! Core data types for mod metadata.
//!
//! This module defines the primary data structures used to represent
//! mod information and loader-specific metadata.

use crate::traits::AddonInfo;
use std::any::Any;

use super::forge;
use super::neoforge;
use super::Manifest;

/// Represents the authors of a mod, which can be either a single author or multiple authors.
///
/// This enum uses serde's `untagged` attribute to deserialize both string and array
/// formats commonly found in mod metadata files.
///
/// # Examples
///
/// ```no_run
/// # use mc_link_core::metadata::Authors;
/// // Single author
/// let single = Authors::Single("ModAuthor".to_string());
/// 
/// // Multiple authors  
/// let multiple = Authors::Multiple(vec![
///     "Author1".to_string(),
///     "Author2".to_string()
/// ]);
/// ```
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Authors {
    /// A single author name
    Single(String),
    /// Multiple author names
    Multiple(Vec<String>),
}

/// Complete mod information extracted from a JAR file.
///
/// This structure combines generic JAR manifest information with loader-specific
/// metadata (Forge, NeoForge, etc.) to provide a comprehensive view of a mod's
/// properties and capabilities.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::ModInfo;
/// use std::path::Path;
///
/// # fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let mod_info = ModInfo::from_jar("example_mod.jar")?;
/// println!("Mod ID: {}", mod_info.id());
/// println!("Display Name: {}", mod_info.display_name());
/// if let Some(version) = mod_info.version() {
///     println!("Version: {}", version);
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ModInfo {
    /// Generic JAR manifest information
    pub(super) manifest: Manifest,
    
    /// Loader-specific metadata (Forge, NeoForge, etc.)
    pub(super) loader_metadata: LoaderMetadata,
    
    /// File system path to the JAR file, if known
    pub(super) file_path: Option<std::path::PathBuf>,
    
    /// Fallback mod ID derived from filename when loader metadata is unavailable
    pub(super) derived_mod_id: Option<String>,
}

/// Loader-specific metadata container.
///
/// This enum holds parsed metadata from different mod loaders, allowing
/// the system to work with various mod formats while maintaining type safety.
/// 
/// # Loader Priority
/// 
/// When a JAR contains multiple metadata formats, the following priority is used:
/// 1. NeoForge (`neoforge.mods.toml`)  
/// 2. Forge (`mods.toml`)
/// 3. Unknown (fallback to manifest data)
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum LoaderMetadata {
    /// Forge mod metadata from `META-INF/mods.toml`
    Forge(forge::ForgeMetadata),
    /// NeoForge mod metadata from `META-INF/neoforge.mods.toml`  
    Neoforge(neoforge::NeoforgeMetadata),
    /// Unknown or unsupported loader type
    Unknown,
}

impl LoaderMetadata {
    /// Returns Forge metadata if this is a Forge mod.
    ///
    /// # Returns
    ///
    /// `Some(&ForgeMetadata)` if this contains Forge metadata, `None` otherwise.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// if let Some(forge_meta) = mod_info.loader_metadata().forge() {
    ///     println!("Forge loader version: {}", forge_meta.loader_version);
    /// }
    /// # }
    /// ```
    pub fn forge(&self) -> Option<&forge::ForgeMetadata> {
        if let LoaderMetadata::Forge(metadata) = self {
            Some(metadata)
        } else {
            None
        }
    }

    /// Returns NeoForge metadata if this is a NeoForge mod.
    ///
    /// # Returns
    ///
    /// `Some(&NeoforgeMetadata)` if this contains NeoForge metadata, `None` otherwise.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// if let Some(neoforge_meta) = mod_info.loader_metadata().neoforge() {
    ///     println!("NeoForge loader version: {}", neoforge_meta.loader_version);
    /// }
    /// # }
    /// ```
    pub fn neoforge(&self) -> Option<&neoforge::NeoforgeMetadata> {
        if let LoaderMetadata::Neoforge(metadata) = self {
            Some(metadata)
        } else {
            None
        }
    }
}

#[typetag::serde]
impl AddonInfo for ModInfo {
    fn id(&self) -> &str {
        self.mod_id().unwrap_or("unknown")
    }

    fn version(&self) -> Option<String> {
        match &self.loader_metadata {
            LoaderMetadata::Forge(meta) => meta.mods.first().map(|m| m.version.as_string()),
            LoaderMetadata::Neoforge(meta) => meta.mods.first().map(|m| m.version.as_string()),
            LoaderMetadata::Unknown => self
                .manifest
                .implementation_version()
                .map(|v| v.as_string()),
        }
    }

    fn display_name(&self) -> &str {
        self.display_name().unwrap_or("Unknown Mod")
    }

    fn relative_path(&self) -> &str {
        "mods"
    }

    fn file_extensions(&self) -> &[&str] {
        &["jar"]
    }

    fn file_path(&self) -> Option<&std::path::Path> {
        self.file_path()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
    
    fn get_type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }

    fn into_addon(self: Box<Self>) -> crate::Addon {
        crate::Addon::Mod(*self)
    }
}

