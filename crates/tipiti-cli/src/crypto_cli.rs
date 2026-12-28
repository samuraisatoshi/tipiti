// CLI integration for PQC hybrid encryption (ML-KEM-1024 + X25519 + Argon2id + ChaCha20-Poly1305).
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tipiti_core::{ArchiveCipher, ArchiveReader, ReaderLimits};
use tipiti_crypto::{
    EncryptRecipient, HybridIdentity, HybridPublicKey, PUB_PREFIX, PqcArchiveCipher,
    UnlockCredential, Zeroizing, parse_recipients_file, write_keyfile_0600,
};

#[derive(Default)]
pub struct CryptoCreateArgs {
    pub recipients: Vec<String>,
    pub passphrase: Option<Zeroizing<String>>,
    pub use_env_passphrase: bool,
}

impl CryptoCreateArgs {
    pub fn is_enabled(&self) -> bool {
        !self.recipients.is_empty() || self.passphrase.is_some() || self.use_env_passphrase
    }
}

#[derive(Default)]
pub struct CryptoOpenArgs {
    pub identity_paths: Vec<PathBuf>,
    pub passphrase: Option<Zeroizing<String>>,
}

pub fn read_passphrase_file(path: &Path) -> Result<Zeroizing<String>, String> {
    let raw = Zeroizing::new(fs::read_to_string(path).map_err(|e| format!("read passphrase file {}: {e}", path.display()))?);
    let trimmed = raw.strip_suffix("\r\n").or_else(|| raw.strip_suffix('\n')).unwrap_or(&raw);
    if trimmed.is_empty() {
        return Err(format!("passphrase file {} is empty", path.display()));
    }
    Ok(Zeroizing::new(trimmed.to_string()))
}

pub fn parse_create_crypto_flag(flag: &str, val: Option<&str>, out: &mut CryptoCreateArgs) -> Result<bool, String> {
    match flag {
        "--recipient" => {
            let v = val.ok_or("--recipient requires a public key or file path")?;
            out.recipients.push(v.to_string());
            Ok(true)
        }
        "--passphrase" => {
            let v = val.ok_or("--passphrase requires a value")?;
            if v.is_empty() { return Err("--passphrase cannot be empty".into()); }
            out.passphrase = Some(Zeroizing::new(v.to_string()));
            Ok(true)
        }
        "--passphrase-file" => {
            let v = val.ok_or("--passphrase-file requires a path")?;
            out.passphrase = Some(read_passphrase_file(Path::new(v))?);
            Ok(true)
        }
        "--encrypt" => {
            out.use_env_passphrase = true;
            Ok(false)
        }
        _ => Err(format!("unknown crypto flag '{flag}'")),
    }
}

pub fn parse_open_crypto_flag(flag: &str, val: &str, out: &mut CryptoOpenArgs) -> Result<(), String> {
    match flag {
        "--identity" => { out.identity_paths.push(PathBuf::from(val)); Ok(()) }
        "--passphrase" => {
            if val.is_empty() { return Err("--passphrase cannot be empty".into()); }
            out.passphrase = Some(Zeroizing::new(val.to_string()));
            Ok(())
        }
        "--passphrase-file" => {
            out.passphrase = Some(read_passphrase_file(Path::new(val))?);
            Ok(())
        }
        _ => Err(format!("unknown crypto flag '{flag}'")),
    }
}

