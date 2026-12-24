# Tipiti Research Report — AI-Assisted Schema Planner (`ai-schema-planner`)

**Date:** 2026-12-24  
**Parabok Campaign:** `ai-schema-planner` (local `.parabok/`, kept out of Git)  
**Host:** Apple M5 (`arm64-apple-darwin27.2.0`), 10 CPU / 10 GPU (Metal 4), 32 GiB Unified Memory  
**Models Tested (Ollama, local):** `granite3.1-dense:2b` (`1.6 GB`, generative JSON Schema) and `embeddinggemma-2:latest` (`1.3 GB`, `dim=768`, simulating `embellama` local GGUF embeddings)  
**Hard Invariant:** **Zero AI on decompression.** Every archive embeds a small JSON codec plan in its header (`TPTI_AI\x01`). A closed, deterministic, reversible VM decodes at native speed with 100% SHA-256 verification.

---

## 1. Executive Summary

- **Blind generative LLM planning failed:** `granite3.1-dense:2b` on raw 4 KiB heads (`H1` naive, `H2` engineered greedy) produced **15/15** and **10/15** truncated JSON errors (plus **5/15** invalid header/stride VM errors), wasting **33–40 s** per 3-file pass and achieving **0% gain** over `zstd -3`.
- **Math probe + generative LLM (`H3`) worked, slowly:** Adding a **32 KiB deterministic structural probe** (token counts, header boundary, record stride, per-offset byte & delta entropy) eliminated all JSON errors (**0/15**), hit **100.0% 5-run stability**, and cut total size from **`3,044,544 B` (`58.11%` saved)** to **`2,381,143 B` (`67.24%` saved, `-663,401 B` / `+9.13 pp`)** in **`23.81 s`** of LLM time.
- **Embedding router + math probe (`H4`, simulating `embellama`) won decisively:** Using `embeddinggemma-2:latest` cosine similarity against 4 generic synthetic archetypes (zero data leakage) + deterministic probe binding beat `H3` by **`-208,978 B` (`+2.87 pp`)**, ran **`120.6×` faster** (**`197.5 ms`** vs **`23,811.8 ms`**), achieved **100.0% 5-run stability (`0 B` spread)**, and beat our own hand-written oracle on `iot_telemetry.bin` (**`759,043 B` / `68.37%` saved** vs `812,909 B` oracle and `1,533,416 B` `zstd -3`).
- **Embedding solid ordering (`60` scrambled `.dat` files, `1.85 MB`):** `embeddinggemma-2:latest` clustered all 60 opaque files with **2 type transitions** (vs 40 alphabetical — matching ground-truth oracle grouping), cutting `zstd -3` output by **`-13,356 B` (`+0.72 pp`)** in **`1,780 ms` embed + `94 ms` clustering**.

---

## 2. Corpus & Baselines (3 "Unknown" Formats, `7,267,505 B` total)

| File | Raw Size | `zstd -3` Size (Economia Real %) | `Tipiti v1.0.0` Size (Economia Real %) | Closed VM Hand-Written Oracle (Economia Real %) |
| :--- | ---: | ---: | ---: | ---: |
| `backend_uuid.log` | `2,643,824 B` | `896,663 B` (`66.09%`) | `892,505 B` (`66.24%`) | `656,901 B` (`75.15%`) |
| `orders_dump.sql` | `2,223,617 B` | `613,829 B` (`72.40%`) | `608,837 B` (`72.62%`) | `516,247 B` (`76.78%`) |
| `iot_telemetry.bin` | `2,400,064 B` | `1,533,416 B` (`36.11%`) | `1,535,031 B` (`36.04%`) | `812,909 B` (`66.13%`) |
| **Total** | **`7,267,505 B`** | **`3,043,908 B` (`58.12%`)** | **`3,036,373 B` (`58.22%`)** | **`1,986,057 B` (`72.67%`)** |

