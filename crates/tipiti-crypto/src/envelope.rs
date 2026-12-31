// TPQE v1 crypto envelope: ML-KEM-1024+X25519 hybrid, Argon2id, ChaCha20-Poly1305 AEAD.
use crate::keys::{HybridIdentity, HybridPublicKey, MLKEM1024_CT_LEN, X25519_KEY_LEN};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    ChaCha20Poly1305, Key, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use hkdf::Hkdf;
use ml_kem::{
    Ciphertext, Decapsulate, DecapsulationKey, Encapsulate, EncapsulationKey, MlKem1024, Seed,
    array::Array,
};
use sha2::{Digest, Sha256, Sha512};
use tipiti_core::ArchiveCipher;
use x25519_dalek::{EphemeralSecret, PublicKey as X25519PublicKey, StaticSecret};
use zeroize::Zeroizing;

pub const CRYPTO_MAGIC: &[u8; 4] = b"TPQE";
pub const CRYPTO_VERSION: u8 = 1;
pub const SUITE_CHACHA20_POLY1305_HKDF_SHA512: u8 = 1;
pub const RECIPIENT_HYBRID_PQC: u8 = 1;
pub const RECIPIENT_ARGON2ID: u8 = 2;
pub const MAX_RECIPIENTS: usize = 64;
pub const MAX_ARGON2_SLOTS_PER_ARCHIVE: usize = 4;
pub const MAX_ARGON2_WORK_PRODUCT: u64 = 1_048_576;
const DEFAULT_ARGON2_M_COST: u32 = 65_536;
const DEFAULT_ARGON2_T_COST: u32 = 3;
const DEFAULT_ARGON2_P_COST: u32 = 4;
const WRAPPED_DEK_LEN: usize = 32 + 16;

pub enum EncryptRecipient {
    HybridPqc(HybridPublicKey),
    Passphrase(Zeroizing<String>),
}

pub enum UnlockCredential {
    Identity(HybridIdentity),
    Passphrase(Zeroizing<String>),
}

pub struct PqcArchiveCipher {
    header_bytes: Vec<u8>,
    block_key: Zeroizing<[u8; 32]>,
    index_key: Zeroizing<[u8; 32]>,
    sidecar_key: Zeroizing<[u8; 32]>,
    block_nonce_prefix: [u8; 4],
    index_nonce: [u8; 12],
    sidecar_nonce: [u8; 12],
}

fn sha256_bytes(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts { h.update(p); }
    let d = h.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&d);
    out
}

fn aead_encrypt(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], pt: &[u8]) -> Result<Vec<u8>, String> {
    let cipher = ChaCha20Poly1305::new(&Key::from(*key));
    cipher.encrypt(&Nonce::from(*nonce), Payload { msg: pt, aad })
        .map_err(|_| "AEAD encryption failed".into())
}

fn aead_decrypt(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], ct: &[u8]) -> Result<Vec<u8>, String> {
    let cipher = ChaCha20Poly1305::new(&Key::from(*key));
    cipher.decrypt(&Nonce::from(*nonce), Payload { msg: ct, aad })
        .map_err(|_| "AEAD authentication failed (wrong key or tampered data)".into())
}

fn derive_hybrid_kek(
    file_salt: &[u8; 32],
    ss_pq: &[u8],
    ss_x: &[u8; 32],
    epk_x: &[u8; 32],
    pk_x: &[u8; 32],
    pk_pq_hash: &[u8; 32],
) -> Result<(Zeroizing<[u8; 32]>, [u8; 12]), String> {
    let mut ikm = Zeroizing::new(Vec::with_capacity(160));
    ikm.extend_from_slice(ss_pq);
    ikm.extend_from_slice(ss_x);
    ikm.extend_from_slice(epk_x);
    ikm.extend_from_slice(pk_x);
    ikm.extend_from_slice(pk_pq_hash);
    let hk = Hkdf::<Sha512>::new(Some(file_salt), &ikm);
    let mut kek = Zeroizing::new([0u8; 32]);
    let mut wnonce = [0u8; 12];
    hk.expand(b"tipiti-v1-pqc-hybrid-mlkem1024-x25519-kek", kek.as_mut())
        .map_err(|_| "HKDF expand failed for hybrid KEK")?;
    hk.expand(b"tipiti-v1-pqc-hybrid-wrap-nonce", &mut wnonce)
        .map_err(|_| "HKDF expand failed for hybrid wrap nonce")?;
    Ok((kek, wnonce))
}

