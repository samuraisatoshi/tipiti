// Post-quantum hybrid identity and public key encoding (ML-KEM-1024 FIPS 203 + X25519).
use ml_kem::{
    DecapsulationKey, EncapsulationKey, KeyExport, MlKem1024, Seed,
    array::Array,
};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret};
use zeroize::{ZeroizeOnDrop, Zeroizing};

pub const PUB_PREFIX: &str = "tipiti1pub:";
pub const SEC_PREFIX: &str = "TIPITI-SECRET-KEY-PQC1:";
pub const X25519_KEY_LEN: usize = 32;
pub const MLKEM1024_EK_LEN: usize = 1568;
pub const MLKEM1024_CT_LEN: usize = 1568;
pub const MLKEM1024_SEED_LEN: usize = 64;
pub const PUB_RAW_LEN: usize = X25519_KEY_LEN + MLKEM1024_EK_LEN;
pub const SEC_RAW_LEN: usize = MLKEM1024_SEED_LEN + X25519_KEY_LEN;

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn hex_decode_exact<const N: usize>(hex: &str, label: &str) -> Result<[u8; N], String> {
    let s = hex.trim();
    if s.len() != N * 2 {
        return Err(format!("invalid {label} hex length (expected {} chars)", N * 2));
    }
    let mut out = [0u8; N];
    for (dst, &[hi_b, lo_b]) in out.iter_mut().zip(s.as_bytes().as_chunks::<2>().0.iter()) {
        let hi = hex_nibble(hi_b).ok_or_else(|| format!("invalid hex in {label}"))?;
        let lo = hex_nibble(lo_b).ok_or_else(|| format!("invalid hex in {label}"))?;
        *dst = (hi << 4) | lo;
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HybridPublicKey {
    pub x25519: [u8; X25519_KEY_LEN],
    pub mlkem_ek: Box<[u8; MLKEM1024_EK_LEN]>,
}

impl HybridPublicKey {
    pub fn to_encoded(&self) -> String {
        let mut raw = Vec::with_capacity(PUB_RAW_LEN);
        raw.extend_from_slice(&self.x25519);
        raw.extend_from_slice(&*self.mlkem_ek);
        format!("{PUB_PREFIX}{}", hex_encode(&raw))
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let hex = trimmed
            .strip_prefix(PUB_PREFIX)
            .ok_or_else(|| format!("public key must start with '{PUB_PREFIX}'"))?;
        let bytes = hex_decode_exact::<PUB_RAW_LEN>(hex, "public key")?;
        let mut x25519 = [0u8; X25519_KEY_LEN];
        let mut mlkem_ek = Box::new([0u8; MLKEM1024_EK_LEN]);
        x25519.copy_from_slice(&bytes[..X25519_KEY_LEN]);
        mlkem_ek.copy_from_slice(&bytes[X25519_KEY_LEN..]);
        let ek_arr = Array::from(*mlkem_ek);
        EncapsulationKey::<MlKem1024>::new(&ek_arr)
            .map_err(|_| "invalid ML-KEM-1024 encapsulation key".to_string())?;
        Ok(Self { x25519, mlkem_ek })
    }

    pub fn fingerprint(&self) -> [u8; 8] {
        let mut h = Sha256::new();
        h.update(self.x25519);
        h.update(*self.mlkem_ek);
        let d = h.finalize();
        let mut fp = [0u8; 8];
        fp.copy_from_slice(&d[..8]);
        fp
    }
}

#[derive(ZeroizeOnDrop)]
pub struct HybridIdentity {
    pub(crate) mlkem_seed: Zeroizing<[u8; MLKEM1024_SEED_LEN]>,
    pub(crate) x25519_sk: Zeroizing<[u8; X25519_KEY_LEN]>,
}

impl HybridIdentity {
    pub fn generate() -> Result<Self, String> {
        let mut mlkem_seed = Zeroizing::new([0u8; MLKEM1024_SEED_LEN]);
        let mut x25519_sk = Zeroizing::new([0u8; X25519_KEY_LEN]);
        getrandom::fill(mlkem_seed.as_mut()).map_err(|e| format!("CSPRNG error: {e}"))?;
        getrandom::fill(x25519_sk.as_mut()).map_err(|e| format!("CSPRNG error: {e}"))?;
        Ok(Self { mlkem_seed, x25519_sk })
    }

    pub fn public_key(&self) -> HybridPublicKey {
        let seed: Seed = Array::from(*self.mlkem_seed);
        let dk = DecapsulationKey::<MlKem1024>::from_seed(seed);
        let ek_bytes = dk.encapsulation_key().to_bytes();
        let mut mlkem_ek = Box::new([0u8; MLKEM1024_EK_LEN]);
        mlkem_ek.copy_from_slice(ek_bytes.as_slice());
        let sk = StaticSecret::from(*self.x25519_sk);
        let pk = X25519PublicKey::from(&sk);
        HybridPublicKey { x25519: pk.to_bytes(), mlkem_ek }
    }

    pub fn to_keyfile_text(&self) -> Zeroizing<String> {
        let pk = self.public_key();
        let mut raw = Zeroizing::new([0u8; SEC_RAW_LEN]);
        raw[..MLKEM1024_SEED_LEN].copy_from_slice(&*self.mlkem_seed);
        raw[MLKEM1024_SEED_LEN..].copy_from_slice(&*self.x25519_sk);
        let encoded = Zeroizing::new(hex_encode(&*raw));
        Zeroizing::new(format!(
            "# Tipiti PQC Hybrid Identity (ML-KEM-1024 FIPS 203 + X25519)\n\
             # public key: {}\n\
             {SEC_PREFIX}{}\n",
            pk.to_encoded(),
            *encoded
        ))
    }

    pub fn parse_keyfile(text: &str) -> Result<Self, String> {
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if let Some(hex) = t.strip_prefix(SEC_PREFIX) {
                let raw = Zeroizing::new(hex_decode_exact::<SEC_RAW_LEN>(hex, "secret key")?);
                let mut mlkem_seed = Zeroizing::new([0u8; MLKEM1024_SEED_LEN]);
                let mut x25519_sk = Zeroizing::new([0u8; X25519_KEY_LEN]);
                mlkem_seed.copy_from_slice(&raw[..MLKEM1024_SEED_LEN]);
                x25519_sk.copy_from_slice(&raw[MLKEM1024_SEED_LEN..]);
                return Ok(Self { mlkem_seed, x25519_sk });
            }
        }
        Err(format!("no '{SEC_PREFIX}' entry found in identity file"))
    }
}

pub fn parse_recipients_file(text: &str) -> Result<Vec<HybridPublicKey>, String> {
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let pk = HybridPublicKey::parse(t)
            .map_err(|e| format!("recipient line {}: {e}", idx + 1))?;
        out.push(pk);
    }
    if out.is_empty() {
        return Err("no recipients found in recipients file".into());
    }
    Ok(out)
}

