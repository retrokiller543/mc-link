//! Implementation of ModInfo accessors and utility methods.
//!
//! This module contains the main implementation methods for the ModInfo struct,
//! providing access to mod metadata, version information, and file operations.

use super::types::{LoaderMetadata, ModInfo};
use crate::{ModLoader, ModSide};

impl ModInfo {
    /// Returns the manifest data.
    ///
    /// The manifest contains generic JAR information extracted from
    /// `META-INF/MANIFEST.MF`, including implementation details and
    /// build information.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// let manifest = mod_info.manifest();
    /// if let Some(title) = manifest.implementation_title() {
    ///     println!("Implementation title: {}", title);
    /// }
    /// # }
    /// ```
    pub fn manifest(&self) -> &super::Manifest {
        &self.manifest
    }

    /// Returns the loader-specific metadata.
    ///
    /// This provides access to parsed metadata from loader-specific files
    /// like `mods.toml` (Forge) or `neoforge.mods.toml` (NeoForge).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// match mod_info.loader_metadata() {
    ///     mc_link_core::metadata::LoaderMetadata::Forge(meta) => {
    ///         println!("Forge loader version: {}", meta.loader_version);
    ///     }
    ///     mc_link_core::metadata::LoaderMetadata::Neoforge(meta) => {
    ///         println!("NeoForge loader version: {}", meta.loader_version);
    ///     }
    ///     mc_link_core::metadata::LoaderMetadata::Unknown => {
    ///         println!("Unknown loader type");
    ///     }
    /// }
    /// # }
    /// ```
    pub fn loader_metadata(&self) -> &LoaderMetadata {
        &self.loader_metadata
    }

    /// Returns the file path if available.
    ///
    /// This path points to the JAR file on the file system. It may be
    /// `None` for ModInfo instances created without file system context
    /// (e.g., from cached data or remote sources).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// if let Some(path) = mod_info.file_path() {
    ///     println!("Mod location: {}", path.display());
    /// } else {
    ///     println!("File path not available");
    /// }
    /// # }
    /// ```
    pub fn file_path(&self) -> Option<&std::path::Path> {
        self.file_path.as_deref()
    }

    /// Returns the mod loader type.
    ///
    /// This method determines the loader type based on the available metadata.
    /// The detection prioritizes NeoForge over Forge when both are present.
    ///
    /// # Returns
    ///
    /// - `ModLoader::Forge` - Forge mod with `mods.toml`
    /// - `ModLoader::NeoForge` - NeoForge mod with `neoforge.mods.toml`  
    /// - `ModLoader::Unknown` - No recognized loader metadata
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::{ModInfo, ModLoader};
    /// # fn example(mod_info: ModInfo) {
    /// match mod_info.loader() {
    ///     ModLoader::Forge => println!("This is a Forge mod"),
    ///     ModLoader::NeoForge => println!("This is a NeoForge mod"),
    ///     ModLoader::Unknown => println!("Unknown or unsupported loader"),
    /// }
    /// # }
    /// ```
    pub fn loader(&self) -> ModLoader {
        match &self.loader_metadata {
            LoaderMetadata::Forge(_) => ModLoader::Forge,
            LoaderMetadata::Neoforge(_) => ModLoader::NeoForge,
            LoaderMetadata::Unknown => ModLoader::Unknown,
        }
    }

    /// Returns the primary mod ID from the loader metadata.
    ///
    /// For mods with multiple sub-mods defined in their metadata, this returns
    /// the ID of the first (primary) mod. For unknown loaders, it returns a
    /// derived ID based on the filename.
    ///
    /// # Returns
    ///
    /// `Some(&str)` containing the mod ID, or `None` if no ID could be determined.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// if let Some(mod_id) = mod_info.mod_id() {
    ///     println!("Mod ID: {}", mod_id);
    /// } else {
    ///     println!("Could not determine mod ID");
    /// }
    /// # }
    /// ```
    pub fn mod_id(&self) -> Option<&str> {
        match &self.loader_metadata {
            LoaderMetadata::Forge(meta) => meta.mods.first().map(|m| m.mod_id.as_str()),
            LoaderMetadata::Neoforge(meta) => meta.mods.first().map(|m| m.mod_id.as_str()),
            LoaderMetadata::Unknown => {
                // For unknown loaders, use the pre-computed derived mod ID
                self.derived_mod_id.as_deref()
            }
        }
    }

    /// Returns the primary mod display name.
    ///
    /// This attempts to find a human-readable name for the mod, trying
    /// loader-specific metadata first, then falling back to manifest data.
    ///
    /// # Returns
    ///
    /// `Some(&str)` containing the display name, or `None` if no name is available.
    ///
    /// # Fallback Order
    ///
    /// 1. Loader metadata display name (Forge/NeoForge)
    /// 2. Manifest implementation title
    /// 3. `None` if nothing is available
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// let display_name = mod_info.display_name().unwrap_or("Unnamed Mod");
    /// println!("Mod name: {}", display_name);
    /// # }
    /// ```
    pub fn display_name(&self) -> Option<&str> {
        match &self.loader_metadata {
            LoaderMetadata::Forge(meta) => {
                meta.mods.first().and_then(|m| m.display_name.as_deref())
            }
            LoaderMetadata::Neoforge(meta) => {
                meta.mods.first().and_then(|m| m.display_name.as_deref())
            }
            LoaderMetadata::Unknown => self.manifest.implementation_title(),
        }
    }

