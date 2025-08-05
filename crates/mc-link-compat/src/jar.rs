use crate::Result;
use mc_link_core::ModInfo;
use std::path::Path;
use tracing::{trace, info, warn};

/// Extract mod information from a JAR file using the new metadata system.
pub fn extract_jar_info<P: AsRef<Path>>(jar_path: P) -> Result<ModInfo> {
    let jar_path = jar_path.as_ref();
    trace!(jar_path = %jar_path.display(), "Extracting jar file");

    // Use the new metadata system from core
    match ModInfo::from_jar(jar_path) {
        Ok(mod_info) => {
            info!(
                jar_path = %jar_path.display(), 
                mod_id = ?mod_info.mod_id(), 
                mod_name = ?mod_info.display_name(), 
                version = ?mod_info.version(), 
                loader = ?mod_info.loader(), 
                "Extracted mod info using new metadata system"
            );
            
            Ok(mod_info)
        }
        Err(e) => {
            warn!(jar_path = %jar_path.display(), error = %e, "Failed to extract mod info using new metadata system");
            
            
            
            Err(e.into())
        }
    }
}