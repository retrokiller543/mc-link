//! Mod metadata extraction and management.
//!
//! This module provides comprehensive functionality for extracting, parsing,
//! and managing metadata from Minecraft mod JAR files. It supports multiple
//! mod loaders including Forge and NeoForge, with fallback mechanisms for
//! unknown or unsupported formats.
//!
//! # Architecture
//!
//! The metadata system consists of several key components:
//!
//! - **[`ModInfo`]** - Primary container for all mod information
//! - **[`LoaderMetadata`]** - Enum containing loader-specific metadata
//! - **[`Manifest`]** - Generic JAR manifest information
//! - **Parsing utilities** - JAR extraction and metadata parsing
//!
//! # Supported Formats
//!
//! - **Forge** - `META-INF/mods.toml` parsing
//! - **NeoForge** - `META-INF/neoforge.mods.toml` parsing
//! - **Generic JAR** - Fallback to `META-INF/MANIFEST.MF`
//!
//! # Usage Examples
//!
//! ## Basic Mod Information Extraction
//!
//! ```no_run
//! use mc_link_core::ModInfo;
//!
//! # fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let mod_info = ModInfo::from_jar("example_mod.jar")?;
//!
//! println!("Mod ID: {}", mod_info.id());
//! println!("Display Name: {}", mod_info.display_name());
//!
//! if let Some(version) = mod_info.version() {
//!     println!("Version: {}", version.as_string());
//! }
//!
//! match mod_info.loader() {
//!     mc_link_core::ModLoader::Forge => println!("Forge mod"),
//!     mc_link_core::ModLoader::NeoForge => println!("NeoForge mod"),
//!     mc_link_core::ModLoader::Unknown => println!("Unknown loader"),
//! }
//! # Ok(())
//! # }
//! ```
//!
//! ## Working with Loader-Specific Metadata
//!
//! ```no_run
//! # use mc_link_core::ModInfo;
//! # fn example(mod_info: ModInfo) {
//! match mod_info.loader_metadata() {
//!     mc_link_core::metadata::LoaderMetadata::Forge(forge_meta) => {
//!         println!("Forge loader version: {}", forge_meta.loader_version);
//!         for mod_def in &forge_meta.mods {
//!             println!("Mod: {} v{}", mod_def.mod_id, mod_def.version.as_string());
//!         }
//!     }
//!     mc_link_core::metadata::LoaderMetadata::Neoforge(neoforge_meta) => {
//!         println!("NeoForge loader version: {}", neoforge_meta.loader_version);
//!         for mod_def in &neoforge_meta.mods {
//!             println!("Mod: {} v{}", mod_def.mod_id, mod_def.version.as_string());
//!         }
//!     }
//!     mc_link_core::metadata::LoaderMetadata::Unknown => {
//!         println!("Using fallback metadata from JAR manifest");
//!         let manifest = mod_info.manifest();
//!         if let Some(title) = manifest.implementation_title() {
//!             println!("Implementation title: {}", title);
//!         }
//!     }
//! }
//! # }
//! ```
//!
//! # Error Handling
//!
//! The parsing system is designed to be robust:
//!
//! - JAR reading errors are returned as [`CoreError::JarError`]
//! - Loader metadata parsing failures are logged but don't prevent ModInfo creation
//! - Debug files are written for parsing failures to aid troubleshooting
//! - Fallback mechanisms ensure ModInfo can be created even for problematic JARs
//!
//! # Performance Considerations
//!
//! - JAR files are read once during `ModInfo::from_jar()`
//! - Metadata is parsed immediately and stored in memory
//! - File paths are stored for later re-reading if needed
//! - Debug file writing only occurs on parsing failures
//!
//! [`CoreError::JarError`]: crate::CoreError::JarError

mod forge;
mod manifest;
mod mod_info_impl;
mod neoforge;
mod parsing;
mod types;

pub use forge::ForgeMetadata;
pub use manifest::Manifest;
pub use neoforge::NeoforgeMetadata;
pub use types::{Authors, LoaderMetadata, ModInfo};


