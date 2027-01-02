# Tipiti v1 Binary Container Format Specification (`TPTI\x00\x01`)

**Status:** Stable (`FORMAT_VERSION = 1`, synced with Tipiti `v1.8.0`)  
**Magic Pair:** Header `TPTI\x00\x01` (`54 50 54 49 00 01`) · Footer `ITPT` (`49 54 50 54`)  
**Legacy Read Compatibility:** `.tarl` v1 (`TARL\x00\x01` / `LRAT`) and POSIX `ustar`  
**Byte Order:** Little-endian for all multi-byte integer fields

---

## 1. Design Goals & Container Layout

Tipiti v1 is an indexed, random-access compression container designed for both lossless archival and direct read-only virtual mounting (`tipiti mount` over loopback NFSv3). A valid archive consists of four contiguous sections:

```text
+-------------------------------------------------------------------+
| 1. File Header (64 bytes, magic "TPTI\x00\x01", header CRC32C)     |
+-------------------------------------------------------------------+
| 2. Data Block Stream (variable)                                   |
|    [ 20-byte Block Header | payload (block_comp_len bytes) ] ...  |
+-------------------------------------------------------------------+
| 3. Central Index Table (variable, covered by index CRC32C)        |
|    [ block_count:u32 | BlockRecord[N] | EntryRecord[M] |          |
|      path_pool_len:u32 | UTF-8 path_pool bytes ]                  |
+-------------------------------------------------------------------+
| 4. File Footer (32 bytes, index offset/size/CRC32C, magic "ITPT") |
+-------------------------------------------------------------------+
```

**Random-access property:** Readers seek directly to `file_size - 32`, validate the footer magic and `index_crc32c`, and resolve any entry's contiguous block slice in O(1) without scanning unrelated blocks. This enables fast `list`, single-entry `extract`, and concurrent `pread`-backed streaming in `tipiti mount`.

---

## 2. File Header (64 bytes)

| Offset | Size | Type | Field | Description |
| ---: | ---: | :--- | :--- | :--- |
| `0` | `6` | `[u8; 6]` | `magic` | ASCII `TPTI\x00\x01` (`54 50 54 49 00 01`); legacy read-compat: `TARL\x00\x01` |
| `6` | `2` | `u16` | `flags` | Feature bitmask: `0x0000` (plaintext), `0x0001` (`FLAG_ENCRYPTED` — PQC hybrid `TPQE v1`, Section 8), `0x0002` (`FLAG_NON_NFS` — closed `--profile ultra` archive; `tipiti mount` must refuse it) |
| `8` | `1` | `u8` | `block_size_log2` | Nominal default block size is `2^N` bytes (written as `20` = `1 MiB` = `DEFAULT_BLOCK_SIZE`); domain-segmented blocks (e.g., video GOPs, image strips, and `4 MiB` line-aligned `StructuredNdjson` blocks clamped to `page_size`) record their exact `raw_len` individually |
| `9` | `1` | `u8` | `algo_id` | Default archive backend (`1` = `ALGO_ZSTD`) |
| `10` | `2` | `[u8; 2]` | `reserved0` | Must be zero |
| `12` | `8` | `u64` | `created_unix_ns` | Archive creation timestamp in Unix nanoseconds |
| `20` | `4` | `u32` | `header_crc32c` | CRC32C (Castagnoli) over header bytes `0..20` |
| `24` | `40` | `[u8; 40]` | `reserved1` | When `FLAG_ENCRYPTED` is set, bytes `24..28` store `crypto_hdr_len: u32 LE` (`1..=1048576`) and bytes `28..64` are zero; otherwise all 40 bytes are zero |

---

## 3. Data Block Stream

Each stored block is prefixed by a 20-byte block header immediately followed by `block_comp_len` payload bytes:

