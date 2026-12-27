# Security Policy

## Supported Versions

Security updates are provided strictly on a **best-effort, AS-IS basis, with no warranty, support commitment, or SLA**:

| Version | Supported |
| --- | --- |
| `1.6.x` | Yes (best-effort, AS-IS, no SLA) |
| `< 1.6.0` | No (please upgrade to the latest `1.6.x` release) |

---

## Reporting a Vulnerability

Please report security vulnerabilities **privately** — do **not** open public GitHub issues for undisclosed vulnerabilities.

- **Preferred:** Open a private report via [GitHub Security Advisories](https://github.com/samuraisatoshi/tipiti/security/advisories/new).
- **Email:** [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net) with `[SECURITY]` in the subject line.

To help us reproduce and resolve the issue quickly, please include:
1. Tipiti version (`tipiti --version`) and build details.
2. OS, CPU architecture, and hardware probe output (`tipiti probe`).
3. Minimal reproducer (e.g., malformed `.tipiti` / `.tarl` sample, hex dump, CLI invocation, or `tipiti mount` RPC sequence).
4. Impact assessment (crash/panic, OOM/DoS, arbitrary write, integrity bypass, etc.) and any suggested remediation.

---

## Response Timeline & Coordinated Disclosure

The timelines below are **voluntary, non-binding best-effort targets** — not a contractual SLA, guarantee, or support commitment:

- **Target acknowledgement (best-effort, non-binding):** ~48 hours of receipt.
- **Target initial triage (best-effort, non-binding):** ~5 business days.
- **Coordinated disclosure (best-effort):** 90-day coordination window when feasible (accelerated when possible for critical memory-safety, arbitrary-write, or remotely triggerable DoS issues).
- **CVEs & credit:** CVE identifiers may be requested via GitHub Security Advisories when warranted. Reporters receive public credit in the advisory/release notes upon request.

---

## Scope

**In scope:**
- Archive header, footer, central index, and block parser (`crates/tipiti-core/src/format.rs`).
- All domain codecs and decoders (`crates/tipiti-core`).
- FFI boundaries (system `libzstd` and optional Apple Silicon Metal 4 bridge).
- Path traversal and unsafe extraction (`validate_entry_path`).
- Decompression bomb / budget bypass (`--max-output`).
- Untrusted-input OOM, integer overflow, or panic/DoS paths.
- Loopback NFSv3 virtual disk server (`tipiti mount`).

**Out of scope:**
- Intentional perceptual loss when using opt-in `--lossy` media modes.
- Benchmark or throughput regressions without crash, corruption, or DoS impact.
- Vulnerabilities in external system libraries (`libzstd`) unrelated to how Tipiti invokes them.

---

## Built-In Defenses & Supply Chain

- **Minimal supply chain:** built with Rust `std`, system `libzstd`, and optional Apple Silicon Metal 4 (`crates/tipiti-core` has zero external crates.io dependencies).
- **Path sanitization:** rejects empty paths, NUL bytes, leading `/` or `\`, drive prefixes, and `..` traversal components.
- **Two-level integrity:** `CRC32C` (Castagnoli) covers the file header and central index; `XXH64` verifies both stored block payloads and reconstructed decoded entries.
- **Resource guards:** `--max-output` anti-zip-bomb cap, `--disk-headroom` (`ENOSPC`) guard, bounded-RAM `DecodeBudget`, and `--max-clients` limits in `tipiti mount`.
- **Format specification:** see [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) for binary layout and mandatory reader validation rules.

---

## No Warranty & No Liability (AS-IS)

Consistent with **Section 6** of [LICENSE](LICENSE), Tipiti, its documentation, and any security fixes, patches, or advisories are provided **"AS IS"**, without warranty, guarantee, support commitment, SLA, or liability of any kind, express or implied, including without limitation warranties of merchantability, fitness for a particular purpose, and non-infringement. The author and copyright holder assume **no responsibility or liability** for any claim, damages, data loss, outage, or other loss arising from the use of, inability to use, or security vulnerabilities in the Work, unless expressly agreed otherwise in a separate signed written Enterprise Support Subscription.
