// Cache-line split-block Bloom filter (256-bit blocks, pure-std XXH64 double hashing).
use crate::checksum::xxh64;

const SEED_A: u64 = 0;
const SEED_B: u64 = 0x9E37_79B9_7F4A_7C15;
const MIN_BLOCKS: usize = 2;
const MAX_BLOCKS: usize = 8192;
const WORDS_PER_BLOCK: usize = 8;
pub const BYTES_PER_BLOCK: usize = WORDS_PER_BLOCK * 4;
pub const MAX_BLOOM_BYTES: usize = MAX_BLOCKS * BYTES_PER_BLOCK;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitBlockBloom {
    bytes: Vec<u8>,
    block_count: usize,
}

impl SplitBlockBloom {
    /// Creates a Bloom filter sized for ~1% false positives within strict bounds.
    pub fn new(expected_items: usize) -> Self {
        let blocks = (expected_items.saturating_mul(10) / 256).clamp(MIN_BLOCKS, MAX_BLOCKS);
        Self { bytes: vec![0u8; blocks * BYTES_PER_BLOCK], block_count: blocks }
    }

    /// Creates a saturated all-ones filter (zero false negatives on extreme-cardinality blocks).
    pub fn new_allow_all() -> Self {
        Self { bytes: vec![0xFFu8; MIN_BLOCKS * BYTES_PER_BLOCK], block_count: MIN_BLOCKS }
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.is_empty() || bytes.len() > MAX_BLOOM_BYTES || !bytes.len().is_multiple_of(BYTES_PER_BLOCK) {
            return Err("invalid split-block Bloom filter size".into());
        }
        let block_count = bytes.len() / BYTES_PER_BLOCK;
        Ok(Self { bytes, block_count })
    }

    pub fn as_bytes(&self) -> &[u8] { &self.bytes }
    pub fn len_bytes(&self) -> usize { self.bytes.len() }

    fn hash_pair(token: &[u8], block_count: usize) -> (usize, u64) {
        let h1 = xxh64(token, SEED_A);
        let h2 = xxh64(token, SEED_B) | 1;
        let blk = ((h1 >> 32) as usize) % block_count;
        let salt = (h1 & 0xFFFF_FFFF) | (h2 << 32);
        (blk, salt)
    }

    fn bit_masks(salt: u64) -> [u32; WORDS_PER_BLOCK] {
        // Apache Parquet Split-Block Bloom Filter salts (8 odd 32-bit constants).
        const SALTS: [u32; WORDS_PER_BLOCK] = [
            0x47b6137b, 0x44974d91, 0x8824ad5b, 0xa2b7289d,
            0x705495c7, 0x2df1424b, 0x9efc4947, 0x5c6bfb31,
        ];
        let mut masks = [0u32; WORDS_PER_BLOCK];
        let base = (salt as u32).wrapping_add((salt >> 32) as u32);
        for (i, &c) in SALTS.iter().enumerate() {
            let bit = (base.wrapping_mul(c) >> 27) & 31;
            masks[i] = 1u32 << bit;
        }
        masks
    }

    pub fn insert(&mut self, token: &[u8]) {
        if self.block_count == 0 { return; }
        let (blk, salt) = Self::hash_pair(token, self.block_count);
        let masks = Self::bit_masks(salt);
        let base = blk * BYTES_PER_BLOCK;
        for (i, mask) in masks.iter().enumerate() {
            let off = base + i * 4;
            let mut w = u32::from_le_bytes([
                self.bytes[off], self.bytes[off + 1], self.bytes[off + 2], self.bytes[off + 3],
            ]);
            w |= mask;
            self.bytes[off..off + 4].copy_from_slice(&w.to_le_bytes());
        }
    }

    pub fn may_contain(&self, token: &[u8]) -> bool {
        if self.block_count == 0 { return true; }
        let (blk, salt) = Self::hash_pair(token, self.block_count);
        let masks = Self::bit_masks(salt);
        let base = blk * BYTES_PER_BLOCK;
        for (i, mask) in masks.iter().enumerate() {
            let off = base + i * 4;
            let w = u32::from_le_bytes([
                self.bytes[off], self.bytes[off + 1], self.bytes[off + 2], self.bytes[off + 3],
            ]);
            if (w & mask) == 0 { return false; }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bloom_zero_false_negatives_and_low_fpr() {
        let n = 5_000usize;
        let mut bf = SplitBlockBloom::new(n);
        for i in 0..n {
            bf.insert(format!("trace-{i:08x}-req").as_bytes());
        }
        for i in 0..n {
            assert!(bf.may_contain(format!("trace-{i:08x}-req").as_bytes()));
        }
        let mut fp = 0usize;
        let probes = 5_000usize;
        for i in 0..probes {
            if bf.may_contain(format!("absent-{i:08x}-xyz").as_bytes()) { fp += 1; }
        }
        let fpr = fp as f64 / probes as f64;
        assert!(fpr < 0.03, "unexpectedly high FPR: {fpr:.4}");
        let round = SplitBlockBloom::from_bytes(bf.as_bytes().to_vec()).unwrap();
        assert_eq!(round, bf);
    }

    #[test]
    fn bloom_rejects_malformed_lengths() {
        assert!(SplitBlockBloom::from_bytes(vec![]).is_err());
        assert!(SplitBlockBloom::from_bytes(vec![0u8; 31]).is_err());
        assert!(SplitBlockBloom::from_bytes(vec![0u8; MAX_BLOOM_BYTES + 32]).is_err());
    }
}

