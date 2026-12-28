# Tipiti v1.9.0 YouTube Pilot — Publish & Rescue Kit

Ready-to-paste YouTube Studio metadata to rescue the existing `10:25` deep-dive video (`EsXlo8ZpgZs`) without deleting its shared URL, launch the thematic Playlist, and publish the 5-piece `v1.9.0` Pilot Batch.

---

## 1. Rescue Plan for Existing Video (`https://youtu.be/EsXlo8ZpgZs`)

- **Do NOT delete this video.** Move it to the **last position (`#7 Archive`)** of the new playlist.
- **New Title:**
  `Tipiti v1.8.0 (Full Deep Dive): Content-Aware Compression & Zero-Extraction Disk in Rust`
- **Top 2 Lines of Description (above the fold):**
  ```text
  Short on time? Jump straight to the live Rust CLI demo (08:13) or watch the 90-second focused guides in the Tipiti Playlist: [PLAYLIST_URL]
  Testing Tipiti v1.9.0 (zero-download AWS S3 & GCS HTTP Range)? Help test real buckets and open Issues: https://github.com/samuraisatoshi/tipiti/issues
  ```
- **Interactive YouTube Cards (`i` icon) at exact retention drop-off timestamps:**
  - `0:14` → Link to **`EP01`** (*Meet Tipiti: Compress Tighter, Mount Without Unpacking*)
  - `0:48` → Link to **`EP04`** (*Mount S3 & GCS Archives Without Downloading Them — v1.9*)
  - `2:15` → Link to **Playlist** (`Tipiti: Squeeze Without Unpacking (Quick Guides)`)
  - `4:02` → Link to **`EP01`** or **Playlist**
- **End Screen (`10:05–10:25`):** 1 **Playlist** element + 1 **Most Recent (`EP04 v1.9`)** element.
- **Pinned Comment (copy-paste):**
  ```text
  Want the TL;DR? Jump straight to the live Rust CLI & virtual disk mount at 08:13, or watch the focused 90-second demos in this playlist: [PLAYLIST_URL]

  Just shipped Tipiti v1.9.0 (direct AWS S3 & GCS HTTP Range reads — validated offline on 136 tests with local mocks). If you run real S3, R2, MinIO, or GCS buckets, try it and report findings here: https://github.com/samuraisatoshi/tipiti/issues
  ```

---

## 2. Playlist Setup

- **Playlist Name:** `Tipiti: Squeeze Without Unpacking (Quick Guides)`
- **Order:**
  1. `EP01` — `Meet Tipiti: Compress Tighter, Mount Without Unpacking` (`tipiti-v19-ep01.mp4`)
  2. `EP04` — `Mount S3 & GCS Archives Without Downloading Them (v1.9)` (`tipiti-v19-ep04.mp4`)
  3. *(Wave 2: `EP02`, `EP03`, `EP05`, `EP06`)*
  4. **Last Position (`Archive`):** `EsXlo8ZpgZs` (`10:25` Full Deep Dive)

---

## 3. Pilot Batch Upload Metadata

### `EP01` — Horizontal `16:9` (`lab/videos/series_v19/tipiti-v19-ep01.mp4`)
- **Thumbnail:** `lab/videos/series_v19/thumb_ep01.png`
- **Subtitles:** `lab/videos/series_v19/ep01/ep01.srt`
- **Title:** `Meet Tipiti: Compress Tighter, Mount Without Unpacking`
- **Description:**
  ```text
  Mount a compressed .tipiti archive as ONE read-only NFSv3 folder with 0 B extracted to disk.
  Pure Rust over libzstd. Verified bit-exact with SHA-256, CRC32C, and XXH64.

  Verified benchmarks (docs/BENCHMARKS.md):
  - 16-bit RAW (rgb16bit.zip, M5, post-offload PC/NAS): -29.8% lossless vs zstd -3 -11.9%
  - Cold OpenSSH logs (loghub_openssh): 32.68x smaller (archival), 120x faster than zstd -19 on RPi 4 (balanced)
  - MP4/HEIC passthrough: 0% bloat (keeps AV1/HEVC/Opus for final delivery)
  - Windows x64/ARM64: standalone static .zip, mount --serve-only over NFSv3 TCP (no SMB)

  Install: brew install samuraisatoshi/tap/tipiti
  Repo & Releases: https://github.com/samuraisatoshi/tipiti
  Next in Playlist: EP04 — Mount S3 & GCS Archives Without Downloading Them (v1.9)
  ```
