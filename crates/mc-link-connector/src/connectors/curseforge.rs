use mc_link_core::prelude::*;
use mc_link_core::traits::ApiBasedModSource;
use mc_link_core::{connector, connector_check};
use std::path::Path;

connector! {
    /// Connector for sourcing mods from CurseForge.
    pub struct CurseForgeConnector {
        pub api_key: String,
    }

    impl for Disconnected {
        async fn connect(self: Box<Self>) -> Result<Box<dyn ConnectedModSource>> {
            todo!()
        }
    }

    impl for Connected {
        async fn disconnect(self: Box<Self>) -> Result<Box<dyn ModSource>> {
            todo!()
        }

        async fn is_connected(&self) -> bool {
            todo!()
        }

        async fn get_source_info(&self) -> Result<SourceInfo> {
            todo!()
        }

        fn as_file_based(&self) -> Option<&dyn FileBasedModSource> {
            None
        }

        fn as_api_based(&self) -> Option<&dyn ApiBasedModSource> {
            connector_check!(self, ApiBasedModSource)
        }
    }
}

#[async_trait::async_trait]
impl ApiBasedModSource for CurseForgeConnector<Connected> {
    async fn list_mods(&self) -> Result<Vec<String>> {
        todo!()
    }

    async fn get_mod(&self, _mod_id: &str) -> Result<()> {
        todo!()
    }

    async fn get_mod_version(&self, _mod_id: &str, _version_id: &str) -> Result<()> {
        todo!()
    }

    async fn download_mod_file(
        &self,
        _mod_id: &str,
        _version_id: &str,
        _file_name: &str,
        _local_path: &Path,
        _progress: Option<ProgressCallback>,
    ) -> Result<()> {
        todo!()
    }
}
