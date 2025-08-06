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

pub use cache::{CacheStats, CachedJarInfo, GlobalJarCache, ServerStructureCache};
pub use error::*;
pub use metadata::ModInfo;
pub use progress::*;
pub use server::*;
pub use version::Version;

pub mod async_trait {
    extern crate async_trait;
    pub use async_trait::async_trait;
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
    ($self_ident:ident, $ident:ident) => {
        {let _ = || {
            fn check<T: $crate::traits::$ident>() {}
            check::<Self>();
        };
        Some($self_ident)}
    };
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
