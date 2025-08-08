use crate::{ManagerError, Result, SyncAction, SyncPlan, SyncTarget};
use mc_link_compat::{CompatConfig, check_compatibility};
use mc_link_config::{CONFIG_MANAGER, ServerConfig};
use mc_link_connector::to_source;
use mc_link_core::prelude::{ConnectedModSource, ModSource};
use mc_link_core::{Addon, CacheProvider, GlobalJarCache, ModInfo, MinecraftAddonDescriptor, ProgressCallback, ProgressReporter, ProgressStage, ProgressUpdate, ServerStructureCache, create_cache_backend, create_cache_backend_from_config, NamespaceCacheProvider};
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use std::path::Path;
use tokio::sync::Mutex;
use tracing::{debug, error, info, warn};
use inventory;
use mc_link_core::traits::AddonInfo;

/// High-level manager for Minecraft server instances.
///
/// Wraps a connector and provides operations for scanning, comparing,
/// and synchronizing Minecraft server files and configurations.
///
/// The manager uses the inventory registry system to discover and scan
/// all registered addon types, providing a fully extensible and type-safe
/// interface for different addon types (mods, resource packs, etc.).
#[allow(dead_code)]
pub struct MinecraftManager<'a, C = NamespaceCacheProvider>
where
    C: CacheProvider + 'static,
{
    /// The underlying connected connector for server communication
    pub(crate) connector: Arc<dyn ConnectedModSource>,
    server_config: Option<&'a ServerConfig>,
    /// Unified storage for all addon types organized by descriptor reference
    addons_by_descriptor: HashMap<&'static MinecraftAddonDescriptor, Vec<Addon>>,
    /// Whether scanning has been completed
    is_scanned: bool,
    /// Whether to enable parallel processing (default: true)
    pub(crate) parallel_enabled: bool,
    /// Generic cache provider for addon metadata
    pub cache: Option<C>,
    /// Server-specific structure cache
    pub(crate) structure_cache: Option<ServerStructureCache>,
    /// Progress reporter for long-running operations
    pub(crate) progress_reporter: Option<Arc<ProgressReporter>>,
}

impl<'a> MinecraftManager<'a, NamespaceCacheProvider> {
    /// Creates a Minecraft manager from a server configuration.
    ///
    /// The instance will use the appropriate connector based on the
    /// `ConnectionType` specified in the configuration and connects immediately.
    pub async fn from_config(server_config: &'a ServerConfig) -> Result<Self> {
        let disconnected_connector = to_source(&server_config.connection);
        let connector = disconnected_connector.connect().await?;

        debug!("Created and connected MinecraftManager from config");

        let structure_cache =
            ServerStructureCache::load(server_config.id.clone(), &CONFIG_MANAGER.cache_dir())
                .unwrap_or_else(|_| ServerStructureCache::new(server_config.id.clone()));

        Ok(Self {
            connector: Arc::from(connector),
            server_config: Some(server_config),
            addons_by_descriptor: HashMap::new(),
            is_scanned: false,
            parallel_enabled: true,
            cache: None,
            structure_cache: Some(structure_cache),
            progress_reporter: None,
        })
    }

    /// Sets up caching for this manager using the global configuration.
    pub async fn with_caching(mut self) -> Result<Self> {
        let config = CONFIG_MANAGER.manager();

        if config.cache.cache_enabled {
            let backend = if let Some(server_config) = self.server_config {
                // TODO: If backend is not specified, dont create a cache
                let backend_name = server_config.cache_backend.as_ref()
                    .unwrap_or(&config.cache.default_backend);
                create_cache_backend(backend_name.as_str(), &config.cache.cache_dir).await?
            } else {
                create_cache_backend_from_config(&config.cache).await?
            };
            
            let server_name = self.server_config.map_or("unknown", |s| s.id.as_str());
            let context = HashMap::from_iter([("server_id".to_string(), server_name.to_string())]);
            let provider = NamespaceCacheProvider::new(backend, context);
            
            self.cache = Some(provider);
            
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
}

impl<'a, C> MinecraftManager<'a, C>
where
    C: CacheProvider + 'static,
{
    /// Creates a new Minecraft manager with the given disconnected connector and connects immediately.
    ///
    /// # Arguments
    ///
    /// * `connector` - The server connector to use for operations
    pub async fn new(
        connector: Box<dyn ModSource>,
    ) -> Result<MinecraftManager<'a, GlobalJarCache>> {
        let connected_connector = connector.connect().await?;
        Ok(MinecraftManager {
            connector: Arc::from(connected_connector),
            server_config: None,
            addons_by_descriptor: HashMap::new(),
            is_scanned: false,
            parallel_enabled: true,
            cache: None,
            structure_cache: None,
            progress_reporter: None,
        })
    }

    /// Creates a manager with parallel processing disabled.
    pub async fn new_sequential(
        connector: Box<dyn ModSource>,
    ) -> Result<MinecraftManager<'a, GlobalJarCache>> {
        let connected_connector = connector.connect().await?;
        Ok(MinecraftManager {
            connector: Arc::from(connected_connector),
            server_config: None,
            addons_by_descriptor: HashMap::new(),
            is_scanned: false,
            parallel_enabled: false,
            cache: None,
            structure_cache: None,
            progress_reporter: None,
        })
    }