| Offset | Size | Type | Field | Description |
| ---: | ---: | :--- | :--- | :--- |
| `0` | `4` | `u32` | `block_raw_len` | Uncompressed payload size in bytes (strictly `< 4 GiB`) |
| `4` | `4` | `u32` | `block_comp_len` | Stored payload size in bytes |
| `8` | `8` | `u64` | `block_xxh64` | XXH64 (`seed = 0`) over the stored `payload` bytes |
| `16` | `1` | `u8` | `transform_id` | Reversible domain pre-transform or codec envelope ID |
| `17` | `1` | `u8` | `algo_id` | Block backend algorithm ID |
| `18` | `2` | `u16` | `flags` | Reserved block flags (must be zero) |
| `20` | `N` | `[u8; N]` | `payload` | Stored bytes (`N == block_comp_len`) |

> **Note:** `BlockRecord.offset` in the Central Index points directly to the start of `payload` (`block_header_offset + 20`), allowing readers to issue a single positional `pread` per block with zero extra framing I/O.

### 3.1 `algo_id` Registry

| `algo_id` | Constant | Description |
| ---: | :--- | :--- |
| `0` | `ALGO_STORE` | Verbatim raw bytes (`block_comp_len == block_raw_len`, `transform_id == 0`) |
| `1` | `ALGO_ZSTD` | `libzstd` frame: raw bytes when `transform_id == 0`, or `stage_len: u32 LE` + `zstd(stage)` when `transform_id == 3` |
| `2` | `ALGO_MULTIPLANE` | Self-describing lossless domain envelope dispatched by `transform_id` |
| `3` | `ALGO_LOSSY` | Opt-in perceptual lossy media envelope; **restricted exclusively** to media transforms `14`, `15`, and `16` (non-media files are never lossy) |
| `4` | `ALGO_LF_WT_BWT` | Non-NFS `--profile ultra` pure-Rust co-occurrence Wavelet Tree BWT with progressive LF induction and gap geometry (`transform_id` `0` or `18`) |
| `5` | `ALGO_VOL3D_NLMS` | Pure-Rust 2D/3D raster 6-tap Sign-NLMS + 125-state gradient bias codec (`V3N1`, `transform_id == 0`) |
| `6` | `ALGO_EC_DAG_REPAIR` | Non-NFS `--profile ultra` stratified canonical DAG RePair grammar + $\pi_{\text{fwd}}$ token `LF-WT-BWT` (`EDR1`, `transform_id` `0` or `18`) |
| `7` | `ALGO_CM_NEURAL` | Non-NFS `--profile ultra` integer Context Mixer + online hashed LM (`CM4\0` 24 experts in v1.13; `CM5\0` 28 in v1.14; `CM6\0` 33 Q12 in v1.15; `CM7\0` 33 experts + `Q20-EF` 17b LM in v1.16; `CM8\0` `Q20-EF` 19b LM + `BH22` primary tables in v1.17, `transform_id` `0` or `18`) |
| `8` | `ALGO_PIC16_CM` | Non-NFS `--profile ultra` pure-integer 16-bit 2D/3D medical/raster codec (`PC16`; `MT16` 2D `NL-PGDL` in v1.16; `MRX3` 2D shifted exact bit-depth & `MRX4` 3D structured `is_zero/sign/unary/mantissa` + 24-tap NLMS + 256K CM12 in v1.17, `transform_id == 0`) |

All other `algo_id` values (`9..=255`) are reserved; readers must return an error on unsupported values.

### 3.2 `transform_id` Registry

