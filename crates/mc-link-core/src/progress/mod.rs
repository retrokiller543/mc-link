//! Progress reporting utilities for long-running operations.
//!
//! This module provides a comprehensive progress reporting system designed for
//! Minecraft server management operations. It supports structured progress updates,
//! multiple reporting channels, and performance metrics like throughput tracking.
//!
//! # Architecture
//!
//! The progress system consists of several key components:
//!
//! - **[`ProgressUpdate`]** - Core data structure containing progress information
//! - **[`ProgressStage`]** - Enum representing different operation phases
//! - **[`ProgressReporter`]** - Callback-based progress consumers
//! - **[`ProgressSender`]** - Channel-based progress distribution
//! - **[`ProgressAware`]** - Trait for operations that support progress reporting
//!
//! # Usage Patterns
//!
//! ## Basic Progress Reporting
//!
//! ```no_run
//! use mc_link_core::progress::{ProgressStage, ProgressUpdate, create_progress_reporter};
//!
//! // Create a simple console reporter
//! let reporter = create_progress_reporter(|update| {
//!     println!("Progress: {}", update);
//! });
//!
//! // Send progress updates
//! let update = ProgressUpdate::new(ProgressStage::Downloading, 50, 100);
//! reporter(update); // Output: "Downloading: 50/100 (50.0%)"
//! ```
//!
//! ## Channel-Based Progress Distribution
//!
//! For scenarios where progress needs to be collected from multiple sources
//! or distributed to multiple consumers:
//!
//! ```no_run
//! use mc_link_core::progress::{
//!     create_progress_sender,
//!     create_channel_progress_reporter,
//!     ProgressStage,
//!     ProgressUpdate
//! };
//!
//! # async fn example() {
//! let (sender, mut receiver) = create_progress_sender();
//! let reporter = create_channel_progress_reporter(sender.clone());
//!
//! // Send progress from multiple workers
//! tokio::spawn({
//!     let sender = sender.clone();
//!     async move {
//!         for i in 0..=10 {
//!             let update = ProgressUpdate::new(ProgressStage::Analyzing, i, 10);
//!             let _ = sender.send(update);
//!         }
//!     }
//! });
//!
//! // Collect all progress updates
//! while let Some(update) = receiver.recv().await {
//!     println!("Received: {}", update);
//!     if update.is_complete() {
//!         break;
//!     }
//! }
//! # }
//! ```
//!
//! ## Integration with Operations
//!
//! Operations can implement [`ProgressAware`] to accept progress reporters:
//!
//! ```no_run
//! use mc_link_core::progress::{ProgressAware, ProgressReporter, ProgressStage, ProgressUpdate};
//!
//! struct ServerScanner {
//!     reporter: Option<ProgressReporter>,
//! }
//!
//! impl ProgressAware for ServerScanner {
//!     fn set_progress_reporter(&mut self, reporter: ProgressReporter) {
//!         self.reporter = Some(reporter);
//!     }
//!
//!     fn clear_progress_reporter(&mut self) {
//!         self.reporter = None;
//!     }
//! }
//!
//! impl ServerScanner {
//!     async fn scan_files(&self, files: &[&str]) {
//!         for (i, file) in files.iter().enumerate() {
//!             // Perform scanning work...
//!             
//!             // Report progress
//!             if let Some(ref reporter) = self.reporter {
//!                 let update = ProgressUpdate::with_message(
//!                     ProgressStage::Analyzing,
//!                     i as u64 + 1,
//!                     files.len() as u64,
//!                     file.to_string()
//!                 );
//!                 reporter(update);
//!             }
//!         }
//!     }
//! }
//! ```
//!
//! # Progress Stages
//!
//! The system defines several standard operation stages:
//!
//! - **Connecting** - Establishing server connections
//! - **Listing** - Enumerating files and directories
//! - **Downloading** - Transferring files
//! - **Analyzing** - Processing and parsing files
//! - **Comparing** - Comparing server states
//! - **Synchronizing** - Applying changes
//! - **CheckingCache** - Validating cached data
//! - **UpdatingCache** - Writing to cache
//! - **CleaningUp** - Cleanup operations
//! - **Completed** - Operation finished
//!
//! # Performance Considerations
//!
//! - Progress reporters should perform minimal work to avoid slowing operations
//! - Channel-based reporters use unbounded channels to prevent blocking
//! - Format operations (like [`format_bytes`]) are optimized for frequent use
//! - Progress updates include optional throughput information for performance monitoring
//!
//! # Error Handling
//!
//! The progress system is designed to be resilient:
//!
//! - Reporter failures don't affect main operations
//! - Channel send failures are handled gracefully
//! - Progress operations are optional and can be disabled
//!
//! [`ProgressUpdate`]: types::ProgressUpdate
//! [`ProgressStage`]: types::ProgressStage
//! [`ProgressReporter`]: reporters::ProgressReporter
//! [`ProgressSender`]: reporters::ProgressSender
//! [`ProgressAware`]: reporters::ProgressAware
//! [`format_bytes`]: utils::format_bytes

