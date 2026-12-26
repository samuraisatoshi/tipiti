# Tipiti Post-Quantum Hybrid Encryption & Config Integrity

## 1. Archive Encryption (`TPQE v1`, Compress-then-Encrypt)
Implemented in the isolated `tipiti-crypto` crate using audited RustCrypto crates (`tipiti-core` remains zero external dependencies).

- **Algorithms:** Hybrid **NIST FIPS 203 `ML-KEM-1024`** + **`X25519`** key encapsulation, **`HKDF-SHA512`** key derivation bound to `SHA-256(TPQE_envelope)`, **`Argon2id`** optional passphrase slots (`64 MiB`, `t=3`, `p=4`), and **`ChaCha20-Poly1305` AEAD** per block (unique `offset`-derived nonce + AAD).
- **Zero metadata leakage:** On-disk 20-byte block headers zero `raw_len`, `xxh64`, `transform_id`, and `algo_id`. The Central Index (entry paths, sizes, timestamps, block records) is encrypted with a separate key/nonce/AAD. Default dedup is disabled when encrypting unless `--dedup` is passed explicitly.

### Commands
```sh
tipiti keygen -o backup.key > backup.pub          # mode 0600 secret key + tipiti1pub:...
tipiti keygen --pub-from backup.key               # export public key from identity
tipiti create vault.tipiti /data --recipient backup.pub [--passphrase-file pass.txt]
tipiti list vault.tipiti --identity backup.key
tipiti verify vault.tipiti --identity backup.key
tipiti extract vault.tipiti -C out/ --identity backup.key
tipiti mount vault.tipiti /mnt/point --identity backup.key
```

### Flags & Environment Variables
- `--recipient KEY|FILE` (repeatable): `tipiti1pub:...` inline string or recipients file (one key per non-comment line).
- `--identity FILE` (repeatable) / `TIPITI_IDENTITY`: secret identity file (`TIPITI-SECRET-KEY-PQC1:...`).
- `--passphrase-file FILE` / `--passphrase TEXT`: Argon2id passphrase for create or unlock.
- `--encrypt`: on `create`, encrypt using `TIPITI_PASSPHRASE` env var (never silently auto-encrypts).
- `TIPITI_PASSPHRASE`: fallback passphrase when unlocking (`list`, `verify`, `extract`, `mount`).

## 2. YAML Configuration Digest Verification
Pure-`std`, single-read (TOCTOU-free, 4 MiB cap), constant-time verification **before** UTF-8 decoding or YAML parsing:

```sh
tipiti config hash tipiti.yaml
tipiti config check tipiti.yaml --sha256 <HEX> [--md5 <HEX>]
tipiti create out.tipiti /data --config tipiti.yaml --config-sha256 <HEX>
```
Environment variables: `TIPITI_CONFIG_SHA256`, `TIPITI_CONFIG_MD5` (legacy; always prefer SHA-256).
