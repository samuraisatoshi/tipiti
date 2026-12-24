// Pure Rust CRC32C (Castagnoli) and XXH64 checksums with zero external crates.
use std::sync::OnceLock;

const CRC32C_POLY: u32 = 0x82F6_3B78;

const XXH64_P1: u64 = 0x9E37_79B1_85EB_CA87;
const XXH64_P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const XXH64_P3: u64 = 0x1656_67B1_9E37_79F9;
const XXH64_P4: u64 = 0x85EB_CA77_C2B2_AE63;
const XXH64_P5: u64 = 0x27D4_EB2F_1656_67C5;

fn crc32c_table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if (c & 1) != 0 { (c >> 1) ^ CRC32C_POLY } else { c >> 1 };
            }
            *slot = c;
        }
        t
    })
}

pub fn crc32c(data: &[u8]) -> u32 {
    let t = crc32c_table();
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = t[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

#[inline(always)]
fn read_u64_le(data: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(data[off..off + 8].try_into().unwrap())
}

#[inline(always)]
fn read_u32_le(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(data[off..off + 4].try_into().unwrap())
}

#[inline(always)]
fn xxh64_round(mut acc: u64, input: u64) -> u64 {
    acc = acc.wrapping_add(input.wrapping_mul(XXH64_P2));
    acc = acc.rotate_left(31);
    acc.wrapping_mul(XXH64_P1)
}

#[inline(always)]
fn xxh64_merge_round(mut acc: u64, val: u64) -> u64 {
    let v = xxh64_round(0, val);
    acc ^= v;
    acc.wrapping_mul(XXH64_P1).wrapping_add(XXH64_P4)
}

pub fn xxh64(data: &[u8], seed: u64) -> u64 {
    let len = data.len();
    let mut i = 0usize;
    let mut h: u64;

    if len >= 32 {
        let mut v1 = seed.wrapping_add(XXH64_P1).wrapping_add(XXH64_P2);
        let mut v2 = seed.wrapping_add(XXH64_P2);
        let mut v3 = seed;
        let mut v4 = seed.wrapping_sub(XXH64_P1);
        while i + 32 <= len {
            v1 = xxh64_round(v1, read_u64_le(data, i));
            v2 = xxh64_round(v2, read_u64_le(data, i + 8));
            v3 = xxh64_round(v3, read_u64_le(data, i + 16));
            v4 = xxh64_round(v4, read_u64_le(data, i + 24));
            i += 32;
        }
        h = v1.rotate_left(1)
            .wrapping_add(v2.rotate_left(7))
            .wrapping_add(v3.rotate_left(12))
            .wrapping_add(v4.rotate_left(18));
        h = xxh64_merge_round(h, v1);
        h = xxh64_merge_round(h, v2);
        h = xxh64_merge_round(h, v3);
        h = xxh64_merge_round(h, v4);
    } else {
        h = seed.wrapping_add(XXH64_P5);
    }

    h = h.wrapping_add(len as u64);

    while i + 8 <= len {
        let k1 = xxh64_round(0, read_u64_le(data, i));
        h ^= k1;
        h = h.rotate_left(27).wrapping_mul(XXH64_P1).wrapping_add(XXH64_P4);
        i += 8;
    }
    if i + 4 <= len {
        h ^= (read_u32_le(data, i) as u64).wrapping_mul(XXH64_P1);
        h = h.rotate_left(23).wrapping_mul(XXH64_P2).wrapping_add(XXH64_P3);
        i += 4;
    }
    while i < len {
        h ^= (data[i] as u64).wrapping_mul(XXH64_P5);
        h = h.rotate_left(11).wrapping_mul(XXH64_P1);
        i += 1;
    }

    h ^= h >> 33;
    h = h.wrapping_mul(XXH64_P2);
    h ^= h >> 29;
    h = h.wrapping_mul(XXH64_P3);
    h ^= h >> 32;
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crc32c_standard_vector() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(crc32c(b""), 0x0000_0000);
    }

    #[test]
    fn test_xxh64_standard_vectors() {
        assert_eq!(xxh64(b"", 0), 0xEF46_DB37_51D8_E999);
        assert_eq!(xxh64(b"Nobody inspects the spammish repetition", 0), 0xFBCE_A83C_8A37_8BF1);
    }
}
