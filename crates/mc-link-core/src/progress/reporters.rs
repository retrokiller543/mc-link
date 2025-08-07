//! Progress reporting implementations and factories.
//!
//! This module provides various implementations of progress reporters,
//! including channel-based reporters, callback-based reporters, and
//! factory functions for creating common reporter types.

use super::types::ProgressUpdate;
use tokio::sync::mpsc;

/// Type alias for progress update senders.
///
/// This sender can be cloned and used across multiple threads to send
/// progress updates to a central receiver. It uses an unbounded channel
/// to prevent blocking on progress updates.
///
/// # Usage Patterns
///
/// ```no_run
/// use mc_link_core::progress::{create_progress_sender, ProgressStage, ProgressUpdate};
///
/// # async fn example() {
/// let (sender, mut receiver) = create_progress_sender();
/// 
/// // Clone sender for use in worker tasks
/// let worker_sender = sender.clone();
/// 
/// // Send progress updates
/// let update = ProgressUpdate::new(ProgressStage::Downloading, 10, 100);
/// let _ = worker_sender.send(update);
/// 
/// // Receive progress updates
/// if let Some(update) = receiver.recv().await {
///     println!("Progress: {}", update);
/// }
/// # }
/// ```
pub type ProgressSender = mpsc::UnboundedSender<ProgressUpdate>;

/// Enhanced progress callback that receives structured progress updates.
///
/// This type represents a thread-safe callback function that can receive
/// progress updates. It's designed to be passed between threads and called
/// from async contexts without blocking.
///
/// # Design Considerations
///
/// - **Thread Safety**: Must be `Send + Sync` for use across threads
/// - **Non-blocking**: Should perform minimal work to avoid slowing operations
/// - **Error Handling**: Failures in progress reporting shouldn't crash operations
///
/// # Usage Examples
///
/// ```no_run
/// use mc_link_core::progress::{ProgressReporter, ProgressUpdate, ProgressStage};
///
/// fn create_console_reporter() -> ProgressReporter {
///     Box::new(|update: ProgressUpdate| {
///         println!("[{}] {}", chrono::Utc::now().format("%H:%M:%S"), update);
///     })
/// }
///
/// fn example_usage() {
///     let reporter = create_console_reporter();
///     let update = ProgressUpdate::new(ProgressStage::Analyzing, 5, 20);
///     reporter(update);
/// }
/// ```
pub type ProgressReporter = Box<dyn Fn(ProgressUpdate) + Send + Sync>;

/// Trait for operations that can report progress.
///
/// This trait standardizes how operations accept and use progress reporters,
/// enabling consistent progress reporting across different operation types.
/// 
/// # Implementation Guidelines
///
/// Implementers should:
/// - Store the reporter in an `Option` to handle the case where no reporter is set
/// - Check for reporter presence before calling to avoid unnecessary work
/// - Handle reporter failures gracefully without stopping the operation
/// - Call reporters at reasonable intervals to avoid overwhelming consumers
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::progress::{ProgressAware, ProgressReporter, ProgressUpdate, ProgressStage};
///
/// struct FileDownloader {
///     reporter: Option<ProgressReporter>,
/// }
///
/// impl ProgressAware for FileDownloader {
///     fn set_progress_reporter(&mut self, reporter: ProgressReporter) {
///         self.reporter = Some(reporter);
///     }
///
///     fn clear_progress_reporter(&mut self) {
///         self.reporter = None;
///     }
/// }
///
/// impl FileDownloader {
///     async fn download(&self, total_bytes: u64) {
///         let mut downloaded = 0;
///         
///         while downloaded < total_bytes {
///             // Simulate download work
///             downloaded += 1024;
///             
///             // Report progress if reporter is available
///             if let Some(ref reporter) = self.reporter {
///                 let update = ProgressUpdate::new(
///                     ProgressStage::Downloading,
///                     downloaded,
///                     total_bytes
///                 );
///                 reporter(update);
///             }
///         }
///     }
/// }
/// ```
pub trait ProgressAware {
    /// Sets the progress reporter for this operation.
    ///
    /// This method configures the operation to send progress updates to
    /// the provided reporter. The reporter will be called at appropriate
    /// intervals during operation execution.
    ///
    /// # Arguments
    ///
    /// * `reporter` - The progress reporter to use for this operation
    fn set_progress_reporter(&mut self, reporter: ProgressReporter);

    /// Removes the progress reporter.
    ///
    /// After calling this method, the operation will no longer send
    /// progress updates. This can be useful for performance optimization
    /// when progress reporting is no longer needed.
    fn clear_progress_reporter(&mut self);
}

