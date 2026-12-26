// Post-quantum hybrid container encryption (ML-KEM-1024 + X25519 + ChaCha20-Poly1305 + Argon2id).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
pub mod envelope;
pub mod keys;

pub use envelope::{
    CRYPTO_MAGIC, CRYPTO_VERSION, EncryptRecipient, MAX_RECIPIENTS, PqcArchiveCipher,
    RECIPIENT_ARGON2ID, RECIPIENT_HYBRID_PQC, SUITE_CHACHA20_POLY1305_HKDF_SHA512, UnlockCredential,
};
pub use keys::{
    HybridIdentity, HybridPublicKey, PUB_PREFIX, SEC_PREFIX, parse_recipients_file, write_keyfile_0600,
};
pub use zeroize::Zeroizing;

#[cfg(test)]
mod tests {
    use super::*;
    use tipiti_core::ArchiveCipher;

    #[test]
    fn keygen_and_keyfile_round_trip() {
        let id = HybridIdentity::generate().unwrap();
        let pk = id.public_key();
        let pk2 = HybridPublicKey::parse(&pk.to_encoded()).unwrap();
        assert_eq!(pk, pk2);
        let text = id.to_keyfile_text();
        let id2 = HybridIdentity::parse_keyfile(&text).unwrap();
        assert_eq!(id2.public_key(), pk);
        assert!(HybridPublicKey::parse("badprefix:00").is_err());
        assert!(HybridIdentity::parse_keyfile("# only comment\n").is_err());
    }

