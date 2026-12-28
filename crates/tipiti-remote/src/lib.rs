// Remote HTTP Range ArchiveSource backends for https://, s3:// (R2/MinIO/OCI), and gs://.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod gcs_auth;
mod http_source;
mod s3_auth;
mod uri;

pub use http_source::{AuthProvider, HttpRangeSource, RemoteConfig, StaticUrlAuth};
pub use uri::{RemoteTarget, is_remote_uri, parse_remote_uri, redact_uri};

use std::sync::Arc;
use tipiti_core::ArchiveSource;

/// Opens a remote `https://`, `http://`, `s3://`, or `gs://` archive via HTTP Range.
pub fn open_remote_source(uri: &str, cfg: RemoteConfig) -> Result<Arc<dyn ArchiveSource>, String> {
    let target = parse_remote_uri(uri, cfg.allow_insecure_http)?;
    let auth: Arc<dyn AuthProvider> = match target {
        RemoteTarget::Http { url } => Arc::new(StaticUrlAuth::new(url)),
        RemoteTarget::S3 { bucket, key } => Arc::new(s3_auth::S3AuthProvider::new(&bucket, &key, &cfg)?),
        RemoteTarget::Gcs { bucket, object } => Arc::new(gcs_auth::GcsAuthProvider::new(&bucket, &object, &cfg)?),
    };
    let src = HttpRangeSource::open(auth, cfg)?;
    Ok(Arc::new(src))
}