pub fn write_keyfile_0600(path: &Path, force: bool, id: &HybridIdentity) -> Result<(), String> {
    if path.exists() && !force {
        return Err(format!("{} already exists (pass --force to overwrite)", path.display()));
    }
    if force && path.exists() {
        fs::remove_file(path).map_err(|e| format!("remove {}: {e}", path.display()))?;
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let content = id.to_keyfile_text();
    f.write_all(content.as_bytes())
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    f.flush().map_err(|e| format!("flush {}: {e}", path.display()))?;
    drop(f);
    #[cfg(windows)]
    restrict_windows_keyfile_acl(path)?;
    Ok(())
}

#[cfg(windows)]
fn restrict_windows_keyfile_acl(path: &Path) -> Result<(), String> {
    let user = std::env::var("USERNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "cannot restrict keyfile ACL: USERNAME env var missing".to_string())?;
    let principal = match std::env::var("USERDOMAIN").ok().filter(|s| !s.is_empty()) {
        Some(dom) => format!("{dom}\\{user}"),
        None => user,
    };
    let grant = format!("{principal}:(F)");
    let out = std::process::Command::new("icacls")
        .arg(path)
        .args(["/inheritance:r", "/grant:r", &grant])
        .output()
        .map_err(|e| format!("failed to run icacls on {}: {e}", path.display()))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("icacls failed on {}: {}", path.display(), stderr.trim()));
    }
    Ok(())
}
