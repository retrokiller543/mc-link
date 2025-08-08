//! JAR parsing and metadata extraction utilities.
//!
//! This module provides functionality for extracting mod metadata from JAR files,
//! including support for multiple loader formats and fallback mechanisms.

use super::types::{LoaderMetadata, ModInfo};
use super::{ForgeMetadata, Manifest, NeoforgeMetadata};
use crate::traits::ExtractJar;
use std::path::Path;

impl ModInfo {
    /// Creates a new ModInfo from a JAR file, attempting to detect the mod loader type.
    ///
    /// This method performs comprehensive JAR analysis, including:
    /// - Manifest extraction from `META-INF/MANIFEST.MF`
    /// - Loader-specific metadata extraction (Forge, NeoForge)
    /// - Fallback mod ID derivation from filename when metadata is unavailable
    /// - Debug file generation for parsing failures
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the JAR file to analyze
    ///
    /// # Returns
    ///
    /// Returns a complete `ModInfo` with all available metadata, or an error
    /// if the JAR cannot be read or is severely malformed.
    ///
    /// # Errors
    ///
    /// This method may return errors for:
    /// - File not found or permission denied
    /// - Corrupted or invalid ZIP/JAR archive
    /// - Critical manifest parsing failures
    ///
    /// Note: Loader-specific metadata parsing failures are logged but do not
    /// cause this method to fail - the mod will be classified as `Unknown` loader.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mc_link_core::ModInfo;
    ///
    /// # fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let mod_info = ModInfo::from_jar("path/to/mod.jar")?;
    /// 
    /// match mod_info.loader() {
    ///     mc_link_core::ModLoader::Forge => println!("Forge mod detected"),
    ///     mc_link_core::ModLoader::NeoForge => println!("NeoForge mod detected"),
    ///     mc_link_core::ModLoader::Unknown => println!("Unknown loader type"),
    /// }
    /// # Ok(())
    /// # }
    /// ```
    #[tracing::instrument(skip(path), level = "debug", err)]
    pub fn from_jar(path: impl AsRef<Path>) -> crate::Result<Self> {
        let path = path.as_ref();

        if !path.exists() {
            return Err(crate::CoreError::JarError {
                file: path.to_string_lossy().to_string(),
                reason: "File does not exist".to_string(),
            });
        }

        let file = std::fs::File::open(path).map_err(|e| crate::CoreError::JarError {
            file: path.to_string_lossy().to_string(),
            reason: format!("Failed to open file: {e}"),
        })?;

        let mut archive = zip::ZipArchive::new(file).map_err(|e| crate::CoreError::JarError {
            file: path.to_string_lossy().to_string(),
            reason: format!("Failed to read ZIP archive: {e}"),
        })?;

        let manifest = Manifest::from_archive(&mut archive)?;

        // Check which metadata files are available
        let can_parse_forge = ForgeMetadata::can_extract(&mut archive);
        let can_parse_neoforge = NeoforgeMetadata::can_extract(&mut archive);

        tracing::debug!(
            jar_path = %path.display(),
            has_forge_toml = can_parse_forge,
            has_neoforge_toml = can_parse_neoforge,
            "Detected metadata files"
        );

        // Try to parse metadata files, with debug file writing on failure
        let mut neoforge_meta = None;
        let mut forge_meta = None;

        if can_parse_neoforge {
            match NeoforgeMetadata::from_archive(&mut archive) {
                Ok(meta) => {
                    tracing::debug!("Successfully parsed NeoForge metadata");
                    neoforge_meta = Some(meta);
                }
                Err(e) => {
                    // Write debug file for NeoForge parsing failure
                    Self::write_toml_debug_file(
                        &mut archive,
                        "META-INF/neoforge.mods.toml",
                        "neoforge",
                        path,
                        &e,
                    );
                    tracing::warn!(
                        jar_path = %path.display(),
                        error = %e,
                        "Failed to parse NeoForge metadata despite file being present"
                    );
                }
            }
        }

        if can_parse_forge {
            match ForgeMetadata::from_archive(&mut archive) {
                Ok(meta) => {
                    tracing::debug!("Successfully parsed Forge metadata");
                    forge_meta = Some(meta);
                }
                Err(e) => {
                    // Write debug file for Forge parsing failure
                    Self::write_toml_debug_file(
                        &mut archive,
                        "META-INF/mods.toml",
                        "forge",
                        path,
                        &e,
                    );
                    tracing::warn!(
                        jar_path = %path.display(),
                        error = %e,
                        "Failed to parse Forge metadata despite file being present"
                    );
                }
            }
        }

        // Determine which metadata to use
        let loader_metadata = match (neoforge_meta, forge_meta) {
            (Some(neoforge), Some(_forge)) => {
                tracing::info!(
                    jar_path = %path.display(),
                    "Mod has both NeoForge and Forge metadata files, prioritizing NeoForge"
                );
                LoaderMetadata::Neoforge(neoforge)
            }
            (Some(neoforge), None) => LoaderMetadata::Neoforge(neoforge),
            (None, Some(forge)) => LoaderMetadata::Forge(forge),
            (None, None) => {
                tracing::debug!(
                    jar_path = %path.display(),
                    "No valid mod loader metadata found, using Unknown"
                );
                LoaderMetadata::Unknown
            }
        };
        
        // TODO: Handle cases where ${file.jarVersion} is used in metadata, Forge and NeoForge will take information from the JAR manifest Fabric might not so that needs to be investigated

        // For unknown loaders, pre-compute the derived mod ID
        let derived_mod_id = if matches!(loader_metadata, LoaderMetadata::Unknown) {
            Self::derive_mod_id_from_path(path)
        } else {
            None
        };

        Ok(ModInfo {
            manifest,
            loader_metadata,
            file_path: Some(path.to_path_buf()),
            derived_mod_id,
        })
    }