    /// Sets a progress reporter for this manager.
    pub fn with_progress_reporter(mut self, reporter: ProgressReporter) -> Self {
        self.progress_reporter = Some(Arc::new(reporter));
        self
    }

    /// Reports progress if a reporter is set.
    pub(crate) fn report_progress(&self, update: ProgressUpdate) {
        if let Some(ref reporter) = self.progress_reporter {
            reporter(update);
        }
    }

    /// Scans server using inventory registry to discover all addon types.
    /// Reads addon metadata in parallel for performance with caching.
    #[tracing::instrument(skip(self))]
    pub async fn scan(&mut self) -> Result<()> {
        self.scan_with_options(false).await
    }

    /// Scans with cache override options using inventory registry.
    #[tracing::instrument(skip(self))]
    pub async fn scan_with_options(&mut self, ignore_cache: bool) -> Result<()> {
        self.report_progress(ProgressUpdate::new(ProgressStage::CheckingCache, 10, 100));

        if !ignore_cache {
            self.try_load_from_cache().await?;
        }

        self.scan_all_addon_types(ignore_cache).await?;
        self.update_caches(ignore_cache).await?;
        
        self.report_progress(ProgressUpdate::new(ProgressStage::Completed, 100, 100));
        self.is_scanned = true;
        
        Ok(())
    }

    /// Try to load from cache, returns true if successful
    async fn try_load_from_cache(&mut self) -> Result<bool> {
        let config = &CONFIG_MANAGER.manager;
        let use_cache = self.structure_cache
            .as_ref()
            .map(|cache| config.cache.cache_enabled 
                && !cache.is_expired(config.cache.cache_ttl_hours) 
                && !cache.jar_hashes.is_empty())
            .unwrap_or(false);

        if !use_cache {
            return Ok(false);
        }

        info!("Using cached server structure");
        self.load_addons_from_cache().await;
        self.report_progress(ProgressUpdate::with_message(
            ProgressStage::Completed, 100, 100, "Using cached structure".to_string()));
        Ok(true)
    }