fn derive_argon2_kek(pass: &str, salt: &[u8; 16], m_cost: u32, t_cost: u32, p_cost: u32) -> Result<(Zeroizing<[u8; 32]>, [u8; 12]), String> {
    if !(8..=524_288).contains(&m_cost) || !(1..=16).contains(&t_cost) || !(1..=16).contains(&p_cost) {
        return Err("Argon2id parameters out of safe bounds".into());
    }
    if u64::from(m_cost).saturating_mul(u64::from(t_cost)) > MAX_ARGON2_WORK_PRODUCT {
        return Err("Argon2id work product exceeds safe limit".into());
    }
    let params = Params::new(m_cost, t_cost, p_cost, Some(44))
        .map_err(|e| format!("invalid Argon2id params: {e}"))?;
    let a2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 44]);
    a2.hash_password_into(pass.as_bytes(), salt, out.as_mut())
        .map_err(|e| format!("Argon2id KDF failed: {e}"))?;
    let mut kek = Zeroizing::new([0u8; 32]);
    let mut wnonce = [0u8; 12];
    kek.copy_from_slice(&out[..32]);
    wnonce.copy_from_slice(&out[32..44]);
    Ok((kek, wnonce))
}

fn hybrid_aad(fp: &[u8; 8], epk_x: &[u8; 32]) -> [u8; 58] {
    let mut aad = [0u8; 58];
    aad[0..18].copy_from_slice(b"tipiti-v1-dek-wrap");
    aad[18..26].copy_from_slice(fp);
    aad[26..58].copy_from_slice(epk_x);
    aad
}

fn argon2_aad(file_salt: &[u8; 32], m_cost: u32, t_cost: u32, p_cost: u32, salt: &[u8; 16]) -> [u8; 81] {
    let mut aad = [0u8; 81];
    aad[0..21].copy_from_slice(b"tipiti-v1-dek-argon2i");
    aad[21..53].copy_from_slice(file_salt);
    aad[53..57].copy_from_slice(&m_cost.to_le_bytes());
    aad[57..61].copy_from_slice(&t_cost.to_le_bytes());
    aad[61..65].copy_from_slice(&p_cost.to_le_bytes());
    aad[65..81].copy_from_slice(salt);
    aad
}

fn derive_archive_keys(file_salt: &[u8; 32], dek: &[u8; 32], envelope_bytes: &[u8]) -> Result<PqcArchiveCipher, String> {
    let env_hash = sha256_bytes(&[envelope_bytes]);
    let hk = Hkdf::<Sha512>::new(Some(file_salt), dek);
    let mut info = Vec::with_capacity(64);
    let mut block_key = Zeroizing::new([0u8; 32]);
    info.clear(); info.extend_from_slice(b"tipiti-v1-block-aead-key"); info.extend_from_slice(&env_hash);
    hk.expand(&info, block_key.as_mut()).map_err(|_| "HKDF block key failed")?;

    let mut index_key = Zeroizing::new([0u8; 32]);
    info.clear(); info.extend_from_slice(b"tipiti-v1-index-aead-key"); info.extend_from_slice(&env_hash);
    hk.expand(&info, index_key.as_mut()).map_err(|_| "HKDF index key failed")?;

    let mut block_nonce_prefix = [0u8; 4];
    info.clear(); info.extend_from_slice(b"tipiti-v1-block-nonce-pfx"); info.extend_from_slice(&env_hash);
    hk.expand(&info, &mut block_nonce_prefix).map_err(|_| "HKDF block nonce failed")?;

    let mut index_nonce = [0u8; 12];
    info.clear(); info.extend_from_slice(b"tipiti-v1-index-nonce"); info.extend_from_slice(&env_hash);
    hk.expand(&info, &mut index_nonce).map_err(|_| "HKDF index nonce failed")?;

    let mut sidecar_key = Zeroizing::new([0u8; 32]);
    info.clear(); info.extend_from_slice(b"tipiti-v1-sidecar-index-key"); info.extend_from_slice(&env_hash);
    hk.expand(&info, sidecar_key.as_mut()).map_err(|_| "HKDF sidecar key failed")?;

    let mut sidecar_nonce = [0u8; 12];
    info.clear(); info.extend_from_slice(b"tipiti-v1-sidecar-index-nonce"); info.extend_from_slice(&env_hash);
    hk.expand(&info, &mut sidecar_nonce).map_err(|_| "HKDF sidecar nonce failed")?;

    Ok(PqcArchiveCipher {
        header_bytes: envelope_bytes.to_vec(),
        block_key,
        index_key,
        sidecar_key,
        block_nonce_prefix,
        index_nonce,
        sidecar_nonce,
    })
}