- **Tags:** `tipiti, rust, compression, zstd, nfsv3, lossless, raw photography, devops, open source`
- **End Screen (`last 12s`):** Playlist + `EP04`.

### `EP04` — Horizontal `16:9` (`lab/videos/series_v19/tipiti-v19-ep04.mp4`)
- **Thumbnail:** `lab/videos/series_v19/thumb_ep04.png`
- **Subtitles:** `lab/videos/series_v19/ep04/ep04.srt`
- **Title:** `Mount S3 & GCS Archives Without Downloading Them (v1.9)`
- **Description:**
  ```text
  Read, verify, extract, or mount .tipiti archives directly from AWS S3, Google Cloud Storage, Cloudflare R2, MinIO, OCI, and HTTPS via HTTP Range — without downloading the whole archive.

  COMMUNITY TESTING DISCLAIMER:
  Tipiti v1.9.0 remote HTTP Range access was validated offline with 136 passing tests against local loopback mock servers (SigV4, GCS OAuth2 / RS256 JWT, ETag pinning on HTTP 412 & 206 drift, and remote TPQE v1 decryption).
  It still needs broader real-world testing against live AWS S3 and GCS buckets. If you test it, please open an issue:
  https://github.com/samuraisatoshi/tipiti/issues

  Release notes & disclaimer: https://github.com/samuraisatoshi/tipiti/blob/main/docs/releases/v1.9.0.md
  Install: brew install samuraisatoshi/tap/tipiti
  ```
- **Tags:** `aws s3, google cloud storage, gcs, http range, rust, tipiti, nfsv3, r2, minio, zero download`
- **End Screen (`last 12s`):** Playlist + `EP01`.

### `S02` — YouTube Short `9:16` (`lab/videos/series_v19/tipiti-v19-s02.mp4`)
- **Subtitles:** `lab/videos/series_v19/s02/s02.srt` (captions already burned in cleanly inside safe zone)
- **Title:** `Full SSD After a RAW Shoot? Shrink -30% Lossless #Shorts`
- **Related Video:** **`EP01`**
- **Description:** `Post-offload 16-bit RAW compression on PC/NAS (-29.8% lossless, SHA-256 exact). Headerless .raw uses --raw-geom. Browse your whole shoot as one folder with tipiti mount (0 B duplicated). https://github.com/samuraisatoshi/tipiti`

### `S03` — YouTube Short `9:16` (`lab/videos/series_v19/tipiti-v19-s03.mp4`)
- **Subtitles:** `lab/videos/series_v19/s03/s03.srt`
- **Title:** `Never Unpack a Backup Just to Import a Database #Shorts`
- **Related Video:** **`EP01`**
- **Description:** `Mount a .tipiti archive as one read-only NFSv3 folder and stream NDJSON/dumps straight into your DB with 0 B unpacked. Cold OpenSSH logs shrink 32.7x; 120x faster than zstd -19 on RPi 4. https://github.com/samuraisatoshi/tipiti`

### `S04` — YouTube Short `9:16` (`lab/videos/series_v19/tipiti-v19-s04.mp4`)
- **Subtitles:** `lab/videos/series_v19/s04/s04.srt`
- **Title:** `Stop Downloading Gigabytes From S3 Just to Read One File #Shorts`
- **Related Video:** **`EP04`**
- **Description:** `Tipiti v1.9.0 reads s3:// and gs:// via HTTP Range with fail-closed ETag pinning (412/206). Validated offline (136 mock tests) — help test real AWS S3 & GCS buckets and open an Issue: https://github.com/samuraisatoshi/tipiti/issues`

---

## 4. Recommended 10-Day Rollout Schedule

| Day | Action |
| :---: | --- |
| **Day 1** | Create Playlist, update `EsXlo8ZpgZs` (new title/description/comment), upload **`EP01`**, activate Cards on `EsXlo8ZpgZs`. |
| **Day 2** | Upload **`S03`** (DB/Logs Short) → link Related Video to **`EP01`**. |
| **Day 4** | Upload **`EP04`** (`v1.9.0` S3/GCS + community testing callout). |
| **Day 5** | Upload **`S04`** (S3/GCS Short) → link Related Video to **`EP04`**. |
| **Day 7** | Upload **`S02`** (Photographers RAW Short) → link Related Video to **`EP01`**. |
| **Day 10** | Measure retention (`0:15 >= 65%`, AVD `>= 55%` on `16:9`; `>= 65%` Viewed vs. Swiped on Shorts) before producing Wave 2 (`EP02`, `EP03`, `EP05`, `EP06`). |

