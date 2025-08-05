use std::path::Path;
use crate::traits::PathExt;

/// Trait for extracting data from a JAR file.
pub trait ExtractJar {
    /// The default path to the file within the JAR archive.
    const FILE_PATH: &'static str;
    
    fn can_extract(archive: &mut zip::ZipArchive<std::fs::File>) -> bool {
        archive.by_name(Self::FILE_PATH).is_ok()
    }

    /// Creates a new instance from a JAR file.
    fn from_jar(path: impl AsRef<Path>) -> crate::Result<Self> where Self: Sized {
        let path = path.as_ref();

        if !path.exists() {
            return Err(crate::CoreError::JarError {
                file: path.to_slash_lossy().to_string(),
                reason: "File does not exist".to_string(),
            });
        }

        let file = std::fs::File::open(path).map_err(|e| {
            crate::CoreError::JarError {
                file: path.to_slash_lossy().to_string(),
                reason: format!("Failed to open file: {}", e),
            }
        })?;

        let mut archive = zip::ZipArchive::new(file).map_err(|e| {
            crate::CoreError::JarError {
                file: path.to_slash_lossy().to_string(),
                reason: format!("Failed to read ZIP archive: {}", e),
            }
        })?;
        
        if !Self::can_extract(&mut archive) {
            return Err(crate::CoreError::JarError {
                file: Self::FILE_PATH.to_string(),
                reason: "File not found in JAR".to_string(),
            });
        }

        Self::from_archive(&mut archive)
    }

    /// Creates a new instance from a JAR archive.
    fn from_archive(archive: &mut zip::ZipArchive<std::fs::File>) -> crate::Result<Self> where Self: Sized;
}