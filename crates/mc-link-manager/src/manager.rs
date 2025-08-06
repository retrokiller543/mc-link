use crate::{ManagerError, MinecraftStructure, Result, SyncAction, SyncPlan, SyncTarget};
use mc_link_compat::{check_compatibility, CompatConfig};
use mc_link_config::{ServerConfig, CONFIG_MANAGER};
use mc_link_connector::to_source;
use mc_link_core::{
    GlobalJarCache, ProgressCallback, ProgressReporter, ProgressStage, ProgressUpdate,
    ServerStructureCache,
};
use std::{collections::HashMap, path::PathBuf};
use tracing::{debug, info};
use mc_link_core::prelude::{ModSource, ConnectedModSource};

/// High-level manager for Minecraft server instances.
///
/// Wraps a connector and provides operations for scanning, comparing,
/// and synchronizing Minecraft server files and configurations.
#[allow(dead_code)]
pub struct MinecraftManager<'a>
{
    /// The underlying connected connector for server communication
    pub(crate) connector: Box<dyn ConnectedModSource>,
    server_config: Option<&'a ServerConfig>,
    /// Cached server structure (None = not scanned yet)
    structure: Option<MinecraftStructure>,
    /// Whether to enable parallel processing (default: true)
    pub(crate) parallel_enabled: bool,
    /// Global JAR cache for mod metadata
    pub jar_cache: Option<GlobalJarCache>,
    /// Server-specific structure cache
    pub(crate) structure_cache: Option<ServerStructureCache>,
    /// Progress reporter for long-running operations
    pub(crate) progress_reporter: Option<ProgressReporter>,
}

impl<'a> MinecraftManager<'a> {
    /// Creates a Minecraft manager from a server configuration.
    ///
    /// The instance will use the appropriate connector based on the
    /// `ConnectionType` specified in the configuration and connects immediately.
    pub async fn from_config(server_config: &'a ServerConfig) -> Result<Self> {
        let disconnected_connector = to_source(&server_config.connection);
        let connector = disconnected_connector.connect().await?;

        debug!(
            "Created and connected MinecraftManager from config"
        );

        let structure_cache =
            ServerStructureCache::load(server_config.id.clone(), &CONFIG_MANAGER.cache_dir())
                .unwrap_or_else(|_| ServerStructureCache::new(server_config.id.clone()));

        Ok(Self {
            connector,
            server_config: Some(server_config),
            structure: None,
            parallel_enabled: true,
            jar_cache: None,
            structure_cache: Some(structure_cache),
            progress_reporter: None,
        })
    }
}

impl<'a> MinecraftManager<'a> {
    /// Creates a new Minecraft manager with the given disconnected connector and connects immediately.
    ///
    /// # Arguments
    ///
    /// * `connector` - The server connector to use for operations
    pub async fn new(connector: Box<dyn ModSource>) -> Result<Self> {
        let connected_connector = connector.connect().await?;
        Ok(Self {
            connector: connected_connector,
            server_config: None,
            structure: None,
            parallel_enabled: true,
            jar_cache: None,
            structure_cache: None,
            progress_reporter: None,
        })
    }

    /// Creates a manager with parallel processing disabled.
    pub async fn new_sequential(connector: Box<dyn ModSource>) -> Result<Self> {
        let connected_connector = connector.connect().await?;
        Ok(Self {
            connector: connected_connector,
            server_config: None,
            structure: None,
            parallel_enabled: false,
            jar_cache: None,
            structure_cache: None,
            progress_reporter: None,
        })
    }

    /// Sets up caching for this manager using the global configuration.
    pub fn with_caching(mut self) -> Result<Self> {
        let config = &CONFIG_MANAGER.manager;

        if config.cache_enabled {
            // Set up global JAR cache
            let cache_dir = CONFIG_MANAGER.cache_dir();
            self.jar_cache = Some(GlobalJarCache::new(cache_dir, config.cache_max_size_mb)?);

            // Set up server-specific structure cache if we have server config and don't already have one
            if let Some(server_config) = self.server_config
                && self.structure_cache.is_none()
            {
                let structure_cache = ServerStructureCache::load(
                    server_config.id.clone(),
                    &CONFIG_MANAGER.cache_dir(),
                )
                .unwrap_or_else(|_| ServerStructureCache::new(server_config.id.clone()));
                self.structure_cache = Some(structure_cache);
            }
        }

        Ok(self)
    }