    #[test]
    fn multi_recipient_seal_open_and_tamper_checks() {
        let id1 = HybridIdentity::generate().unwrap();
        let id2 = HybridIdentity::generate().unwrap();
        let id3 = HybridIdentity::generate().unwrap();
        let pw = Zeroizing::new("hunter2-pqc-pass".to_string());
        let wrong_pw = Zeroizing::new("wrong-pass".to_string());

        let sealed = PqcArchiveCipher::seal(&[
            EncryptRecipient::HybridPqc(id1.public_key()),
            EncryptRecipient::HybridPqc(id2.public_key()),
            EncryptRecipient::Passphrase(pw.clone()),
        ]).unwrap();

        let pt = b"secret compressed payload";
        let aad = b"offset=84|len=25";
        let ct = sealed.encrypt_block(84, aad, pt).unwrap();
        assert_ne!(&ct[..pt.len()], pt);

        let idx_ct = sealed.encrypt_index(b"idx-aad", b"central-index").unwrap();

        let env = sealed.header_bytes().to_vec();
        // Both PQC identities and the passphrase must decrypt identically.
        let o1 = PqcArchiveCipher::open(&env, &[UnlockCredential::Identity(id1)]).unwrap();
        assert_eq!(o1.decrypt_block(84, aad, &ct).unwrap(), pt);
        assert_eq!(o1.decrypt_index(b"idx-aad", &idx_ct).unwrap(), b"central-index");

        let o2 = PqcArchiveCipher::open(&env, &[UnlockCredential::Identity(id2)]).unwrap();
        assert_eq!(o2.decrypt_block(84, aad, &ct).unwrap(), pt);

        let o3 = PqcArchiveCipher::open(&env, &[UnlockCredential::Passphrase(pw)]).unwrap();
        assert_eq!(o3.decrypt_block(84, aad, &ct).unwrap(), pt);

        // Wrong identity, wrong passphrase, or missing creds must fail.
        assert!(PqcArchiveCipher::open(&env, &[UnlockCredential::Identity(id3)]).is_err());
        assert!(PqcArchiveCipher::open(&env, &[UnlockCredential::Passphrase(wrong_pw)]).is_err());
        assert!(PqcArchiveCipher::open(&env, &[]).is_err());

        // Ciphertext bit-flip, wrong AAD, block swap (wrong offset), and index tamper must fail.
        let mut bad_ct = ct.clone();
        bad_ct[0] ^= 0x01;
        assert!(o1.decrypt_block(84, aad, &bad_ct).is_err());
        assert!(o1.decrypt_block(84, b"wrong-aad", &ct).is_err());
        assert!(o1.decrypt_block(100, aad, &ct).is_err());
        let mut bad_idx = idx_ct.clone();
        bad_idx[0] ^= 0x80;
        assert!(o1.decrypt_index(b"idx-aad", &bad_idx).is_err());

        // Envelope tampering breaks derived keys even before parsing.
        let mut bad_env = env.clone();
        bad_env[8] ^= 0x01;
        assert!(PqcArchiveCipher::open(&bad_env, &[UnlockCredential::Identity(HybridIdentity::generate().unwrap())]).is_err());

        // Oversized Argon2id m_cost DoS attempt is rejected.
        let mut dos_env = Vec::new();
        dos_env.extend_from_slice(CRYPTO_MAGIC);
        dos_env.push(CRYPTO_VERSION);
        dos_env.push(SUITE_CHACHA20_POLY1305_HKDF_SHA512);
        dos_env.extend_from_slice(&1u16.to_le_bytes());
        dos_env.extend_from_slice(&[0u8; 32]);
        dos_env.push(RECIPIENT_ARGON2ID);
        dos_env.extend_from_slice(&76u16.to_le_bytes());
        dos_env.extend_from_slice(&u32::MAX.to_le_bytes());
        dos_env.extend_from_slice(&3u32.to_le_bytes());
        dos_env.extend_from_slice(&1u32.to_le_bytes());
        dos_env.extend_from_slice(&[0u8; 16 + 48]);
        assert!(PqcArchiveCipher::open(&dos_env, &[UnlockCredential::Passphrase(Zeroizing::new("x".into()))]).is_err());

        let huge = vec![0u8; tipiti_core::MAX_CRYPTO_HEADER_BYTES + 1];
        assert!(PqcArchiveCipher::open(&huge, &[UnlockCredential::Passphrase(Zeroizing::new("x".into()))]).is_err());

        let mut work_env = Vec::new();
        work_env.extend_from_slice(CRYPTO_MAGIC);
        work_env.push(CRYPTO_VERSION);
        work_env.push(SUITE_CHACHA20_POLY1305_HKDF_SHA512);
        work_env.extend_from_slice(&1u16.to_le_bytes());
        work_env.extend_from_slice(&[0u8; 32]);
        work_env.push(RECIPIENT_ARGON2ID);
        work_env.extend_from_slice(&76u16.to_le_bytes());
        work_env.extend_from_slice(&524_288u32.to_le_bytes());
        work_env.extend_from_slice(&4u32.to_le_bytes());
        work_env.extend_from_slice(&1u32.to_le_bytes());
        work_env.extend_from_slice(&[0u8; 16 + 48]);
        assert!(PqcArchiveCipher::open(&work_env, &[UnlockCredential::Passphrase(Zeroizing::new("x".into()))]).is_err());

        let mut many_a2 = Vec::new();
        many_a2.extend_from_slice(CRYPTO_MAGIC);
        many_a2.push(CRYPTO_VERSION);
        many_a2.push(SUITE_CHACHA20_POLY1305_HKDF_SHA512);
        many_a2.extend_from_slice(&5u16.to_le_bytes());
        many_a2.extend_from_slice(&[0u8; 32]);
        for _ in 0..5 {
            many_a2.push(RECIPIENT_ARGON2ID);
            many_a2.extend_from_slice(&76u16.to_le_bytes());
            many_a2.extend_from_slice(&65_536u32.to_le_bytes());
            many_a2.extend_from_slice(&1u32.to_le_bytes());
            many_a2.extend_from_slice(&1u32.to_le_bytes());
            many_a2.extend_from_slice(&[0u8; 16 + 48]);
        }
        assert!(PqcArchiveCipher::open(&many_a2, &[UnlockCredential::Passphrase(Zeroizing::new("x".into()))]).is_err());
    }
}
