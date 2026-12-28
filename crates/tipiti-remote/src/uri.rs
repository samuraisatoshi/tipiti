// Remote URI parsing, redaction, RFC 3986 encoding, and minimal std JSON helpers.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteTarget {
    Http { url: String },
    S3 { bucket: String, key: String },
    Gcs { bucket: String, object: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlParts {
    pub scheme: String,
    pub host: String,
    pub host_header: String,
    pub path: String,
    pub query: String,
}

pub fn is_remote_uri(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("s3://")
        || lower.starts_with("gs://")
}

pub fn is_loopback_host(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    h.eq_ignore_ascii_case("localhost") || h == "127.0.0.1" || h == "::1"
}

pub fn split_url_parts(raw: &str) -> Result<UrlParts, String> {
    let (scheme, rest) = raw.split_once("://").ok_or("URL missing scheme")?;
    let scheme = scheme.to_ascii_lowercase();
    let no_frag = rest.split('#').next().unwrap_or(rest);
    let (before_q, query) = match no_frag.split_once('?') {
        Some((b, q)) => (b, q.to_string()),
        None => (no_frag, String::new()),
    };
    let (authority, path) = match before_q.split_once('/') {
        Some((a, p)) => (a, format!("/{p}")),
        None => (before_q, "/".to_string()),
    };
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    if host_port.is_empty() {
        return Err("URL missing host".into());
    }
    let host = if let Some(after) = host_port.strip_prefix('[') {
        let (ip, _) = after.split_once(']').ok_or("unterminated IPv6 host")?;
        format!("[{ip}]")
    } else {
        host_port.split(':').next().unwrap_or(host_port).to_string()
    };
    Ok(UrlParts { scheme, host, host_header: host_port.to_string(), path, query })
}

pub fn parse_remote_uri(raw: &str, allow_insecure_http: bool) -> Result<RemoteTarget, String> {
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("https://") {
        let _ = split_url_parts(raw)?;
        return Ok(RemoteTarget::Http { url: raw.to_string() });
    }
    if lower.starts_with("http://") {
        let parts = split_url_parts(raw)?;
        if !allow_insecure_http && !is_loopback_host(&parts.host) {
            return Err("plain http:// requires --allow-insecure-http for non-loopback hosts".into());
        }
        return Ok(RemoteTarget::Http { url: raw.to_string() });
    }
    if let Some(rest) = raw.strip_prefix("s3://").or_else(|| raw.strip_prefix("S3://")) {
        let (bucket, key) = split_bucket_key(rest, "s3://")?;
        return Ok(RemoteTarget::S3 { bucket, key });
    }
    if let Some(rest) = raw.strip_prefix("gs://").or_else(|| raw.strip_prefix("GS://")) {
        let (bucket, object) = split_bucket_key(rest, "gs://")?;
        return Ok(RemoteTarget::Gcs { bucket, object });
    }
    Err("unsupported remote URI scheme (expected gs://, s3://, https://, or http://)".into())
}

fn split_bucket_key(rest: &str, scheme: &str) -> Result<(String, String), String> {
    let no_frag = rest.split('#').next().unwrap_or(rest);
    let no_q = no_frag.split('?').next().unwrap_or(no_frag);
    let (bucket, key) = no_q
        .split_once('/')
        .ok_or_else(|| format!("{scheme} URI must include bucket and object key"))?;
    if bucket.is_empty() || key.is_empty() {
        return Err(format!("{scheme} URI must have non-empty bucket and object key"));
    }
    Ok((bucket.to_string(), key.to_string()))
}

/// Strips userinfo, query strings, and fragments so presigned URLs/tokens never leak in logs.
pub fn redact_uri(raw: &str) -> String {
    let Some((scheme, rest)) = raw.split_once("://") else {
        return raw.split('?').next().unwrap_or(raw).to_string();
    };
    let no_frag = rest.split('#').next().unwrap_or(rest);
    let no_q = no_frag.split('?').next().unwrap_or(no_frag);
    let (authority, path) = match no_q.split_once('/') {
        Some((a, p)) => (a, format!("/{p}")),
        None => (no_q, String::new()),
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    format!("{scheme}://{host}{path}")
}

pub fn percent_encode(input: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        let keep = b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'_' | b'.' | b'~')
            || (!encode_slash && b == b'/');
        if keep {
            out.push(b as char);
        } else {
            out.push('%');
            let hex = b"0123456789ABCDEF";
            out.push(hex[(b >> 4) as usize] as char);
            out.push(hex[(b & 0x0f) as usize] as char);
        }
    }
    out
}