fn wrap_hybrid(file_salt: &[u8; 32], dek: &[u8; 32], pk: &HybridPublicKey) -> Result<Vec<u8>, String> {
    let eph_x = EphemeralSecret::random();
    let epk_x = X25519PublicKey::from(&eph_x).to_bytes();
    let ss_x = eph_x.diffie_hellman(&X25519PublicKey::from(pk.x25519));
    if !ss_x.was_contributory() {
        return Err("non-contributory X25519 shared secret".into());
    }
    let ek_arr = Array::from(*pk.mlkem_ek);
    let ek = EncapsulationKey::<MlKem1024>::new(&ek_arr)
        .map_err(|_| "invalid ML-KEM-1024 encapsulation key")?;
    let (ct_pq, ss_pq) = ek.encapsulate();
    let fp = pk.fingerprint();
    let pq_hash = sha256_bytes(&[&*pk.mlkem_ek]);
    let (kek, wnonce) = derive_hybrid_kek(file_salt, ss_pq.as_slice(), ss_x.as_bytes(), &epk_x, &pk.x25519, &pq_hash)?;
    let aad = hybrid_aad(&fp, &epk_x);
    let wrapped = aead_encrypt(&kek, &wnonce, &aad, dek)?;

    let mut body = Vec::with_capacity(8 + X25519_KEY_LEN + MLKEM1024_CT_LEN + WRAPPED_DEK_LEN);
    body.extend_from_slice(&fp);
    body.extend_from_slice(&epk_x);
    body.extend_from_slice(ct_pq.as_slice());
    body.extend_from_slice(&wrapped);
    Ok(body)
}

fn unwrap_hybrid(file_salt: &[u8; 32], body: &[u8], id: &HybridIdentity) -> Option<Zeroizing<[u8; 32]>> {
    if body.len() != 8 + X25519_KEY_LEN + MLKEM1024_CT_LEN + WRAPPED_DEK_LEN {
        return None;
    }
    let pk = id.public_key();
    let fp = pk.fingerprint();
    if body.get(..8)? != fp { return None; }
    let mut epk_x = [0u8; X25519_KEY_LEN];
    epk_x.copy_from_slice(body.get(8..40)?);
    let ct_slice = body.get(40..40 + MLKEM1024_CT_LEN)?;
    let wrapped = body.get(40 + MLKEM1024_CT_LEN..)?;

    let sk_x = StaticSecret::from(*id.x25519_sk);
    let ss_x = sk_x.diffie_hellman(&X25519PublicKey::from(epk_x));
    if !ss_x.was_contributory() { return None; }
    let seed: Seed = Array::from(*id.mlkem_seed);
    let dk = DecapsulationKey::<MlKem1024>::from_seed(seed);
    let ct: Ciphertext<MlKem1024> = Array::try_from(ct_slice).ok()?;
    let ss_pq = dk.decapsulate(&ct);
    let pq_hash = sha256_bytes(&[&*pk.mlkem_ek]);
    let (kek, wnonce) = derive_hybrid_kek(file_salt, ss_pq.as_slice(), ss_x.as_bytes(), &epk_x, &pk.x25519, &pq_hash).ok()?;
    let aad = hybrid_aad(&fp, &epk_x);
    let pt = Zeroizing::new(aead_decrypt(&kek, &wnonce, &aad, wrapped).ok()?);
    if pt.len() != 32 { return None; }
    let mut dek = Zeroizing::new([0u8; 32]);
    dek.copy_from_slice(&pt);
    Some(dek)
}

