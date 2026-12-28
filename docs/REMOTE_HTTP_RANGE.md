# Tipiti Remote HTTP Range Guide (HTTPS, S3/R2/MinIO, GCS)

> [!WARNING]
> **Community Testing Disclaimer (`v1.9.x`):** Remote HTTP Range access (`https://`, `s3://`, `gs://`) is **validated offline** with `136` passing tests against local loopback mock servers (covering AWS SigV4 vectors, GCS OAuth2 / Service Account RS256 JWT, end-to-end `list`/`verify`/`extract`/`mount`, remote `TPQE v1` decryption, and fail-closed `ETag` drift checks).
>
> **It still needs broader real-world testing against live AWS S3 (and R2/MinIO/OCI) and live Google Cloud Storage (GCS) buckets.** If you test it in a real cloud environment, please [open a GitHub Issue](https://github.com/samuraisatoshi/tipiti/issues) with your OS/arch, provider, auth method, and sanitized logs. See also [`docs/releases/v1.9.0.md`](releases/v1.9.0.md).

Tipiti `v1.9.0+` reads remote `.tipiti` containers directly via **HTTP Range requests** without downloading the entire archive first. `tipiti mount` exposes one remote container as **one read-only virtual NFSv3 folder**, reproducing its internal file tree and fetching only the compressed blocks you actually read.

---

## 1. Supported URIs & Commands

All four read commands accept remote URIs directly:

```sh
# Public HTTP / HTTPS Range or public buckets
tipiti list    https://example.com/archive.tipiti
tipiti list    s3://public-bucket/archive.tipiti --no-sign-request
tipiti list    gs://public-bucket/archive.tipiti --no-sign-request

# Private AWS S3 / Cloudflare R2 / MinIO / OCI
tipiti verify  s3://my-bucket/archive.tipiti --s3-region us-east-1
tipiti extract s3://my-bucket/archive.tipiti --only logs/app.log -C ./out/
tipiti mount   s3://my-bucket/archive.tipiti /mnt/remote --remote-concurrency 8

# Custom S3-compatible endpoint (MinIO / R2 / OCI)
tipiti list    s3://my-bucket/archive.tipiti --s3-endpoint https://minio.internal:9000 --s3-path-style

# Private Google Cloud Storage (GCS)
tipiti mount   gs://my-bucket/archive.tipiti /mnt/gcs
```

> **Windows note:** Direct OS mount is unsupported on Windows (**SMB is not used**). Use `tipiti mount s3://... --serve-only` to expose loopback TCP NFSv3 (for Windows Client for NFS or WSL2).

---

## 2. How It Works

- **1–2 RTT Cold Open:** fetches the 64-byte header and the trailing `ITPT` central index table (64 KiB tail bootstrap) to resolve any file and block offset in `O(1)`.
- **Coalescing & Concurrency:** merges nearby block reads (up to `64 KiB` gap / `16 MiB` coalesced window) and fetches ranges in parallel with bounded retries and backoff.
- **Minimal Footprint & Zero CMake/NASM:** `tipiti-core` remains at **zero external crates** (pure `std` `ArchiveSource` trait). The optional `tipiti-remote` crate uses `ureq` v3 + `rustls` backed by `ring` (no `aws-lc-sys` dependency).
- **Optional Feature:** build without remote support using `cargo build -p tipiti-cli --no-default-features`.

---

## 3. Authentication Matrix

| Scheme | Method | Configuration / Precedence |
| --- | --- | --- |
| `s3://` | **Native AWS SigV4** | `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` / optional `AWS_SESSION_TOKEN` → `~/.aws/credentials` & `~/.aws/config` → `--no-sign-request`. Region via `--s3-region` or `AWS_REGION` / `AWS_DEFAULT_REGION`. |
| `gs://` | **Native GCS OAuth2** | `TIPITI_GCS_TOKEN` / `GOOGLE_OAUTH_ACCESS_TOKEN` → `GOOGLE_APPLICATION_CREDENTIALS` → ADC (`~/.config/gcloud/application_default_credentials.json`, or `%APPDATA%\gcloud\...` on Windows) → Service Account RS256 JWT → GCE Metadata Server → `--no-sign-request`. |
| `https://` | **Direct / Pre-signed** | Standard `https://` URLs (including pre-signed S3/GCS URLs). |

Optional GCS emulator/endpoint override: `TIPITI_GCS_ENDPOINT` or `STORAGE_EMULATOR_HOST`.

---

## 4. CLI Options (`list`, `extract`, `verify`, `mount`)

| Flag | Purpose |
| --- | --- |
| `--remote-timeout SECS` | HTTP Range request timeout (default `30`). |
| `--remote-retries N` | Retry count for transient HTTP errors (default `3`). |
| `--remote-concurrency N` | Parallel range fetch concurrency (`1..=32`, default `6`). |
| `--allow-insecure-http` | Allow non-loopback plain `http://` URIs (off by default). |
| `--no-sign-request` | Skip AWS SigV4 / GCS OAuth2 signing for public buckets. |
| `--s3-endpoint URL` | Custom S3-compatible endpoint (R2, MinIO, OCI). |
| `--s3-region REGION` | Override AWS SigV4 signing region. |
| `--s3-path-style` | Use path-style S3 bucket URLs (`endpoint/bucket/key`). |

---

## 5. Fail-Closed Security Guarantees

- **HTTPS Enforced:** plain `http://` outside loopback is rejected unless `--allow-insecure-http` is explicitly set.
- **ETag Pinning (`412` & `206`):** pins the object `ETag` on cold open, sends `If-Match`, and fails closed on both HTTP `412 Precondition Failed` and silent `ETag` drift returned in HTTP `206 Partial Content`.
- **Client-Side `TPQE v1` Decryption:** encrypted archives decrypt strictly in local RAM (`ML-KEM-1024 + X25519 + Argon2id + ChaCha20-Poly1305`) — the cloud bucket never sees keys or plaintext.
- **Secret Hygiene:** credentials and OAuth tokens are wrapped in `Zeroizing`; CLI display output redacts query strings and embedded credentials.