/// Creates a progress sender/receiver pair for channel-based progress reporting.
///
/// This function creates an unbounded mpsc channel specifically designed for
/// progress updates. The sender can be cloned and distributed to multiple
/// workers, while the receiver collects all updates in a single location.
///
/// # Channel Characteristics
///
/// - **Unbounded**: Progress updates never block the sender
/// - **Multi-producer**: Multiple senders can write to the same receiver
/// - **Single-consumer**: Only one receiver per channel
/// - **Async-compatible**: Works with tokio async runtime
///
/// # Returns
///
/// A tuple containing:
/// - `ProgressSender` - Can be cloned and distributed to workers
/// - `UnboundedReceiver<ProgressUpdate>` - Receives all progress updates
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::progress::{create_progress_sender, ProgressStage, ProgressUpdate};
/// use tokio;
///
/// # async fn example() {
/// let (sender, mut receiver) = create_progress_sender();
/// 
/// // Spawn a background task that sends progress
/// let worker_sender = sender.clone();
/// tokio::spawn(async move {
///     for i in 0..=100 {
///         let update = ProgressUpdate::new(ProgressStage::Downloading, i, 100);
///         if worker_sender.send(update).is_err() {
///             break; // Receiver was dropped
///         }
///         tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;
///     }
/// });
/// 
/// // Process progress updates
/// while let Some(update) = receiver.recv().await {
///     println!("Progress: {}", update);
///     if update.is_complete() {
///         break;
///     }
/// }
/// # }
/// ```
pub fn create_progress_sender() -> (ProgressSender, mpsc::UnboundedReceiver<ProgressUpdate>) {
    mpsc::unbounded_channel()
}

/// Creates a progress reporter that sends updates via a channel.
///
/// This function creates a `ProgressReporter` that forwards all progress
/// updates to the provided channel sender. This is useful for decoupling
/// progress generation from progress consumption.
///
/// # Error Handling
///
/// If the channel is closed (receiver dropped), send attempts will fail
/// silently. This prevents progress reporting failures from affecting
/// the main operation.
///
/// # Arguments
///
/// * `sender` - The channel sender to forward updates to
///
/// # Returns
///
/// A `ProgressReporter` that sends updates via the provided channel.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::progress::{
///     create_progress_sender, 
///     create_channel_progress_reporter,
///     ProgressStage, 
///     ProgressUpdate
/// };
///
/// # async fn example() {
/// let (sender, mut receiver) = create_progress_sender();
/// let reporter = create_channel_progress_reporter(sender);
/// 
/// // Use the reporter
/// let update = ProgressUpdate::new(ProgressStage::Connecting, 1, 5);
/// reporter(update);
/// 
/// // Receive the update
/// if let Some(received_update) = receiver.recv().await {
///     println!("Received: {}", received_update);
/// }
/// # }
/// ```
pub fn create_channel_progress_reporter(sender: ProgressSender) -> ProgressReporter {
    Box::new(move |update: ProgressUpdate| {
        let _ = sender.send(update);
    })
}

/// Helper function to create a simple progress reporter from a callback function.
///
/// This is a convenience function that wraps any compatible callback function
/// into a `ProgressReporter`. The callback must be thread-safe and have a
/// compatible signature.
///
/// # Type Constraints
///
/// The callback function must be:
/// - `Fn(ProgressUpdate)` - Takes progress updates as input
/// - `Send + Sync + 'static` - Thread-safe and owns all its data
///
/// # Arguments
///
/// * `callback` - The callback function to wrap
///
/// # Returns
///
/// A `ProgressReporter` that calls the provided callback.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::progress::{create_progress_reporter, ProgressUpdate, ProgressStage};
///
/// // Create a simple console reporter
/// let console_reporter = create_progress_reporter(|update: ProgressUpdate| {
///     println!("[PROGRESS] {}", update);
/// });
///
/// // Create a reporter that logs to a specific target
/// let log_reporter = create_progress_reporter(|update: ProgressUpdate| {
///     tracing::info!(
///         stage = ?update.stage,
///         current = update.current,
///         total = update.total,
///         percentage = update.percentage() * 100.0,
///         "Progress update"
///     );
/// });
///
/// // Use the reporters
/// let update = ProgressUpdate::new(ProgressStage::Analyzing, 10, 50);
/// console_reporter(update.clone());
/// log_reporter(update);
/// ```
///
/// # Advanced Usage with State
///
/// For reporters that need to maintain state, consider using `Arc<Mutex<T>>`
/// or other thread-safe containers:
///
/// ```no_run
/// use mc_link_core::progress::{create_progress_reporter, ProgressUpdate};
/// use std::sync::{Arc, Mutex};
///
/// #[derive(Default)]
/// struct ProgressStats {
///     updates_received: usize,
///     last_percentage: f64,
/// }
///
/// let stats = Arc::new(Mutex::new(ProgressStats::default()));
/// let stats_clone = Arc::clone(&stats);
///
/// let tracking_reporter = create_progress_reporter(move |update: ProgressUpdate| {
///     if let Ok(mut stats) = stats_clone.lock() {
///         stats.updates_received += 1;
///         stats.last_percentage = update.percentage();
///     }
/// });
/// ```
pub fn create_progress_reporter<F>(callback: F) -> ProgressReporter
where
    F: Fn(ProgressUpdate) + Send + Sync + 'static,
{
    Box::new(callback)
}