#![cfg_attr(debug_assertions, feature(const_type_name))]

//! Core abstractions and types for Minecraft server management.
//!
//! This crate provides the fundamental building blocks for connecting to and managing
//! Minecraft servers across different platforms and connection methods.

//#![cfg_attr(not(debug_assertions), forbid(missing_docs))]

pub mod cache;
pub mod error;
pub mod logging;
pub mod metadata;
pub mod prelude;
pub mod progress;
pub mod server;
pub mod traits;
pub mod version;
mod addon_registry;

use serde::{Deserialize, Serialize};
pub use cache::{CacheBackend, CacheBackendError, FileCacheBackend, MemoryCacheBackend, NamespaceKey, NamespaceKeyBuf, NamespaceCacheProvider, TemplateContext, create_cache_backend, create_cache_backend_from_config, is_supported_backend, supported_backends, CacheStats, CachedJarInfo, GlobalJarCache, ServerStructureCache};
pub use traits::CacheProvider;
pub use error::*;
pub use metadata::ModInfo;
pub use progress::*;
pub use server::*;
pub use version::Version;
pub use addon_registry::*;

pub mod async_trait {
    extern crate async_trait;
    pub use async_trait::async_trait;
}

/// Generates a unified enum for different addon types with automatic trait implementations.
///
/// This macro creates an enum with the specified variants plus a `Custom` variant for
/// plugin support, and automatically implements the `AddonInfo` trait by delegating
/// to the underlying types.
///
/// # Example
///
/// ```ignore
/// use mc_link_core::addon_enum;
///
/// addon_enum! {
///     #[derive(Serialize, Deserialize)]
///     pub enum Addon {
///         Mod(ModInfo),
///         ResourcePack(ResourcePackInfo),
///     }
/// }
/// ```
#[macro_export]
macro_rules! addon_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $(
                $(#[$variant_meta:meta])*
                $variant:ident($type:ty)
            ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Serialize, Deserialize)]
        #[serde(tag = "type", content = "info", rename_all = "snake_case")]
        $vis enum $name {
            $(
                $(#[$variant_meta])*
                $variant($type),
            )*
            /// Custom addon type for plugin support
            Custom(Box<dyn $crate::traits::AddonInfo>),
        }

        #[typetag::serde]
        impl $crate::traits::AddonInfo for $name {
            fn id(&self) -> &str {
                match self {
                    $(Self::$variant(info) => <dyn $crate::traits::AddonInfo>::id(info),)*
                    Self::Custom(info) => <dyn $crate::traits::AddonInfo>::id(info.as_ref()),
                }
            }

            fn version(&self) -> Option<String> {
                match self {
                    $(Self::$variant(info) => <dyn $crate::traits::AddonInfo>::version(info),)*
                    Self::Custom(info) => <dyn $crate::traits::AddonInfo>::version(info.as_ref()),
                }
            }

            fn display_name(&self) -> &str {
                match self {
                    $(Self::$variant(info) => <dyn $crate::traits::AddonInfo>::display_name(info),)*
                    Self::Custom(info) => <dyn $crate::traits::AddonInfo>::display_name(info.as_ref()),
                }
            }

            fn relative_path(&self) -> &str {
                match self {
                    $(Self::$variant(info) => <dyn $crate::traits::AddonInfo>::relative_path(info),)*
                    Self::Custom(info) => <dyn $crate::traits::AddonInfo>::relative_path(info.as_ref()),
                }
            }

            fn file_extensions(&self) -> &[&str] {
                match self {
                    $(Self::$variant(info) => <dyn $crate::traits::AddonInfo>::file_extensions(info),)*
                    Self::Custom(info) => <dyn $crate::traits::AddonInfo>::file_extensions(info.as_ref()),
                }
            }

            fn file_path(&self) -> Option<&std::path::Path> {
                match self {
                    $(Self::$variant(info) => <dyn $crate::traits::AddonInfo>::file_path(info),)*
                    Self::Custom(info) => <dyn $crate::traits::AddonInfo>::file_path(info.as_ref()),
                }
            }

            fn as_any(&self) -> &dyn std::any::Any {
                match self {
                    $(Self::$variant(info) => <dyn $crate::traits::AddonInfo>::as_any(info),)*
                    Self::Custom(info) => <dyn $crate::traits::AddonInfo>::as_any(info.as_ref()),
                }
            }
            
            fn get_type_id(&self) -> std::any::TypeId {
                match self {
                    $(Self::$variant(info) => <dyn $crate::traits::AddonInfo>::get_type_id(info),)*
                    Self::Custom(info) => <dyn $crate::traits::AddonInfo>::get_type_id(info.as_ref()),
                }
            }

            fn into_addon(self: Box<Self>) -> $name {
                *self
            }
        }

        // Generate From implementations for easy conversion
        $(
            impl From<$type> for $name {
                fn from(info: $type) -> Self {
                    Self::$variant(info)
                }
            }
        )*

        impl From<Box<dyn $crate::traits::AddonInfo>> for $name {
            fn from(info: Box<dyn $crate::traits::AddonInfo>) -> Self {
                Self::from_dynamic(info)
            }
        }

        impl $name {
            /// Attempts to downcast to a specific addon type.
            pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
                match self {
                    $(
                        Self::$variant(info) => {
                            // Try to downcast the info to the requested type
                            <dyn $crate::traits::AddonInfo>::as_any(info).downcast_ref::<T>()
                        }
                    )*
                    Self::Custom(info) => {
                        <dyn $crate::traits::AddonInfo>::as_any(info.as_ref()).downcast_ref::<T>()
                    }
                }
            }

            /// Checks if this addon is of a specific variant type.
            pub fn is_variant<T: 'static>(&self) -> bool {
                self.downcast_ref::<T>().is_some()
            }

            /// Creates an addon from a dynamic addon info.
            /// This method now delegates to the `into_addon` method of the trait,
            /// allowing concrete types to specify how they should be converted.
            pub fn from_dynamic(info: Box<dyn $crate::traits::AddonInfo>) -> Self {
                info.into_addon()
            }
        }
    };
}

