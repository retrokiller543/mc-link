//! Core progress reporting types and data structures.
//!
//! This module defines the fundamental types used throughout the progress
//! reporting system, including stages, updates, and formatting utilities.

use std::fmt;

/// Represents different stages of a Minecraft server operation.
///
/// This enum provides a comprehensive set of operation stages that can occur
/// during server management tasks like scanning, synchronization, and cache
/// operations. Each stage represents a distinct phase with its own progress
/// characteristics.
///
/// # Usage in Progress Reporting
///
/// Progress stages help users understand what operation is currently happening
/// and provide context for progress percentages. Different stages may have
/// different progress semantics (file count, byte count, etc.).
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::progress::ProgressStage;
///
/// let stage = ProgressStage::Downloading;
/// println!("Current operation: {}", stage); // "Current operation: Downloading"
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgressStage {
    /// Establishing connection to server
    ///
    /// This stage represents the initial connection phase, including
    /// authentication, network setup, and handshake operations.
    Connecting,
    
    /// Listing files on the server
    ///
    /// During this stage, the system is enumerating files and directories
    /// on the remote server or local filesystem.
    Listing,
    
    /// Downloading files from server
    ///
    /// Active file transfer operations, typically measured in bytes
    /// transferred and transfer rates.
    Downloading,
    
    /// Analyzing downloaded files (JAR extraction, etc.)
    ///
    /// This stage involves parsing JAR files, extracting metadata,
    /// and building mod information structures.
    Analyzing,
    
    /// Comparing server structures
    ///
    /// The system is comparing two server configurations to determine
    /// differences and generate synchronization plans.
    Comparing,
    
    /// Synchronizing files between servers
    ///
    /// Active synchronization operations, including file transfers,
    /// deletions, and directory structure updates.
    Synchronizing,
    
    /// Checking cache for existing data
    ///
    /// Cache lookup operations to determine if data is already available
    /// locally, avoiding redundant operations.
    CheckingCache,
    
    /// Updating cache with new data
    ///
    /// Writing new or updated information to persistent cache storage,
    /// including index updates and cleanup operations.
    UpdatingCache,
    
    /// Cleaning up temporary files
    ///
    /// Removing temporary files, closing connections, and performing
    /// final cleanup operations before completion.
    CleaningUp,
    
    /// Operation completed
    ///
    /// All operations have finished successfully. This is a terminal
    /// state indicating the process is complete.
    Completed,
}

impl fmt::Display for ProgressStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProgressStage::Connecting => write!(f, "Connecting"),
            ProgressStage::Listing => write!(f, "Listing files"),
            ProgressStage::Downloading => write!(f, "Downloading"),
            ProgressStage::Analyzing => write!(f, "Analyzing"),
            ProgressStage::Comparing => write!(f, "Comparing"),
            ProgressStage::Synchronizing => write!(f, "Synchronizing"),
            ProgressStage::CheckingCache => write!(f, "Checking cache"),
            ProgressStage::UpdatingCache => write!(f, "Updating cache"),
            ProgressStage::CleaningUp => write!(f, "Cleaning up"),
            ProgressStage::Completed => write!(f, "Completed"),
        }
    }
}

/// Represents a progress update for an operation.
///
/// This structure contains all information needed to display progress to users,
/// including the current stage, numerical progress, optional messages, and
/// performance metrics like throughput.
///
/// # Progress Semantics
///
/// The `current` and `total` fields represent progress units, which may be:
/// - File counts (e.g., "15 of 100 files processed")
/// - Byte counts (e.g., "1.5 MB of 10 MB downloaded")  
/// - Abstract units (e.g., "3 of 5 servers compared")
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::progress::{ProgressStage, ProgressUpdate};
///
/// // Basic progress update
/// let update = ProgressUpdate::new(ProgressStage::Downloading, 50, 100);
/// assert_eq!(update.percentage(), 0.5);
/// println!("{}", update); // "Downloading: 50/100 (50.0%)"
///
/// // Progress update with context message
/// let update = ProgressUpdate::with_message(
///     ProgressStage::Analyzing,
///     3,
///     10,
///     "example_mod.jar".to_string()
/// );
/// println!("{}", update); // "Analyzing: 3/10 (30.0%) - example_mod.jar"
///
/// // Progress update with throughput information
/// let update = ProgressUpdate::with_throughput(
///     ProgressStage::Downloading,
///     1024,
///     2048,
///     512  // 512 bytes/second
/// );
/// println!("{}", update); // "Downloading: 1024/2048 (50.0%) (512 B/s)"
/// ```
#[derive(Debug, Clone)]
pub struct ProgressUpdate {
    /// Current stage of the operation
    pub stage: ProgressStage,
    
    /// Current progress value (e.g., files processed, bytes transferred)
    pub current: u64,
    
    /// Total expected progress (e.g., total files, total bytes)
    pub total: u64,
    
    /// Optional message providing additional context
    ///
    /// This can contain information like the current filename being processed,
    /// server name, or other contextual details that help users understand
    /// what specific operation is happening.
    pub message: Option<String>,
    
    /// Optional indication of data transfer rate (bytes per second)
    ///
    /// This field is primarily useful for download/upload operations where
    /// throughput provides meaningful feedback about performance and allows
    /// estimation of remaining time.
    pub throughput: Option<u64>,
}