fn wrap_argon2(file_salt: &[u8; 32], dek: &[u8; 32], pass: &str) -> Result<Vec<u8>, String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|e| format!("CSPRNG error: {e}"))?;
    let (m, t, p) = (DEFAULT_ARGON2_M_COST, DEFAULT_ARGON2_T_COST, DEFAULT_ARGON2_P_COST);
    let (kek, wnonce) = derive_argon2_kek(pass, &salt, m, t, p)?;
    let aad = argon2_aad(file_salt, m, t, p, &salt);
    let wrapped = aead_encrypt(&kek, &wnonce, &aad, dek)?;
    let mut body = Vec::with_capacity(12 + 16 + WRAPPED_DEK_LEN);
    body.extend_from_slice(&m.to_le_bytes());
    body.extend_from_slice(&t.to_le_bytes());
    body.extend_from_slice(&p.to_le_bytes());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&wrapped);
    Ok(body)
}

fn unwrap_argon2(file_salt: &[u8; 32], body: &[u8], pass: &str) -> Result<Option<Zeroizing<[u8; 32]>>, String> {
    if body.len() != 12 + 16 + WRAPPED_DEK_LEN {
        return Err("truncated Argon2id recipient slot".into());
    }
    let m = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);
    let t = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
    let p = u32::from_le_bytes([body[8], body[9], body[10], body[11]]);
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&body[12..28]);
    let wrapped = &body[28..];
    let (kek, wnonce) = derive_argon2_kek(pass, &salt, m, t, p)?;
    let aad = argon2_aad(file_salt, m, t, p, &salt);
    match aead_decrypt(&kek, &wnonce, &aad, wrapped) {
        Ok(raw) if raw.len() == 32 => {
            let mut dek = Zeroizing::new([0u8; 32]);
            dek.copy_from_slice(&raw);
            Ok(Some(dek))
        }
        _ => Ok(None),
    }
}

impl PqcArchiveCipher {
    /// Seals a fresh random 256-bit DEK for one or more hybrid PQC / Argon2id recipients.
    pub fn seal(recipients: &[EncryptRecipient]) -> Result<Self, String> {
        if recipients.is_empty() || recipients.len() > MAX_RECIPIENTS {
            return Err(format!("recipient count must be 1..={MAX_RECIPIENTS}"));
        }
        let mut file_salt = [0u8; 32];
        let mut dek = Zeroizing::new([0u8; 32]);
        getrandom::fill(&mut file_salt).map_err(|e| format!("CSPRNG error: {e}"))?;
        getrandom::fill(dek.as_mut()).map_err(|e| format!("CSPRNG error: {e}"))?;

        let mut env = Vec::with_capacity(40 + recipients.len() * 1700);
        env.extend_from_slice(CRYPTO_MAGIC);
        env.push(CRYPTO_VERSION);
        env.push(SUITE_CHACHA20_POLY1305_HKDF_SHA512);
        env.extend_from_slice(&(recipients.len() as u16).to_le_bytes());
        env.extend_from_slice(&file_salt);

        for r in recipients {
            let (kind, body) = match r {
                EncryptRecipient::HybridPqc(pk) => (RECIPIENT_HYBRID_PQC, wrap_hybrid(&file_salt, &dek, pk)?),
                EncryptRecipient::Passphrase(pw) => (RECIPIENT_ARGON2ID, wrap_argon2(&file_salt, &dek, pw)?),
            };
            env.push(kind);
            env.extend_from_slice(&(body.len() as u16).to_le_bytes());
            env.extend_from_slice(&body);
        }
        derive_archive_keys(&file_salt, &dek, &env)
    }