// Define the unified addon enum using our macro
addon_enum! {
    /// Unified enum representing different types of Minecraft addons.
    ///
    /// This enum can represent any type of addon (mods, resource packs, etc.)
    /// in a type-safe way, while also supporting custom plugin addons through
    /// the `Custom` variant.
    ///
    /// Note: Clone and other traits are not derived due to the Custom variant
    /// containing a trait object. Use manual implementations if needed.
    #[derive(Debug)]
    pub enum Addon {
        /// Minecraft mod addon
        Mod(ModInfo),
        // Future addon types can be added here:
        // ResourcePack(ResourcePackInfo),
        // ShaderPack(ShaderPackInfo),
        // DataPack(DataPackInfo),
    }
}

/// A helper macro for the `connector!` macro to implement trait checks.
///
/// This macro is used within the `as_file_based` and `as_api_based` methods
/// to provide a compile-time check that the connector struct actually implements
/// the specified trait. It allows returning `Some(self)` if the trait is implemented.
///
/// This is not intended for direct use outside of the `connector!` macro's expansion.
#[macro_export]
macro_rules! connector_check {
    ($self_ident:ident, $ident:ident) => {{
        let _ = || {
            fn check<T: $crate::traits::$ident>() {}
            check::<Self>();
        };
        Some($self_ident)
    }};
}

/// Defines a state-managed connector for a `ModSource`.
///
/// This macro generates a struct that manages the connection state (`Disconnected` or `Connected`)
/// and implements the `ModSource` and `ConnectedModSource` traits based on the provided blocks.
/// This reduces boilerplate for creating new connectors.
///
/// # Usage
///
/// The macro is invoked with the definition of a struct, followed by `impl` blocks
/// for the common, `Disconnected`, and `Connected` states.
///
/// - The `struct` block defines the fields of your connector. The macro will add the
///   state management fields automatically.
/// - The `impl` block is for common methods, like a `new` constructor, that should be

///   available regardless of the connection state.
/// - The `impl for Disconnected` block is for the `ModSource` trait. You must implement
///   the `connect` method here.
/// - The `impl for Connected` block is for the `ConnectedModSource` trait. You must
///   implement `disconnect`, `is_connected`, `get_source_info`, and the `as_*` methods here.
///
/// # Example
///
/// ```ignore
/// use mc_link_core::prelude::*;
/// use mc_link_core::connector;
/// use std::marker::PhantomData;
///
/// connector! {
///     /// A struct for a local filesystem connector.
///     pub struct LocalConnector {
///         pub path: String,
///     }
///
///     impl {
///         /// Creates a new LocalConnector.
///         pub fn new(path: &str) -> Self {
///             Self {
///                 path: path.to_string(),
///                 _state: PhantomData,
///             }
///         }
///     }
///
///     impl for Disconnected {
///         async fn connect(self: Box<Self>) -> Result<Box<dyn ConnectedModSource>> {
///             // ... connection logic ...
///             println!("Connecting to {}...", self.path);
///             Ok(Box::new(LocalConnector::<Connected> {
///                 path: self.path,
///                 _state: PhantomData,
///             }))
///         }
///     }
///
///     impl for Connected {
///         async fn disconnect(self: Box<Self>) -> Result<Box<dyn ModSource>> {
///             // ... disconnection logic ...
///             println!("Disconnecting from {}...", self.path);
///             Ok(Box::new(LocalConnector::<Disconnected> {
///                 path: self.path,
///                 _state: PhantomData,
///             }))
///         }
///
///         async fn is_connected(&self) -> bool { true }
///
///         async fn get_source_info(&self) -> Result<SourceInfo> {
///             // ... logic to get source info ...
///             Ok(SourceInfo::default())
///         }
///
///         fn as_file_based(&self) -> Option<&dyn FileBasedModSource> {
///             // Use the helper macro to ensure the trait is implemented
///             connector_check!(self, FileBasedModSource)
///         }
///
///         fn as_api_based(&self) -> Option<&dyn ApiBasedModSource> {
///             None
///         }
///     }
/// }
/// ```
#[macro_export]
macro_rules! connector {
    {
        $(#[$meta:meta])*
        $vis:vis struct $ident:ident {
            $(
                $(#[$field_meta:meta])*
                $field_vis:vis $field:ident: $ty:ty
            ),* $(,)?
        }

        $(impl { $($common_impl:item)* })?

        $(impl for Disconnected {
            $($disconnected_impl:item)*
        })?

        $(impl for Connected {
            $($connected_impl:item)*
        })?
    } => {
        $(#[$meta])*
        $vis struct $ident<S: $crate::traits::ConnectionState = $crate::traits::Disconnected> {
            $(
                $(#[$field_meta])*
                $field_vis $field: $ty,
            )*
            _state: ::std::marker::PhantomData<S>,
        }

        impl<S: $crate::traits::ConnectionState> $ident<S> {
            $($($common_impl)*)?
        }

        $(#[$crate::async_trait::async_trait]
        impl $crate::traits::ModSource for $ident<$crate::traits::Disconnected> {
            $($disconnected_impl)*
        })?

        $(#[$crate::async_trait::async_trait]
        impl $crate::traits::ConnectedModSource for $ident<$crate::traits::Connected> {
            $($connected_impl)*
        })?
    };
}
