# Tipiti `cargo-fuzz` Suite

Isolated Cargo workspace keeping fuzzing dependencies completely separate from the root `tipiti` workspace (`crates/tipiti-core` remains zero external crates.io dependencies).

## Targets

| Target | Coverage |
| --- | --- |
| `fuzz_format_open` | `TPTI\x00\x01` / `TARL\x00\x01` header, footer, central index, `ReaderLimits`, `read_raw_block`, `pread`, `decode_block` |
| `fuzz_router` | `router::classify` (18 extensions), `shannon_entropy`, `is_ustar_archive`, `validate_entry_path` |
| `fuzz_decode_logs_ndjson` | `LOG_TEMPLATE_COL`, `TEXT_TEMPLATE_V2`, `ONTOLOGY_COLUMNAR` (NDJSON), `STRUCT_AUTO` |
| `fuzz_decode_tensors` | `TENSOR_AUTO` multi-plane decoder + `tensor_parse::inspect_file` (`GGUF`, `Safetensors`, `.npy`) |
| `fuzz_decode_media` | `RAW16_MEDIA`, `PCM_AUDIO`, `VIDEO_AVI`, `VIDEO_MEDIA` (ll/lossy), `IMAGE_MEDIA` (ll/lossy), `AUDIO_MEDIA` (ll/lossy) |
| `fuzz_decode_pcm` | Dedicated `TRANSFORM_PCM_AUDIO` (`FORMAT_VER = 1` byte-plane MDL & `FORMAT_VER = 2` adaptive LPC/Rice) |
| `fuzz_decode_bin` | `bin_bcj::local_arm64_slices` + `BIN_HOMOLOGY` decoder |
| `fuzz_crypto_envelope` | `TPQE v1` envelope opener, Argon2id bounds, key/keyfile parser, encrypted `ArchiveReader` + AEAD |

## Baseline Results

Verified locally on macOS ARM64 (`nightly-aarch64-apple-darwin`, `cargo-fuzz 0.13.2`, `-rss_limit_mb=2048`) with 0 crashes, 0 panics, and 0 OOMs:

| Target | Duration | Execs | Exec/s | Peak RSS | Result |
| --- | ---: | ---: | ---: | ---: | --- |
| `fuzz_format_open` | 15s | 93,293 | 5,830 | 60 MB | PASS |
| `fuzz_router` | 15s | 366,400 | 22,900 | 217 MB | PASS |
| `fuzz_decode_logs_ndjson` | 20s | 694,772 | 33,084 | 463 MB | PASS |
| `fuzz_decode_tensors` | 20s | 176,557 | 8,407 | 148 MB | PASS |
| `fuzz_decode_media` | 20s | 142,265 | 6,774 | 430 MB | PASS |
| `fuzz_decode_bin` | 20s | 847,507 | 40,357 | 516 MB | PASS |
| `fuzz_crypto_envelope` | 21s | 484,573 | 23,075 | 72 MB | PASS |
| `fuzz_decode_pcm` | 16s | 665,094 | 41,568 | 282 MB | PASS |

CI runs the `fuzz-smoke` job (`ubuntu-latest`, 10s per target, `-rss_limit_mb=2048`) on pull requests and pushes to `main`.

## Usage

```sh
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --locked

cargo +nightly fuzz list
cargo +nightly fuzz run fuzz_format_open -- -max_total_time=30 -rss_limit_mb=2048
cargo +nightly fuzz run fuzz_decode_media -- -max_total_time=30 -rss_limit_mb=2048
```
