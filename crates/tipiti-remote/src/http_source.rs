// HTTP Range ArchiveSource with cold open bootstrap, ETag pinning, coalescing, and retries.
use crate::uri::{redact_uri, split_url_parts};
use std::io::Read;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use tipiti_core::ArchiveSource;

const HEAD_BOOTSTRAP_BYTES: usize = 8192;
const TAIL_BOOTSTRAP_BYTES: usize = 65536;
const COALESCE_GAP_BYTES: u64 = 65536;
const COALESCE_MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone)]
pub struct RemoteConfig {
    pub timeout_secs: u64,
    pub retries: u32,
    pub concurrency: usize,
    pub allow_insecure_http: bool,
    pub no_sign_request: bool,
    pub s3_endpoint: Option<String>,
    pub s3_region: Option<String>,
    pub s3_path_style: bool,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            timeout_secs: 30,
            retries: 3,
            concurrency: 6,
            allow_insecure_http: false,
            no_sign_request: false,
            s3_endpoint: None,
            s3_region: None,
            s3_path_style: false,
        }
    }
}

pub trait AuthProvider: Send + Sync {
    fn request_url(&self, generation: Option<&str>) -> String;
    fn sign_headers(
        &self,
        method: &str,
        url: &str,
        range: Option<&str>,
        if_match: Option<&str>,
    ) -> Result<Vec<(String, String)>, String>;
}

pub struct StaticUrlAuth {
    url: String,
}

impl StaticUrlAuth {
    pub fn new(url: String) -> Self { Self { url } }
}

impl AuthProvider for StaticUrlAuth {
    fn request_url(&self, _generation: Option<&str>) -> String { self.url.clone() }
    fn sign_headers(
        &self,
        _method: &str,
        _url: &str,
        range: Option<&str>,
        if_match: Option<&str>,
    ) -> Result<Vec<(String, String)>, String> {
        let mut hdrs = Vec::new();
        if let Some(r) = range { hdrs.push(("Range".to_string(), r.to_string())); }
        if let Some(e) = if_match { hdrs.push(("If-Match".to_string(), e.to_string())); }
        Ok(hdrs)
    }
}

pub struct HttpRangeSource {
    agent: ureq::Agent,
    auth: Arc<dyn AuthProvider>,
    cfg: RemoteConfig,
    total_len: u64,
    etag: Option<String>,
    generation: Option<String>,
    bootstrap_head: Mutex<Option<Vec<u8>>>,
    bootstrap_tail: Mutex<Option<Vec<u8>>>,
}

static RING_PROVIDER: OnceLock<Arc<rustls::crypto::CryptoProvider>> = OnceLock::new();

pub(crate) fn build_agent(timeout_secs: u64, connect_secs: u64) -> ureq::Agent {
    // Use ring to keep static cross-platform builds free of CMake/NASM; archive PQC uses TPQE v1.
    #[allow(deprecated)]
    let provider = RING_PROVIDER
        .get_or_init(|| Arc::new(rustls::crypto::ring::default_provider()))
        .clone();
    let tls_cfg = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(provider)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls_cfg)
        .timeout_global(Some(Duration::from_secs(timeout_secs.max(1))))
        .timeout_connect(Some(Duration::from_secs(connect_secs.max(1))))
        .timeout_recv_body(Some(Duration::from_secs(timeout_secs.max(1))))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .new_agent()
}

fn header_str(resp: &ureq::http::Response<ureq::Body>, name: &str) -> Option<String> {
    resp.headers().get(name).and_then(|v| v.to_str().ok()).map(|s| s.to_string())
}

fn parse_content_range(val: &str) -> Result<(u64, u64, u64), String> {
    let rest = val
        .strip_prefix("bytes ")
        .ok_or_else(|| format!("unsupported Content-Range '{val}'"))?;
    let (span, total_s) = rest
        .split_once('/')
        .ok_or_else(|| format!("malformed Content-Range '{val}'"))?;
    let (start_s, end_s) = span
        .split_once('-')
        .ok_or_else(|| format!("malformed Content-Range span '{val}'"))?;
    let start: u64 = start_s.parse().map_err(|_| "invalid Content-Range start")?;
    let end: u64 = end_s.parse().map_err(|_| "invalid Content-Range end")?;
    let total: u64 = total_s
        .parse()
        .map_err(|_| "remote server returned unknown total length in Content-Range")?;
    if end < start || end >= total {
        return Err("Content-Range bounds out of order".into());
    }
    Ok((start, end, total))
}