    /// Load addons from cache and match them to their descriptors
    async fn load_addons_from_cache(&mut self) {
        let mut addons_to_store: Vec<(&'static MinecraftAddonDescriptor, Addon)> = Vec::new();
        
        if let (Some(cache_provider), Some(structure_cache)) = (&self.cache, &self.structure_cache) {
            for filename in &structure_cache.jar_hashes {
                if let Some(cached_addon) = cache_provider.get(filename).await {
                    // Find the appropriate descriptor for this addon
                    for descriptor in inventory::iter::<MinecraftAddonDescriptor> {
                        if (descriptor.supports_info_type)(&cached_addon as &dyn AddonInfo) {
                            addons_to_store.push((descriptor, cached_addon));
                            break;
                        }
                    }
                }
            }
        }
        
        // Store all the collected addons
        for (descriptor, addon) in addons_to_store {
            self.store_addon_by_descriptor(descriptor, addon);
        }
        
        let total_addons: usize = self.addons_by_descriptor.values().map(|v| v.len()).sum();
        info!("Loaded {} addons from cache", total_addons);
    }

    /// Store addon using descriptor reference as key
    fn store_addon_by_descriptor(&mut self, descriptor: &'static MinecraftAddonDescriptor, addon: Addon) {
        self.addons_by_descriptor.entry(descriptor).or_insert_with(Vec::new).push(addon);
    }

    /// Scan all registered addon types using inventory
    async fn scan_all_addon_types(&mut self, ignore_cache: bool) -> Result<()> {
        self.report_progress(ProgressUpdate::new(ProgressStage::Listing, 20, 100));
        
        // Use inventory to discover all registered addon types
        for descriptor in inventory::iter::<MinecraftAddonDescriptor> {
            info!("Scanning {} addons", descriptor.type_name);
            self.scan_addon_type(descriptor, ignore_cache).await?;
        }

        let total_addons: usize = self.addons_by_descriptor.values().map(|v| v.len()).sum();
        info!("Found {} total addons across all types", total_addons);

        Ok(())
    }

    /// Scan a specific addon type
    async fn scan_addon_type(&mut self, descriptor: &'static MinecraftAddonDescriptor, ignore_cache: bool) -> Result<()> {
        let file_source = self.connector.as_file_based()
            .ok_or_else(|| ManagerError::UpdateFailed {
                action: "List addon files".to_string(),
                reason: "Connector does not support file operations".to_string(),
            })?;

        let items = file_source.list_items(Path::new(descriptor.relative_path)).await.unwrap_or_default();
        let valid_items: Vec<_> = items.into_iter()
            .filter(|item| (descriptor.is_valid_item)(item))
            .collect();

        if valid_items.is_empty() {
            return Ok(());
        }

        info!("Processing {} {} files", valid_items.len(), descriptor.type_name);
        let addons = self.process_addon_items(&valid_items, descriptor, ignore_cache).await?;
        
        if !addons.is_empty() {
            self.addons_by_descriptor.entry(descriptor).or_insert_with(Vec::new).extend(addons);
        }

        Ok(())
    }

    /// Process addon items for a specific type
    #[tracing::instrument(skip(self, items), err, fields(type = descriptor.type_name))]
    async fn process_addon_items(&mut self, items: &[mc_link_core::traits::Item], descriptor: &'static MinecraftAddonDescriptor, ignore_cache: bool) -> Result<Vec<Addon>> {
        let mut cached_addons = Vec::new();
        let mut items_to_download = Vec::new();

        // Stage 1: Fast cache check
        #[cfg(feature = "performance")]
        let start_time = std::time::Instant::now();
        
        if !ignore_cache {
            if let Some(ref cache) = self.cache {
                for item in items {
                    if let Some(filename) = item.path().file_name().and_then(|n| n.to_str()) {
                        if let Some(cached_addon) = cache.get(filename).await {
                            cached_addons.push(cached_addon);
                        } else {
                            items_to_download.push(item.clone());
                        }
                    }
                }
            } else {
                items_to_download.extend_from_slice(items);
            }
        } else {
            items_to_download.extend_from_slice(items);
        }
        
        #[cfg(feature = "performance")]
        {
            let elapsed = start_time.elapsed();
            info!("Cache check took: {:?}", elapsed);
        }
        
        #[cfg(feature = "performance")]
        let start_time = std::time::Instant::now();

        // Stage 2: Concurrent downloads
        let total_downloads = items_to_download.len() as u64;
        let download_progress = Arc::new(Mutex::new(0));
        self.report_progress(ProgressUpdate::new(ProgressStage::Downloading, 0, total_downloads));

        let download_futures = items_to_download.into_iter().map(|item| {
            let connector = Arc::clone(&self.connector);
            let progress = Arc::clone(&download_progress);
            let reporter = self.progress_reporter.clone();
            async move {
                let result = Self::download_item_for_scanning(&item, connector).await;
                let mut num = progress.lock().await;
                
                *num += 1;
                
                if let Some(reporter) = reporter {
                    reporter(ProgressUpdate::new(ProgressStage::Downloading, *num, total_downloads));
                }
                
                result
            }
        });
        let downloaded_items: Vec<_> = futures::future::join_all(download_futures)
            .await
            .into_iter()
            .filter_map(Result::ok)
            .collect();
        
        #[cfg(feature = "performance")]
        {
            let elapsed = start_time.elapsed();
            info!("Download stage took: {:?}", elapsed);
        }
        
        #[cfg(feature = "performance")]
        let start_time = std::time::Instant::now();

        // Stage 3: Concurrent scanning
        let total_scans = downloaded_items.len() as u64;
        let scan_progress = Arc::new(Mutex::new(0));
        self.report_progress(ProgressUpdate::new(ProgressStage::Analyzing, 0, total_scans));

        let scan_futures = downloaded_items.into_iter().map(|item| {
            let progress = Arc::clone(&scan_progress);
            let reporter = self.progress_reporter.clone();
            async move {
                let result = Self::scan_local_item(&item, descriptor).await;
                let mut num = progress.lock().await;
                *num += 1;
                if let Some(reporter) = reporter {
                    reporter(ProgressUpdate::new(ProgressStage::Analyzing, *num, total_scans));
                }
                result
            }
        });
        let mut processed_addons: Vec<Addon> = futures::future::join_all(scan_futures)
            .await
            .into_iter()
            .filter_map(|result| result)
            .collect();
        
        #[cfg(feature = "performance")]
        {
            let elapsed = start_time.elapsed();
            info!("Scan stage took: {:?}", elapsed);
        }
        
        #[cfg(feature = "performance")]
        let start_time = std::time::Instant::now();

        // Stage 4: Cache update and merge
        if !ignore_cache {
            if let Some(ref mut cache) = self.cache {
                let total_updates = processed_addons.len() as u64;
                let reporter = self.progress_reporter.clone();
                
                if let Some(reporter) = reporter {
                    reporter(ProgressUpdate::new(ProgressStage::UpdatingCache, 0, total_updates));
                }
                
                let cache_progress = Arc::new(Mutex::new(0));

                for addon in &processed_addons {
                    let reporter = self.progress_reporter.clone();
                    
                    if let Some(filename) = addon.file_path().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
                        let _ = cache.put(filename, addon).await;
                        
                        if let Some(reporter) = reporter {
                            let total_updates = processed_addons.len() as u64;
                            let mut num = cache_progress.lock().await;
                            *num += 1;
                            
                            reporter(ProgressUpdate::new(ProgressStage::UpdatingCache, *num, total_updates));
                        }
                    }
                }
            }
        }
        
        processed_addons.extend(cached_addons);
        
        #[cfg(feature = "performance")]
        {
            let elapsed = start_time.elapsed();
            info!("Cache update stage took: {:?}", elapsed);
        }
        
        Ok(processed_addons)
    }

