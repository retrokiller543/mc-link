use crate::traits::{AddonInfo, ExtractJar};
use crate::version::Version;
use crate::{ModLoader, ModSide};
use std::any::Any;
use std::path::Path;

mod forge;
mod manifest;
mod neoforge;

pub use forge::ForgeMetadata;
pub use manifest::Manifest;
pub use neoforge::NeoforgeMetadata;

/// Represents the authors of a mod, which can be either a single author or multiple authors.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Authors {
    Single(String),
    Multiple(Vec<String>),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ModInfo {
    manifest: Manifest,
    loader_metadata: LoaderMetadata,
    file_path: Option<std::path::PathBuf>,
    derived_mod_id: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum LoaderMetadata {
    Forge(forge::ForgeMetadata),
    Neoforge(neoforge::NeoforgeMetadata),
    Unknown,
}

impl ModInfo {
    /// Creates a new ModInfo from a JAR file, attempting to detect the mod loader type.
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

    /// Derives a mod ID from a file path by cleaning up the filename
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

    /// Returns the manifest data.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Returns the loader-specific metadata.
    pub fn loader_metadata(&self) -> &LoaderMetadata {
        &self.loader_metadata
    }

    /// Returns the file path if available.
    pub fn file_path(&self) -> Option<&std::path::Path> {
        self.file_path.as_deref()
    }

    /// Returns the mod loader type.
    pub fn loader(&self) -> ModLoader {
        match &self.loader_metadata {
            LoaderMetadata::Forge(_) => ModLoader::Forge,
            LoaderMetadata::Neoforge(_) => ModLoader::NeoForge,
            LoaderMetadata::Unknown => ModLoader::Unknown,
        }
    }

    /// Returns the primary mod ID from the loader metadata.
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
    pub fn version(&self) -> Option<&Version> {
        match &self.loader_metadata {
            LoaderMetadata::Forge(meta) => meta.mods.first().map(|m| &m.version),
            LoaderMetadata::Neoforge(meta) => meta.mods.first().map(|m| &m.version),
            LoaderMetadata::Unknown => self.manifest.implementation_version(),
        }
    }

    /// Returns the primary mod version as a string.
    pub fn version_string(&self) -> Option<String> {
        self.version().map(|v| v.as_string())
    }

    /// Returns the mod side compatibility.
    pub fn side(&self) -> ModSide {
        // For now, default to Both - could be enhanced to analyze dependencies
        ModSide::Both
    }

    /// Returns all mods defined in this JAR.
    pub fn all_mods(&self) -> Vec<&str> {
        match &self.loader_metadata {
            LoaderMetadata::Forge(meta) => meta.mods.iter().map(|m| m.mod_id.as_str()).collect(),
            LoaderMetadata::Neoforge(meta) => meta.mods.iter().map(|m| m.mod_id.as_str()).collect(),
            LoaderMetadata::Unknown => Vec::new(),
        }
    }

    /// Updates the file path for this ModInfo (useful for cached entries).
    pub fn set_file_path(&mut self, new_path: std::path::PathBuf) {
        self.file_path = Some(new_path);
    }

    /// Creates a minimal ModInfo for cases where JAR extraction fails.
    /// This should only be used as a fallback when proper extraction is not possible.
    pub fn create_fallback(mod_name: String, file_path: std::path::PathBuf) -> Self {
        Self {
            manifest: Manifest::empty(),
            loader_metadata: LoaderMetadata::Unknown,
            file_path: Some(file_path),
            derived_mod_id: Some(mod_name),
        }
    }

    /// Writes TOML parsing failure debug information to a file for debugging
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
}

impl LoaderMetadata {
    pub fn forge(&self) -> Option<&forge::ForgeMetadata> {
        if let LoaderMetadata::Forge(metadata) = self {
            Some(metadata)
        } else {
            None
        }
    }

    pub fn neoforge(&self) -> Option<&neoforge::NeoforgeMetadata> {
        if let LoaderMetadata::Neoforge(metadata) = self {
            Some(metadata)
        } else {
            None
        }
    }
}
