// Pure-Rust AWS SigV4 signer and S3/R2/MinIO credential provider chain.
use crate::http_source::{AuthProvider, RemoteConfig, build_agent};
use crate::uri::{extract_json_string, percent_encode, split_url_parts, unix_now_secs};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use zeroize::Zeroizing;

type HmacSha256 = Hmac<Sha256>;
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

#[derive(Clone)]
struct AwsCreds {
    access_key: Zeroizing<String>,
    secret_key: Zeroizing<String>,
    session_token: Option<Zeroizing<String>>,
    expires_at: Option<u64>,
}

pub struct S3AuthProvider {
    url: String,
    region: String,
    no_sign: bool,
    creds_cache: Mutex<Option<AwsCreds>>,
}

impl S3AuthProvider {
    pub fn new(bucket: &str, key: &str, cfg: &RemoteConfig) -> Result<Self, String> {
        let region = cfg
            .s3_region
            .clone()
            .or_else(|| env_non_empty("AWS_REGION"))
            .or_else(|| env_non_empty("AWS_DEFAULT_REGION"))
            .or_else(read_aws_config_region)
            .unwrap_or_else(|| "us-east-1".to_string());
        let endpoint = cfg
            .s3_endpoint
            .clone()
            .or_else(|| env_non_empty("AWS_ENDPOINT_URL"));
        let enc_key = percent_encode(key, false);
        let url = if let Some(ep) = endpoint {
            let ep = ep.trim_end_matches('/');
            if !cfg.allow_insecure_http && ep.to_ascii_lowercase().starts_with("http://") {
                let p = split_url_parts(ep)?;
                if !crate::uri::is_loopback_host(&p.host) {
                    return Err("plain http:// S3 endpoint requires --allow-insecure-http".into());
                }
            }
            format!("{ep}/{bucket}/{enc_key}")
        } else if cfg.s3_path_style || bucket.contains('.') {
            format!("https://s3.{region}.amazonaws.com/{bucket}/{enc_key}")
        } else {
            format!("https://{bucket}.s3.{region}.amazonaws.com/{enc_key}")
        };
        Ok(Self {
            url,
            region,
            no_sign: cfg.no_sign_request,
            creds_cache: Mutex::new(None),
        })
    }

    fn resolve_creds(&self) -> Result<AwsCreds, String> {
        let now = unix_now_secs();
        if let Ok(g) = self.creds_cache.lock()
            && let Some(ref c) = *g
            && c.expires_at.is_none_or(|exp| now + 60 < exp)
        {
            return Ok(c.clone());
        }
        let creds = load_aws_creds()?;
        if let Ok(mut g) = self.creds_cache.lock() {
            *g = Some(creds.clone());
        }
        Ok(creds)
    }
}

impl AuthProvider for S3AuthProvider {
    fn request_url(&self, _generation: Option<&str>) -> String { self.url.clone() }