    /// Downloads a single item for scanning.
    #[tracing::instrument(skip(connector), err)]
    async fn download_item_for_scanning(item: &mc_link_core::traits::Item, connector: Arc<dyn ConnectedModSource>) -> Result<mc_link_core::traits::Item> {
        let file_source = connector.as_file_based().ok_or_else(|| ManagerError::UpdateFailed {
            action: "Download".to_string(),
            reason: "Not a file-based connector".to_string(),
        })?;
        
        let temp_dir = std::env::temp_dir().join("mc-link-scanning");
        tokio::fs::create_dir_all(&temp_dir).await.map_err(|e| {
            ManagerError::UpdateFailed {
                action: "Create temp directory for scanning".to_string(),
                reason: e.to_string(),
            }
        })?;

        let filename = item.path().file_name().unwrap_or_else(|| std::ffi::OsStr::new("unknown"));
        let local_path = temp_dir.join(filename);

        file_source
            .download_file(item.path(), &local_path, None)
            .await
            .map_err(|e| ManagerError::UpdateFailed {
                action: "Download file for scanning".to_string(),
                reason: e.to_string(),
            })?;

        Ok(mc_link_core::traits::minecraft_addon::Item::new(
            local_path,
            item.is_hidden(),
            false, 
            true,
        ))
    }

    /// Scans a single local item.
    #[tracing::instrument(skip(descriptor))]
    async fn scan_local_item(item: &mc_link_core::traits::Item, descriptor: &'static MinecraftAddonDescriptor) -> Option<Addon> {
        if !(descriptor.is_valid_item)(item) {
            debug!("Downloaded item {} is not valid for scanning", item.path().display());
            return None;
        }

        match (descriptor.scan_item)(item).await {
            Ok(addon_info) => Some(Addon::from_dynamic(addon_info)),
            Err(e) => {
                warn!("Failed to scan {}: {}", item.path().display(), e);
                None
            }
        }
    }

