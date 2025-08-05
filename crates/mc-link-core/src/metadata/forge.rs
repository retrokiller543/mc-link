use crate::prelude::Authors;
use crate::traits::ExtractJar;
use crate::version::Version;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use toml::Value;
use zip::ZipArchive;

type Table = BTreeMap<String, Value>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeMetadata {
    #[serde(rename = "modLoader")]
    mod_loader: String,
    #[serde(rename = "loaderVersion")]
    loader_version: String,
    license: String,
    #[serde(rename = "showAsResourcePack", default)]
    show_as_resource_pack: bool,
    #[serde(rename = "showAsDataPack", default)]
    show_as_data_pack: bool,
    #[serde(default)]
    services: Vec<String>,
    #[serde(default)]
    properties: Table,
    #[serde(rename = "issueTrackerURL")]
    issue_tracker_url: Option<String>,
    pub mods: Vec<ForgeMod>,
    #[serde(default)]
    dependencies: BTreeMap<String, Vec<ForgeDependency>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeMod {
    #[serde(rename = "modId")]
    pub mod_id: String,
    #[serde(default)]
    pub namespace: String,
    pub version: Version,
    #[serde(rename = "displayName")]
    pub display_name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(rename = "logoFile")]
    logo_file: Option<String>,
    #[serde(rename = "logoBlur", default)]
    logo_blur: bool,
    #[serde(rename = "updateJSONURL")]
    update_json_url: Option<String>,
    #[serde(default)]
    features: Table,
    #[serde(rename = "modProperties", default)]
    mod_properties: Table,
    #[serde(rename = "modUrl")]
    mod_url: Option<String>,
    #[serde(default)]
    credits: Option<String>,
    #[serde(default)]
    authors: Option<Authors>,
    #[serde(rename = "displayURL")]
    display_url: Option<String>,
    #[serde(rename = "enumExtensions")]
    enum_extensions: Option<String>,
    #[serde(rename = "featureFlags")]
    feature_flags: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ForgeOrdering {
    Before,
    After,
    #[default]
    None,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ForgeSide {
    Client,
    Server,
    #[default]
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeDependency {
    #[serde(rename = "modId")]
    pub mod_id: String,
    #[serde(default)]
    reason: Option<String>,
    #[serde(rename = "versionRange", default = "default_version_range")]
    pub version_range: String,
    #[serde(default)]
    pub ordering: ForgeOrdering,
    #[serde(default)]
    pub side: ForgeSide,
}

fn default_version_range() -> String {
    "*".to_string()
}

impl ExtractJar for ForgeMetadata {
    const FILE_PATH: &'static str = "META-INF/mods.toml";

    fn from_archive(archive: &mut ZipArchive<std::fs::File>) -> crate::Result<Self> {
        let mut file =
            archive
                .by_name(Self::FILE_PATH)
                .map_err(|e| crate::CoreError::JarError {
                    file: Self::FILE_PATH.to_string(),
                    reason: format!("Failed to read file from JAR: {e}"),
                })?;

        let mut contents = String::new();
        file.read_to_string(&mut contents)
            .map_err(|e| crate::CoreError::JarError {
                file: Self::FILE_PATH.to_string(),
                reason: format!("Failed to read file contents: {e}"),
            })?;

        toml::from_str(&contents).map_err(Into::into)
    }
}