| `transform_id` | Constant | Allowed `algo_id` | Envelope / Format Summary |
| ---: | :--- | :--- | :--- |
| `0` | `TRANSFORM_NONE` | `0`, `1` | Generic fallback or `STORE` bypass |
| `3` | `TRANSFORM_ONTOLOGY_COLUMNAR` | `1` | NDJSON schema-factored columnar encoding; payload is `stage_len: u32 LE` followed by `zstd(stage)` |
| `4` | `TRANSFORM_RAW16_MEDIA` | `2` | `ENVELOPE_VER = 1` — 16-bit RAW imagery (`RGB16`/`Bayer16`/`Gray16` LE/BE): `i32` reversible `YCoCg-R`/`Haar-G` lifting, hybrid 4-tap/MED prediction, per-plane MDL between `k`-split+`zstd` and `Tile64` Golomb-Rice |
| `7` | `TRANSFORM_TENSOR_AUTO` | `2` | `ENVELOPE_VER = 1` — Self-describing AI tensors (`GGUF v2/v3`, `Safetensors`, `.npy`): 12-byte header + 9-byte per-plane table (`[codec: 0=STORE / 1=ZSTD, raw_len:u32, comp_len:u32]`) + plane payloads + verbatim tail; `7.85 bpb` per-plane entropy bypass |
| `8` | `TRANSFORM_LOG_TEMPLATE_COL` | `2` | `FORMAT_VER = 1` — Plain-text cloud logs: template extraction (`0x01` sentinel, `N`/`P`/`I` typed slots), `i128` DoD ZigZag varints, 4-plane IPv4 octets |
| `9` | `TRANSFORM_STRUCT_AUTO` | `2` | `FORMAT_VER = 1` — Fixed-stride binary structs (`4..=96 B` stride via 32 KiB entropy probe): per-field modular deltas (`u64`/`u32`/`u16`), `byte_planes`, or `store` |
| `10` | `TRANSFORM_TEXT_TEMPLATE_V2` | `2` | `FORMAT_VER = 1` — Generalized structured text logs: 16 global typed streams (UUIDv4, hex IDs, quoted enums, IPv4, DoD ZigZag integers) |
| `11` | `TRANSFORM_PCM_AUDIO` | `2` | `FORMAT_VER = 1` (fast `fast`/`balanced`: reversible `Mid/Side`, fixed LPC `k=1..3`, byte-plane MDL) and `FORMAT_VER = 2` (`max-stream`/`archival`, `level >= 10`: `32`-sample mini-frame + `4096`-sample frames, `L/R`/`L/S`/`S/R`/`M/S` per frame, fixed `0..=4` or integer LPC `1..=12`, partitioned Rice, per-group MDL vs v1; inspired by IETF CELLAR RFC 9639) |
| `12` | `TRANSFORM_VIDEO_AVI` | `2` | Magic `VID1` — Byte-exact RIFF/AVI (`I420` + optional PCM) GOP-segmented demux/remux; encodes with `v1.6` V6 (`TAG_V6_INTRA=7`, `TAG_V6_INTER=8`) and retains legacy H5 decode compatibility |
| `13` | `TRANSFORM_BIN_HOMOLOGY` | `2` | Flags `FLAG_BCJ_ZSTD=0x01`, `FLAG_HAS_SLICES=0x02` — Slice-aware ARM64 BCJ (`Mach-O`, `Fat Mach-O`, `ELF aarch64`) + 4-stream columnar byte homology (`tokens \| snp_gaps \| snp_muts \| literals`) |
| `14` | `TRANSFORM_VIDEO_MEDIA` | `2`, `3` | Magic `VID2`, 26-byte header + 9-byte MDL chunks (`[flag, raw_len:u32, comp_len:u32]`) — Unified AVI/Y4M/MOV/MKV GOP codec (`v1.6` SIMD/slice-parallel V6 lossless, legacy H5 decode, opt-in HEVC-T8 DCT lossy) |
| `15` | `TRANSFORM_IMAGE_MEDIA` | `2`, `3` | Magic `IMG2`, `ENVELOPE_VER = 1`, 28-byte header, flags `LOSSY=1`/`ALPHA=2`/`F32_LL=4`/`TOP_DOWN=8` — Unified PNM/BMP/TGA/TIFF/DNG/DPX/OpenEXR/RAW strip codec (alpha and `float32` remain bit-exact) |
| `16` | `TRANSFORM_AUDIO_MEDIA` | `2`, `3` | Magic `AUD2`, `ENVELOPE_VER = 1`, 20-byte header, flags `LOSSY=1`/`F32_LL=2` — Unified WAV/RF64/AIFF/AIFC/CAF 1–8 ch audio codec (lossless LPC/float or opt-in MDCT-1024 lossy) |
| `17` | `TRANSFORM_NDJSON_V2` | `2` | Magic `TJ2\x01`, 10-byte header + 9-byte per-stream MDL table (`10` or `11` streams) — Zero-DOM byte-exact nested NDJSON codec with inline keys, dynamic row templates, deduplicated binary hex (`16`/`20`/`32` B), and optional schema-agnostic line clustering (`perm`) |
| `18` | `TRANSFORM_ULTRA_PP` | `1`, `4`, `6`, `7` | Ultra reversible preprocessor envelope: `[pp_tag:u8 \| stage_len:u32 LE \| codec_payload]` (`pp_tag`: `1=x86_bcj`, `2=img2d`, `3=struct_v2`, `4=wrt_lite`, `5=fmt1`, `6=wrt3`, `7=fmt2_int`, `8=tgr1`, `9=slq2`, `10=goc2`, `11=sgm1`, `12=pil2`, `13=tgr2` `TGR2/GF2`) |