    /// Process a single addon item following the correct cache/download/scan flow
    async fn _process_single_addon_item(&mut self, item: &mc_link_core::traits::Item, descriptor: &'static MinecraftAddonDescriptor, ignore_cache: bool) -> Option<Addon> {
        let filename = item.path().file_name()?.to_str()?.to_string();

        // Step 1: Check cache first if enabled
        if !ignore_cache {
            if let Some(ref cache) = self.cache {
                if let Some(cached_addon) = cache.get(&filename).await {
                    debug!("Cache hit for {}", filename);
                    return Some(cached_addon);
                }
            }
        }

        // Step 2: Cache miss or bypassed - download the file
        let file_source = self.connector.as_file_based()?;
        let local_item = match self.download_file_for_scanning(item, file_source).await {
            Ok(local_item) => local_item,
            Err(e) => {
                error!("Failed to download file for scanning {}: {}", filename, e);
                return None;
            }
        };

        // Step 3: Check if the downloaded item is valid to scan
        if !(descriptor.is_valid_item)(&local_item) {
            debug!("Downloaded item {} is not valid for scanning", filename);
            return None;
        }

        // Step 4: Scan the local downloaded file
        match (descriptor.scan_item)(&local_item).await {
            Ok(addon_info) => {
                let addon = Addon::from_dynamic(addon_info);
                
                // Step 5: Store in cache if enabled
                if !ignore_cache && let Some(ref mut cache) = self.cache {
                    info!("Storing {} in cache", filename);
                    let _ = cache.put(&filename, &addon).await;
                }
                
                Some(addon)
            }
            Err(e) => {
                warn!("Failed to scan {}: {}", filename, e);
                None
            }
        }
    }

    /// Downloads a file for scanning and returns a local Item
    async fn download_file_for_scanning(
        &self,
        remote_item: &mc_link_core::traits::Item,
        file_source: &dyn mc_link_core::prelude::FileBasedModSource,
    ) -> crate::Result<mc_link_core::traits::minecraft_addon::Item> {
        // Create temp directory for downloads
        let temp_dir = std::env::temp_dir().join("mc-link-scanning");
        tokio::fs::create_dir_all(&temp_dir).await.map_err(|e| {
            crate::ManagerError::UpdateFailed {
                action: "Create temp directory for scanning".to_string(),
                reason: e.to_string(),
            }
        })?;

        let filename = remote_item.path().file_name().unwrap_or_else(|| std::ffi::OsStr::new("unknown"));
        let local_path = temp_dir.join(filename);

        // Download the file
        file_source
            .download_file(remote_item.path(), &local_path, None)
            .await
            .map_err(|e| crate::ManagerError::UpdateFailed {
                action: "Download file for scanning".to_string(),
                reason: e.to_string(),
            })?;

        // Return local Item for the downloaded file
        Ok(mc_link_core::traits::minecraft_addon::Item::new(
            local_path,
            remote_item.is_hidden(),
            false, // downloaded file is not a directory
            true,  // downloaded file is a file
        ))
    }

    /// Update all caches
    async fn update_caches(&mut self, ignore_cache: bool) -> Result<()> {
        if ignore_cache {
            return Ok(());
        }

        self.report_progress(ProgressUpdate::new(ProgressStage::UpdatingCache, 95, 100));

        // Update structure cache with addon filenames
        if let Some(ref mut structure_cache) = self.structure_cache {
            let addon_hashes: Vec<String> = self.addons_by_descriptor
                .values()
                .flatten()
                .filter_map(|addon| addon.file_path())
                .filter_map(|path| path.file_name())
                .filter_map(|name| name.to_str())
                .map(|s| s.to_lowercase())
                .collect();

            let directory_structure: HashMap<String, bool> = inventory::iter::<MinecraftAddonDescriptor>()
                .map(|desc| (desc.relative_path.to_string(), self.addons_by_descriptor.contains_key(desc)))
                .collect();

            structure_cache.update(addon_hashes, directory_structure);

            if let Err(e) = structure_cache.save(&CONFIG_MANAGER.cache_dir()) {
                debug!("Failed to save structure cache: {}", e);
            }
        }

        // Save addon cache
        if let Some(cache) = &self.cache {
            if let Err(e) = cache.save().await {
                debug!("Failed to save addon cache: {}", e);
            } else {
                debug!("Successfully saved addon cache");
            }
        }

        Ok(())
    }

