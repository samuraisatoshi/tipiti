// Zero-dependency encryption hook for Tipiti v1 containers (implemented by tipiti-crypto).
pub const FLAG_ENCRYPTED: u16 = 0x0001;
pub const FLAG_NON_NFS: u16 = 0x0002;
pub const MAX_CRYPTO_HEADER_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveFingerprint {
    pub file_len: u64,
    pub header_crc32c: u32,
    pub index_crc32c: u32,
    pub block_count: u32,
    pub entry_count: u32,
    pub encrypted: bool,
}

pub trait ArchiveCipher: Send + Sync {
    fn header_bytes(&self) -> &[u8];
    fn encrypt_block(&self, block_offset: u64, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String>;
    fn decrypt_block(&self, block_offset: u64, aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, String>;
    fn encrypt_index(&self, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String>;
    fn decrypt_index(&self, aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, String>;
    fn encrypt_sidecar(&self, _aad: &[u8], _plaintext: &[u8]) -> Result<Vec<u8>, String> {
        Err("cipher does not support sidecar index encryption".into())
    }
    fn decrypt_sidecar(&self, _aad: &[u8], _ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        Err("cipher does not support sidecar index decryption".into())
    }
}

pub fn build_block_aad(offset: u64, raw_len: u32, transform_id: u8, algo_id: u8) -> [u8; 14] {
    let mut aad = [0u8; 14];
    aad[0..8].copy_from_slice(&offset.to_le_bytes());
    aad[8..12].copy_from_slice(&raw_len.to_le_bytes());
    aad[12] = transform_id;
    aad[13] = algo_id;
    aad
}

pub fn build_index_aad(index_offset: u64, entry_count: u32) -> [u8; 12] {
    let mut aad = [0u8; 12];
    aad[0..8].copy_from_slice(&index_offset.to_le_bytes());
    aad[8..12].copy_from_slice(&entry_count.to_le_bytes());
    aad
}

pub(crate) fn rd_u16(b: &[u8], off: usize) -> Result<u16, String> {
    let s = b.get(off..off + 2).ok_or("truncated u16 field")?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}
pub(crate) fn rd_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let s = b.get(off..off + 4).ok_or("truncated u32 field")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
pub(crate) fn rd_u64(b: &[u8], off: usize) -> Result<u64, String> {
    let s = b.get(off..off + 8).ok_or("truncated u64 field")?;
    Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}
pub(crate) fn rd_i64(b: &[u8], off: usize) -> Result<i64, String> {
    Ok(i64::from_le_bytes(rd_u64(b, off)?.to_le_bytes()))
}