    /// Derives a mod ID from a file path by cleaning up the filename.
    ///
    /// This method attempts to extract a reasonable mod identifier from the JAR
    /// filename by removing version numbers, loader names, and other common
    /// suffixes. It's used as a fallback when loader-specific metadata is
    /// unavailable.
    ///
    /// # Algorithm
    ///
    /// 1. Split filename by hyphens and underscores
    /// 2. Identify where version-like patterns begin
    /// 3. Take only the parts before the version
    /// 4. Clean up special characters and normalize casing
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the JAR file
    ///
    /// # Returns
    ///
    /// Returns `Some(String)` with a derived mod ID, or `None` if the filename
    /// cannot be processed.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use mc_link_core::ModInfo;
    /// # use std::path::Path;
    /// // "example-mod-1.2.3-forge.jar" -> "example_mod"
    /// // "MyMod_v2.0_neoforge.jar" -> "mymod" 
    /// // "complex-name-with-dashes-1.0.jar" -> "complex_name_with_dashes"
    /// ```
    fn derive_mod_id_from_path(path: &Path) -> Option<String> {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .map(|filename| {
                // First, try to extract the mod name from common patterns
                let parts: Vec<&str> = filename.split(&['-', '_'][..]).collect();

                // Find where version-like patterns start
                let version_start = parts.iter().position(|part| {
                    // Check if this part looks like a version
                    let first_char = part.chars().next().unwrap_or('a');
                    first_char.is_ascii_digit()
                        || part.contains('.')
                        || part.eq_ignore_ascii_case("v")
                        || part.eq_ignore_ascii_case("forge")
                        || part.eq_ignore_ascii_case("fabric")
                        || part.eq_ignore_ascii_case("neoforge")
                        || part.parse::<f64>().is_ok()
                });

                let mod_name_parts = if let Some(version_idx) = version_start {
                    &parts[..version_idx]
                } else {
                    &parts[..]
                };

                // Join the mod name parts and clean up
                let cleaned = if mod_name_parts.is_empty() {
                    // Fallback: use the whole filename
                    filename.to_string()
                } else {
                    mod_name_parts.join("_")
                };

                // Final cleanup: lowercase, replace spaces, remove special chars
                cleaned
                    .to_lowercase()
                    .replace([' ', '-'], "_")
                    .chars()
                    .filter(|c| c.is_alphanumeric() || *c == '_')
                    .collect::<String>()
                    .trim_matches('_')
                    .to_string()
            })
    }

    /// Writes TOML parsing failure debug information to a file for debugging.
    ///
    /// When loader-specific metadata parsing fails, this method creates a debug
    /// file containing the raw TOML content and error details. This helps with
    /// troubleshooting parsing issues in the field.
    ///
    /// # Arguments
    ///
    /// * `archive` - ZIP archive containing the TOML file
    /// * `toml_path` - Path to the TOML file within the archive
    /// * `loader_type` - Human-readable loader type (e.g., "forge", "neoforge")
    /// * `jar_path` - Path to the JAR file being processed
    /// * `error` - The parsing error that occurred
    ///
    /// # Debug File Format
    ///
    /// Debug files are created in the current directory with names like:
    /// `toml_debug_forge_modname.txt` or `toml_debug_neoforge_modname.txt`
    ///
    /// The files contain:
    /// - JAR file path and TOML file path
    /// - Parsing error details
    /// - Timestamp
    /// - Complete raw TOML content
    fn write_toml_debug_file(
        archive: &mut zip::ZipArchive<std::fs::File>,
        toml_path: &str,
        loader_type: &str,
        jar_path: &Path,
        error: &crate::CoreError,
    ) {
        use std::io::Read;

        // Try to read the TOML content
        let toml_content = match archive.by_name(toml_path) {
            Ok(mut file) => {
                let mut contents = String::new();
                match file.read_to_string(&mut contents) {
                    Ok(_) => contents,
                    Err(e) => format!("Failed to read TOML file: {e}"),
                }
            }
            Err(e) => format!("Failed to open TOML file: {e}"),
        };

        // Create debug filename from JAR name
        let jar_name = jar_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown");

        let debug_filename = format!("toml_debug_{loader_type}_{jar_name}.txt");
        let debug_path = std::path::Path::new("./").join(&debug_filename);

        // Write debug information
        let debug_content = format!(
            "TOML Parsing Failure Debug Report\n\
            =====================================\n\
            JAR File: {}\n\
            TOML File: {}\n\
            Loader Type: {}\n\
            Error: {}\n\
            Timestamp: {}\n\n\
            TOML Content:\n\
            =============\n\
            {}\n",
            jar_path.display(),
            toml_path,
            loader_type,
            error,
            chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC"),
            toml_content
        );

        if let Err(e) = std::fs::write(&debug_path, debug_content) {
            tracing::error!(
                debug_file = %debug_path.display(),
                error = %e,
                "Failed to write TOML debug file"
            );
        } else {
            tracing::info!(
                debug_file = %debug_path.display(),
                jar_path = %jar_path.display(),
                "Wrote TOML parsing debug file"
            );
        }
    }
}