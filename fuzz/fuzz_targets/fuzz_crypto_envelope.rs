#![no_main]
use libfuzzer_sys::fuzz_target;
use std::fs;
use std::sync::{Arc, OnceLock};
use tipiti_core::ArchiveCipher;
use tipiti_core::format::{ArchiveReader, ReaderLimits, decode_block};
use tipiti_crypto::{
    EncryptRecipient, HybridIdentity, HybridPublicKey, PqcArchiveCipher, UnlockCredential,
    Zeroizing,
};

struct FuzzState {
    keyfile_text: Zeroizing<String>,
    sealed: PqcArchiveCipher,
    temp_path: std::path::PathBuf,
}

fn state() -> &'static FuzzState {
    static STATE: OnceLock<FuzzState> = OnceLock::new();
    STATE.get_or_init(|| {
        let identity = HybridIdentity::generate().unwrap_or_else(|e| panic!("keygen: {e}"));
        let keyfile_text = identity.to_keyfile_text();
        let sealed = PqcArchiveCipher::seal(&[EncryptRecipient::HybridPqc(identity.public_key())])
            .unwrap_or_else(|e| panic!("seal: {e}"));
        let temp_path =
            std::env::temp_dir().join(format!("tipiti_fuzz_crypto_{}.tipiti", std::process::id()));
        FuzzState { keyfile_text, sealed, temp_path }
    })
}

fn load_id(st: &FuzzState) -> HybridIdentity {
    HybridIdentity::parse_keyfile(&st.keyfile_text).unwrap_or_else(|e| panic!("parse id: {e}"))
}

fuzz_target!(|data: &[u8]| {
    if data.is_empty() || data.len() > 131_072 {
        return;
    }
    let st = state();
    let body = &data[1..];
    match data[0] & 3 {
        0 => {
            let creds = [UnlockCredential::Identity(load_id(st))];
            if let Ok(cipher) = PqcArchiveCipher::open(body, &creds) {
                let _ = cipher.decrypt_block(84, b"aad", body);
                let _ = cipher.decrypt_index(b"aad", body);
            }
        }
        1 => {
            let creds = [UnlockCredential::Passphrase(Zeroizing::new("fuzz-pass".into()))];
            let _ = PqcArchiveCipher::open(body, &creds);
        }
        2 => {
            if let Ok(text) = std::str::from_utf8(body) {
                let _ = HybridPublicKey::parse(text);
                let _ = HybridIdentity::parse_keyfile(text);
            }
        }
        _ => {
            if body.len() >= 8 {
                let mut off_bytes = [0u8; 8];
                off_bytes.copy_from_slice(&body[..8]);
                let offset = u64::from_le_bytes(off_bytes);
                let ct = &body[8..];
                let _ = st.sealed.decrypt_block(offset, b"aad", ct);
                let _ = st.sealed.decrypt_index(b"aad", ct);
            }
            if fs::write(&st.temp_path, body).is_ok() {
                let limits = ReaderLimits {
                    max_index_bytes: 131_072,
                    max_block_comp_len: 262_144,
                    max_block_raw_len: 262_144,
                    max_blocks: 512,
                    max_entries: 512,
                };
                if let Ok(mut reader) = ArchiveReader::open_with_cipher_opener(
                    &st.temp_path,
                    limits,
                    |_, env| {
                        let creds = [UnlockCredential::Identity(load_id(st))];
                        Ok(Arc::new(PqcArchiveCipher::open(env, &creds)?))
                    },
                ) {
                    let recs: Vec<_> = reader.blocks.iter().take(4).cloned().collect();
                    for rec in &recs {
                        if let Ok(payload) = reader.read_raw_block(rec) {
                            let _ = decode_block(rec, &payload);
                        }
                    }
                }
            }
        }
    }
});

