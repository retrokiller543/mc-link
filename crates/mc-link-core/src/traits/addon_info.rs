use std::any::Any;

/// Base trait for all Minecraft addon information types.
///
/// This trait is object-safe and provides the core interface for addon metadata.
/// It serves as the foundation for both static addon types and dynamic plugin addons.
/// All addon information types must implement this trait to be managed by the system.
#[typetag::serde]
pub trait AddonInfo: Send + Sync + std::fmt::Debug + erased_serde::Serialize {
    /// Returns the unique identifier for this addon.
    ///
    /// This should be a stable identifier that uniquely identifies the addon,
    /// typically the mod ID, resource pack name, etc.
    fn id(&self) -> &str;

    /// Returns the version of this addon, if available.
    ///
    /// The version format may vary depending on the addon type and loader.
    /// Returns an owned String since versions are often computed or formatted.
    fn version(&self) -> Option<String>;

    /// Returns the human-readable display name for this addon.
    ///
    /// This is the name that should be shown to users in interfaces.
    fn display_name(&self) -> &str;

    /// Returns the relative path from server root where this addon type is stored.
    ///
    /// For example: "mods", "resourcepacks", "shaderpacks", etc.
    fn relative_path(&self) -> &str;

    /// Returns the file extensions supported by this addon type.
    ///
    /// For example: &["jar"] for mods, &["zip"] for resource packs.
    fn file_extensions(&self) -> &[&str];

    /// Returns the file path for this specific addon instance, if available.
    ///
    /// This may be None for addon info that was created without a file association.
    fn file_path(&self) -> Option<&std::path::Path>;

    /// Provides access to the concrete type for downcasting.
    ///
    /// This enables type-specific operations when working with trait objects.
    /// Use `downcast_ref::<ConcreteType>()` on the returned `Any` to access
    /// the original type.
    fn as_any(&self) -> &dyn Any;
    
    fn get_type_id(&self) -> std::any::TypeId;

    /// Converts a boxed `AddonInfo` trait object into a concrete `Addon` enum.
    ///
    /// This method is used to transform a generic addon into its specific enum
    /// variant (e.g., `Addon::Mod`). The default implementation handles custom
    /// addons by wrapping them in the `Addon::Custom` variant.
    ///
    /// For built-in addon types like `ModInfo`, this method should be overridden
    /// to return the correct variant, e.g., `Addon::Mod(self)`.
    fn into_addon(self: Box<Self>) -> crate::Addon;
}