IDs `1`, `2`, `5`, `6`, and `19..=255` are unassigned/reserved. Conformant readers must return an error on any unrecognized `transform_id` or `algo_id`.

### 3.3 Zero-Byte Block Deduplication

Tipiti performs cross-file and intra-file block deduplication using a 128-bit key computed over the uncompressed block bytes:

```text
DedupKey = (h1: xxh64(raw, 0), h2: xxh64(raw, 0x9E37_79B9_7F4A_7C15), raw_len: u32)
```

Multiple `BlockRecord` entries in the Central Index may point to the same `(offset, comp_len, xxh64, transform_id, algo_id)` payload slice in Section 2 without writing duplicate bytes.

### 3.4 Routing, Entropy Bypass & Zero-Regret MDL Invariants

1. **Magic-byte classification (`router.rs`):** Detects pre-compressed formats (`PNG`, `JPEG`, `WEBP`, `ZIP`, `GZIP`, `XZ`, `ZSTD`, `LZ4`, `MP4 ftyp`), video (`AVI`, `Y4M`, `MOV`, `MKV`), audio (`WAV`, `RF64`, `AIFF`/`AIFC`, `CAF`), imagery (`PNM`, `BMP`, `TGA`, `TIFF`, `DNG`, `DPX`, `OpenEXR`), `NDJSON`, cloud logs, text/code, and binary payloads.
2. **Entropy bypass:** 4 KiB Shannon entropy probe routes incompressible generic inputs above `7.75 bits/byte` (`ENTROPY_STORE_THRESHOLD`) straight to `ALGO_STORE`. Binary blocks and individual tensor planes bypass compression above `7.85 bits/byte` (`PLANE_ENTROPY_STORE_THRESHOLD`).
3. **Zero-Regret MDL gate:** For all lossless paths, the writer compares candidate encoded payload size against `raw_len` (and against raw `zstd`). If no candidate shrinks the block, the writer emits `ALGO_STORE` with `transform_id = 0` and `block_comp_len == block_raw_len`.

---

## 4. Central Index Table

The Central Index immediately follows the final data block payload at byte offset `index_offset` and has total length `index_size` bytes. All five segments are packed contiguously:

1. `block_count: u32` (4 bytes)
2. `blocks: [BlockRecord; block_count]` (28 bytes each)
3. `entries: [EntryRecord; entry_count]` (48 bytes each; `entry_count` is read from the Footer)
4. `path_pool_len: u32` (4 bytes)
5. `path_pool: [u8; path_pool_len]` (packed UTF-8 path bytes, no NUL terminators)

### 4.1 `BlockRecord` (28 bytes)

| Offset | Size | Type | Field | Description |
| ---: | ---: | :--- | :--- | :--- |
| `0` | `8` | `u64` | `offset` | Absolute file offset to payload start (`block_header_offset + 20`) |
| `8` | `4` | `u32` | `raw_len` | Uncompressed block size in bytes |
| `12` | `4` | `u32` | `comp_len` | Stored payload size in bytes |
| `16` | `8` | `u64` | `xxh64` | XXH64 (`seed = 0`) of stored payload bytes |
| `24` | `1` | `u8` | `transform_id` | Block transform identifier |
| `25` | `1` | `u8` | `algo_id` | Block algorithm identifier |
| `26` | `2` | `u16` | `reserved` | Must be zero |

