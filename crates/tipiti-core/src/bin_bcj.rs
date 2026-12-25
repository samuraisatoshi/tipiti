// Binary container detector and reversible ARM64 B/BL/ADRP BCJ slice transform.
const CPU_TYPE_ARM64: u32 = 0x0100_000C;
const CPU_TYPE_ARM64_32: u32 = 0x0200_000C;
const EM_AARCH64: u16 = 183;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BcjSlice {
    pub offset: u32,
    pub len: u32,
    pub base_word: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinFormat {
    MachOArm64,
    MachOOther,
    FatMachO,
    ElfAarch64,
    ElfOther,
    PeCoff,
    StaticArchive,
    Font,
}

impl BinFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::MachOArm64 => "Mach-O 64-bit arm64",
            Self::MachOOther => "Mach-O executable",
            Self::FatMachO => "Fat Mach-O (universal)",
            Self::ElfAarch64 => "ELF aarch64",
            Self::ElfOther => "ELF executable",
            Self::PeCoff => "PE/COFF executable",
            Self::StaticArchive => "ar/rlib static archive",
            Self::Font => "TrueType/OpenType font",
        }
    }

    pub fn is_executable(self) -> bool {
        matches!(
            self,
            Self::MachOArm64 | Self::MachOOther | Self::FatMachO | Self::ElfAarch64 | Self::ElfOther | Self::PeCoff
        )
    }
}

fn rd_u16_le(b: &[u8], off: usize) -> u16 { u16::from_le_bytes([b[off], b[off + 1]]) }
fn rd_u32_le(b: &[u8], off: usize) -> u32 { u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) }
fn rd_u32_be(b: &[u8], off: usize) -> u32 { u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) }
fn rd_u64_be(b: &[u8], off: usize) -> u64 { u64::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3], b[off + 4], b[off + 5], b[off + 6], b[off + 7]]) }

fn is_macho_magic(b: &[u8]) -> bool {
    b.len() >= 4
        && matches!(
            rd_u32_le(b, 0),
            0xFEED_FACF | 0xCF_FA_ED_FE | 0xFEED_FACE | 0xCE_FA_ED_FE
        )
}

/// Detects executable, static-archive, or font container format from file header bytes.
pub fn detect_bin_format(head: &[u8]) -> Option<BinFormat> {
    if head.len() < 16 { return None; }
    let m_le = rd_u32_le(head, 0);
    if m_le == 0xFEED_FACF {
        return Some(if rd_u32_le(head, 4) == CPU_TYPE_ARM64 {
            BinFormat::MachOArm64
        } else {
            BinFormat::MachOOther
        });
    }
    if matches!(m_le, 0xCF_FA_ED_FE | 0xFEED_FACE | 0xCE_FA_ED_FE) {
        return Some(BinFormat::MachOOther);
    }
    let m_be = rd_u32_be(head, 0);
    if m_be == 0xCAFE_BABE || m_be == 0xCAFE_BABF {
        let narch = rd_u32_be(head, 4) as usize;
        if (1..=16).contains(&narch) && head.len() >= 8 + narch.min(1) * 20 {
            let entry_sz = if m_be == 0xCAFE_BABF { 32 } else { 20 };
            if head.len() >= 8 + entry_sz {
                let cputype = rd_u32_be(head, 8);
                if matches!(cputype, 0x0100_0007 | CPU_TYPE_ARM64 | CPU_TYPE_ARM64_32 | 0x0000_0007 | 0x0000_000C) {
                    return Some(BinFormat::FatMachO);
                }
            }
        }
    }
    if head.starts_with(b"\x7FELF") && head.len() >= 20 {
        let is_le = head[5] == 1;
        let e_machine = if is_le { rd_u16_le(head, 18) } else { u16::from_be_bytes([head[18], head[19]]) };
        return Some(if is_le && e_machine == EM_AARCH64 {
            BinFormat::ElfAarch64
        } else {
            BinFormat::ElfOther
        });
    }
    if head.starts_with(b"MZ") && head.len() >= 64 {
        let pe = rd_u32_le(head, 60) as usize;
        if pe <= 1024 && (pe + 4 > head.len() || &head[pe..pe + 4] == b"PE\0\0") {
            return Some(BinFormat::PeCoff);
        }
    }
    if head.starts_with(b"!<arch>\n") { return Some(BinFormat::StaticArchive); }
    if head.starts_with(b"ttcf") || head.starts_with(b"OTTO") || head.starts_with(b"\x00\x01\x00\x00") {
        // Distinguish SFNT fonts (numTables usually 4..=64) from arbitrary zero-prefixed blobs.
        if head.starts_with(b"\x00\x01\x00\x00") {
            let ntables = u16::from_be_bytes([head[4], head[5]]);
            return (4..=64).contains(&ntables).then_some(BinFormat::Font);
        }
        return Some(BinFormat::Font);
    }
    None
}

