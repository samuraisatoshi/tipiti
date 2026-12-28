// GCS OAuth2 bearer auth: env token, ADC authorized_user, Service Account RS256 JWT, and Metadata Server.
use crate::http_source::{AuthProvider, RemoteConfig, build_agent};
use crate::uri::{base64url_encode, extract_json_string, extract_json_u64, percent_encode, unix_now_secs};
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::sha2::Sha256;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::RsaPrivateKey;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use zeroize::Zeroizing;

const DEFAULT_GCS_ENDPOINT: &str = "https://storage.googleapis.com";
const DEFAULT_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
const GCS_READ_SCOPE: &str = "https://www.googleapis.com/auth/devstorage.read_only";

#[derive(Clone)]
struct CachedToken {
    token: Zeroizing<String>,
    expires_at: Option<u64>,
}

pub struct GcsAuthProvider {
    base_url: String,
    bucket: String,
    object_enc: String,
    no_sign: bool,
    token_cache: Mutex<Option<CachedToken>>,
}

impl GcsAuthProvider {
    pub fn new(bucket: &str, object: &str, cfg: &RemoteConfig) -> Result<Self, String> {
        let base_url = env_non_empty("TIPITI_GCS_ENDPOINT")
            .or_else(|| env_non_empty("STORAGE_EMULATOR_HOST").map(|h| {
                if h.starts_with("http://") || h.starts_with("https://") {
                    h
                } else {
                    format!("http://{h}")
                }
            }))
            .unwrap_or_else(|| DEFAULT_GCS_ENDPOINT.to_string())
            .trim_end_matches('/')
            .to_string();
        if !cfg.allow_insecure_http && base_url.to_ascii_lowercase().starts_with("http://") {
            let parts = crate::uri::split_url_parts(&base_url)?;
            if !crate::uri::is_loopback_host(&parts.host) {
                return Err("plain http:// GCS endpoint requires --allow-insecure-http".into());
            }
        }
        Ok(Self {
            base_url,
            bucket: bucket.to_string(),
            object_enc: percent_encode(object, true),
            no_sign: cfg.no_sign_request,
            token_cache: Mutex::new(None),
        })
    }

    fn resolve_token(&self) -> Result<Zeroizing<String>, String> {
        let now = unix_now_secs();
        if let Ok(g) = self.token_cache.lock()
            && let Some(ref c) = *g
            && c.expires_at.is_none_or(|exp| now + 60 < exp)
        {
            return Ok(c.token.clone());
        }
        let fresh = fetch_gcs_token()?;
        if let Ok(mut g) = self.token_cache.lock() {
            *g = Some(fresh.clone());
        }
        Ok(fresh.token)
    }
}

impl AuthProvider for GcsAuthProvider {
    fn request_url(&self, generation: Option<&str>) -> String {
        let base = format!(
            "{}/storage/v1/b/{}/o/{}?alt=media",
            self.base_url, self.bucket, self.object_enc
        );
        if let Some(gen_id) = generation {
            format!("{base}&generation={}", percent_encode(gen_id, true))
        } else {
            base
        }
    }