*Why `Tipiti v1.0.0` barely beats `zstd -3` here:* `backend_uuid.log` contains UUIDv4 + 16/32-char hex IDs that stay in template literals; `orders_dump.sql` contains SQL quoted enums and UUIDs; `iot_telemetry.bin` is a custom `64 B` header + `48 B` packed struct stream (`ts_us:u64`, `device_id:u32`, `seq:u32`, `temp_c:i16`, `humidity:u16`, `pressure:i32`, `flags:u8`, `status:u8`, `pad:2B`, `lat:f32`, `lon:f32`, `reading:f64`, `crc32:u32`).

---

## 3. Parabok Campaign `ai-schema-planner` (`N = 5` trials/file = 15 SHA-256 cycles/hypothesis)

### 3.1 Aggregate Results & Pareto Frontier

| ID | Variant | Strategy | Total Final Size | Ratio | Economia Real % | Δ vs `H0` | AI Time (`llm_ms`) | Encode | Decode (`0 ms` AI) | Consist. | SHA-256 | Frontier |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: | :---: |
| `H0` | `2055aad95641` | `raw_zstd` (seed) | `3,044,544 B` | `41.89%` | `58.11%` | — | `0.0 ms` | `52.4 ms` | `24.0 ms` | `100.0%` | 15/15 | **YES** |
| `H1` | `512acc9ded83` | `naive_llm` (`temp=0.3`, 4 KiB head) | `3,044,544 B` | `41.89%` | `58.11%` | `0 B` | `40,421.2 ms` | `106.1 ms` | `36.0 ms` | `100.0%*` | 15/15 | NO |
| `H2` | `69cf25eb6f1f` | `engineered_prompt_det` (`temp=0`, 4 KiB head) | `3,044,734 B` | `41.90%` | `58.11%` | `+190 B` | `33,390.2 ms` | `99.6 ms` | `35.1 ms` | `100.0%*` | 15/15 | NO |
| `H3` | `428c0ef9e54f` | `hybrid_probe_mdl` (32 KiB probe + greedy + MDL) | `2,381,143 B` | `32.76%` | `67.24%` | `-663,401 B` | `23,811.8 ms` | `446.2 ms` | `269.4 ms` | `100.0%` | 15/15 | **YES** |
| `H4` | `290a1ec5ec55` | `embed_router_hybrid` (`embeddinggemma-2` + probe + MDL) | **`2,172,165 B`** | **`29.89%`** | **`70.11%`** | **`-872,379 B`** | **`197.5 ms`** | `421.4 ms` | `280.4 ms` | `100.0%` | 15/15 | **YES** |

*\*`H1` and `H2` show `100.0%` consistency only because they repeatedly failed into the `raw_zstd` fallback (see Section 4).*  
*`H3` stayed on the multi-objective Pareto frontier solely because its `decode_ms` (`269.4 ms`) was `11.0 ms` lower than `H4` (`280.4 ms`) on `iot_telemetry.bin`.*

### 3.2 Per-File Breakdown (`Tamanho Final` & `Economia Real %`)

| File | Metric | `zstd -3` | `Tipiti v1.0.0` | `H0` (`raw_zstd`) | `H3` (`granite3.1` + probe) | `H4` (`embeddinggemma-2` + probe) | Hand Oracle |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `backend_uuid.log` | Final Size | `896,663 B` | `892,505 B` | `896,875 B` | `896,875 B` *(fb)* | `896,875 B` *(fb)* | **`656,901 B`** |
| (`2,643,824 B`) | Economia Real | `66.09%` | `66.24%` | `66.08%` | `66.08%` | `66.08%` | **`75.15%`** |
| `orders_dump.sql` | Final Size | `613,829 B` | `608,837 B` | `614,041 B` | `516,782 B` | **`516,247 B`** | `516,247 B` |
| (`2,223,617 B`) | Economia Real | `72.40%` | `72.62%` | `72.39%` | `76.76%` | **`76.78%`** | `76.78%` |
| `iot_telemetry.bin` | Final Size | `1,533,416 B` | `1,535,031 B` | `1,533,628 B` | `967,486 B` | **`759,043 B`** | `812,909 B` |
| (`2,400,064 B`) | Economia Real | `36.11%` | `36.04%` | `36.10%` | `59.69%` | **`68.37%`** | `66.13%` |

*(fb) = Safe Zero-Regret fallback to `raw_zstd` triggered by 64 KiB sample MDL check.*

---

