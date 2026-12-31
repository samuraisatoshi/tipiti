# Tipiti Zero-Extraction Read-Only Mount (`tipiti mount`)

Mounts any `.tipiti` container (plaintext or PQC-encrypted) as a read-only virtual filesystem over loopback NFSv3 with zero disk extraction. Encrypted archives decrypt only the requested block(s) in RAM via authenticated positional `pread`.

> **Note:** Archives created with `--profile ultra` set `FLAG_NON_NFS` (`0x0002`) and cannot be mounted over NFSv3. `tipiti mount` refuses them cleanly and directs you to `tipiti extract` or `tipiti list`.

## Usage
```sh
tipiti mount <archive.tipiti> <mountpoint> [options]
tipiti mount <archive.tipiti> --serve-only [options]
```

## Options
- `--serve-only`: bind local loopback NFSv3 without calling OS `mount` (useful without root); prints OS-specific `hint:` command.
- `--cache-size SIZE`: decoded block LRU cache budget (default: scaled from system RAM).
- `--buffer-size SIZE|auto`: streaming read-ahead target (`>= 1M` or `auto`).
- `--workers N`: background prefetch/decode workers (`1..=16`).
- `--readahead N`: explicit read-ahead block depth (`0` = auto).
- `--max-clients N`: concurrent client limit (`1..=512`, default `64`).
- `--port PORT`: fixed loopback TCP port (`0` = ephemeral).
- `--identity FILE` / `--passphrase-file FILE` / `--passphrase TEXT`: unlock PQC-encrypted archives.

## OS Mount Hints (`--serve-only`)
- **Linux:** `mount -t nfs -o nolock,soft,intr,vers=3,tcp,rsize=1048576,actimeo=300,port=<PORT>,mountport=<PORT>,ro 127.0.0.1:/tipiti-<PORT> <mnt>`
- **macOS:** `mount_nfs -o nolocks,soft,intr,deadtimeout=5,vers=3,tcp,rsize=1048576,readahead=<RA>,acregmin=60,acregmax=300,acdirmin=60,acdirmax=300,port=<PORT>,mountport=<PORT>,ro 127.0.0.1:/tipiti-<PORT> <mnt>`
- **Windows (`--serve-only`):** `mount -o anon,nolock,fileaccess=4 127.0.0.1:/tipiti-<PORT> Z:` (requires Windows Client for NFS or WSL2; SMB is not used)

## Remote Object Storage (`https://`, `s3://`, `gs://`)
Pass a remote URI directly to `list`, `extract`, `verify`, or `mount` to read via HTTP Range with zero full download:
- `--remote-timeout SECS`, `--remote-retries N`, `--remote-concurrency N`
- `--allow-insecure-http`, `--no-sign-request`, `--s3-endpoint URL`, `--s3-region REGION`, `--s3-path-style`

Send `SIGTERM` or `Ctrl-C` for clean unmount and shutdown statistics.