fn resolve_redirect(base_url: &str, location: &str) -> Result<String, String> {
    let loc = location.trim();
    if loc.starts_with("https://") || loc.starts_with("http://") {
        return Ok(loc.to_string());
    }
    let bp = split_url_parts(base_url)?;
    if loc.starts_with('/') {
        Ok(format!("{}://{}{}", bp.scheme, bp.host_header, loc))
    } else {
        let dir = match bp.path.rfind('/') {
            Some(i) => &bp.path[..=i],
            None => "/",
        };
        Ok(format!("{}://{}{}{}", bp.scheme, bp.host_header, dir, loc))
    }
}

fn is_transient_status(status: u16) -> bool {
    matches!(status, 408 | 429 | 500 | 502 | 503 | 504)
}

fn retry_sleep(attempt: u32) {
    let ms = (100u64.saturating_mul(1u64 << attempt.min(5))).min(2000);
    thread::sleep(Duration::from_millis(ms));
}

fn read_exact_bounded(mut body: ureq::Body, expected: usize) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity(expected);
    body.as_reader()
        .take(expected as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("read remote body: {e}"))?;
    if buf.len() != expected {
        return Err(format!("remote body length mismatch: got {} B, expected {} B", buf.len(), expected));
    }
    Ok(buf)
}

struct RangeReply {
    status: u16,
    etag: Option<String>,
    generation: Option<String>,
    content_range: Option<String>,
    content_length: Option<u64>,
    body: ureq::Body,
}

fn send_get_with_redirects(
    agent: &ureq::Agent,
    auth: &dyn AuthProvider,
    cfg: &RemoteConfig,
    start_url: &str,
    range: Option<&str>,
    if_match: Option<&str>,
) -> Result<RangeReply, String> {
    let mut url = start_url.to_string();
    let mut cross_host = false;
    for _ in 0..=MAX_REDIRECTS {
        let parts = split_url_parts(&url)?;
        if parts.scheme == "http"
            && !cfg.allow_insecure_http
            && !crate::uri::is_loopback_host(&parts.host)
        {
            return Err(format!(
                "refused insecure redirect to {} without --allow-insecure-http",
                redact_uri(&url)
            ));
        }
        let mut req = agent.get(&url);
        if cross_host {
            if let Some(r) = range { req = req.header("Range", r); }
            if let Some(e) = if_match { req = req.header("If-Match", e); }
        } else {
            for (k, v) in auth.sign_headers("GET", &url, range, if_match)? {
                req = req.header(&k, &v);
            }
        }
        let resp = req
            .call()
            .map_err(|e| format!("HTTP GET {} failed: {e}", redact_uri(&url)))?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = header_str(&resp, "location")
                .ok_or_else(|| format!("redirect HTTP {status} missing Location header"))?;
            let next_url = resolve_redirect(&url, &loc)?;
            let next_parts = split_url_parts(&next_url)?;
            if !next_parts.host.eq_ignore_ascii_case(&parts.host) {
                cross_host = true;
            }
            url = next_url;
            continue;
        }
        let etag = header_str(&resp, "etag");
        let generation = header_str(&resp, "x-goog-generation");
        let content_range = header_str(&resp, "content-range");
        let content_length = header_str(&resp, "content-length").and_then(|s| s.parse::<u64>().ok());
        return Ok(RangeReply {
            status,
            etag,
            generation,
            content_range,
            content_length,
            body: resp.into_body(),
        });
    }
    Err(format!("too many redirects for {}", redact_uri(start_url)))
}