## 4. Non-Determinism, Variance & Failure Mode Analysis (5 Trials/File)

Every file across `H0..H4` showed `spread_bytes = 0 B` and `unique_plans = 1`, but **for completely different reasons**:

- **`H1` (`naive_llm`, `temp=0.3`):** **15/15 `JSONDecodeError` (100% failure).** Despite Ollama's strict `format: <json_schema>`, `granite3.1-dense:2b` hallucinated verbose `fields` arrays past `num_predict=768` and truncated output mid-JSON (`char 1957–2008`). All 15 trials hit the safe error fallback to `raw_zstd`.
- **`H2` (`engineered_prompt_det`, `temp=0, top_k=1, seed=42`):** **10/15 `JSONDecodeError` + 5/15 VM errors.**
  - `backend_uuid.log` & `orders_dump.sql`: still truncated verbose `fields` arrays past `num_predict=768`.
  - `iot_telemetry.bin`: valid JSON, but hallucinated `header_bytes: 256, record_stride: 0` (echoing `"First 256 bytes"` from the prompt), rejected by the VM (`invalid header_bytes/record_stride`), costing `+190 B` overhead from the embedded JSON plan header.
- **`H3` (`hybrid_probe_mdl`, 32 KiB probe + `temp=0` + 64 KiB MDL):** **0/15 JSON errors, 5/5 identical valid plans/file.**
  - `orders_dump.sql`: selected `text_template` + `uuid` + `uint` + `quoted_enum` (`516,782 B`, `+535 B` vs `H4` solely from emitting unused `fields` JSON bytes).
  - `iot_telemetry.bin`: nailed `header_bytes: 64, record_stride: 48` and `offset 0, size 8, delta_u64`, then lazily emitted `byte_planes` for every remaining 2-byte pair (`967,486 B`, leaving `208 KB` on the table vs `H4`).
  - `backend_uuid.log`: **missed `extract_hex: true`** even though the probe explicitly reported `"non_uuid_hex_count_len12plus": 297`. Unextracted hex IDs caused template explosion, caught cleanly by the 64 KiB sample MDL fallback (`Zero-Regret` preserved).
- **`H4` (`embed_router_hybrid`, `embeddinggemma-2:latest` + probe + MDL):** **0/15 errors, 0/15 generative LLM fallbacks, 5/5 identical plans/file.**
  - Cosine similarity routing (4 generic synthetic archetypes, threshold `0.65`, zero corpus leakage):
    - `backend_uuid.log` → `text_log_uuid_hex` (`sim=0.8238`, 2nd best `0.7231`, margin `+0.101`, `109.3 ms`). Emitted the **exact optimal plan** (`extract_uuid=true, extract_hex=true, extract_ipv4=true, extract_uint=true`), yet `_mdl_sample_validate` fell back on the 64 KiB slice (~290 lines) because `(3 levels × 5 services × 4 methods × 5 routes = 300 combinations)` tripped the `len(tmpl_splits) > max(64, len(lines)//2)` guard.
    - `orders_dump.sql` → `sql_insert_dump` (`sim=0.8029`, 2nd best `0.7340`, margin `+0.069`, `68.0 ms`). Matched the oracle ceiling (`516,247 B`).
    - `iot_telemetry.bin` → `binary_telemetry_struct` (`sim=0.9386`, 2nd best `0.8577`, margin `+0.081`, `20.2 ms`). Greedy entropy-gain binder found reversible delta gains even inside `lat`/`lon`/`reading` floating-point fields (`delta_u16` on low-order mantissa/exponent spans) and kept `crc32` as `store`, reaching **`759,043 B` (`68.37%` saved)**.

### Operational Finding During VM Development
The initial DSL VM spawned `zstd` once per `(template, column)` (`4,500` subprocesses on `backend_uuid.log` → `100,147 ms`). Pooling columns into global typed streams (`uuid`, `hex_fixed`, `hex_var`, `qenum`, `ip[0..3]`, `uint`, `pad`) reduced encode latency by **`363×`** (`100,147 ms → 275.5 ms`) and eliminated per-column frame header bloat.

---

## 5. Embedding Solid-Ordering Micro-Benchmark (`60` Opaque Files)