pub fn is_exec_or_font(head: &[u8]) -> bool {
    detect_bin_format(head).is_some()
}

/// Returns ARM64-only `(offset, len)` byte ranges within a binary file (skips x86_64 slices).
pub fn arm64_ranges_for_file(head: &[u8], file_len: u64) -> Vec<(u64, u64)> {
    let Some(fmt) = detect_bin_format(head) else { return Vec::new(); };
    match fmt {
        BinFormat::MachOArm64 | BinFormat::ElfAarch64 => vec![(0, file_len)],
        BinFormat::FatMachO => {
            let m_be = rd_u32_be(head, 0);
            let is64 = m_be == 0xCAFE_BABF;
            let narch = rd_u32_be(head, 4) as usize;
            let entry_sz = if is64 { 32 } else { 20 };
            if !(1..=16).contains(&narch) || head.len() < 8 + narch * entry_sz {
                return Vec::new();
            }
            let hdr_end = (8 + narch * entry_sz) as u64;
            let mut out = Vec::new();
            for i in 0..narch {
                let p = 8 + i * entry_sz;
                let cpu = rd_u32_be(head, p);
                let (off, sz) = if is64 {
                    (rd_u64_be(head, p + 8), rd_u64_be(head, p + 16))
                } else {
                    (u64::from(rd_u32_be(head, p + 8)), u64::from(rd_u32_be(head, p + 12)))
                };
                if off < hdr_end || sz < 16 || off.checked_add(sz).is_none_or(|e| e > file_len) {
                    return Vec::new();
                }
                if matches!(cpu, CPU_TYPE_ARM64 | CPU_TYPE_ARM64_32) {
                    out.push((off, sz));
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Filters ARM64 ranges against an in-memory block and confirms Fat slice Mach-O headers.
pub fn slices_in_block(file_ranges: &[(u64, u64)], block_start: u64, block_len: usize) -> Vec<BcjSlice> {
    let block_end = block_start + block_len as u64;
    let mut out = Vec::new();
    for &(r_off, r_len) in file_ranges {
        let r_end = r_off + r_len;
        let lo = r_off.max(block_start);
        let hi = r_end.min(block_end);
        if hi <= lo + 16 { continue; }
        let rel_off = (lo - block_start) as u32;
        let len = (hi - lo) as u32;
        let base_word = ((lo - r_off) / 4) as u32;
        out.push(BcjSlice { offset: rel_off, len, base_word });
    }
    out
}

/// Reversible ARM64 B/BL and ADRP PC-relative bijection on one aligned slice.
pub fn arm64_bcj_slice(buf: &mut [u8], base_word: u32, encode: bool) {
    let nw = buf.len() / 4;
    for i in 0..nw {
        let pos = i * 4;
        let mut w = u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]);
        let wi = base_word.wrapping_add(i as u32);
        if (w & 0x7C00_0000) == 0x1400_0000 {
            let imm = w & 0x03FF_FFFF;
            let mapped = if encode { imm.wrapping_add(wi) } else { imm.wrapping_sub(wi) } & 0x03FF_FFFF;
            w = (w & 0xFC00_0000) | mapped;
            buf[pos..pos + 4].copy_from_slice(&w.to_le_bytes());
        } else if (w & 0x9F00_0000) == 0x9000_0000 {
            let immlo = (w >> 29) & 3;
            let immhi = (w >> 5) & 0x7_FFFF;
            let imm = (immhi << 2) | immlo;
            let pg = wi >> 10;
            let mapped = if encode { imm.wrapping_add(pg) } else { imm.wrapping_sub(pg) } & 0x1F_FFFF;
            w = (w & 0x9F00_001F) | ((mapped & 3) << 29) | (((mapped >> 2) & 0x7_FFFF) << 5);
            buf[pos..pos + 4].copy_from_slice(&w.to_le_bytes());
        }
    }
}

pub fn apply_bcj_slices(buf: &mut [u8], slices: &[BcjSlice], encode: bool) -> bool {
    let mut applied = false;
    for s in slices {
        let start = s.offset as usize;
        let end = start.saturating_add(s.len as usize);
        if end <= buf.len() && s.len >= 16 {
            arm64_bcj_slice(&mut buf[start..end], s.base_word, encode);
            applied = true;
        }
    }
    applied
}

/// Returns ARM64 slices for a standalone block, verifying Fat Mach-O slice magic when present.
pub fn local_arm64_slices(data: &[u8]) -> Vec<BcjSlice> {
    let ranges = arm64_ranges_for_file(data, data.len() as u64);
    let slices = slices_in_block(&ranges, 0, data.len());
    if detect_bin_format(data) == Some(BinFormat::FatMachO) {
        return slices
            .into_iter()
            .filter(|s| {
                let st = s.offset as usize;
                st + 4 <= data.len() && is_macho_magic(&data[st..st + 4])
            })
            .collect();
    }
    slices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm64_bcj_is_exact_bijection_across_chunks() {
        let mut src = Vec::with_capacity(4096);
        for i in 0..1024u32 {
            let w = match i % 5 {
                0 => 0x9400_0100u32.wrapping_sub(i),
                1 => 0x1400_0080u32.wrapping_add(i),
                2 => 0x9000_0020u32 | ((i & 3) << 29),
                _ => 0xD503_201Fu32 ^ (i * 17),
            };
            src.extend_from_slice(&w.to_le_bytes());
        }
        let mut whole = src.clone();
        arm64_bcj_slice(&mut whole, 0, true);
        let mut c0 = src[..2048].to_vec();
        let mut c1 = src[2048..].to_vec();
        arm64_bcj_slice(&mut c0, 0, true);
        arm64_bcj_slice(&mut c1, 512, true);
        assert_eq!(&whole[..2048], &c0[..]);
        assert_eq!(&whole[2048..], &c1[..]);
        arm64_bcj_slice(&mut c0, 0, false);
        arm64_bcj_slice(&mut c1, 512, false);
        assert_eq!(c0, src[..2048]);
        assert_eq!(c1, src[2048..]);
    }

    #[test]
    fn fat_macho_selects_only_arm64_slice() {
        let mut fat = vec![0u8; 4096];
        fat[0..4].copy_from_slice(&0xCAFE_BABEu32.to_be_bytes());
        fat[4..8].copy_from_slice(&2u32.to_be_bytes());
        // Entry 0: x86_64 at 1024, size 1024
        fat[8..12].copy_from_slice(&0x0100_0007u32.to_be_bytes());
        fat[16..20].copy_from_slice(&1024u32.to_be_bytes());
        fat[20..24].copy_from_slice(&1024u32.to_be_bytes());
        // Entry 1: arm64 at 2048, size 2048
        fat[28..32].copy_from_slice(&CPU_TYPE_ARM64.to_be_bytes());
        fat[36..40].copy_from_slice(&2048u32.to_be_bytes());
        fat[40..44].copy_from_slice(&2048u32.to_be_bytes());
        fat[1024..1028].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
        fat[2048..2052].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
        let slices = local_arm64_slices(&fat);
        assert_eq!(slices, vec![BcjSlice { offset: 2048, len: 2048, base_word: 0 }]);
    }
}