impl HttpRangeSource {
    pub fn open(auth: Arc<dyn AuthProvider>, cfg: RemoteConfig) -> Result<Self, String> {
        let mut cfg = cfg;
        cfg.concurrency = cfg.concurrency.clamp(1, 32);
        let agent = build_agent(cfg.timeout_secs, cfg.timeout_secs.min(10));
        let url = auth.request_url(None);
        let range = format!("bytes=0-{}", HEAD_BOOTSTRAP_BYTES - 1);

        let (head_buf, total_len, etag, generation) = {
            let mut attempt = 0u32;
            loop {
                match send_get_with_redirects(&agent, auth.as_ref(), &cfg, &url, Some(&range), None) {
                    Ok(rep) if rep.status == 206 => {
                        let cr = rep.content_range.ok_or("HTTP 206 missing Content-Range header")?;
                        let (start, end, total) = parse_content_range(&cr)?;
                        if start != 0 {
                            return Err(format!("expected byte offset 0 on open, got {start}"));
                        }
                        let expected = (end - start + 1) as usize;
                        let data = read_exact_bounded(rep.body, expected)?;
                        break (data, total, rep.etag, rep.generation);
                    }
                    Ok(rep) if rep.status == 200 => {
                        let Some(clen) = rep.content_length else {
                            return Err("remote server does not support HTTP Range requests (received 200 OK without Content-Length)".into());
                        };
                        if clen > HEAD_BOOTSTRAP_BYTES as u64 {
                            return Err("remote server does not support HTTP Range requests (received 200 OK)".into());
                        }
                        let data = read_exact_bounded(rep.body, clen as usize)?;
                        break (data, clen, rep.etag, rep.generation);
                    }
                    Ok(rep) if is_transient_status(rep.status) && attempt < cfg.retries => {
                        retry_sleep(attempt);
                        attempt += 1;
                    }
                    Ok(rep) => {
                        return Err(format!(
                            "remote open {} failed with HTTP {}",
                            redact_uri(&url),
                            rep.status
                        ));
                    }
                    Err(_e) if attempt < cfg.retries => {
                        retry_sleep(attempt);
                        attempt += 1;
                    }
                    Err(e) => return Err(e),
                }
            }
        };

        let src = Self {
            agent,
            auth,
            cfg,
            total_len,
            etag,
            generation,
            bootstrap_head: Mutex::new(Some(head_buf)),
            bootstrap_tail: Mutex::new(None),
        };
        let head_len = src
            .bootstrap_head
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|v| v.len() as u64))
            .unwrap_or(0);
        if src.total_len > head_len {
            let tail_start = src.total_len.saturating_sub(TAIL_BOOTSTRAP_BYTES as u64);
            let tail_len = (src.total_len - tail_start) as usize;
            let mut tail = vec![0u8; tail_len];
            src.read_exact_at(tail_start, &mut tail)?;
            if let Ok(mut g) = src.bootstrap_tail.lock() {
                *g = Some(tail);
            }
        }
        Ok(src)
    }

    fn fetch_range(&self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        if len == 0 {
            return Ok(Vec::new());
        }
        let end_excl = offset.checked_add(len as u64).ok_or("remote range overflow")?;
        if end_excl > self.total_len {
            return Err("remote range out of archive bounds".into());
        }
        let range = format!("bytes={offset}-{}", end_excl - 1);
        let url = self.auth.request_url(self.generation.as_deref());
        let if_match = self.etag.as_deref();
        let mut attempt = 0u32;
        loop {
            match send_get_with_redirects(
                &self.agent,
                self.auth.as_ref(),
                &self.cfg,
                &url,
                Some(&range),
                if_match,
            ) {
                Ok(rep) if rep.status == 412 => {
                    return Err("remote object modified during read (HTTP 412 ETag mismatch)".into());
                }
                Ok(rep) if rep.status == 206 => {
                    if let (Some(exp), Some(got)) = (self.etag.as_deref(), rep.etag.as_deref())
                        && got != exp
                    {
                        return Err("remote object modified during read (ETag mismatch on HTTP 206)".into());
                    }
                    let cr = rep.content_range.ok_or("HTTP 206 missing Content-Range header")?;
                    let (start, end, _) = parse_content_range(&cr)?;
                    if start != offset || end != end_excl - 1 {
                        return Err(format!(
                            "unexpected Content-Range {start}-{end}, expected {offset}-{}",
                            end_excl - 1
                        ));
                    }
                    return read_exact_bounded(rep.body, len);
                }
                Ok(rep) if rep.status == 200 && offset == 0 && len as u64 == self.total_len => {
                    return read_exact_bounded(rep.body, len);
                }
                Ok(rep) if rep.status == 200 => {
                    return Err("remote server does not support HTTP Range requests (received 200 OK)".into());
                }
                Ok(rep) if is_transient_status(rep.status) && attempt < self.cfg.retries => {
                    retry_sleep(attempt);
                    attempt += 1;
                }
                Ok(rep) => {
                    return Err(format!(
                        "remote range GET {} failed with HTTP {}",
                        redact_uri(&url),
                        rep.status
                    ));
                }
                Err(_e) if attempt < self.cfg.retries => {
                    retry_sleep(attempt);
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

struct MergedRange {
    start: u64,
    end: u64,
    members: Vec<(usize, u64, usize)>,
}

fn coalesce_ranges(ranges: &[(u64, usize)]) -> Vec<MergedRange> {
    if ranges.is_empty() {
        return Vec::new();
    }
    let mut indexed: Vec<(usize, u64, usize)> = ranges
        .iter()
        .enumerate()
        .map(|(i, &(off, len))| (i, off, len))
        .collect();
    indexed.sort_by_key(|&(_, off, _)| off);
    let mut merged: Vec<MergedRange> = Vec::new();
    for (orig_idx, off, len) in indexed {
        let r_end = off.saturating_add(len as u64);
        if let Some(last) = merged.last_mut() {
            let new_end = last.end.max(r_end);
            if off <= last.end.saturating_add(COALESCE_GAP_BYTES)
                && new_end.saturating_sub(last.start) <= COALESCE_MAX_BYTES
            {
                last.end = new_end;
                last.members.push((orig_idx, off, len));
                continue;
            }
        }
        merged.push(MergedRange { start: off, end: r_end, members: vec![(orig_idx, off, len)] });
    }
    merged
}

impl ArchiveSource for HttpRangeSource {
    fn len(&self) -> u64 { self.total_len }
    fn is_remote(&self) -> bool { true }

    fn bootstrap_head_tail(
        &self,
        _head_cap: usize,
        _tail_cap: usize,
    ) -> Result<Option<tipiti_core::source::HeadTailBootstrap>, String> {
        let head = self.bootstrap_head.lock().ok().and_then(|mut g| g.take());
        let tail = self.bootstrap_tail.lock().ok().and_then(|mut g| g.take());
        match (head, tail) {
            (Some(h), Some(t)) => Ok(Some((h, t))),
            (Some(h), None) => Ok(Some((h, Vec::new()))),
            _ => Ok(None),
        }
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let data = self.fetch_range(offset, buf.len())?;
        buf.copy_from_slice(&data);
        Ok(())
    }

    fn read_ranges(&self, ranges: &[(u64, usize)]) -> Result<Vec<Vec<u8>>, String> {
        let merged = coalesce_ranges(ranges);
        if merged.is_empty() {
            return Ok(Vec::new());
        }
        let workers = self.cfg.concurrency.min(merged.len()).max(1);
        let fetched: Vec<Result<Vec<u8>, String>> = if workers <= 1 {
            merged
                .iter()
                .map(|m| self.fetch_range(m.start, (m.end - m.start) as usize))
                .collect()
        } else {
            let chunk_size = merged.len().div_ceil(workers);
            thread::scope(|s| {
                let handles: Vec<_> = merged
                    .chunks(chunk_size)
                    .map(|chunk| {
                        s.spawn(move || {
                            chunk
                                .iter()
                                .map(|m| self.fetch_range(m.start, (m.end - m.start) as usize))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                let mut all = Vec::with_capacity(merged.len());
                for h in handles {
                    match h.join() {
                        Ok(part) => all.extend(part),
                        Err(_) => all.push(Err("remote fetch worker panicked".into())),
                    }
                }
                all
            })
        };
        let mut out = vec![Vec::new(); ranges.len()];
        for (m, res) in merged.into_iter().zip(fetched) {
            let buf = res?;
            for (orig_idx, off, len) in m.members {
                let rel = (off - m.start) as usize;
                out[orig_idx] = buf[rel..rel + len].to_vec();
            }
        }
        Ok(out)
    }
}