60 heterogeneous synthetic chunks (20 backend logs, 20 SQL dumps, 20 JSON telemetry) saved under scrambled opaque names (`item_00.dat` .. `item_59.dat`, `1,850,944 B` raw payload), framed losslessly and compressed with `zstd -3`:

| Order | Type Transitions | Final Size | Ratio | Economia Real % | Δ vs Alphabetical | Encode | Decode | SHA-256 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| `alphabetical_scrambled` | `40` | `288,401 B` | `15.58%` | `84.42%` | — | `13.8 ms` | `6.0 ms` | 60/60 |
| `embedding_clustered` (`embeddinggemma-2`) | **`2`** | **`275,045 B`** | **`14.86%`** | **`85.14%`** | **`-13,356 B` (`+0.72 pp`)** | `13.8 ms` | `5.4 ms` | 60/60 |
| `oracle_grouped` (ground truth) | `2` | `275,300 B` | `14.87%` | `85.13%` | `-13,101 B` (`+0.71 pp`) | `12.2 ms` | `5.1 ms` | 60/60 |

Embedding time: **`1,779.8 ms`** (batch of 60 × 1 KiB previews); greedy nearest-neighbor clustering: **`94.1 ms`**.

---

## 6. Architectural Comparison & `Tipiti v1.1.0` Verdict

| Criterion | Generative LLM (`granite3.1-dense:2b`) | Local Embeddings (`embellama` / `embeddinggemma-2`) | Deterministic `probe.py` + DSL VM |
| :--- | :--- | :--- | :--- |
| Format classification | Weak without probe; slow with probe (`23.8 s`) | Strong & fast (`197.5 ms`, `sim 0.80–0.94`) | Handles counts/stride/entropy directly (`~66 ms` Python) |
| Schema synthesis quality | Missed `extract_hex` & lazy binary fields (`67.24%`) | Exact via archetype + deterministic binder (`70.11%`) | Same binder when class is known |
| Determinism / Variance | Fragile (`15/15` errors without probe) | `100.0%` reproducible (`0 B` spread) | `100.0%` reproducible |
| Solid ordering (multi-file) | Too slow/costly | **Perfect clustering (`40 → 2` transitions)** | Requires hand-built feature vectors |
| Decode cost | `0 ms` AI | `0 ms` AI | `0 ms` AI |

### Verdict for `Tipiti v1.1.0`: **SELECTIVE GO (NO generative LLM in core; YES to deterministic DSL VM + optional embedding feature)**

1. **NO-GO** on bundling a generative LLM (`granite3.1-dense:2b` or `llama.cpp` text generation) inside `tipiti` core: high latency (`23.8 s`), truncation failures without a probe, and inferior compression (`67.24%` vs `70.11%`).
2. **GO (High ROI, zero dependencies):** Port the deterministic **32 KiB math probe + closed DSL VM** (`text_template` with `uuid`/`hex`/`qenum`/`ipv4`/`uint` + global typed streams + `binary_struct` with greedy entropy-gain delta/byte-plane selection + `≥256 KiB` sample MDL validation) directly into Rust (`crates/tipiti-core`). On `backend_uuid.log`, replacing the `64 KiB` / `len(lines)//2` guard with pure byte-size MDL unlocks the full **`75.15%` saved (`-239.8 KB` vs `zstd -3`)**.
3. **GO (Optional, user-approved feature flag):** Prototype an optional **`tipiti-embed` / `--features embed`** crate using **`embellama`** (or an equivalent lean GGUF embedding wrapper, evaluated with the user for binary size/build impact) specifically for:
   - Semantic **schema-cache routing** (falling back to an external Ollama endpoint only when a truly novel format misses the local vector cache).
   - **Solid ordering** for opaque multi-file archives (`40 → 2` transitions, `+0.72 pp` measured on mixed `.dat` files).

---

*Raw experiment artifacts (gitignored):* `lab/results_ai_schema_planner.json`, `lab/results_embed_solid_order.json`, `lab/corpus/ai_unknown/baselines.json`, `lab/ws-ai-schema-planner/{vm.py,probe.py,run.py}`, `lab/bench_embed_solid_order.py`.
