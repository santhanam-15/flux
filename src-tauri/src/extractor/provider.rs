use async_trait::async_trait;

use crate::core::errors::FluxError;
use crate::core::models::{EngineInfo, MediaMetadata, PlaylistMetadata};

#[async_trait]
pub trait ExtractorProvider: Send + Sync {
    async fn check_health(&self) -> EngineInfo;
    async fn inspect_media(&self, url: &str) -> Result<MediaMetadata, FluxError>;
    async fn inspect_playlist(&self, url: &str) -> Result<PlaylistMetadata, FluxError>;
    fn binary_path(&self) -> String;
}