impl ProgressUpdate {
    /// Creates a new basic progress update.
    ///
    /// This constructor creates a progress update with only the essential
    /// information: stage, current progress, and total expected progress.
    ///
    /// # Arguments
    ///
    /// * `stage` - The current operation stage
    /// * `current` - Current progress value
    /// * `total` - Total expected progress value
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mc_link_core::progress::{ProgressStage, ProgressUpdate};
    ///
    /// let update = ProgressUpdate::new(ProgressStage::Listing, 25, 100);
    /// assert_eq!(update.current, 25);
    /// assert_eq!(update.total, 100);
    /// assert_eq!(update.percentage(), 0.25);
    /// ```
    pub fn new(stage: ProgressStage, current: u64, total: u64) -> Self {
        Self {
            stage,
            current,
            total,
            message: None,
            throughput: None,
        }
    }

    /// Creates a progress update with a contextual message.
    ///
    /// This is useful when you want to provide additional context about
    /// what specific item is being processed within the current stage.
    ///
    /// # Arguments
    ///
    /// * `stage` - The current operation stage
    /// * `current` - Current progress value
    /// * `total` - Total expected progress value  
    /// * `message` - Descriptive message for additional context
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mc_link_core::progress::{ProgressStage, ProgressUpdate};
    ///
    /// let update = ProgressUpdate::with_message(
    ///     ProgressStage::Analyzing,
    ///     1,
    ///     5,
    ///     "jei-1.19.2.jar".to_string()
    /// );
    /// 
    /// assert_eq!(update.message, Some("jei-1.19.2.jar".to_string()));
    /// ```
    pub fn with_message(stage: ProgressStage, current: u64, total: u64, message: String) -> Self {
        Self {
            stage,
            current,
            total,
            message: Some(message),
            throughput: None,
        }
    }

    /// Creates a progress update with throughput information.
    ///
    /// This constructor is particularly useful for file transfer operations
    /// where transfer speed is relevant to user experience.
    ///
    /// # Arguments
    ///
    /// * `stage` - The current operation stage
    /// * `current` - Current progress value (typically bytes transferred)
    /// * `total` - Total expected progress value (typically total bytes)
    /// * `throughput` - Transfer rate in units per second (typically bytes/second)
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mc_link_core::progress::{ProgressStage, ProgressUpdate};
    ///
    /// let update = ProgressUpdate::with_throughput(
    ///     ProgressStage::Downloading,
    ///     1048576,  // 1 MB transferred
    ///     5242880,  // 5 MB total
    ///     262144    // 256 KB/s throughput
    /// );
    /// 
    /// assert_eq!(update.throughput, Some(262144));
    /// ```
    pub fn with_throughput(
        stage: ProgressStage,
        current: u64,
        total: u64,
        throughput: u64,
    ) -> Self {
        Self {
            stage,
            current,
            total,
            message: None,
            throughput: Some(throughput),
        }
    }

    /// Returns the progress as a percentage (0.0-1.0).
    ///
    /// This method safely handles division by zero by returning 0.0
    /// when the total is 0.
    ///
    /// # Returns
    ///
    /// A floating-point value between 0.0 and 1.0 representing the
    /// completion percentage. Values may exceed 1.0 if current > total.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mc_link_core::progress::{ProgressStage, ProgressUpdate};
    ///
    /// let update = ProgressUpdate::new(ProgressStage::Downloading, 25, 100);
    /// assert_eq!(update.percentage(), 0.25);
    ///
    /// let update = ProgressUpdate::new(ProgressStage::Downloading, 0, 0);
    /// assert_eq!(update.percentage(), 0.0); // Safe division by zero handling
    /// ```
    pub fn percentage(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.current as f64 / self.total as f64
        }
    }

    /// Returns whether the operation is complete.
    ///
    /// An operation is considered complete if either:
    /// 1. The stage is explicitly `ProgressStage::Completed`
    /// 2. The current progress equals or exceeds the total
    ///
    /// # Returns
    ///
    /// `true` if the operation is complete, `false` otherwise.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mc_link_core::progress::{ProgressStage, ProgressUpdate};
    ///
    /// // Explicit completion
    /// let update = ProgressUpdate::new(ProgressStage::Completed, 50, 100);
    /// assert!(update.is_complete());
    ///
    /// // Progress-based completion
    /// let update = ProgressUpdate::new(ProgressStage::Downloading, 100, 100);
    /// assert!(update.is_complete());
    ///
    /// // Incomplete operation
    /// let update = ProgressUpdate::new(ProgressStage::Downloading, 50, 100);
    /// assert!(!update.is_complete());
    /// ```
    pub fn is_complete(&self) -> bool {
        self.stage == ProgressStage::Completed || self.current >= self.total
    }
}

impl fmt::Display for ProgressUpdate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}/{} ({:.1}%)",
            self.stage,
            self.current,
            self.total,
            self.percentage() * 100.0
        )?;

        if let Some(ref message) = self.message {
            write!(f, " - {message}")?;
        }

        if let Some(throughput) = self.throughput {
            write!(f, " ({}/s)", super::format_bytes(throughput))?;
        }

        Ok(())
    }
}