    /// Returns the primary mod version.
    ///
    /// This method returns the version object from loader metadata or manifest,
    /// providing access to the full version parsing capabilities.
    ///
    /// # Returns
    ///
    /// `Some(&Version)` containing the parsed version, or `None` if no version
    /// information is available.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// if let Some(version) = mod_info.version() {
    ///     println!("Version: {}", version.as_string());
    ///     println!("Major: {:?}", version.major());
    ///     println!("Minor: {:?}", version.minor());
    /// }
    /// # }
    /// ```
    pub fn version(&self) -> Option<&crate::version::Version> {
        match &self.loader_metadata {
            LoaderMetadata::Forge(meta) => meta.mods.first().map(|m| &m.version),
            LoaderMetadata::Neoforge(meta) => meta.mods.first().map(|m| &m.version),
            LoaderMetadata::Unknown => self.manifest.implementation_version(),
        }
    }

    /// Returns the primary mod version as a string.
    ///
    /// This is a convenience method that extracts the version string without
    /// requiring access to the full Version object.
    ///
    /// # Returns
    ///
    /// `Some(String)` containing the version string, or `None` if no version
    /// information is available.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// let version_str = mod_info.version_string().unwrap_or_else(|| "unknown".to_string());
    /// println!("Version: {}", version_str);
    /// # }
    /// ```
    pub fn version_string(&self) -> Option<String> {
        self.version().map(|v| v.as_string())
    }

    /// Returns the mod side compatibility.
    ///
    /// This determines whether the mod runs on the client, server, or both.
    /// Currently defaults to `ModSide::Both` but could be enhanced to analyze
    /// dependencies and annotations for more accurate detection.
    ///
    /// # Returns
    ///
    /// The side compatibility of this mod. Currently always returns `ModSide::Both`.
    ///
    /// # Future Enhancement
    ///
    /// This method could be improved to:
    /// - Analyze dependency declarations for side information
    /// - Check for side-specific annotations in the mod
    /// - Examine class usage patterns
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::{ModInfo, ModSide};
    /// # fn example(mod_info: ModInfo) {
    /// match mod_info.side() {
    ///     ModSide::Client => println!("Client-side only mod"),
    ///     ModSide::Server => println!("Server-side only mod"), 
    ///     ModSide::Both => println!("Compatible with both sides"),
    /// }
    /// # }
    /// ```
    pub fn side(&self) -> ModSide {
        // For now, default to Both - could be enhanced to analyze dependencies
        ModSide::Both
    }

    /// Returns all mods defined in this JAR.
    ///
    /// Some JAR files can define multiple mods in their metadata. This method
    /// returns the IDs of all defined mods, not just the primary one.
    ///
    /// # Returns
    ///
    /// A vector of mod ID strings. For unknown loaders, this returns an empty vector.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # fn example(mod_info: ModInfo) {
    /// let all_mods = mod_info.all_mods();
    /// if all_mods.len() > 1 {
    ///     println!("Multi-mod JAR with {} mods:", all_mods.len());
    ///     for mod_id in all_mods {
    ///         println!("  - {}", mod_id);
    ///     }
    /// }
    /// # }
    /// ```
    pub fn all_mods(&self) -> Vec<&str> {
        match &self.loader_metadata {
            LoaderMetadata::Forge(meta) => meta.mods.iter().map(|m| m.mod_id.as_str()).collect(),
            LoaderMetadata::Neoforge(meta) => meta.mods.iter().map(|m| m.mod_id.as_str()).collect(),
            LoaderMetadata::Unknown => Vec::new(),
        }
    }

    /// Updates the file path for this ModInfo (useful for cached entries).
    ///
    /// This method allows updating the file path after creation, which is
    /// useful when loading ModInfo from cache and the file has been moved
    /// or when associating cached data with a new file location.
    ///
    /// # Arguments
    ///
    /// * `new_path` - The new file system path to associate with this mod
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # use std::path::PathBuf;
    /// # fn example(mut mod_info: ModInfo) {
    /// // Update path after moving the file
    /// mod_info.set_file_path(PathBuf::from("/new/location/mod.jar"));
    /// 
    /// assert_eq!(
    ///     mod_info.file_path().unwrap().to_string_lossy(),
    ///     "/new/location/mod.jar"
    /// );
    /// # }
    /// ```
    pub fn set_file_path(&mut self, new_path: std::path::PathBuf) {
        self.file_path = Some(new_path);
    }

    /// Creates a minimal ModInfo for cases where JAR extraction fails.
    ///
    /// This factory method creates a fallback ModInfo when normal JAR parsing
    /// is not possible (e.g., corrupted files, permission issues, or unsupported
    /// formats). The resulting ModInfo will have minimal information but can
    /// still be used in the system.
    ///
    /// # Arguments
    ///
    /// * `mod_name` - A name to use as the mod identifier
    /// * `file_path` - Path to the JAR file
    ///
    /// # Returns
    ///
    /// A ModInfo with `LoaderMetadata::Unknown` and minimal manifest data.
    ///
    /// # Use Cases
    ///
    /// This method should only be used as a last resort when:
    /// - JAR files are corrupted but still need to be tracked
    /// - Permission issues prevent reading internal files
    /// - Non-standard JAR formats that can't be parsed normally
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # use std::path::PathBuf;
    /// # fn example() {
    /// let fallback_info = ModInfo::create_fallback(
    ///     "unknown_mod".to_string(),
    ///     PathBuf::from("problematic_mod.jar")
    /// );
    /// 
    /// assert_eq!(fallback_info.id(), "unknown_mod");
    /// assert_eq!(fallback_info.loader(), mc_link_core::ModLoader::Unknown);
    /// # }
    /// ```
    pub fn create_fallback(mod_name: String, file_path: std::path::PathBuf) -> Self {
        Self {
            manifest: super::Manifest::empty(),
            loader_metadata: LoaderMetadata::Unknown,
            file_path: Some(file_path),
            derived_mod_id: Some(mod_name),
        }
    }
}