### 4.2 `EntryRecord` (48 bytes)

| Offset | Size | Type | Field | Description |
| ---: | ---: | :--- | :--- | :--- |
| `0` | `4` | `u32` | `path_offset` | Byte offset into `path_pool` |
| `4` | `4` | `u32` | `path_len` | Byte length in `path_pool` |
| `8` | `4` | `u32` | `mode` | POSIX permission mode bits |
| `12` | `8` | `i64` | `mtime_ns` | Modification timestamp in Unix nanoseconds |
| `20` | `8` | `u64` | `raw_size` | Total uncompressed entry size in bytes |
| `28` | `8` | `u64` | `content_xxh64` | XXH64 (`seed = 0`) over the full decoded entry byte stream |
| `36` | `4` | `u32` | `first_block_idx` | Starting index into `blocks[]` |
| `40` | `4` | `u32` | `block_count` | Number of contiguous `BlockRecord`s belonging to this entry |
| `44` | `1` | `u8` | `transform_id` | Representative first-block `transform_id` (display hint for `list`) |
| `45` | `1` | `u8` | `algo_id` | Representative first-block `algo_id` (display hint for `list`) |
| `46` | `2` | `u16` | `reserved` | Must be zero |

---

## 5. File Footer (32 bytes)

The File Footer occupies the final 32 bytes of the archive (`[file_size - 32 .. file_size]`):

| Offset | Size | Type | Field | Description |
| ---: | ---: | :--- | :--- | :--- |
| `0` | `8` | `u64` | `index_offset` | Byte offset of Section 3 from start of file |
| `8` | `8` | `u64` | `index_size` | Total byte length of Section 3 |
| `16` | `4` | `u32` | `entry_count` | Number of `EntryRecord`s in Section 3 |
| `20` | `4` | `u32` | `index_crc32c` | CRC32C over bytes `[index_offset .. index_offset + index_size]` |
| `24` | `2` | `u16` | `version` | Container format version (`1`) |
| `26` | `2` | `u16` | `flags` | Reserved footer flags (currently `0`) |
| `28` | `4` | `[u8; 4]` | `magic` | ASCII `ITPT` (`49 54 50 54`); legacy read-compat: `LRAT` |

### 5.1 Mandatory Open Validation Rules

When opening an archive, readers must validate:
1. `total_file_size >= 96` (`HEADER_SIZE + FOOTER_SIZE`).
2. Header magic and footer magic form a valid matching pair:
   - `TPTI\x00\x01` ↔ `ITPT` (Tipiti v1), or
   - `TARL\x00\x01` ↔ `LRAT` (legacy `.tarl` v1).
3. `crc32c(header[0..20]) == header_crc32c`.
4. `version == 1`.
5. `index_offset + index_size + 32 == total_file_size` (using checked arithmetic to prevent overflow).
6. `crc32c(index[0..index_size]) == index_crc32c`.
7. Every entry path passes UTF-8 decoding and path sanitization (Section 7).

---

## 6. Checksums & Integrity Verification

### 6.1 CRC32C (Castagnoli)
- Reflected polynomial: `0x82F6_3B78`
- Initial value: `0xFFFF_FFFF`
- Final XOR: `0xFFFF_FFFF`
- Reference vectors:
  - `crc32c(b"") == 0x0000_0000`
  - `crc32c(b"123456789") == 0xE306_9283`

### 6.2 XXH64
- Standard 64-bit xxHash (`seed = 0`)
- Reference vectors:
  - `xxh64(b"", 0) == 0xEF46_DB37_51D8_E999`
  - `xxh64(b"Nobody inspects the spammish repetition", 0) == 0xFBCE_A83C_8A37_8BF1`

### 6.3 Two-Level Integrity Model
1. **Per-block (`block_xxh64`):** Verified over the compressed/stored payload bytes before decoding.
2. **Per-entry (`content_xxh64`):** Verified incrementally across the reconstructed uncompressed byte stream when extracting or verifying an entry (for opt-in `ALGO_LOSSY` media entries, this matches the deterministic decoded reconstruction produced during encoding).

