//! Server connector implementations for various connection methods.
//!
//! This crate provides concrete implementations of the [`ModSource`] trait
//! for different connection methods like local filesystem access, FTP, SSH, etc.

#![cfg_attr(not(debug_assertions), forbid(missing_docs))]

pub mod connectors;
pub mod prelude;

pub use connectors::*;

use mc_link_core::prelude::ModSource;
use serde::{Deserialize, Serialize};