    /// Sets a progress reporter for this manager.
    pub fn with_progress_reporter(mut self, reporter: ProgressReporter) -> Self {
        self.progress_reporter = Some(reporter);
        self
    }

    /// Reports progress if a reporter is set.
    pub(crate) fn report_progress(&self, update: ProgressUpdate) {
        if let Some(ref reporter) = self.progress_reporter {
            reporter(update);
        }
    }

    /// Connects to the server and scans its structure.
    ///
    /// This will scan the mods directory and other relevant folders,
    /// reading mod metadata in parallel for performance.
    /// Uses caching when available to improve performance.
    #[tracing::instrument(skip(self))]
    pub async fn scan(&mut self) -> Result<&MinecraftStructure> {
        self.scan_with_options(false).await
    }

    /// Scans with cache override options.
    #[tracing::instrument(skip(self))]
    pub async fn scan_with_options(&mut self, ignore_cache: bool) -> Result<&MinecraftStructure> {
        use tracing::info;

        self.report_progress(ProgressUpdate::new(ProgressStage::CheckingCache, 10, 100));

        // Get source info to determine root structure
        let _source_info = self.connector.get_source_info().await?;

        // Check if we can use cached structure
        let config = &CONFIG_MANAGER.manager;
        let use_cache = if ignore_cache {
            false
        } else if let Some(ref structure_cache) = self.structure_cache {
            config.cache_enabled 
                && !structure_cache.is_expired(config.cache_ttl_hours)
                && !structure_cache.jar_hashes.is_empty() // Don't use cache if it's empty
        } else {
            false
        };

        if use_cache {
            info!("Using cached server structure");
            self.report_progress(ProgressUpdate::with_message(
                ProgressStage::Completed,
                100,
                100,
                "Using cached structure".to_string(),
            ));

            // Load structure from cache - for now create a basic structure
            // In the future, we could store the full MinecraftStructure in cache
            let mut structure = MinecraftStructure::new(PathBuf::from("."));

            // Mark directories as existing based on cache
            if let Some(ref cache) = self.structure_cache {
                structure.mods.exists = cache
                    .directory_structure
                    .get("mods")
                    .copied()
                    .unwrap_or(false);
                structure.config.exists = cache
                    .directory_structure
                    .get("config")
                    .copied()
                    .unwrap_or(false);
                structure.resourcepacks.exists = cache
                    .directory_structure
                    .get("resourcepacks")
                    .copied()
                    .unwrap_or(false);
                structure.shaderpacks.exists = cache
                    .directory_structure
                    .get("shaderpacks")
                    .copied()
                    .unwrap_or(false);

                // Try to load mod info from JAR cache for each cached filename
                if let Some(ref mut jar_cache) = self.jar_cache {
                    for filename in &cache.jar_hashes {
                        if let Some(mod_info) =
                            jar_cache.get_by_filename(filename, config.cache_ttl_hours)
                        {
                            structure.mods.mods.push(mod_info);
                        }
                    }
                }

                info!("Loaded {} mods from cache", structure.mods.mods.len());
            }

            self.structure = Some(structure);
            return Ok(self.structure.as_ref().unwrap());
        }

        let mut structure = MinecraftStructure::new(PathBuf::from("."));

        self.report_progress(ProgressUpdate::new(ProgressStage::Listing, 20, 100));

        // Scan mods directory
        info!("Starting mod directory scan...");
        self.scan_mods_directory(&mut structure, ignore_cache).await?;

        self.report_progress(ProgressUpdate::new(ProgressStage::Analyzing, 80, 100));

        info!("Found {} mods total", structure.mods.mods.len());

        // Log each mod found
        for (i, mod_info) in structure.mods.mods.iter().enumerate() {
            info!(
                index = i,
                mod_id = ?mod_info.mod_id(),
                mod_name = ?mod_info.display_name(),
                version = ?mod_info.version(),
                file_path = ?mod_info.file_path().map(|p| p.display()),
                side = ?mod_info.side(),
                loader = ?mod_info.loader(),
                "Scanned mod"
            );
        }

        self.report_progress(ProgressUpdate::new(ProgressStage::Listing, 90, 100));

        // Scan other directories
        structure.config.exists = self.check_directory_exists(&structure.config.path).await?;
        structure.resourcepacks.exists = self
            .check_directory_exists(&structure.resourcepacks.path)
            .await?;
        structure.shaderpacks.exists = self
            .check_directory_exists(&structure.shaderpacks.path)
            .await?;

        self.report_progress(ProgressUpdate::new(ProgressStage::UpdatingCache, 95, 100));

        // Update structure cache with new data (unless cache is disabled for this run)
        if !ignore_cache && let Some(ref mut structure_cache) = self.structure_cache {
            let jar_hashes: Vec<String> = structure
                .mods
                .mods
                .iter()
                .filter_map(|mod_info| {
                    mod_info
                        .file_path()
                        .and_then(|p| p.file_name())
                        .and_then(|name| name.to_str())
                        .map(|s| s.to_lowercase())
                })
                .collect();

            let mut directory_structure = HashMap::new();
            directory_structure.insert("mods".to_string(), structure.mods.exists);
            directory_structure.insert("config".to_string(), structure.config.exists);
            directory_structure.insert("resourcepacks".to_string(), structure.resourcepacks.exists);
            directory_structure.insert("shaderpacks".to_string(), structure.shaderpacks.exists);

            structure_cache.update(jar_hashes, directory_structure);

            // Save structure cache to disk
            let cache_dir = CONFIG_MANAGER.cache_dir();
            if let Err(e) = structure_cache.save(&cache_dir) {
                debug!("Failed to save structure cache: {}", e);
            }
        }

        // Save JAR cache if it exists (unless cache is disabled for this run)
        if !ignore_cache
            && let Some(ref jar_cache) = self.jar_cache
            && let Err(e) = jar_cache.save_cache_index()
        {
            debug!("Failed to save JAR cache index: {}", e);
        }

        // Log final cache statistics if enabled
        if let Some(ref jar_cache) = self.jar_cache {
            let stats = &jar_cache.stats;
            info!(
                final_cache_hits = stats.hits,
                final_cache_misses = stats.misses,
                final_hit_rate = if stats.hits + stats.misses > 0 {
                    (stats.hits as f64 / (stats.hits + stats.misses) as f64) * 100.0
                } else {
                    0.0
                },
                total_mods_found = structure.mods.mods.len(),
                "Final scan statistics"
            );
        }

        self.report_progress(ProgressUpdate::new(ProgressStage::Completed, 100, 100));

        self.structure = Some(structure);
        Ok(self.structure.as_ref().unwrap())
    }