pub mod reporters;
pub mod types;
pub mod utils;

pub use reporters::{
    create_channel_progress_reporter, 
    create_progress_reporter, 
    create_progress_sender,
    ProgressAware, 
    ProgressReporter, 
    ProgressSender
};
pub use types::{ProgressStage, ProgressUpdate};
pub use utils::format_bytes;

// Test module for integration tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_progress_percentage() {
        let progress = ProgressUpdate::new(ProgressStage::Downloading, 50, 100);
        assert_eq!(progress.percentage(), 0.5);

        let progress = ProgressUpdate::new(ProgressStage::Downloading, 0, 100);
        assert_eq!(progress.percentage(), 0.0);

        let progress = ProgressUpdate::new(ProgressStage::Downloading, 100, 100);
        assert_eq!(progress.percentage(), 1.0);

        let progress = ProgressUpdate::new(ProgressStage::Downloading, 0, 0);
        assert_eq!(progress.percentage(), 0.0);
    }

    #[test]
    fn test_progress_is_complete() {
        let progress = ProgressUpdate::new(ProgressStage::Completed, 50, 100);
        assert!(progress.is_complete());

        let progress = ProgressUpdate::new(ProgressStage::Downloading, 100, 100);
        assert!(progress.is_complete());

        let progress = ProgressUpdate::new(ProgressStage::Downloading, 50, 100);
        assert!(!progress.is_complete());
    }

    #[test]
    fn test_progress_display() {
        let progress = ProgressUpdate::new(ProgressStage::Downloading, 50, 100);
        assert_eq!(progress.to_string(), "Downloading: 50/100 (50.0%)");

        let progress = ProgressUpdate::with_message(
            ProgressStage::Downloading,
            25,
            100,
            "mod-file.jar".to_string(),
        );
        assert_eq!(
            progress.to_string(),
            "Downloading: 25/100 (25.0%) - mod-file.jar"
        );

        let progress = ProgressUpdate::with_throughput(ProgressStage::Downloading, 50, 100, 1024);
        assert_eq!(
            progress.to_string(),
            "Downloading: 50/100 (50.0%) (1.0 KB/s)"
        );
    }

    #[tokio::test]
    async fn test_channel_progress_reporter() {
        let (sender, mut receiver) = create_progress_sender();
        let reporter = create_channel_progress_reporter(sender);

        let update = ProgressUpdate::new(ProgressStage::Analyzing, 10, 20);
        reporter(update);

        let received = receiver.recv().await.unwrap();
        assert_eq!(received.current, 10);
        assert_eq!(received.total, 20);
        assert_eq!(received.stage, ProgressStage::Analyzing);
    }

    #[test]
    fn test_callback_progress_reporter() {
        use std::sync::{Arc, Mutex};
        
        let updates = Arc::new(Mutex::new(Vec::new()));
        let updates_clone = Arc::clone(&updates);
        
        let reporter = create_progress_reporter(move |update| {
            updates_clone.lock().unwrap().push(update);
        });

        let update = ProgressUpdate::new(ProgressStage::Connecting, 1, 5);
        reporter(update);

        let stored_updates = updates.lock().unwrap();
        assert_eq!(stored_updates.len(), 1);
        assert_eq!(stored_updates[0].current, 1);
        assert_eq!(stored_updates[0].total, 5);
    }
}