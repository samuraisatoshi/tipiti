---
status: accepted
tags:
    - architecture
    - asm
    - pal
    - multi-arch
title: TARL Hexagonal Assembly Architecture
---
# TARL Hexagonal Assembly Architecture

## Purpose
TARL is a pure Assembly archiver and compressor that evolves POSIX tar.
The codebase contains zero C source files and zero runtime framework dependencies.

## Hexagonal Layer Boundaries

### Domain Core (`src/arch/<isa>/core/`)
The domain core holds pure ISA assembly with zero OS calls and zero C runtime assumptions.
Modules in this layer own:
- CLI argument parsing and command dispatch.
- TARL v1 binary header, block, footer, and index codec.
- POSIX ustar and PAX header parser and converter.
- Native LZ block compression and decompression.
- XXH64 and CRC32C checksum routines.

### Platform Ports (`include/tarl_pal.inc`)
The PAL header defines a fixed register-ABI port contract for each ISA.
The domain core calls only these port symbols:
- `pal_write(fd, buf, len) -> nbytes_or_neg`
- `pal_exit(code) -> noreturn`
- Planned: `pal_read`, `pal_open`, `pal_close`, `pal_stat`, `pal_mkdir`, `pal_seek`

### Platform Adapters (`src/pal/<os>/<isa>/`)
Adapters bind the PAL ports to one OS and ISA combination:
- Linux (`arm64`, `x86_64`): raw Linux syscalls (`svc #0` / `syscall`). Links as static zero-dependency ELF.
- macOS (`arm64`, `x86_64`): Apple `libSystem` ABI. Raw syscalls are unstable on Darwin, so adapters call `libSystem` directly. Links as Mach-O.
- Windows (`x86_64`, `arm64`): Win32 `kernel32.dll` ABI (`GetStdHandle`, `WriteFile`, `CreateFileA`, `ReadFile`, `ExitProcess`). Links as PE.

### Composition Root (`src/pal/<os>/<isa>/entry.S`)
The entry adapter bridges the OS startup symbol (`_main`, `_start`, or `mainCRTStartup`) to `tarl_main(argc, argv)`.
After `tarl_main` returns, `entry.S` passes the exit code to `pal_exit`.

## Cross-OS ABI Macros (`include/tarl_abi.inc`)
Preprocessed LLVM/GAS `.S` files use `//` comments only. Never start comments with `#`.
- `SYM(name)`: prefixes `_` on `__APPLE__`, keeps bare `name` on ELF and COFF.
- `TEXT_SECTION` and `RODATA_SECTION`: emit platform-appropriate section directives.
- `LOAD_ADDR reg, sym`: uses `adrp` + `@PAGE`/`@PAGEOFF` on Darwin arm64 and `adrp` + `:lo12:` on ELF arm64.

## Toolchain Strategy
- Source format: LLVM/GAS preprocessed assembly (`.S`).
- Host build (`darwin-arm64`): Apple `clang -arch arm64` assembles and links Mach-O against `libSystem`.
- Cross builds (future CD-008): `clang` / `llvm-mc` with `ld.lld` or containerized cross-toolchains for Linux ELF and Windows PE.

## Tier-1 Target Matrix
| Target | ISA | OS | Object Format | OS Boundary |
|---|---|---|---|---|
| `darwin-arm64` | arm64 | macOS | Mach-O | libSystem |
| `darwin-x86_64` | x86_64 | macOS | Mach-O | libSystem |
| `linux-arm64` | arm64 | Linux | ELF static | raw `svc #0` |
| `linux-x86_64` | x86_64 | Linux | ELF static | raw `syscall` |
| `windows-arm64` | arm64 | Windows | PE/COFF | kernel32.dll |
| `windows-x86_64` | x86_64 | Windows | PE/COFF | kernel32.dll |

## Future ISA Extension Path
Adding `riscv64`, `arm32`, or FreeBSD requires only a new `src/arch/<isa>/core/` and `src/pal/<os>/<isa>/`.
Existing ISA cores and OS adapters require zero edits.