    /// Compares this manager's instance with another and returns a sync plan.
    ///
    /// The returned plan contains actions needed to make the `other` manager's
    /// instance match this manager's instance.
    ///
    /// # Arguments
    ///
    /// * `other` - The other Minecraft manager to compare with
    /// * `compat_config` - Configuration for compatibility checking
    ///
    /// # Returns
    ///
    /// A `SyncPlan` containing actions to synchronize `other` to match `self`.
    pub async fn compare_with<'b>(
        &mut self,
        other: &mut MinecraftManager<'b>,
        compat_config: &CompatConfig,
    ) -> Result<SyncPlan>
    {
        // Ensure both managers have scanned their structures
        let self_structure = match self.structure {
            Some(ref s) => s,
            None => {
                self.scan().await?;
                self.structure.as_ref().unwrap()
            }
        };

        let other_structure = match other.structure {
            Some(ref s) => s,
            None => {
                other.scan().await?;
                other.structure.as_ref().unwrap()
            }
        };

        // Perform compatibility check
        use tracing::info;
        info!(
            "Starting compatibility check: {} source mods vs {} target mods",
            self_structure.mods.mods.len(),
            other_structure.mods.mods.len()
        );

        let compat_result = check_compatibility(
            &self_structure.mods.mods,
            &other_structure.mods.mods,
            compat_config,
        )?;

        // Log detailed compatibility results
        info!(
            is_compatible = compat_result.is_compatible,
            missing_on_server = compat_result.missing_on_server.len(),
            missing_on_client = compat_result.missing_on_client.len(),
            version_mismatches = compat_result.version_mismatches.len(),
            ignored_mods = compat_result.ignored_mods.len(),
            "Compatibility check completed"
        );

        // Log missing mods details
        for mod_info in &compat_result.missing_on_server {
            info!(
                mod_name = ?mod_info.display_name(),
                version = ?mod_info.version(),
                "Missing on server (will add)"
            );
        }

        for mod_info in &compat_result.missing_on_client {
            info!(
                mod_name = ?mod_info.display_name(),
                version = ?mod_info.version(),
                "Missing on client (will remove from server)"
            );
        }

        // Build sync plan based on compatibility results
        let mut plan = SyncPlan::new();
        plan.will_be_compatible = compat_result.is_compatible;

        // Handle missing mods on target (other)
        for missing_mod in &compat_result.missing_on_server {
            plan.add_action(SyncAction::AddMod {
                mod_info: missing_mod.clone(),
                target: SyncTarget::Server,
            });
        }

        // Handle missing mods on source (self) - these should be removed from target
        for extra_mod in &compat_result.missing_on_client {
            plan.add_action(SyncAction::RemoveMod {
                mod_id: extra_mod.display_name().unwrap_or("unknown").to_string(), // Use the mod name as ID
                mod_info: extra_mod.clone(),
                target: SyncTarget::Client,
            });
        }

        // Handle version mismatches
        for version_mismatch in &compat_result.version_mismatches {
            // Find the source mod for the update
            if let Some(source_mod) = self_structure
                .mods
                .mods
                .iter()
                .find(|m| m.display_name().unwrap_or("unknown") == version_mismatch.mod_name)
                && let Some(target_mod) =
                    other_structure.mods.mods.iter().find(|m| {
                        m.display_name().unwrap_or("unknown") == version_mismatch.mod_name
                    })
            {
                plan.add_action(SyncAction::UpdateMod {
                    mod_id: version_mismatch.mod_id.clone(),
                    from_version: version_mismatch.server_version.clone(),
                    to_version: version_mismatch.client_version.clone(),
                    current_path: target_mod
                        .file_path()
                        .unwrap_or(&std::path::PathBuf::new())
                        .to_path_buf(),
                    new_path: source_mod
                        .file_path()
                        .unwrap_or(&std::path::PathBuf::new())
                        .to_path_buf(),
                });
            }
        }

        // Handle ignored mods
        for ignored_mod_id in &compat_result.ignored_mods {
            plan.add_action(SyncAction::KeepAsIs {
                mod_id: ignored_mod_id.clone(),
                reason: "Mod ignored by compatibility rules".to_string(),
            });
        }

        Ok(plan)
    }

    /// Executes a sync plan, performing the actual file operations.
    ///
    /// # Arguments
    ///
    /// * `plan` - The sync plan to execute
    /// * `progress` - Optional progress callback for file operations
    pub async fn execute_sync_plan(
        &mut self,
        plan: &SyncPlan,
        _progress: Option<ProgressCallback>,
    ) -> Result<()> {

        for action in &plan.actions {
            match action {
                SyncAction::AddMod {
                    mod_info,
                    target: SyncTarget::Server,
                } => {
                    // Upload the mod file
                    let remote_path = PathBuf::from("mods").join(
                        mod_info
                            .file_path()
                            .and_then(|p| p.file_name())
                            .unwrap_or_default(),
                    );

                    if let Some(file_source) = self.connector.as_file_based() {
                        file_source
                            .upload_file(
                                mod_info.file_path().unwrap_or(&std::path::PathBuf::new()),
                                &remote_path,
                                None, // Progress callbacks not supported for individual file operations yet
                            )
                            .await
                            .map_err(|e| ManagerError::UpdateFailed {
                                action: format!(
                                    "Add mod {}",
                                    mod_info.display_name().unwrap_or("unknown")
                                ),
                                reason: e.to_string(),
                            })?;
                    } else {
                        return Err(ManagerError::UpdateFailed {
                            action: format!(
                                "Add mod {}",
                                mod_info.display_name().unwrap_or("unknown")
                            ),
                            reason: "Connector does not support file operations".to_string(),
                        });
                    }
                }

                SyncAction::RemoveMod {
                    mod_info,
                    target: SyncTarget::Server,
                    ..
                } => {
                    // Delete the mod file
                    let remote_path = PathBuf::from("mods").join(
                        mod_info
                            .file_path()
                            .and_then(|p| p.file_name())
                            .unwrap_or_default(),
                    );

                    if let Some(file_source) = self.connector.as_file_based() {
                        file_source
                            .delete_file(&remote_path)
                            .await
                            .map_err(|e| ManagerError::UpdateFailed {
                                action: format!(
                                    "Remove mod {}",
                                    mod_info.display_name().unwrap_or("unknown")
                                ),
                                reason: e.to_string(),
                            })?;
                    } else {
                        return Err(ManagerError::UpdateFailed {
                            action: format!(
                                "Remove mod {}",
                                mod_info.display_name().unwrap_or("unknown")
                            ),
                            reason: "Connector does not support file operations".to_string(),
                        });
                    }
                }

                SyncAction::UpdateMod {
                    mod_id,
                    new_path,
                    current_path,
                    ..
                } => {
                    if let Some(file_source) = self.connector.as_file_based() {
                        // Replace the mod file
                        let remote_path =
                            PathBuf::from("mods").join(current_path.file_name().unwrap_or_default());

                        // Delete old version
                        let _ = file_source.delete_file(&remote_path).await;

                        // Upload new version
                        let new_remote_path =
                            PathBuf::from("mods").join(new_path.file_name().unwrap_or_default());

                        file_source
                            .upload_file(
                                new_path,
                                &new_remote_path,
                                None, // Progress callbacks not supported for individual file operations yet
                            )
                            .await
                            .map_err(|e| ManagerError::UpdateFailed {
                                action: format!("Update mod {mod_id}"),
                                reason: e.to_string(),
                            })?;
                    } else {
                        return Err(ManagerError::UpdateFailed {
                            action: format!("Update mod {mod_id}"),
                            reason: "Connector does not support file operations".to_string(),
                        });
                    }
                }

                SyncAction::KeepAsIs { .. } => {
                    // No action needed
                }

                // Handle client-side actions (not implemented for server connectors)
                SyncAction::AddMod {
                    target: SyncTarget::Client,
                    ..
                }
                | SyncAction::RemoveMod {
                    target: SyncTarget::Client,
                    ..
                } => {
                    return Err(ManagerError::UpdateFailed {
                        action: "Client-side action".to_string(),
                        reason: "Cannot perform client actions with server connector".to_string(),
                    });
                }
            }
        }

        // Invalidate cached structure to force rescan
        self.structure = None;

        Ok(())
    }

    /// Returns a reference to the cached structure, if available.
    pub fn structure(&self) -> Option<&MinecraftStructure> {
        self.structure.as_ref()
    }

    /// Returns cache statistics if JAR cache is available.
    pub fn cache_stats(&self) -> Option<mc_link_core::CacheStats> {
        self.jar_cache.as_ref().map(|cache| cache.stats())
    }

    /// Forces a fresh scan, ignoring any cached structure.
    pub async fn refresh(&mut self) -> Result<&MinecraftStructure> {
        self.structure = None;
        self.scan().await
    }

    async fn check_directory_exists(&self, path: &std::path::Path) -> Result<bool> {
        if let Some(file_source) = self.connector.as_file_based() {
            let files = file_source.list_files(path).await;
            Ok(files.is_ok())
        } else {
            // For non-file-based connectors, assume directories don't exist
            Ok(false)
        }
    }
}

impl<'a> std::fmt::Debug for MinecraftManager<'a>
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MinecraftManager")
            .field("structure", &self.structure)
            .field("parallel_enabled", &self.parallel_enabled)
            .finish_non_exhaustive()
    }
}
