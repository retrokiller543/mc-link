//! Progress reporting utilities and helper functions.
//!
//! This module provides utility functions for formatting progress information,
//! working with byte counts, and other common operations in progress reporting.

/// Helper function to format bytes in a human-readable way.
///
/// This function converts raw byte counts into human-readable format using
/// binary prefixes (1024-based) with appropriate unit suffixes. The output
/// is formatted to be concise while maintaining readability.
///
/// # Binary vs Decimal Prefixes
///
/// This function uses binary prefixes (1024-based) rather than decimal 
/// prefixes (1000-based) as is common in computing contexts. This means:
/// - 1024 bytes = "1.0 KB"
/// - 1048576 bytes = "1.0 MB"
///
/// # Arguments
///
/// * `bytes` - The byte count to format
///
/// # Returns
///
/// A formatted string with the appropriate unit suffix. Integer values
/// are shown for bytes, while fractional values (1 decimal place) are
/// shown for larger units.
///
/// # Examples
///
/// ```no_run
/// use mc_link_core::progress::format_bytes;
///
/// assert_eq!(format_bytes(0), "0 B");
/// assert_eq!(format_bytes(512), "512 B");
/// assert_eq!(format_bytes(1024), "1.0 KB");
/// assert_eq!(format_bytes(1536), "1.5 KB");
/// assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
/// assert_eq!(format_bytes(5 * 1024 * 1024 * 1024), "5.0 GB");
/// ```
///
/// # Performance
///
/// This function performs minimal allocations and uses efficient arithmetic
/// operations. It's suitable for use in progress reporting loops where it
/// may be called frequently.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit_index = 0;

    while size >= 1024.0 && unit_index < UNITS.len() - 1 {
        size /= 1024.0;
        unit_index += 1;
    }

    if unit_index == 0 {
        format!("{} {}", bytes, UNITS[unit_index])
    } else {
        format!("{:.1} {}", size, UNITS[unit_index])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(format_bytes(1024 * 1024 * 1024), "1.0 GB");
    }

    #[test]
    fn test_format_bytes_edge_cases() {
        // Very large values
        assert_eq!(format_bytes(5 * 1024_u64.pow(4)), "5.0 TB");
        
        // Just under threshold values
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024 * 1024 - 1), "1024.0 KB");
    }

    #[test]
    fn test_format_bytes_precision() {
        // Test decimal precision
        assert_eq!(format_bytes(1024 + 512), "1.5 KB"); // 1.5 * 1024
        assert_eq!(format_bytes((1.75 * 1024.0) as u64), "1.8 KB"); // Rounding
    }
}