pub fn build_create_cipher(args: &CryptoCreateArgs) -> Result<Option<Arc<dyn ArchiveCipher>>, String> {
    if !args.is_enabled() {
        return Ok(None);
    }
    let mut recipients = Vec::new();
    for spec in &args.recipients {
        if spec.trim_start().starts_with(PUB_PREFIX) {
            recipients.push(EncryptRecipient::HybridPqc(HybridPublicKey::parse(spec)?));
        } else {
            let txt = fs::read_to_string(spec).map_err(|e| format!("read recipient file {spec}: {e}"))?;
            for pk in parse_recipients_file(&txt)? {
                recipients.push(EncryptRecipient::HybridPqc(pk));
            }
        }
    }
    if let Some(ref pw) = args.passphrase {
        recipients.push(EncryptRecipient::Passphrase(pw.clone()));
    } else if args.use_env_passphrase {
        let env_pw = std::env::var("TIPITI_PASSPHRASE")
            .ok()
            .filter(|v| !v.is_empty())
            .map(Zeroizing::new);
        if let Some(pw) = env_pw {
            recipients.push(EncryptRecipient::Passphrase(pw));
        } else if recipients.is_empty() {
            return Err("--encrypt requires --recipient, --passphrase-file, or TIPITI_PASSPHRASE".into());
        }
    }
    if recipients.is_empty() {
        return Err("no encryption recipients or passphrase provided".into());
    }
    Ok(Some(Arc::new(PqcArchiveCipher::seal(&recipients)?)))
}

fn resolve_open_creds(args: &CryptoOpenArgs) -> Result<Vec<UnlockCredential>, String> {
    let mut creds = Vec::new();
    let mut id_paths = args.identity_paths.clone();
    if id_paths.is_empty()
        && let Some(p) = std::env::var_os("TIPITI_IDENTITY").filter(|v| !v.is_empty())
    {
        id_paths.push(PathBuf::from(p));
    }
    for path in id_paths {
        let text = Zeroizing::new(
            fs::read_to_string(&path).map_err(|e| format!("read identity {}: {e}", path.display()))?,
        );
        creds.push(UnlockCredential::Identity(HybridIdentity::parse_keyfile(&text)?));
    }
    if let Some(ref pw) = args.passphrase {
        creds.push(UnlockCredential::Passphrase(pw.clone()));
    } else if let Ok(v) = std::env::var("TIPITI_PASSPHRASE") && !v.is_empty() {
        creds.push(UnlockCredential::Passphrase(Zeroizing::new(v)));
    }
    Ok(creds)
}

pub fn open_archive_with_crypto(path: &Path, args: &CryptoOpenArgs) -> Result<ArchiveReader, String> {
    ArchiveReader::open_with_cipher_opener(path, ReaderLimits::default(), |_, env| {
        let creds = resolve_open_creds(args)?;
        Ok(Arc::new(PqcArchiveCipher::open(env, &creds)?))
    })
}

#[cfg(feature = "remote")]
pub fn open_source_with_crypto(
    source: Arc<dyn tipiti_core::ArchiveSource>,
    args: &CryptoOpenArgs,
) -> Result<ArchiveReader, String> {
    ArchiveReader::open_source_with_cipher_opener(source, ReaderLimits::default(), |_, env| {
        let creds = resolve_open_creds(args)?;
        Ok(Arc::new(PqcArchiveCipher::open(env, &creds)?))
    })
}

pub fn cmd_keygen(args: &[String]) -> Result<(), String> {
    let (mut out_path, mut pub_from, mut force) = (None::<PathBuf>, None::<PathBuf>, false);
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                i += 1;
                out_path = Some(PathBuf::from(args.get(i).ok_or("-o requires an output path")?));
            }
            "--pub-from" => {
                i += 1;
                pub_from = Some(PathBuf::from(args.get(i).ok_or("--pub-from requires an identity path")?));
            }
            "--force" => force = true,
            f => return Err(format!("unknown flag '{f}' for keygen (expected -o PATH [--force] | --pub-from PATH)")),
        }
        i += 1;
    }
    if let Some(id_path) = pub_from {
        let text = Zeroizing::new(
            fs::read_to_string(&id_path).map_err(|e| format!("read identity {}: {e}", id_path.display()))?,
        );
        let id = HybridIdentity::parse_keyfile(&text)?;
        println!("{}", id.public_key().to_encoded());
        return Ok(());
    }
    let id = HybridIdentity::generate()?;
    let pub_enc = id.public_key().to_encoded();
    if let Some(path) = out_path {
        write_keyfile_0600(&path, force, &id)?;
        eprintln!("wrote PQC hybrid identity to {} (mode 0600)", path.display());
        println!("{pub_enc}");
    } else {
        print!("{}", *id.to_keyfile_text());
    }
    Ok(())
}