pub fn base64url_encode(data: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((data.len() * 4).div_ceil(3));
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[((n >> 18) & 63) as usize] as char);
        out.push(TBL[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TBL[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TBL[(n & 63) as usize] as char);
        }
    }
    out
}

fn find_json_value_start<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut search = json;
    while let Some(pos) = search.find(&needle) {
        let after_key = search[pos + needle.len()..].trim_start();
        if let Some(after_colon) = after_key.strip_prefix(':') {
            return Some(after_colon.trim_start());
        }
        search = &search[pos + needle.len()..];
    }
    None
}

fn parse_json_str(input: &str) -> Option<String> {
    let rest = input.strip_prefix('"')?;
    let mut chars = rest.chars();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'b' => out.push('\u{08}'),
                'f' => out.push('\u{0c}'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let h: String = (0..4).filter_map(|_| chars.next()).collect();
                    if h.len() != 4 { return None; }
                    let code = u16::from_str_radix(&h, 16).ok()?;
                    if let Some(c) = char::from_u32(code as u32) {
                        out.push(c);
                    }
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    None
}

pub fn extract_json_string(json: &str, key: &str) -> Option<String> {
    parse_json_str(find_json_value_start(json, key)?)
}

pub fn extract_json_u64(json: &str, key: &str) -> Option<u64> {
    let val = find_json_value_start(json, key)?;
    let digits: String = val.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() { return None; }
    digits.parse().ok()
}

pub fn unix_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_and_redact_uris() {
        assert!(parse_remote_uri("http://example.com/a.tipiti", false).is_err());
        assert!(parse_remote_uri("http://127.0.0.1:9000/a.tipiti", false).is_ok());
        assert!(parse_remote_uri("http://example.com/a.tipiti", true).is_ok());
        assert_eq!(
            parse_remote_uri("s3://my-bkt/dir/f.tipiti", false).unwrap(),
            RemoteTarget::S3 { bucket: "my-bkt".into(), key: "dir/f.tipiti".into() }
        );
        assert_eq!(
            parse_remote_uri("gs://my-bkt/dir/f.tipiti", false).unwrap(),
            RemoteTarget::Gcs { bucket: "my-bkt".into(), object: "dir/f.tipiti".into() }
        );
        assert_eq!(
            redact_uri("https://user:secret@host/a.tipiti?X-Amz-Signature=deadbeef#x"),
            "https://host/a.tipiti"
        );
    }

    #[test]
    fn test_encode_json_and_b64() {
        assert_eq!(percent_encode("a/b c.tipiti", true), "a%2Fb%20c.tipiti");
        assert_eq!(percent_encode("a/b c.tipiti", false), "a/b%20c.tipiti");
        assert_eq!(base64url_encode(b"f"), "Zg");
        assert_eq!(base64url_encode(b"foo"), "Zm9v");
        let j = r#"{"type":"service_account","private_key":"LINE1\nLINE2\n","expires_in":3599}"#;
        assert_eq!(extract_json_string(j, "type").as_deref(), Some("service_account"));
        assert_eq!(extract_json_string(j, "private_key").as_deref(), Some("LINE1\nLINE2\n"));
        assert_eq!(extract_json_u64(j, "expires_in"), Some(3599));
    }
}