    /// Get addons by their addon type using the MinecraftAddon trait
    pub fn get_addons_by_addon_type<T: mc_link_core::traits::MinecraftAddon>(&self) -> Vec<T::Info> 
    where
        T::Info: Clone,
    {
        for (descriptor, addons) in &self.addons_by_descriptor {
            // Check if this descriptor is for the requested addon type by testing with a dummy addon
            if let Some(first_addon) = addons.first() {
                if T::supports_info_type(first_addon as &dyn AddonInfo) {
                    return addons
                        .iter()
                        .filter_map(|addon| addon.downcast_ref::<T::Info>().cloned())
                        .collect();
                }
            }
        }
        Vec::new()
    }

    /// Extract mod infos from addons for compatibility checking
    fn get_mod_infos(&self) -> Vec<ModInfo> {
        self.get_addons_by_addon_type::<mc_link_core::traits::Mods>()
    }

    /// Compares this manager's instance with another and returns a sync plan.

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
    ) -> Result<SyncPlan> {
        // Ensure both managers have scanned
        if !self.is_scanned {
            self.scan().await?;
        }
        if !other.is_scanned {
            other.scan().await?;
        }

        // Extract mod infos for compatibility check
        let self_mods = self.get_mod_infos();
        let other_mods = other.get_mod_infos();

        info!("Starting compatibility check: {} source mods vs {} target mods", 
              self_mods.len(), other_mods.len());

        let compat_result = check_compatibility(&self_mods, &other_mods, compat_config)?;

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
            // Find the source and target mods for the update
            if let Some(source_mod) = self_mods
                .iter()
                .find(|m| m.display_name().unwrap_or("unknown") == version_mismatch.mod_name)
                && let Some(target_mod) = other_mods.iter().find(|m| {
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
                        file_source.delete_file(&remote_path).await.map_err(|e| {
                            ManagerError::UpdateFailed {
                                action: format!(
                                    "Remove mod {}",
                                    mod_info.display_name().unwrap_or("unknown")
                                ),
                                reason: e.to_string(),
                            }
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
                        let remote_path = PathBuf::from("mods")
                            .join(current_path.file_name().unwrap_or_default());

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

        // Mark as unscanned to force rescan
        self.is_scanned = false;

        Ok(())
    }

    /// Returns the count of addons by type
    pub fn addon_counts(&self) -> HashMap<String, usize> {
        self.addons_by_descriptor.iter()
            .map(|(descriptor, addons)| (descriptor.type_name.to_string(), addons.len()))
            .collect()
    }

    /// Returns cache statistics if cache is available (GlobalJarCache only).
    pub fn cache_stats(&self) -> Option<mc_link_core::CacheStats> {
        if let Some(cache) = &self.cache {
            // Try to downcast to GlobalJarCache to get stats
            if let Some(jar_cache) = (cache as &dyn std::any::Any).downcast_ref::<GlobalJarCache>()
            {
                Some(jar_cache.stats())
            } else {
                None
            }
        } else {
            None
        }
    }

    /// Forces a fresh scan, ignoring any cached structure.
    pub async fn refresh(&mut self) -> Result<()> {
        self.is_scanned = false;
        self.addons_by_descriptor.clear();
        self.scan().await
    }

    async fn _check_directory_exists(&self, path: &std::path::Path) -> Result<bool> {
        if let Some(file_source) = self.connector.as_file_based() {
            let items = file_source.list_items(path).await;
            Ok(items.is_ok())
        } else {
            // For non-file-based connectors, assume directories don't exist
            Ok(false)
        }
    }
}

impl<'a> std::fmt::Debug for MinecraftManager<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MinecraftManager")
            .field("addons_by_descriptor", &self.addon_counts())
            .field("parallel_enabled", &self.parallel_enabled)
            .field("is_scanned", &self.is_scanned)
            .finish_non_exhaustive()
    }
}