    /// Parses a TPQE v1 envelope and unlocks the DEK using the first matching credential.
    pub fn open(envelope: &[u8], creds: &[UnlockCredential]) -> Result<Self, String> {
        if envelope.len() > tipiti_core::MAX_CRYPTO_HEADER_BYTES {
            return Err("TPQE crypto header exceeds maximum size".into());
        }
        if envelope.len() < 40 || envelope.get(..4) != Some(CRYPTO_MAGIC) {
            return Err("invalid TPQE crypto header magic".into());
        }
        if envelope[4] != CRYPTO_VERSION || envelope[5] != SUITE_CHACHA20_POLY1305_HKDF_SHA512 {
            return Err("unsupported TPQE crypto version or suite".into());
        }
        let nrec = u16::from_le_bytes([envelope[6], envelope[7]]) as usize;
        if nrec == 0 || nrec > MAX_RECIPIENTS {
            return Err("invalid TPQE recipient count".into());
        }
        let mut file_salt = [0u8; 32];
        file_salt.copy_from_slice(&envelope[8..40]);
        let mut off = 40usize;
        let mut slots = Vec::with_capacity(nrec);
        let mut argon2_slots = 0usize;
        for _ in 0..nrec {
            let kind = *envelope.get(off).ok_or("truncated TPQE slot kind")?;
            if kind == RECIPIENT_ARGON2ID {
                argon2_slots += 1;
                if argon2_slots > MAX_ARGON2_SLOTS_PER_ARCHIVE {
                    return Err("too many Argon2id recipient slots".into());
                }
            }
            let blen_s = envelope.get(off + 1..off + 3).ok_or("truncated TPQE slot len")?;
            let blen = u16::from_le_bytes([blen_s[0], blen_s[1]]) as usize;
            let end = off.checked_add(3).and_then(|v| v.checked_add(blen)).ok_or("TPQE slot overflow")?;
            let body = envelope.get(off + 3..end).ok_or("truncated TPQE slot body")?;
            slots.push((kind, body));
            off = end;
        }
        if off != envelope.len() {
            return Err("trailing bytes in TPQE crypto header".into());
        }
        if creds.is_empty() {
            return Err("archive is encrypted (PQC); provide --identity <keyfile> or --passphrase-file <path>".into());
        }
        for (kind, body) in &slots {
            for cred in creds {
                match (kind, cred) {
                    (&RECIPIENT_HYBRID_PQC, UnlockCredential::Identity(id)) => {
                        if let Some(dek) = unwrap_hybrid(&file_salt, body, id) {
                            return derive_archive_keys(&file_salt, &dek, envelope);
                        }
                    }
                    (&RECIPIENT_ARGON2ID, UnlockCredential::Passphrase(pw)) => {
                        if let Some(dek) = unwrap_argon2(&file_salt, body, pw)? {
                            return derive_archive_keys(&file_salt, &dek, envelope);
                        }
                    }
                    _ => {}
                }
            }
        }
        Err("failed to unlock archive: no matching identity or passphrase".into())
    }

    fn block_nonce(&self, block_offset: u64) -> [u8; 12] {
        let mut n = [0u8; 12];
        n[0..4].copy_from_slice(&self.block_nonce_prefix);
        n[4..12].copy_from_slice(&block_offset.to_be_bytes());
        n
    }
}

impl ArchiveCipher for PqcArchiveCipher {
    fn header_bytes(&self) -> &[u8] { &self.header_bytes }

    fn encrypt_block(&self, block_offset: u64, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
        aead_encrypt(&self.block_key, &self.block_nonce(block_offset), aad, plaintext)
    }

    fn decrypt_block(&self, block_offset: u64, aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        aead_decrypt(&self.block_key, &self.block_nonce(block_offset), aad, ciphertext)
    }

    fn encrypt_index(&self, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
        aead_encrypt(&self.index_key, &self.index_nonce, aad, plaintext)
    }

    fn decrypt_index(&self, aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        aead_decrypt(&self.index_key, &self.index_nonce, aad, ciphertext)
    }

    fn encrypt_sidecar(&self, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
        aead_encrypt(&self.sidecar_key, &self.sidecar_nonce, aad, plaintext)
    }

    fn decrypt_sidecar(&self, aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        aead_decrypt(&self.sidecar_key, &self.sidecar_nonce, aad, ciphertext)
    }
}