---

## 7. Security, Path Sanitization & Reader Conformance

- **Path traversal rejection (`validate_entry_path`):** Readers and writers must reject empty paths, NUL bytes (`\0`), leading `/` or `\`, Windows drive prefixes (e.g., `C:`), and any `..` (`ParentDir`), root, or prefix path component.
- **Anti-zip-bomb guard (`--max-output`):** Streaming extraction enforces a strict remaining byte budget across both declared `block_raw_len` and actual decoded output size, aborting safely if exceeded.
- **Untrusted metadata bounds:** Conformant readers processing untrusted archives must validate `index_size`, `block_count`, `entry_count`, `path_pool_len`, block `offset`, `comp_len`, and `raw_len` against the actual file length and maximum allocation ceilings *before* allocating heap buffers, returning structured errors without panicking.

---

## 8. Post-Quantum Hybrid Encryption (`FLAG_ENCRYPTED = 0x0001`, `TPQE v1`)

When `hdr.flags & 0x0001 != 0`, Tipiti applies **Compress-then-Encrypt** using the isolated `tipiti-crypto` crate (keeping `tipiti-core` free of external dependencies via the `ArchiveCipher` trait):

1. **Crypto Envelope (`TPQE v1`, immediately after the 64-byte File Header):**
   - Bytes `0..4`: ASCII `TPQE`
   - Byte `4`: `version = 1`
   - Byte `5`: `suite = 1` (`ChaCha20-Poly1305` AEAD + `HKDF-SHA512`)
   - Bytes `6..8`: `recipient_count: u16 LE` (`1..=64`)
   - Bytes `8..40`: `file_salt` (32 random bytes)
   - Followed by `recipient_count` slots (`[kind: u8, body_len: u16 LE, body]`):
     - `kind = 1` (`RECIPIENT_HYBRID_PQC`, 1,656 B): `fingerprint (8 B) || epk_x25519 (32 B) || ct_mlkem1024 (1,568 B) || wrapped_dek (48 B)`. Combines **NIST FIPS 203 `ML-KEM-1024`** + **`X25519`** via `HKDF-SHA512`.
     - `kind = 2` (`RECIPIENT_ARGON2ID`, 76 B): `m_cost_kib: u32 LE || t_cost: u32 LE || p_cost: u32 LE || salt (16 B) || wrapped_dek (48 B)`. Defaults: `64 MiB`, `t=3`, `p=4` (reader caps `m_cost <= 512 MiB`, `t/p <= 16`).
2. **Per-block AEAD & zero metadata leakage:**
   - Keys and nonce prefixes derive from `HKDF-SHA512(file_salt, DEK)` bound to `SHA-256(TPQE_envelope)`.
   - Each block uses a unique 12-byte nonce (`block_nonce_prefix[4] || payload_offset_be[8]`) and AAD (`payload_offset LE || raw_len LE || transform_id || algo_id`).
   - On disk, encrypted 20-byte block headers zero `raw_len`, `xxh64`, `transform_id`, and `algo_id`, storing only `comp_len`.
   - Default deduplication is automatically disabled when encryption is enabled unless `--dedup` is passed explicitly.
3. **Encrypted Central Index:**
   - The full Central Index (entry paths, sizes, timestamps, block records, plaintext `xxh64` tags) is encrypted with a separate `index_key`, `index_nonce`, and AAD (`index_offset LE || entry_count LE`).
   - Readers without a matching `--identity` / `TIPITI_IDENTITY` or `--passphrase-file` / `TIPITI_PASSPHRASE` cannot run `list`, `verify`, `extract`, or `mount`.
4. **Zero-extraction `tipiti mount`:**
   - Authenticated random-access `pread` decrypts only the requested block(s) in RAM via `VirtualFs::open_with_reader`; plaintext is never written to disk.

---

## 9. Versioning & Legacy Compatibility

- **Format evolution (`FORMAT_VERSION = 1`):** New codecs and improvements are introduced via new `transform_id` assignments or versioned inner envelope tags (e.g., `VID1`/`VID2` carrying both `v1.6` V6 tags and legacy H5 decoders) without breaking the outer 64/20/28/48/32-byte v1 container layout.
- **Legacy `.tarl` v1:** Archives carrying `TARL\x00\x01` / `LRAT` use the identical binary layout and are read transparently by `ArchiveReader::open`.
- **POSIX `ustar` detection:** `is_ustar_archive` checks bytes `257..263` for ASCII `ustar\0` or `ustar ` to support listing and converting standard `.tar` archives.

---

## 10. Reference Implementation

The canonical Rust reference implementation lives in `crates/tipiti-core/src/` (and `crates/tipiti-crypto/src/`):

- [`format.rs`](../crates/tipiti-core/src/format.rs) — container constants, `ArchiveWriter`, `ArchiveReader`, index serialization/parsing
- [`format_crypto.rs`](../crates/tipiti-core/src/format_crypto.rs) — zero-dependency `ArchiveCipher` trait, `FLAG_ENCRYPTED`, AAD builders
- [`envelope.rs`](../crates/tipiti-crypto/src/envelope.rs) — `TPQE v1` envelope (`ML-KEM-1024` + `X25519` + `Argon2id` + `ChaCha20-Poly1305`)
- [`keys.rs`](../crates/tipiti-crypto/src/keys.rs) — hybrid key generation, `tipiti1pub:` encoding, `0600` keyfile persistence
- [`block_codec.rs`](../crates/tipiti-core/src/block_codec.rs) — `encode_*_framed`, `decode_block`, MDL selection, algorithm/transform dispatch
- [`checksum.rs`](../crates/tipiti-core/src/checksum.rs) — pure-Rust `crc32c`, `xxh64`, and streaming `Xxh64Hasher`
- [`router.rs`](../crates/tipiti-core/src/router.rs) — content classification, Shannon entropy probe, `is_ustar_archive`, `validate_entry_path`
- [`dedup.rs`](../crates/tipiti-core/src/dedup.rs) — 128-bit `DedupKey`, in-memory and `--disk-swap` deduplication index
- [`pcm_codec.rs`](../crates/tipiti-core/src/pcm_codec.rs), [`pcm_lpc.rs`](../crates/tipiti-core/src/pcm_lpc.rs), [`pcm_rice.rs`](../crates/tipiti-core/src/pcm_rice.rs) — `TRANSFORM_PCM_AUDIO` v1 byte-plane MDL and v2 adaptive LPC + partitioned Rice codec

### 10.1 External Standards & Testbench Attribution

- **IETF CELLAR working group — [RFC 9639 (Free Lossless Audio Codec / FLAC)](https://www.rfc-editor.org/rfc/rfc9639):** Design reference for `TRANSFORM_PCM_AUDIO` `FORMAT_VER = 2` (adaptive per-frame quantized LPC, 4-mode stereo decorrelation, and partitioned Golomb-Rice residual coding; Tipiti implements its own container-independent pure-Rust codec with zero external crates).
- **IETF CELLAR FLAC Decoder Testbench — [`ietf-wg-cellar/flac-test-files`](https://github.com/ietf-wg-cellar/flac-test-files) (Martijn van Beurden, `CC0-1.0` Public Domain):** Used for multichannel `16/24-bit` round-trip validation and conformance benchmarking of `auto/pcm` v1/v2.

---

## 11. Sidecar Search Index (`TIDX\x00\x01`, `v1.10.0`)

Optional sidecar search indexes (`<archive>.tipiti.idx`) leave the outer `TPTI\x00\x01` container untouched while enabling 3-layer block-pruned queries (Inverted Index + Split-Block Bloom Filter + Zone Maps) locally and over HTTP Range. When `FLAG_ENCRYPTED` is set, sidecar indexes **must** be encrypted under HKDF-SHA512 domain-separated `TPQE v1` keys with the first 44 header bytes authenticated as AEAD AAD. See [`docs/SEARCH_INDEX.md`](SEARCH_INDEX.md) for the full `TIDX\x00\x01` layout, `random-db` profile guide, and measured benchmarks.
