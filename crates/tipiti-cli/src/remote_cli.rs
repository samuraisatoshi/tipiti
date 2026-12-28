// CLI flags and ArchiveReader dispatch for remote https://, s3://, and gs:// URIs.
use crate::crypto_cli::{CryptoOpenArgs, open_archive_with_crypto};
use std::path::Path;
use tipiti_core::ArchiveReader;

#[derive(Debug, Clone, Default)]
pub struct RemoteOpenArgs {
    pub timeout_secs: Option<u64>,
    pub retries: Option<u32>,
    pub concurrency: Option<usize>,
    pub allow_insecure_http: bool,
    pub no_sign_request: bool,
    pub s3_endpoint: Option<String>,
    pub s3_region: Option<String>,
    pub s3_path_style: bool,
}

fn next_val<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    *i += 1;
    args.get(*i).map(|s| s.as_str()).ok_or_else(|| format!("{flag} requires a value"))
}

pub fn parse_remote_flag(
    flag: &str,
    args: &[String],
    i: &mut usize,
    out: &mut RemoteOpenArgs,
) -> Result<bool, String> {
    match flag {
        "--remote-timeout" => {
            let v: u64 = next_val(args, i, flag)?.parse().map_err(|_| "--remote-timeout expects seconds")?;
            if v == 0 { return Err("--remote-timeout must be >= 1".into()); }
            out.timeout_secs = Some(v);
            Ok(true)
        }
        "--remote-retries" => {
            let v: u32 = next_val(args, i, flag)?.parse().map_err(|_| "--remote-retries expects integer")?;
            out.retries = Some(v);
            Ok(true)
        }
        "--remote-concurrency" => {
            let v: usize = next_val(args, i, flag)?.parse().map_err(|_| "--remote-concurrency expects integer")?;
            if v == 0 || v > 32 { return Err("--remote-concurrency must be 1..=32".into()); }
            out.concurrency = Some(v);
            Ok(true)
        }
        "--allow-insecure-http" => { out.allow_insecure_http = true; Ok(true) }
        "--no-sign-request" => { out.no_sign_request = true; Ok(true) }
        "--s3-endpoint" => { out.s3_endpoint = Some(next_val(args, i, flag)?.to_string()); Ok(true) }
        "--s3-region" => { out.s3_region = Some(next_val(args, i, flag)?.to_string()); Ok(true) }
        "--s3-path-style" => { out.s3_path_style = true; Ok(true) }
        _ => Ok(false),
    }
}

pub fn is_remote_target(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("s3://")
        || lower.starts_with("gs://")
}

pub fn display_target(target: &str) -> String {
    #[cfg(feature = "remote")]
    if is_remote_target(target) {
        return tipiti_remote::redact_uri(target);
    }
    target.to_string()
}

pub fn open_archive_target(
    target: &str,
    crypto: &CryptoOpenArgs,
    remote: &RemoteOpenArgs,
) -> Result<ArchiveReader, String> {
    if is_remote_target(target) {
        #[cfg(feature = "remote")]
        {
            let mut cfg = tipiti_remote::RemoteConfig::default();
            if let Some(t) = remote.timeout_secs { cfg.timeout_secs = t; }
            if let Some(r) = remote.retries { cfg.retries = r; }
            if let Some(c) = remote.concurrency { cfg.concurrency = c; }
            cfg.allow_insecure_http = remote.allow_insecure_http;
            cfg.no_sign_request = remote.no_sign_request;
            cfg.s3_endpoint = remote.s3_endpoint.clone();
            cfg.s3_region = remote.s3_region.clone();
            cfg.s3_path_style = remote.s3_path_style;
            let src = tipiti_remote::open_remote_source(target, cfg)?;
            crate::crypto_cli::open_source_with_crypto(src, crypto)
        }
        #[cfg(not(feature = "remote"))]
        {
            let _ = remote;
            Err("remote URIs require tipiti built with the 'remote' feature".into())
        }
    } else {
        let _ = remote;
        open_archive_with_crypto(Path::new(target), crypto)
    }
}