    fn sign_headers(
        &self,
        _method: &str,
        _url: &str,
        range: Option<&str>,
        if_match: Option<&str>,
    ) -> Result<Vec<(String, String)>, String> {
        let mut hdrs = Vec::new();
        if let Some(r) = range { hdrs.push(("Range".into(), r.into())); }
        if let Some(e) = if_match { hdrs.push(("If-Match".into(), e.into())); }
        if !self.no_sign {
            let tok = self.resolve_token()?;
            hdrs.push(("Authorization".into(), format!("Bearer {}", tok.as_str())));
        }
        Ok(hdrs)
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn adc_path() -> Option<PathBuf> {
    if let Some(p) = env_non_empty("GOOGLE_APPLICATION_CREDENTIALS") {
        return Some(PathBuf::from(p));
    }
    #[cfg(windows)]
    if let Some(appdata) = env_non_empty("APPDATA") {
        let p = PathBuf::from(appdata).join("gcloud").join("application_default_credentials.json");
        if p.exists() {
            return Some(p);
        }
    }
    let home = env_non_empty("HOME").or_else(|| env_non_empty("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config").join("gcloud").join("application_default_credentials.json"))
}

fn fetch_gcs_token() -> Result<CachedToken, String> {
    if let Some(tok) = env_non_empty("TIPITI_GCS_TOKEN").or_else(|| env_non_empty("GOOGLE_OAUTH_ACCESS_TOKEN")) {
        return Ok(CachedToken { token: Zeroizing::new(tok), expires_at: None });
    }
    if let Some(path) = adc_path()
        && let Ok(content) = fs::read_to_string(&path)
    {
        let content = Zeroizing::new(content);
        let ctype = extract_json_string(&content, "type").unwrap_or_default();
        match ctype.as_str() {
            "authorized_user" => return exchange_authorized_user(&content, DEFAULT_TOKEN_URI),
            "service_account" => return exchange_service_account(&content),
            _ => {}
        }
    }
    if let Ok(tok) = fetch_gce_metadata_token() {
        return Ok(tok);
    }
    Err("no GCS credentials found (set TIPITI_GCS_TOKEN/GOOGLE_OAUTH_ACCESS_TOKEN, GOOGLE_APPLICATION_CREDENTIALS, run gcloud auth application-default login, or pass --no-sign-request)".into())
}

fn form_post_token(token_uri: &str, body: &str) -> Result<CachedToken, String> {
    let agent = build_agent(15, 5);
    let resp = agent
        .post(token_uri)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(body)
        .map_err(|e| format!("GCS OAuth2 token request failed: {e}"))?;
    let status = resp.status().as_u16();
    let text = Zeroizing::new(resp.into_body().read_to_string().map_err(|e| e.to_string())?);
    if status != 200 {
        return Err(format!("GCS OAuth2 token endpoint returned HTTP {status}"));
    }
    let access_token = extract_json_string(&text, "access_token")
        .ok_or("GCS OAuth2 response missing access_token")?;
    let expires_in = extract_json_u64(&text, "expires_in").unwrap_or(3600);
    Ok(CachedToken {
        token: Zeroizing::new(access_token),
        expires_at: Some(unix_now_secs().saturating_add(expires_in)),
    })
}

fn exchange_authorized_user(json: &str, token_uri: &str) -> Result<CachedToken, String> {
    let cid = extract_json_string(json, "client_id").ok_or("ADC missing client_id")?;
    let csec = Zeroizing::new(extract_json_string(json, "client_secret").ok_or("ADC missing client_secret")?);
    let rtok = Zeroizing::new(extract_json_string(json, "refresh_token").ok_or("ADC missing refresh_token")?);
    let body = Zeroizing::new(format!(
        "grant_type=refresh_token&client_id={}&client_secret={}&refresh_token={}",
        percent_encode(&cid, true),
        percent_encode(csec.as_str(), true),
        percent_encode(rtok.as_str(), true)
    ));
    form_post_token(token_uri, &body)
}

fn sign_rs256_jwt(client_email: &str, pem: &str, token_uri: &str, now: u64) -> Result<String, String> {
    let header = r#"{"alg":"RS256","typ":"JWT"}"#;
    let claims = format!(
        r#"{{"iss":"{client_email}","scope":"{GCS_READ_SCOPE}","aud":"{token_uri}","iat":{now},"exp":{}}}"#,
        now.saturating_add(3600)
    );
    let signing_input = format!(
        "{}.{}",
        base64url_encode(header.as_bytes()),
        base64url_encode(claims.as_bytes())
    );
    let priv_key = RsaPrivateKey::from_pkcs8_pem(pem)
        .map_err(|e| format!("invalid GCS service account private_key PEM: {e}"))?;
    let signer = SigningKey::<Sha256>::new(priv_key);
    let sig = signer.sign(signing_input.as_bytes());
    Ok(format!("{signing_input}.{}", base64url_encode(&sig.to_bytes())))
}

fn exchange_service_account(json: &str) -> Result<CachedToken, String> {
    let email = extract_json_string(json, "client_email")
        .ok_or("service account JSON missing client_email")?;
    let pem = Zeroizing::new(
        extract_json_string(json, "private_key")
            .ok_or("service account JSON missing private_key")?,
    );
    let token_uri = extract_json_string(json, "token_uri")
        .unwrap_or_else(|| DEFAULT_TOKEN_URI.to_string());
    let jwt = Zeroizing::new(sign_rs256_jwt(&email, pem.as_str(), &token_uri, unix_now_secs())?);
    let body = Zeroizing::new(format!(
        "grant_type={}&assertion={}",
        percent_encode("urn:ietf:params:oauth:grant-type:jwt-bearer", true),
        percent_encode(jwt.as_str(), true)
    ));
    form_post_token(&token_uri, &body)
}

fn fetch_gce_metadata_token() -> Result<CachedToken, String> {
    let agent = build_agent(2, 1);
    let resp = agent
        .get("http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token")
        .header("Metadata-Flavor", "Google")
        .call()
        .map_err(|e| format!("GCE metadata failed: {e}"))?;
    if resp.status().as_u16() != 200 {
        return Err(format!("GCE metadata HTTP {}", resp.status().as_u16()));
    }
    let text = Zeroizing::new(resp.into_body().read_to_string().map_err(|e| e.to_string())?);
    let tok = extract_json_string(&text, "access_token")
        .ok_or("GCE metadata missing access_token")?;
    let exp = extract_json_u64(&text, "expires_in").unwrap_or(300);
    Ok(CachedToken {
        token: Zeroizing::new(tok),
        expires_at: Some(unix_now_secs().saturating_add(exp)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs1v15::{Signature, VerifyingKey};
    use rsa::pkcs8::{EncodePrivateKey, LineEnding};
    use rsa::signature::Verifier;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn test_gcs_url_encoding_and_generation() {
        let cfg = RemoteConfig { no_sign_request: true, ..Default::default() };
        let auth = GcsAuthProvider::new("my-bkt", "dir/sub file.tipiti", &cfg).unwrap();
        assert_eq!(
            auth.request_url(None),
            "https://storage.googleapis.com/storage/v1/b/my-bkt/o/dir%2Fsub%20file.tipiti?alt=media"
        );
        assert_eq!(
            auth.request_url(Some("1700001")),
            "https://storage.googleapis.com/storage/v1/b/my-bkt/o/dir%2Fsub%20file.tipiti?alt=media&generation=1700001"
        );
    }

    #[test]
    fn test_rs256_jwt_sign_and_verify() {
        let mut rng = rand_core_dummy();
        let priv_key = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let pem = priv_key.to_pkcs8_pem(LineEnding::LF).unwrap();
        let jwt = sign_rs256_jwt(
            "svc@proj.iam.gserviceaccount.com",
            pem.as_str(),
            DEFAULT_TOKEN_URI,
            1_700_000_000,
        )
        .unwrap();
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let msg = format!("{}.{}", parts[0], parts[1]);
        let sig_bytes = base64url_decode(parts[2]);
        let sig = Signature::try_from(sig_bytes.as_slice()).unwrap();
        let vk = VerifyingKey::<Sha256>::new(priv_key.to_public_key());
        assert!(vk.verify(msg.as_bytes(), &sig).is_ok());
    }

    #[test]
    fn test_mock_oauth_exchange_authorized_user() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut data = Vec::new();
            let mut chunk = [0u8; 1024];
            let mut expected_total: Option<usize> = None;
            loop {
                let n = stream.read(&mut chunk).unwrap();
                if n == 0 { break; }
                data.extend_from_slice(&chunk[..n]);
                if expected_total.is_none()
                    && let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let hdr = String::from_utf8_lossy(&data[..pos]).to_ascii_lowercase();
                    let cl: usize = hdr.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))).unwrap_or(0);
                    expected_total = Some(pos + 4 + cl);
                }
                if expected_total.is_some_and(|t| data.len() >= t) { break; }
            }
            let req = String::from_utf8_lossy(&data).to_string();
            assert!(req.contains("grant_type=refresh_token"));
            assert!(req.contains("refresh_token=rt-xyz"));
            let body = r#"{"access_token":"ya29.mocktok","expires_in":3600}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });
        let json = r#"{"type":"authorized_user","client_id":"cid","client_secret":"csec","refresh_token":"rt-xyz"}"#;
        let tok = exchange_authorized_user(json, &format!("http://{addr}/token")).unwrap();
        assert_eq!(tok.token.as_str(), "ya29.mocktok");
        assert!(tok.expires_at.is_some());
        handle.join().unwrap();
    }

    struct DetRng(u64);
    impl rsa::rand_core::RngCore for DetRng {
        fn next_u32(&mut self) -> u32 { self.next_u64() as u32 }
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn fill_bytes(&mut self, dest: &mut [u8]) {
            for b in dest.iter_mut() { *b = self.next_u32() as u8; }
        }
        fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rsa::rand_core::Error> {
            self.fill_bytes(dest);
            Ok(())
        }
    }
    impl rsa::rand_core::CryptoRng for DetRng {}
    fn rand_core_dummy() -> DetRng { DetRng(0x5eed_cafe_babe_1234) }

    fn base64url_decode(s: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(s.len() * 3 / 4);
        let mut acc = 0u32;
        let mut bits = 0u32;
        for b in s.bytes() {
            let v = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'-' => 62,
                b'_' => 63,
                _ => continue,
            } as u32;
            acc = (acc << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push(((acc >> bits) & 0xff) as u8);
            }
        }
        out
    }
}