    fn sign_headers(
        &self,
        method: &str,
        url: &str,
        range: Option<&str>,
        if_match: Option<&str>,
    ) -> Result<Vec<(String, String)>, String> {
        if self.no_sign {
            let mut hdrs = Vec::new();
            if let Some(r) = range { hdrs.push(("Range".into(), r.into())); }
            if let Some(e) = if_match { hdrs.push(("If-Match".into(), e.into())); }
            return Ok(hdrs);
        }
        let creds = self.resolve_creds()?;
        let (amz_date, date_stamp) = format_amz_utc(unix_now_secs());
        sign_sigv4_headers(method, url, &self.region, &creds, &amz_date, &date_stamp, range, if_match)
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn aws_home_file(env_override: &str, filename: &str) -> Option<PathBuf> {
    if let Some(p) = env_non_empty(env_override) {
        return Some(PathBuf::from(p));
    }
    let home = env_non_empty("HOME").or_else(|| env_non_empty("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".aws").join(filename))
}

fn parse_ini_section(content: &str, section: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut in_sec = false;
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let name = rest.trim();
            in_sec = name == section;
            continue;
        }
        if in_sec && let Some((k, v)) = line.split_once('=') {
            out.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    out
}

fn read_aws_config_region() -> Option<String> {
    let path = aws_home_file("AWS_CONFIG_FILE", "config")?;
    let content = fs::read_to_string(path).ok()?;
    let profile = env_non_empty("AWS_PROFILE").unwrap_or_else(|| "default".into());
    let sec = if profile == "default" {
        "default".to_string()
    } else {
        format!("profile {profile}")
    };
    parse_ini_section(&content, &sec).get("region").cloned()
}

fn load_aws_creds() -> Result<AwsCreds, String> {
    if let (Some(ak), Some(sk)) = (env_non_empty("AWS_ACCESS_KEY_ID"), env_non_empty("AWS_SECRET_ACCESS_KEY")) {
        return Ok(AwsCreds {
            access_key: Zeroizing::new(ak),
            secret_key: Zeroizing::new(sk),
            session_token: env_non_empty("AWS_SESSION_TOKEN").map(Zeroizing::new),
            expires_at: None,
        });
    }
    if let Some(path) = aws_home_file("AWS_SHARED_CREDENTIALS_FILE", "credentials")
        && let Ok(content) = fs::read_to_string(path)
    {
        let profile = env_non_empty("AWS_PROFILE").unwrap_or_else(|| "default".into());
        let map = parse_ini_section(&content, &profile);
        if let (Some(ak), Some(sk)) = (map.get("aws_access_key_id"), map.get("aws_secret_access_key")) {
            return Ok(AwsCreds {
                access_key: Zeroizing::new(ak.clone()),
                secret_key: Zeroizing::new(sk.clone()),
                session_token: map.get("aws_session_token").cloned().map(Zeroizing::new),
                expires_at: None,
            });
        }
    }
    if let Some(rel) = env_non_empty("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI") {
        let url = format!("http://169.254.170.2{rel}");
        if let Ok(creds) = fetch_json_creds(&url, None) {
            return Ok(creds);
        }
    }
    if let Ok(creds) = fetch_imds_v2_creds() {
        return Ok(creds);
    }
    Err("no AWS credentials found (set AWS_ACCESS_KEY_ID/AWS_SECRET_ACCESS_KEY, configure ~/.aws/credentials, or pass --no-sign-request)".into())
}

fn fetch_json_creds(url: &str, token: Option<&str>) -> Result<AwsCreds, String> {
    let agent = build_agent(2, 1);
    let mut req = agent.get(url);
    if let Some(t) = token {
        req = req.header("X-aws-ec2-metadata-token", t);
    }
    let resp = req.call().map_err(|e| format!("metadata creds failed: {e}"))?;
    if resp.status().as_u16() != 200 {
        return Err(format!("metadata creds HTTP {}", resp.status().as_u16()));
    }
    let body = resp.into_body().read_to_string().map_err(|e| e.to_string())?;
    let ak = extract_json_string(&body, "AccessKeyId").ok_or("missing AccessKeyId")?;
    let sk = extract_json_string(&body, "SecretAccessKey").ok_or("missing SecretAccessKey")?;
    let st = extract_json_string(&body, "Token").map(Zeroizing::new);
    Ok(AwsCreds {
        access_key: Zeroizing::new(ak),
        secret_key: Zeroizing::new(sk),
        session_token: st,
        expires_at: Some(unix_now_secs() + 900),
    })
}

fn fetch_imds_v2_creds() -> Result<AwsCreds, String> {
    let agent = build_agent(2, 1);
    let tok_resp = agent
        .put("http://169.254.169.254/latest/api/token")
        .header("X-aws-ec2-metadata-token-ttl-seconds", "21600")
        .send_empty()
        .map_err(|e| format!("IMDSv2 token failed: {e}"))?;
    if tok_resp.status().as_u16() != 200 {
        return Err("IMDSv2 token denied".into());
    }
    let token = Zeroizing::new(tok_resp.into_body().read_to_string().map_err(|e| e.to_string())?);
    let role_resp = agent
        .get("http://169.254.169.254/latest/meta-data/iam/security-credentials/")
        .header("X-aws-ec2-metadata-token", token.as_str())
        .call()
        .map_err(|e| format!("IMDSv2 role lookup failed: {e}"))?;
    let role = role_resp.into_body().read_to_string().map_err(|e| e.to_string())?;
    let role = role.lines().next().unwrap_or("").trim();
    if role.is_empty() {
        return Err("IMDSv2 returned empty role".into());
    }
    let creds_url = format!("http://169.254.169.254/latest/meta-data/iam/security-credentials/{role}");
    fetch_json_creds(&creds_url, Some(token.as_str()))
}

fn hex_lower(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 0x0f) as usize] as char);
    }
    s
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> Result<Vec<u8>, String> {
    let mut mac = HmacSha256::new_from_slice(key).map_err(|_| "invalid HMAC key")?;
    mac.update(msg);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn sha256_hex(msg: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(msg);
    hex_lower(&h.finalize())
}

fn canonical_query(query: &str) -> String {
    if query.is_empty() {
        return String::new();
    }
    let mut pairs: Vec<(String, String)> = query
        .split('&')
        .filter(|s| !s.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (percent_encode(k, true), percent_encode(v, true))
        })
        .collect();
    pairs.sort();
    pairs
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

#[allow(clippy::too_many_arguments)]
fn sign_sigv4_headers(
    method: &str,
    url: &str,
    region: &str,
    creds: &AwsCreds,
    amz_date: &str,
    date_stamp: &str,
    range: Option<&str>,
    if_match: Option<&str>,
) -> Result<Vec<(String, String)>, String> {
    let parts = split_url_parts(url)?;
    let mut canon_hdrs = BTreeMap::new();
    canon_hdrs.insert("host", parts.host_header.as_str());
    if let Some(e) = if_match { canon_hdrs.insert("if-match", e.trim()); }
    if let Some(r) = range { canon_hdrs.insert("range", r.trim()); }
    canon_hdrs.insert("x-amz-content-sha256", EMPTY_SHA256);
    canon_hdrs.insert("x-amz-date", amz_date);
    if let Some(ref st) = creds.session_token {
        canon_hdrs.insert("x-amz-security-token", st.as_str());
    }
    let canonical_headers: String = canon_hdrs.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed_headers: String = canon_hdrs.keys().copied().collect::<Vec<_>>().join(";");
    let canon_req = format!(
        "{method}\n{}\n{}\n{canonical_headers}\n{signed_headers}\n{EMPTY_SHA256}",
        parts.path,
        canonical_query(&parts.query)
    );
    let scope = format!("{date_stamp}/{region}/s3/aws4_request");
    let sts = format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", sha256_hex(canon_req.as_bytes()));
    let k_secret = Zeroizing::new(format!("AWS4{}", creds.secret_key.as_str()));
    let k_date = hmac_sha256(k_secret.as_bytes(), date_stamp.as_bytes())?;
    let k_region = hmac_sha256(&k_date, region.as_bytes())?;
    let k_service = hmac_sha256(&k_region, b"s3")?;
    let k_signing = hmac_sha256(&k_service, b"aws4_request")?;
    let signature = hex_lower(&hmac_sha256(&k_signing, sts.as_bytes())?);
    let auth = format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        creds.access_key.as_str()
    );
    let mut out = vec![
        ("Authorization".to_string(), auth),
        ("x-amz-content-sha256".to_string(), EMPTY_SHA256.to_string()),
        ("x-amz-date".to_string(), amz_date.to_string()),
    ];
    if let Some(r) = range { out.push(("Range".to_string(), r.to_string())); }
    if let Some(e) = if_match { out.push(("If-Match".to_string(), e.to_string())); }
    if let Some(ref st) = creds.session_token {
        out.push(("x-amz-security-token".to_string(), st.to_string()));
    }
    Ok(out)
}

/// Formats unix seconds into `(YYYYMMDDTHHMMSSZ, YYYYMMDD)` using Howard Hinnant's civil date math.
pub fn format_amz_utc(secs: u64) -> (String, String) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (hour, min, sec) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let ds = format!("{y:04}{m:02}{d:02}");
    (format!("{ds}T{hour:02}{min:02}{sec:02}Z"), ds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_amz_utc_and_sigv4_vector() {
        assert_eq!(format_amz_utc(1_369_353_600), ("20130524T000000Z".into(), "20130524".into()));
        // Official AWS S3 SigV4 GET Object test vector.
        let creds = AwsCreds {
            access_key: Zeroizing::new("AKIAIOSFODNN7EXAMPLE".into()),
            secret_key: Zeroizing::new("wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into()),
            session_token: None,
            expires_at: None,
        };
        let hdrs = sign_sigv4_headers(
            "GET",
            "https://examplebucket.s3.amazonaws.com/test.txt",
            "us-east-1",
            &creds,
            "20130524T000000Z",
            "20130524",
            Some("bytes=0-9"),
            None,
        )
        .unwrap();
        let auth = hdrs.iter().find(|(k, _)| k == "Authorization").unwrap().1.as_str();
        assert!(auth.contains("Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"));
    }
}

