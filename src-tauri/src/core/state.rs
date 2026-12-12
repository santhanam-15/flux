use std::sync::Arc;

use crate::core::models::AppSettings;
use crate::downloader::manager::DownloadManager;
use crate::extractor::provider::ExtractorProvider;
use crate::extractor::ytdlp::YtDlpProvider;
use crate::integrations::clipboard::ClipboardMonitor;
use crate::media::conversion::ConversionManager;
use crate::network::bandwidth::BandwidthManager;
use crate::storage::database::Database;
use crate::storage::{jobs as job_store, settings as settings_store};

pub struct AppState {
    pub db: Database,
    pub extractor: Arc<dyn ExtractorProvider>,
    pub bandwidth: BandwidthManager,
    pub downloads: DownloadManager,
    pub conversions: ConversionManager,
    pub clipboard: ClipboardMonitor,
}

impl AppState {
    pub fn init(db: Database) -> Result<Self, crate::core::errors::FluxError> {
        // Recover any jobs left active from an unexpected shutdown
        let _ = job_store::recover_interrupted_jobs(&db);

        let settings: AppSettings = settings_store::load_settings(&db)?;
        let ytdlp = YtDlpProvider::new();
        let ytdlp_bin = ytdlp.binary_path();

        let bandwidth = BandwidthManager::new(
            settings.bandwidth_limit_kbps,
            settings.network_profile.clone(),
        );
        let downloads = DownloadManager::new(
            db.clone(),
            bandwidth.clone(),
            ytdlp_bin,
            settings.parallel_downloads,
        );
        let conversions = ConversionManager::new();
        let clipboard = ClipboardMonitor::new(settings.clipboard_monitoring);

        Ok(Self {
            db,
            extractor: Arc::new(ytdlp),
            bandwidth,
            downloads,
            conversions,
            clipboard,
        })
    }
}
