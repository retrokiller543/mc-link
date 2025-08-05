use crate::traits::ExtractJar;
use crate::version::Version;
use std::collections::BTreeMap;
use std::io::Read;

/// Represents a JAR files MANIFEST.MF file.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Manifest {
    implementation_title: Option<String>,
    implementation_version: Option<Version>,
    implementation_vendor: Option<String>,
    other: BTreeMap<String, String>,
}

impl Manifest {
    /// Returns the implementation title from the manifest.
    pub fn implementation_title(&self) -> Option<&str> {
        self.implementation_title.as_deref()
    }

    /// Returns the implementation version from the manifest.
    pub fn implementation_version(&self) -> Option<&Version> {
        self.implementation_version.as_ref()
    }

    /// Returns the implementation version as a string.
    pub fn implementation_version_string(&self) -> Option<String> {
        self.implementation_version.as_ref().map(|v| v.as_string())
    }

    /// Returns the implementation vendor from the manifest.
    pub fn implementation_vendor(&self) -> Option<&str> {
        self.implementation_vendor.as_deref()
    }

    /// Returns entries from the manifest.
    pub fn get(&self, key: impl AsRef<str>) -> Option<String> {
        match key.as_ref() {
            "Implementation-Title" => self.implementation_title().map(|s| s.to_string()),
            "Implementation-Version" => self.implementation_version_string(),
            "Implementation-Vendor" => self.implementation_vendor().map(|s| s.to_string()),
            key => self.other.get(key).cloned(),
        }
    }

    /// Creates an empty manifest (for fallback cases).
    pub fn empty() -> Self {
        Self {
            implementation_title: None,
            implementation_version: None,
            implementation_vendor: None,
            other: BTreeMap::new(),
        }
    }
}

impl ExtractJar for Manifest {
    /// The path to the MANIFEST.MF file within a JAR archive.
    const FILE_PATH: &'static str = "META-INF/MANIFEST.MF";

    /// Parses the MANIFEST.MF file from a JAR archive and returns a Manifest instance.
    fn from_archive(archive: &mut zip::ZipArchive<std::fs::File>) -> crate::Result<Self> {
        let mut manifest = Manifest {
            implementation_title: None,
            implementation_version: None,
            implementation_vendor: None,
            other: BTreeMap::new(),
        };

        if let Ok(mut file) = archive.by_name(Self::FILE_PATH) {
            let mut contents = String::new();
            file.read_to_string(&mut contents)?;

            for line in contents.lines() {
                if let Some((key, value)) = line.split_once(':') {
                    match key.trim() {
                        "Implementation-Title" => {
                            manifest.implementation_title = Some(value.trim().to_string())
                        }
                        "Implementation-Version" => {
                            manifest.implementation_version = Some(Version::parse(value.trim()))
                        }
                        "Implementation-Vendor" => {
                            manifest.implementation_vendor = Some(value.trim().to_string())
                        }
                        key => {
                            manifest
                                .other
                                .insert(key.to_string(), value.trim().to_string());
                        }
                    }
                }
            }
        } else {
            return Err(crate::CoreError::JarError {
                file: Self::FILE_PATH.to_string(),
                reason: "File not found in JAR".to_string(),
            });
        }

        Ok(manifest)
    }
}
