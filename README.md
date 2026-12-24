# TARL — Multi-Arch Pure Assembly Archiver

`tarl` is a pure Assembly (LLVM/GAS) evolution of POSIX `tar`, orchestrated as a UKAR workspace (`tarl`).

## Goals
- **Indexed `.tarl` v1 container:** 64-byte header, framed data blocks, central index table, and 32-byte footer for fast `list` and single-entry `extract`.
- **Native ASM compression & integrity:** Planned LZ block compression and XXH64/CRC32C verification written in pure assembly.
- **POSIX `tar` compatibility:** Planned `ustar`/PAX auto-detection, read, extract, and lossless `convert` between `.tar` and `.tarl`.
- **Multi-OS, multi-ISA binaries:** Hexagonal architecture separating ISA domain cores from OS×ISA PAL adapters.

## `.tarl` v1 vs POSIX `tar`
| Capability | POSIX `tar` | `tarl` v1 |
|---|---|---|
| Single-entry lookup | Linear full scan | Central index via 32B footer |
| Compression | External pipeline (gzip/zstd) | Integrated per-block ASM LZ |
| Checksums | Header sum only | Header/index CRC32C + block XXH64 |
| Legacy interop | Native | Auto-detect `ustar`/PAX + `convert` |

## Hexagonal Assembly Layout
```text
include/
  tarl_abi.inc      Cross-OS symbol, section, and address-loading macros
  tarl_pal.inc      Platform Abstraction Layer (PAL) port ABI contract
  tarl_format.inc   TARL v1 format and exit-code constants
src/
  arch/
    arm64/core/     Pure ARM64 domain core (zero OS calls)
    x86_64/core/    Planned x86_64 domain core
  pal/
    darwin/arm64/   macOS ARM64 libSystem PAL adapter + entry.S
    darwin/x86_64/  Planned macOS x86_64 adapter
    linux/arm64/    Planned Linux ARM64 raw syscall adapter
    linux/x86_64/   Planned Linux x86_64 raw syscall adapter
    windows/arm64/  Planned Windows ARM64 Win32 adapter
    windows/x86_64/ Planned Windows x86_64 Win32 adapter
tests/
  smoke_darwin_arm64.sh
vault/
  00-Architecture/  Architecture and TARL v1 binary format specs
  12-Scope-Docs/    Card Policy v2 scope documents
```

## Tier-1 Target Matrix
| Target | ISA | OS | Format | Status |
|---|---|---|---|---|
| `darwin-arm64` | arm64 | macOS | Mach-O | Active (`v0.1.0` host CLI) |
| `darwin-x86_64` | x86_64 | macOS | Mach-O | Planned |
| `linux-arm64` | arm64 | Linux | ELF static | Planned (`CD-002`) |
| `linux-x86_64` | x86_64 | Linux | ELF static | Planned (`CD-002`) |
| `windows-arm64` | arm64 | Windows | PE/COFF | Planned (`CD-003`) |
| `windows-x86_64` | x86_64 | Windows | PE/COFF | Planned (`CD-003`) |

## Quickstart
```sh
make
make test
./bin/tarl --version
./bin/tarl --help
```
