//! Legacy compatibility types for the unimplemented GSPN adapter.
//!
//! Actual GSP over NTL must carry opaque, bounded canonical GSP frames to
//! authorised peers. A hop receipt is not a durable application acknowledgement.
//! Until that transport exists, this adapter deliberately fails closed.

use crate::protocol::MutationBatch;
use serde::{Deserialize, Serialize};
use siafudb_core::error::SiafuError;
use uuid::Uuid;

/// Reserved configuration for the legacy GSPN adapter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GspnConfig {
    /// Local NTL endpoint; unused until a real transport is implemented.
    pub ntl_endpoint: String,
    /// Legacy signal type prefix.
    pub signal_type_prefix: String,
    /// Legacy instance identifier, not an authenticated NTL identity.
    pub instance_id: Uuid,
    /// Legacy payload preference; never authorises sending plaintext.
    pub include_payload: bool,
}

/// Legacy signal representation retained for source compatibility.
/// It is not a canonical GSP frame and is not transmitted by this adapter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphSyncSignal {
    /// Legacy signal type.
    pub signal_type: String,
    /// Legacy mutation batch.
    pub batch: MutationBatch,
    /// Legacy signal weight.
    pub weight: f32,
    /// Legacy source fragment identifier.
    pub source_fragment: Uuid,
}

/// Unimplemented GSPN transport. All operations fail closed.
pub struct GspnAdapter {
    _config: GspnConfig,
}

impl GspnAdapter {
    /// Retain the configuration without connecting or emitting anything.
    pub fn new(config: GspnConfig) -> Self {
        Self { _config: config }
    }

    /// The adapter's name, used in diagnostics.
    pub fn name(&self) -> &str {
        "gspn"
    }

    /// Returns an error until authenticated NTL transport is implemented.
    pub async fn connect(&mut self) -> Result<(), SiafuError> {
        Err(unavailable())
    }

    /// Returns an error without transmitting or acknowledging the batch.
    pub async fn emit(&self, _batch: MutationBatch, _weight: f32) -> Result<(), SiafuError> {
        Err(unavailable())
    }

    /// Returns an error rather than reporting a successful empty receive.
    pub async fn receive(&self) -> Result<Option<GraphSyncSignal>, SiafuError> {
        Err(unavailable())
    }

    /// Always false until a real transport is available.
    pub async fn is_available(&self) -> bool {
        false
    }
}

fn unavailable() -> SiafuError {
    SiafuError::SyncError("GSPN: authenticated transport is not implemented".to_string())
}

impl Default for GspnConfig {
    fn default() -> Self {
        Self {
            ntl_endpoint: String::from("ntl://localhost:4222"),
            signal_type_prefix: String::from("graph.sync"),
            instance_id: Uuid::new_v4(),
            include_payload: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unimplemented_transport_never_reports_success() {
        let mut adapter = GspnAdapter::new(GspnConfig::default());
        assert!(!adapter.is_available().await);
        for _ in 0..2 {
            assert!(matches!(
                adapter.connect().await,
                Err(SiafuError::SyncError(_))
            ));
            assert!(!adapter.is_available().await);
            assert!(matches!(
                adapter.emit(MutationBatch::new(Vec::new()), 1.0).await,
                Err(SiafuError::SyncError(_))
            ));
            assert!(matches!(
                adapter.receive().await,
                Err(SiafuError::SyncError(_))
            ));
        }
        assert!(!adapter.is_available().await);
    }
}
