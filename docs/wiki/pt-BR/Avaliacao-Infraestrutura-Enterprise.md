# Tipiti v1.5.0 — Avaliação de Infraestrutura Enterprise

**Público-alvo:** times de Engenharia de Infraestrutura, Encoding de Mídia, Storage, Observabilidade, Sistemas de ML e FinOps de empresas como **Netflix, YouTube, Spotify e xAI**.  
**Plataforma de teste:** Apple M5 (10 cores CPU, 10 cores GPU Metal 4, 32 GiB RAM unificada, macOS 27.2.1, `rustc 1.100.1`, `libzstd 1.5.7`, `ffmpeg 8.1.2`, `flac 1.5.0`, `cjxl 0.12.0`, `lz4 1.10.0`, `brotli 1.2.0`).  
**Dados de origem:** `lab/results_enterprise_market.json` (campanha comparativa complementar), `lab/lossy_qa/qa_metrics.json`, `lab/results_llm_tensor.json`, `lab/results_v04_gptoss.json` e [docs/BENCHMARKS.md](../../BENCHMARKS.md).

> **Conclusão Executiva:** O Tipiti **não** substitui codecs inter-frame de entrega final ao consumidor (`AV1`, `HEVC`, `VP9`, `Opus`). Ele **é** uma camada unificada de armazenamento e streaming sem extração (`tipiti mount`) que vence as ferramentas incumbentes onde a infraestrutura realmente consome dinheiro em escala: **logs de nuvem/observabilidade (5,7×–24,7× menores que `xz`/`zstd`/`gzip`/`lz4`)**, **checkpoints de IA `BF16` e quantizados (~10% menores que `zstd -3` e superando `zstd -19` a 188× sua velocidade de encode)**, **vídeo mezzanine lossless/near-lossless (menor que `FFV1 L3` e `Apple ProRes 422 HQ`)**, **áudio 32-bit IEEE float (onde `FLAC` falha)** e **mount NFSv3 multi-cliente (`1,12 GB/s` agregados, zero staging em disco)**.

[← Voltar para Home (PT-BR)](Home.md) · [English Edition (EN-US)](../Enterprise-Infrastructure-Evaluation.md)

---

## 1. Matriz Executiva de Encaixe (Onde o Tipiti Vence vs. Onde Manter os Codecs Atuais)

| Camada / Workload | Baseline Incumbente | Resultado Tipiti v1.5.0 | Veredito Honesto |
| --- | --- | --- | --- |
| **Logs de Nuvem / CDN / Serviços** | `lz4`, `gzip -6`, `zstd -3/-19`, `brotli -6`, `xz -6` | `53,1 KB` vs `301–1.314 KB` (`98,85%` economia) a `235 MB/s` enc / `521 MB/s` verify | **Vitória clara** — Substituir compressores genéricos em logs hot/warm/cold |
| **NDJSON Estruturado & Logs com UUID** | `zstd -3/-19`, `xz -6`, `brotli -6` | `96,85%` (NDJSON) e `75,46%` (UUID), `18–22×` mais rápido no encode que `xz`/`zstd -19` | **Vitória clara** — Ganho imediato de storage e CPU |
| **Structs Binárias de Telemetria** | `zstd -3/-19`, `brotli -6`, `xz -6` | `67,91%` vs `36,11%` (`zstd -3`) / `56,16%` (`xz -6`) | **Vitória clara** — Transformação colunar nativa (`auto/str`) |
| **Checkpoints de IA (`BF16`/`GGUF`/`MXFP4`)** | `lz4`, `gzip -1`, `zstd -1/-3/-19`, `ZipNN` | `BF16 256M`: `31,34%` vs `23,77%` (`zstd -3`); `BF16 50M`: vence `zstd -19` a **188×** a velocidade; `gpt-oss-20b MXFP4`: `-489,43 MiB` vs `zstd -3` | **Vitória clara** — Checkpointing, registries e replicação cross-region |
| **Distribuição de Binários / Libs** | `zstd -3`, `zstd -19` | `-10,1%` em 24 binários reais (`-26,6%` em Fat Mach-O; vence `zstd -19` no `btop`) | **Vitória** — Camadas de container, SDKs e rollout em frota |
| **Vídeo Mezzanine / Arquivo (`I420`/10-bit)** | `FFV1 L3`, `Apple ProRes 422 HQ` | `lossless` vence **ambos** (`-3,15 MB` vs `FFV1 L3`, `-3,63 MB` vs `ProRes HQ`); `near` é **25,4% menor** que `ProRes 422 HQ` (`48,61 dB`) | **Vitória clara** — Arquivo mestre + transcode farm sem extração |
| **Entrega Final Vídeo (CDN consumidor)** | `SVT-AV1`, `HEVC (x265)`, `H.264 (x264)`, `VP9` | `streaming` intra/block-DCT: `18,19 MB` (`36,60 dB`) vs `SVT-AV1` `8,19 MB` (`36,28 dB`) / `x265` `6,43 MB` | **Manter atuais** — AV1/HEVC/H.264/VP9 continuam melhores na borda CDN |
| **Áudio Master 32-bit IEEE Float** | `FLAC`, `lz4`, `zstd -3` | `FLAC` rejeita o formato (`exit=1`); Tipiti economiza `21,25%` lossless (`auto/aud`) ou `81,06%` (`40,06 dB` SNR) | **Vitória clara** — Arquivo de estúdio/DAW e stems |
| **Áudio 24-bit Lossless (5.1 & Banda Larga)** | `FLAC -5` | `15,95%` vs `18,08%` (banda larga, **decode 1,68× mais rápido**); `52,20%` vs `55,12%` (515 MB cinema 5.1); `48,64%` vs `36,82%` (1 GB 5.1) | **Misto / Vitória em Decode e 5.1** — Contêiner unificado e leitura mais rápida |
| **Entrega Final Áudio (CDN consumidor)** | `Opus 128k/256k`, `AAC 192k` | `Opus 128k`: `0,15 MB` vs Tipiti `streaming` `0,59 MB` (MDCT banda fixa) | **Manter atuais** — Opus/AAC continuam imbatíveis no last-mile |
| **Imagem RAW 16-bit / VFX / OpenEXR** | `PNG 16-bit`, `FFV1 L3`, `JPEG XL (d=0)` | Vence `PNG 16-bit` e `FFV1 L3` (`10–12×` mais rápido no decode que FFV1); **`JPEG XL`** é menor (`-1,9` a `-5,1 MB`), Tipiti decodifica **`2,1–5,9×` mais rápido** | **Tradeoff favorável** — Tipiti para velocidade/EXR/DPX/DNG em mount; JXL para máxima densidade fria |
| **Cloud Drives (`iCloud`, `OneDrive`, `GDrive`, `Dropbox`)** | `.zip`, `.tar.gz`, `.tar.zst` (extrair para ver) | **Visualização e play direto do `.tipiti` em repouso sem descomprimir em disco** (`HTTP 206`/`NFSv3`, RAM limitada), `store/raw` zero inflação em `HEIC`/`MP4`, dedup GPU (`56 GB/s`) | **Vitória clara de UX & Infra** — Elimina *scratch storage* e download integral antes do play |
| **Logs Frios (`AWS`, `GCP`, `Azure`)** | `gzip -6` (export padrão), `zstd -3` | `53,1 KB` vs `757 KB` `gzip -6` (**`14,3×` menor**), ingestão **`4,75×` mais rápida**, auditoria `909,5 MB/s` frio via `mount` sem descongelar/extrair | **Vitória clara** — Corta retenção de 5 anos (SIEM/LGPD) e CPU de ingestão |
| **Mídia Já Comprimida (`MP4`, `PNG`, `FLAC`)** | `store` / `zstd` | Roteado automaticamente para `store/raw` (`-0,02%` a `-0,04%` de overhead) | **Zero-Regret** — Nunca infla ativos já comprimidos |

---

## 2. Arquitetura e Escala de Streaming (`tipiti mount` NFSv3)

Pipelines tradicionais pagam o imposto **extrair-para-processar**: baixar arquivo comprimido → alocar 2–10× de NVMe temporário → descomprimir tudo → alimentar encoder/inferência → apagar temporário. O **Tipiti v1.5.0 elimina a extração** usando um servidor NFSv3 loopback embutido, somente leitura e zero-kext (`tipiti mount`), com memória limitada, cache compartilhado de GOPs/blocos, coalescing de requisições e prefetch bidirecional.

```mermaid
flowchart LR
  S["Arquivo .tipiti Comprimido (Object Store / NVMe)"] --> R["Roteador por Conteudo (MDL + Guarda Lossless)"]
  R --> C["Cache Compartilhado Limitado (--buffer-size / --cache-size)"]
  C --> N["Servidor NFSv3 Loopback (Zero-Kext, RO, Coalesced)"]
  N --> W1["Transcode Farm (ffmpeg / x264 / AV1)"]
  N --> W2["Ferramentas DAW / NLE / VFX (EXR / WAV / AVI)"]
  N --> W3["ML Loader / Analytics de Logs (BF16 / NDJSON)"]
```

**Destaques medidos de concorrência e governança de recursos (Apple M5, 10 cores, `depth=16 × 1 MiB`):**
- **6 clientes simultâneos** no mesmo `video_1080p.avi` (`2,24 GB` totais): **`1.120,12 MB/s`** agregados, `hits=2.128 [98,5%]`, `misses=1`, `coalesced=31`, `peak_inflight=267,0 MiB`, 100% SHA-256 verificado.
- **2 cabeças opostas (ida e volta)** no mesmo AVI (`0→1` vs `3→2`): **`cancelled=0`**, `fwd=[916,63, 0,14] ms`, `rev=[977,37, 0,21] ms`.
- **Justiça (*noisy-neighbor*):** flooder pesado em AVI vs 20 leituras leves HTML/MP4 → **`p50 = 0,05 ms`** (`19/20` em `0,04–0,47 ms`).
- **Teto rígido (`--cache-size 256M --buffer-size 128M`, 4 workers × 4 clientes, `1,49 GB`):** **`700,41 MB/s`** agregados com `peak_buf=178,0 MiB` e `peak_inflight=178,0 MiB`.
- **Sessão real remota no iPadOS (`ducks_720p50.y4m`, preset `streaming`):** `2.063,2 MiB` servidos em 15 streams HTTP 206, `hits=2.115 [99,9%]`, `evictions=0`, **`decode_waits=0`**.
- **Aceleração lossy no mount (`video_1080p.avi`, `373,30 MB`):** leitura fria sobe de `172,9 MB/s` (`lossless`) para **`694,1 MB/s` (`streaming`, 4,0× mais rápido)**.

---

## 3. Benchmarks Reproduzíveis de Mercado

Todas as tabelas mostram **Original | Comprimido | % do Original | Economia | Enc / Dec (MB/s) | Qualidade / Paridade**. Todos os resultados lossless passaram por verificação **SHA-256 byte-a-byte** (salvo onde indicado como decodificação de contêiner de mídia).

### 3.1 Trilha A — Vídeo Mezzanine e Entrega (Netflix / YouTube)

**Ativo:** vídeo real Xiph.org Derf `ducks_take_off_420_720p50.y4m` (`165.888.755 B` / `165,89 MB`, `1280×720`, 50 fps, 120 frames, água/movimento de alta entropia).  
*(Para o `Tipiti`, `Dec MB/s` mostra throughput frio de mount NFSv3; o throughput quente aparece em Notas.)*

| Codec / Preset | Original | Comprimido | % Original | Economia | Enc / Dec (MB/s) | Y-PSNR / SSIM-Y | Notas |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- |
| **`Tipiti lossless` (`auto/vid`)** | `165,89 MB` | **`87,95 MB`** | **`53,02%`** | **`46,98%`** | `23,6 / 37,4` | **∞ / 1,0000** | Mount quente `1.247,1 MB/s`; vence `FFV1 L3` e `ProRes HQ` |
| `FFV1 L3 (intra)` | `165,89 MB` | `91,10 MB` | `54,91%` | `45,09%` | `135,3 / 198,8` | ∞ / 1,0000 | Baseline archival lossless (`+3,15 MB` vs Tipiti) |
| `Apple ProRes 422 HQ` | `165,89 MB` | `91,57 MB` | `55,20%` | `44,80%` | `191,7 / 285,1` | `49,45 dB / 0,9983` | Mezzanine (lossy, `+3,63 MB` vs Tipiti lossless) |
| `zstd -T0 -3` | `165,89 MB` | `129,80 MB` | `78,25%` | `21,75%` | `468,5 / 511,1` | ∞ / 1,0000 | Compressor genérico (`+41,86 MB` vs Tipiti) |
| **`Tipiti near` (`q92`)** | `165,89 MB` | **`68,27 MB`** | **`41,15%`** | **`58,85%`** | `66,1 / 227,7` | `48,61 dB / 0,9978` | Quente `1.700,9 MB/s`; **25,4% menor que `ProRes 422 HQ`** |
| **`Tipiti balanced` (`q68`)** | `165,89 MB` | `28,96 MB` | `17,46%` | `82,54%` | `75,1 / 216,6` | `39,41 dB / 0,9843` | Quente `1.629,8 MB/s`; intra/block-DCT |
| **`Tipiti streaming` (`q52`)** | `165,89 MB` | `18,19 MB` | `10,97%` | `89,03%` | `77,2 / 232,5` | `36,60 dB / 0,9727` | Quente `1.420,5 MB/s`; random-access sem extração |
| `VP9 rt cpu4 CRF 30` *(entrega)* | `165,89 MB` | `10,60 MB` | `6,39%` | `93,61%` | `25,6 / 188,2` | `36,23 dB / 0,9694` | Entrega inter-frame CDN |
| `libx264 fast CRF 18` *(entrega)* | `165,89 MB` | `8,26 MB` | `4,98%` | `95,02%` | `61,2 / 345,0` | `35,61 dB / 0,9677` | Entrega inter-frame CDN |
| `SVT-AV1 p8 CRF 28` *(entrega)* | `165,89 MB` | `8,19 MB` | `4,94%` | `95,06%` | `68,8 / 257,0` | `36,28 dB / 0,9706` | Entrega inter-frame CDN |
| `libx265 fast CRF 20` *(entrega)* | `165,89 MB` | `6,43 MB` | `3,88%` | `96,12%` | `21,2 / 213,2` | `34,81 dB / 0,9621` | Entrega inter-frame CDN |
| `libx264 fast CRF 23` *(entrega)* | `165,89 MB` | `3,88 MB` | `2,34%` | `97,66%` | `78,9 / 584,9` | `32,71 dB / 0,9420` | Entrega inter-frame CDN |

**Suíte broadcast histórica de 3 clipes (`525,00 MB` Xiph.org `AVI I420` + áudio 6ch 24-bit 48 kHz, [docs/BENCHMARKS.md §9](../../BENCHMARKS.md#9-real-live-action-broadcast-video-autovid-vs-ffv1-l3--flac)):**  
`zstd -T0 -3`: `360,99 MB` (`31,24%`) · `FFV1 L3 + FLAC`: `236,01 MB` (`55,05%`) · **`Tipiti v1.2.0+` lossless**: **`225,31 MB` (`57,08%`, `-10,69 MB` vs `FFV1 L3 + FLAC`)**.

### 3.2 Trilha B — Áudio Master e Streaming (Spotify)

**Ativo B1 — `broadband_24bit.wav` (`2.880.044 B` / `2,88 MB`, 48 kHz estéreo 24-bit, acordes + transientes + ruído rosa, 10s):**

| Codec / Preset | Original | Comprimido | % Original | Economia | Enc / Dec (MB/s) | Paridade / SNR |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `lz4` | `2,88 MB` | `2,88 MB` | `100,00%` | `0,00%` | `176,0 / 275,0` | SHA-256 OK |
| `zstd -T0 -3` | `2,88 MB` | `2,88 MB` | `100,00%` | `0,00%` | `189,7 / 243,6` | SHA-256 OK |
| `FLAC -5` | `2,88 MB` | `2,36 MB` | `81,92%` | `18,08%` | `60,1 / 66,0` | PCM lossless |
| **`Tipiti lossless` (`auto/pcm`)** | `2,88 MB` | `2,42 MB` | `84,05%` | `15,95%` | `53,0 / 110,9` | **SHA-256 OK (decode `1,68×` vs FLAC)** |
| **`Tipiti near` (`q92`, MDCT-1024)** | `2,88 MB` | `1,12 MB` | `38,91%` | `61,09%` | `46,4 / 97,1` | **`55,13 dB` SNR** |
| **`Tipiti balanced` (`q68`, MDCT-1024)** | `2,88 MB` | `0,73 MB` | `25,24%` | `74,76%` | `69,9 / 71,5` | **`40,06 dB` SNR** |
| **`Tipiti streaming` (`q52`, MDCT-1024)** | `2,88 MB` | `0,59 MB` | `20,35%` | `79,65%` | `52,4 / 48,5` | **`32,66 dB` SNR** |
| `Opus 256k (ogg)` *(entrega)* | `2,88 MB` | `0,30 MB` | `10,52%` | `89,48%` | `16,2 / 33,8` | `19,25 dB` SNR de forma de onda* |
| `AAC 192k (m4a)` *(entrega)* | `2,88 MB` | `0,24 MB` | `8,44%` | `91,56%` | `7,6 / 40,9` | `24,64 dB` SNR de forma de onda* |
| `Opus 128k (ogg)` *(entrega)* | `2,88 MB` | `0,15 MB` | `5,22%` | `94,78%` | `12,0 / 23,6` | `18,25 dB` SNR de forma de onda* |

*\*Opus/AAC aplicam mascaramento psicoacústico e deslocamento de fase; o SNR amostra-a-amostra penaliza codecs perceptuais mesmo quando transparentes ao ouvido. Mantenha Opus/AAC na entrega final ao consumidor.*

**Ativo B2 — `studio_32f.wav` (`3.840.044 B` / `3,84 MB`, 48 kHz estéreo 32-bit IEEE float):**

| Codec / Preset | Original | Comprimido | % Original | Economia | Enc / Dec (MB/s) | Resultado |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `FLAC -5` | `3,84 MB` | — | — | — | — | **FALHOU (`rc=1`: `ERROR: unsupported format type 3`)** |
| `lz4` | `3,84 MB` | `3,84 MB` | `100,00%` | `0,00%` | `358,0 / 264,0` | SHA-256 OK |
| `zstd -T0 -3` | `3,84 MB` | `3,54 MB` | `92,26%` | `7,74%` | `151,4 / 219,7` | SHA-256 OK |
| **`Tipiti lossless` (`auto/aud`)** | `3,84 MB` | **`3,02 MB`** | **`78,75%`** | **`21,25%`** | `122,9 / 170,0` | **SHA-256 OK (verify `294,5 MB/s`)** |
| **`Tipiti balanced` (`q68`)** | `3,84 MB` | `0,73 MB` | `18,94%` | `81,06%` | `100,4 / 108,9` | `40,06 dB` SNR |

**Referências históricas 5.1 surround ([docs/BENCHMARKS.md §6](../../BENCHMARKS.md#6-wavpcm-audio-autopcm--real-cinema-51--large-stress-tests)):**  
- `BigBuckBunny-surround.wav` (`515,3 MB`, 6ch 24-bit real): `zstd -3` `24,95%` · `FLAC` **`55,12%`** (`231,3 MB`) · `Tipiti` `52,20%` (`246,3 MB`, `3,18s` create).  
- `audio_1gb_51_24bit.wav` (`1,05 GB`, 6ch 24-bit): `zstd -3` `35,16%` · `FLAC` `36,82%` · **`Tipiti` `48,64%`** (`539,2 MB`, `17,4 MiB` peak RSS).

### 3.3 Trilha C — Imagem RAW 16-bit e VFX (Netflix IMF / Estúdios)

Medido em fotos públicas 16-bit de `imagecompression.info/test_images/rgb16bit.zip`:

| Ativo / Codec | Original | Comprimido | % Original | Economia | Enc / Dec (MB/s) | Notas |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| **`flower_foveon.ppm`** (`lz4`) | `20,58 MB` | `19,82 MB` | `96,33%` | `3,67%` | `769,2 / 673,2` | SHA-256 OK |
| `flower_foveon.ppm` (`zstd -T0 -3`) | `20,58 MB` | `16,54 MB` | `80,40%` | `19,60%` | `184,6 / 328,6` | SHA-256 OK |
| `flower_foveon.ppm` (`PNG 16-bit`) | `20,58 MB` | `15,60 MB` | `75,83%` | `24,17%` | `13,0 / 79,8` | Lossless |
| `flower_foveon.ppm` (`zstd -T0 -19`) | `20,58 MB` | `14,71 MB` | `71,49%` | `28,51%` | `2,73 / 222,9` | SHA-256 OK (enc 9,8× mais lento) |
| `flower_foveon.ppm` (`FFV1 L3`) | `20,58 MB` | `12,55 MB` | `61,00%` | `39,00%` | `57,7 / 16,0` | Lossless (decode lento) |
| **`flower_foveon.ppm` (`Tipiti lossless`)** | `20,58 MB` | **`12,11 MB`** | **`58,84%`** | **`41,16%`** | `26,9 / 166,2` | **SHA-256 OK; decode `10,4×` vs FFV1** |
| `flower_foveon.ppm` (`JPEG XL d=0 e=5`) | `20,58 MB` | **`10,19 MB`** | **`49,53%`** | **`50,47%`** | `33,2 / 28,1` | Menor arquivo; decode `5,9×` mais lento vs Tipiti |
| **`cathedral.ppm`** (`lz4`) | `36,10 MB` | `34,74 MB` | `96,23%` | `3,77%` | `795,0 / 575,5` | SHA-256 OK |
| `cathedral.ppm` (`zstd -T0 -3`) | `36,10 MB` | `31,65 MB` | `87,67%` | `12,33%` | `107,5 / 216,7` | SHA-256 OK |
| `cathedral.ppm` (`PNG 16-bit`) | `36,10 MB` | `30,29 MB` | `83,92%` | `16,08%` | `15,1 / 77,3` | Lossless |
| `cathedral.ppm` (`zstd -T0 -19`) | `36,10 MB` | `27,64 MB` | `76,57%` | `23,43%` | `2,36 / 135,3` | SHA-256 OK (enc 13× mais lento) |
| `cathedral.ppm` (`FFV1 L3`) | `36,10 MB` | `26,72 MB` | `74,01%` | `25,99%` | `49,0 / 13,8` | Lossless (decode lento) |
| **`cathedral.ppm` (`Tipiti lossless`)** | `36,10 MB` | **`26,37 MB`** | **`73,07%`** | **`26,93%`** | `30,6 / 164,9` | **SHA-256 OK; decode `11,9×` vs FFV1** |
| `cathedral.ppm` (`JPEG XL d=0 e=5`) | `36,10 MB` | **`21,29 MB`** | **`58,98%`** | **`41,02%`** | `23,4 / 78,1` | Menor arquivo; decode `2,1×` mais lento vs Tipiti |

**Cobertura histórica adicional ([docs/BENCHMARKS.md §5 e §12.2](../../BENCHMARKS.md#122-broad-image-formats-ppmpgm-bmp-tga-tiff-dng-dpx-openexr-raw--alpha-always-lossless)):**  
- **Diretório completo de 15 fotos RAW 16-bit (`941,2 MB`, Hasselblad / Leaf Aptus):** `zstd -3` `828,8 MB` (`11,94%`) vs **`Tipiti` `661,3 MB` (`29,75%`, `62,9 / 622,7 MB/s`, `200,8 MiB` RSS)**.  
- **VFX OpenEXR e proteção de alfa:** `cinema_half_rgba.exr` (`6,30 MB`): lossless `1,08 MB` (`82,88%`), `balanced` `0,31 MB` (`54,04 dB`, **`alpha_diff=0`**). `cinema_float_rgb.exr` (`9,45 MB`): lossless `3,19 MB` (`66,22%`), `balanced` `0,01 MB` (`54,06 dB`).

### 3.4 Trilha D — Logs de Nuvem, NDJSON, UUID e Structs Binárias (Todos os Times)

| Arquivo (Original) | `lz4` | `gzip -6` | `zstd -T0 -3` | `brotli -6` | `zstd -T0 -19` | `xz -6` | **`Tipiti v1.5.0`** | Tipiti Enc / Dec / Ver |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| **`cloud_logs.log`** (`4,64 MB`) | `1,31 MB` (`71,65%`) | `757 KB` (`83,66%`) | `639 KB` (`86,21%`) | `444 KB` (`90,43%`) | `319 KB` (`93,12%`, `2,08 MB/s`) | `301 KB` (`93,50%`, `1,57 MB/s`) | **`53,1 KB` (`98,85%`, `auto/log`)** | **`234,8 / 315,5 / 520,8 MB/s`** |
| **`telemetry.ndjson`** (`257,5 KB`) | `65,3 KB` (`74,62%`) | `35,2 KB` (`86,34%`) | `40,2 KB` (`84,40%`) | `29,2 KB` (`88,66%`) | `21,8 KB` (`91,55%`, `3,42 MB/s`) | `22,5 KB` (`91,27%`, `10,1 MB/s`) | **`8,1 KB` (`96,85%`, `zstd/col`)** | `29,9 / 48,6 / 46,9 MB/s` |
| **`backend_uuid.log`** (`2,64 MB`) | `1,54 MB` (`41,68%`) | `913 KB` (`65,46%`) | `897 KB` (`66,08%`) | `855 KB` (`67,65%`) | `743 KB` (`71,90%`, `5,07 MB/s`) | `735 KB` (`72,18%`, `4,03 MB/s`) | **`648,9 KB` (`75,46%`, `auto/tpl`)** | **`89,8 / 283,5 / 353,6 MB/s`** |
| **`iot_telemetry.bin`** (`2,40 MB`) | `2,05 MB` (`14,78%`) | `1,46 MB` (`39,25%`) | `1,53 MB` (`36,11%`) | `1,28 MB` (`46,82%`) | `1,29 MB` (`46,19%`, `4,97 MB/s`) | `1,05 MB` (`56,16%`, `5,20 MB/s`) | **`770,2 KB` (`67,91%`, `auto/str`)** | **`124,4 / 249,8 / 360,3 MB/s`** |

**Fator de tamanho vs `Tipiti` em `cloud_logs.log`:** `lz4` é **`24,7×` maior**, `gzip -6` é **`14,3×` maior**, `zstd -3` é **`12,0×` maior**, `brotli -6` é **`8,4×` maior**, `zstd -19` é **`6,0×` maior** (e **113× mais lento** no encode) e `xz -6` é **`5,7×` maior** (e **149× mais lento** no encode). Todos verificados 100% SHA-256.

### 3.5 Trilha E — Checkpoints de Modelos de IA (xAI)

Medido somente-leitura em blobs reais locais Ollama `Safetensors BF16` (100% SHA-256):

| Checkpoint / Codec | Original | Comprimido | % Original | Economia | Δ vs `zstd -3` | Enc / Dec (MB/s) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **`BF16 50,6 MiB`** (`lz4`) | `53,08 MB` | `53,08 MB` | `100,00%` | `0,00%` | `+11,33 MB` | `2.009,5 / 1.571,5` |
| `BF16 50,6 MiB` (`gzip -1`) | `53,08 MB` | `42,53 MB` | `80,12%` | `19,88%` | `+0,77 MB` | `48,2 / 371,2` |
| `BF16 50,6 MiB` (`zstd -T0 -1`) | `53,08 MB` | `41,75 MB` | `78,64%` | `21,36%` | `-0,01 MB` | `2.063,7 / 1.025,3` |
| `BF16 50,6 MiB` (`zstd -T0 -3`) | `53,08 MB` | `41,76 MB` | `78,66%` | `21,34%` | — | `1.447,4 / 1.045,1` |
| `BF16 50,6 MiB` (`zstd -T0 -19`) | `53,08 MB` | `40,73 MB` | `76,72%` | `23,28%` | `-1,03 MB` | `5,28 / 380,8` |
| **`BF16 50,6 MiB` (`Tipiti auto/tns`)** | `53,08 MB` | **`37,27 MB`** | **`70,22%`** | **`29,78%`** | **`-4,48 MB` (`-10,7%`)** | **`995,1 / 957,6` (ver `2.631,5`)** |
| **`BF16 256 MiB`** (`lz4`) | `268,44 MB` | `263,50 MB` | `98,16%` | `1,84%` | `+58,87 MB` | `1.807,4 / 2.271,9` |
| `BF16 256 MiB` (`gzip -1`) | `268,44 MB` | `210,39 MB` | `78,38%` | `21,62%` | `+5,76 MB` | `42,9 / 369,5` |
| `BF16 256 MiB` (`zstd -T0 -1`) | `268,44 MB` | `204,65 MB` | `76,24%` | `23,76%` | `+0,02 MB` | `3.682,4 / 820,8` |
| `BF16 256 MiB` (`zstd -T0 -3`) | `268,44 MB` | `204,63 MB` | `76,23%` | `23,77%` | — | `2.061,9 / 838,9` |
| **`BF16 256 MiB` (`Tipiti auto/tns`)** | `268,44 MB` | **`184,31 MB`** | **`68,66%`** | **`31,34%`** | **`-20,32 MB` (`-9,9%`)** | **`720,4 / 816,8` (ver `2.287,9`)** |

**GGUF quantizado e baseline `ZipNN` (`lab/results_llm_tensor.json`, `lab/results_v04_gptoss.json`):**
- **`gpt-oss-20b-MXFP4.gguf` (`12.109.566.624 B` / `11,28 GiB`):** `zstd -3` = `11.463.774.482 B` (`5,33%`) vs **`Tipiti auto/tns` = `10.950.567.711 B` (`9,57%`, `-489,43 MiB` menor)**, 11.868 blocos verificados em `4,8s`.
- **Conjunto `Q8_0 + MXFP4` (`400,7 MB`):** `zstd -3` `94,41%` · `ZipNN` byte-2 shuffle + `zstd -3` `94,21%` · **`Tipiti H6 dexp-maxsplit` `92,34%` (`-7,47 MB` vs `ZipNN`)**.
- **24 executáveis / libs / Fat Mach-O reais (`108,79 MB`, [docs/BENCHMARKS.md §10](../../BENCHMARKS.md#10-real-executables-shared-libraries-fat-mach-o--non-executable-binaries-autobin)):** `zstd -3` `43,09 MB` vs **`Tipiti v1.3.0+` `38,76 MB` (`-10,1%`, `-26,6%` em Fat Mach-O)**.

---

## 4. Deep Dive por Workload e Modelos Paramétricos de TCO

> **Aviso importante:** os valores abaixo são **modelos paramétricos ilustrativos por 1 PB (`1.000.000 GB`) de entrada bruta**, usando preço público de referência AWS S3 Standard (`USD 0.023/GB-mês`; `USD 0.276/GB-ano`). Não representam descontos contratuais nem cotações comerciais — substitua pelas tarifas reais da sua infraestrutura (hot/warm/cold, NVMe de staging e transferência inter-região).

**Fórmula:** `Custo_Anual_Storage_USD = Raw_GB × Taxa_Retida × Tarifa_GB_Mes × 12`

### 4.1 Netflix / YouTube — Arquivo Mezzanine, Transcode Mount e Logs de Edge

- **Vídeo mezzanine / IMF (`1 PB` raw, proporções `ducks_720p50.y4m`):**
  - `Apple ProRes 422 HQ` (`55,20%` = `552,0 TB`): `USD 12,696/mês` (`USD 152,352/ano`).
  - `Tipiti near` (`41,15%` = `411,5 TB`, `48,61 dB Y-PSNR`): `USD 9,465/mês` (`USD 113,574/ano`) → **`USD 38,778/ano/PB` economizados**.
  - `FFV1 L3 (intra)` (`54,91%` = `549,1 TB`): `USD 12,629/mês` (`USD 151,552/ano`).
  - `Tipiti lossless` (`53,02%` = `530,2 TB`): `USD 12,195/mês` (`USD 146,335/ano`) → **`USD 5,217/ano/PB` economizados** com fidelidade bit-a-bit.
- **Ganho operacional na transcode farm:** `tipiti mount` elimina staging local em NVMe nos workers — leitura direta via NFSv3 loopback com `peak_buf` limitado (`178 MiB` para 4 clientes a `700,4 MB/s`) e aceleração **`4,0×`** no frio em camadas lossy/proxy (`694,1 MB/s` vs `172,9 MB/s`).
- **Logs de CDN / playback / microsserviços (`1 PB` raw, proporções `cloud_logs.log`):**
  - `gzip -6` (`16,34%` = `163,4 TB`): `USD 3,758/mês` (`USD 45,098/ano`).
  - `zstd -3` (`13,79%` = `137,9 TB`): `USD 3,172/mês` (`USD 38,060/ano`).
  - **`Tipiti auto/log` (`1,15%` = `11,5 TB`):** **`USD 265/mês` (`USD 3,174/ano`)** → **`USD 34,886/ano/PB` economizados vs `zstd -3`** (`USD 41,924/ano/PB` vs `gzip -6`).

### 4.2 Spotify — Masters 32-bit Float / 24-bit, Stems e Logs de Observabilidade

- **Contêiner único para catálogos mistos:** `FLAC` falha em IEEE 32-bit float (`rc=1`). O Tipiti cobre `WAV 8–32f`, `RF64`, `AIFF`/`AIFC` e `CAF` (1–8 canais) em um único arquivo indexado, verificado via CRC32C/XXH64 e montável com acesso aleatório.
- **CPU de decode e stems 5.1:** em PCM 24-bit banda larga, decodifica **`1,68×` mais rápido** que `FLAC -5` (`110,9` vs `66,0 MB/s`); em stress 5.1 de `1 GB`, economizou **`48,64%`** vs `36,82%` do `FLAC` usando apenas `17,4 MiB` de RSS.
- **Logs de observabilidade / playback:** mesma redução de **`12,0×`** vs `zstd -3` (`USD 34,886/ano/PB` a `USD 0.023/GB-mês`), além de `96,85%` em telemetria NDJSON.
- **Last-mile ao ouvinte:** manter `Opus` / `AAC` / `Ogg Vorbis`.

### 4.3 xAI — Checkpoints de Modelos, Logs de Cluster e Distribuição de Binários

- **Checkpoints `BF16` (`1 PB` raw, proporções `safetensors_bf16_256m`):**
  - `lz4` (`98,16%` = `981,6 TB`): `USD 22,577/mês` (`USD 270,922/ano`).
  - `zstd -3` (`76,23%` = `762,3 TB`): `USD 17,533/mês` (`USD 210,395/ano`).
  - **`Tipiti auto/tns` (`68,66%` = `686,6 TB`):** **`USD 15,792/mês` (`USD 189,502/ano`)** → **`USD 20,893/ano/PB` economizados vs `zstd -3`** e **`USD 81,420/ano/PB` vs `lz4`**.
- **Banda de replicação:** cada cópia de `1 PB` BF16 trafega **`75,7 TB` a menos** que `zstd -3` (a `USD 0.02/GB` intra-cloud, **`USD 1,514` por cópia completa**; **`USD 5,900`** vs `lz4`). Diferente de `zstd -19` (`5,28 MB/s`), o Tipiti codifica a **`720–995 MB/s`**, viável no caminho crítico de checkpoints sem travar clusters de GPU.
- **Logs/telemetria de cluster + frota:** `auto/log` (`98,85%`), `zstd/col` (`96,85%`), `auto/tpl` (`75,46%`) e `auto/str` (`67,91%`) reduzem observabilidade em `1,4×–12,0×` vs `zstd -3`; `auto/bin` corta mais **`10,1%`** em executáveis/libs.

### 4.4 Cloud Drives e Storage Consumo/Pro (Apple iCloud, Microsoft OneDrive, Google Drive, Dropbox)

- **Dor central (imposto extrair-para-visualizar):** pacotes tradicionais `.zip`/`.tar.gz`/`.tar.zst` e ativos comprimidos em repouso obrigam o servidor de preview ou o dispositivo do usuário a **baixar e descomprimir o arquivo inteiro em disco** só para abrir uma foto, ler um log ou dar play no meio de um vídeo.
- **Diferenciador principal do Tipiti — entrega sem descompressão em disco:** graças ao índice de blocos e ao `tipiti mount` (leitura por faixa de bytes `HTTP 206` / `NFSv3` em RAM limitada), o Tipiti entrega **somente os blocos do trecho visualizado** direto do contêiner comprimido — **`0 B` extraídos em disco temporário**. Validado ao vivo no iPadOS (`2.063,2 MiB` servidos em 15 streams, `99,9%` cache hit, `decode_waits=0`).
- **Contêiner misto sem penalizar arquivos já comprimidos:** `HEIC`/`JPEG`/`MP4`/`PDF` seguem em `store/raw` (zero inflação, zero CPU desperdiçada e seek imediato), enquanto ativos Pro/Enterprise na mesma pasta encolhem fortemente: RAW 16-bit (`-29,75%` na suíte Hasselblad/Leaf Aptus), `ProRes 422 HQ` (`-25,4%` em `near` a `48,61 dB`), `OpenEXR` (alfa `0` diff), `WAV`/`CAF` 32-bit float (`-21,25%` lossless onde `FLAC` falha) e SQL/NDJSON/logs (`75,46%–98,85%`).
- **Deduplicação cross-file em GPU:** fingerprinting Metal 4 (`56,05 GB/s` no Apple Silicon) elimina blocos repetidos entre revisões de projetos (`v1`, `v2`, `final`) dentro do mesmo arquivo.

### 4.5 Logs Frios em Hiperescala e Arquivos de Compliance (AWS, GCP, Azure)

Exportações padrão de logs em nuvem (CloudTrail, ALB, VPC Flow, S3 Access, GCP Logging Sink, Azure Monitor) usam **`gzip`** ou **`zstd -3`**. Em logs mistos reais (`cloud_logs.log`, `4,64 MB`), o Tipiti entrega um salto estrutural em storage, CPU de ingestão e velocidade de auditoria:

| Métrica (`cloud_logs.log`, `4,64 MB`) | `gzip -6` (padrão AWS/GCP) | `zstd -T0 -3` | **`Tipiti auto/log`** | Vantagem do Tipiti |
| --- | ---: | ---: | ---: | --- |
| Tamanho final | `757 KB` (`16,34%`) | `639 KB` (`13,79%`) | **`53,1 KB` (`1,15%`)** | **`14,3×` menor que `gzip`** · **`12,0×` menor que `zstd -3`** |
| Velocidade de ingestão (encode) | `49,4 MB/s` | `179,1 MB/s` | **`234,8 MB/s`** | **`4,75×` mais rápido que `gzip`** (menos CPU na ingestão) |
| Leitura de auditoria / compliance | Exige descompressão `.gz` | Exige descompressão `.zst` | **`909,5 MB/s` frio via `mount`** | **Zero extração em disco** para SOC / SIEM / LGPD |
| `10 PB` S3 Standard (`USD 0.023/GB-mês`) | `USD 450,984/ano` | `USD 380,604/ano` | **`USD 31,740/ano`** | **`-USD 419,244/ano` vs `gzip`** (`-USD 348,864/ano` vs `zstd -3`) |
| `10 PB` Tier Frio (`USD 0.004/GB-mês`, ex. Glacier Instant / Coldline) | `USD 78,432/ano` (`USD 392,160` / 5 anos) | `USD 66,192/ano` (`USD 330,960` / 5 anos) | **`USD 5,520/ano` (`USD 27,600` / 5 anos)** | **`-USD 72,912/ano` (`-USD 364,560` em 5 anos vs `gzip`)** |

*(Em dados estruturados: `telemetry.ndjson` cai `96,85%` — `4,3×` menor que `gzip -6`; `backend_uuid.log` cai `75,46%` — superando `xz -6` com encode `22×` mais rápido.)*

---

## 5. Segurança, Supply Chain e Verificação Formal

- **Zero crates Rust externas:** superfície de ataque mínima (`std`, `libzstd` do sistema e Metal 4 opcional em Apple Silicon).
- **Contrato estrito não-mídia (`crates/tipiti-cli/tests/lossy_contract.rs`):** mesmo com `--lossy streaming`, logs, NDJSON, texto/código, structs binárias, executáveis e tensores de IA **nunca** sofrem perda (`protected=N`).
- **Canal alfa intacto:** todos os formatos RGBA (incluindo OpenEXR float32) mantêm **`alpha_diff = 0`** em qualquer preset lossy.
- **Proteção anti-zip-bomb e integridade:** CRC32C + XXH64 por bloco (`tipiti verify`) e guarda `--max-output` no `extract` (padrão `1G`).
- **Prova formal Spock (`tlc-rs 0.3.0`):** `lab/specs/TipitiLossyStreamingQA.tla` validada exaustivamente (**3.076 estados gerados, 423 distintos, profundidade 15, 0 erros**) nos 6 invariantes (`TypeOK`, `InvNonMediaProtected`, `InvAlphaAlwaysLossless`, `InvBoundedMemory`, `InvUncontaminatedAB`, `InvMonotonicQuality`).
- **Ressalvas / Roadmap:** medições executadas em Apple M5 (`aarch64-apple-darwin`); binários Linux `x86_64` são publicados via CI (`v1.5.0`), e pilotos enterprise devem remedir em frotas Xeon/EPYC/Graviton e NVMe/object-store reais.

### 5.1 Limites Honestos no Last-Mile e Roadmap de Engenharia Middle-Mile

Por que `Tipiti streaming` gera `18,19 MB` vs `6,43–8,19 MB` em `x265`/`SVT-AV1` (vídeo) e `0,59 MB` vs `0,15–0,24 MB` em `Opus`/`AAC` (áudio)?

- **Vídeo *Last-Mile* ao Consumidor — 6 Camadas Ausentes (fora do escopo atual):**
  1. Compensação de movimento inter-frame sub-pixel (`1/4-pel`) e B-frames bidirecionais (~50–65% da diferença em cenas como `ducks_take_off`).
  2. Predição intra direcional e blocos variáveis (HEVC: 35 modos; AV1: 56 modos até `64×64` DCT/ADST vs DCT fixo `8×8` do Tipiti).
  3. Filtros *in-loop* (`Deblocking`, `SAO`, `CDEF`).
  4. Codificação de entropia adaptativa por contexto (`CABAC` / `rANS`) + otimização `RDO`.
  5. Quantização adaptativa perceptual guiada por `VMAF` / `per-title encoding`.
  6. **Barreira de ecossistema/silício:** decodificadores dedicados em hardware (`ASIC` / `VideoToolbox` / `NVDEC`), autonomia de bateria, DRM protegido em hardware (`Widevine L1`, `FairPlay`, `PlayReady`) e empacotamento ABR (`HLS`/`DASH`/`CMAF`).
- **Áudio *Last-Mile* ao Consumidor — 5 Camadas Psicoacústicas Ausentes:**
  1. Modelo psicoacústico completo em bandas Bark/ERB.
  2. Troca dinâmica de janela (*window switching*) para evitar pré-eco em transientes.
  3. Estéreo conjunto Mid/Side por banda e *Intensity/Parametric Stereo*.
  4. `SBR` / *noise filling* espectral acima de ~10 kHz.
  5. Decodificação nativa universal no OS/navegador/Bluetooth (`Opus` / `AAC`).

**Roadmap Middle-Mile de Alto ROI (onde não há trava de silício de TV nem DRM de cliente):**

| Evolução Planejada | Problema Real Resolvido | Impacto por Segmento |
| --- | --- | --- |
| **1. `tipiti mount` direto sobre S3 / GCS / R2 (HTTP Range + cache NVMe)** | Montar `.tipiti` direto do object storage sem baixar/extrair arquivos inteiros nos workers | **Altíssimo** — Netflix, YouTube, Spotify, xAI, Cloud Drives |
| **2. Aceleração SIMD / GPU (`AVX-512` / `NEON` / `CUDA` / `Metal`) no `auto/vid` lossless** | O Tipiti lossless já vence `FFV1 L3` em tamanho (`87,95` vs `91,10 MB`), mas ainda é mais lento (`23,6 / 37,4` vs `135 / 199 MB/s`) | **Altíssimo** — Vence `FFV1` em tamanho **e** velocidade |
| **3. Inter-frame leve por mini-GOP (16–32 fr) + HDR 10/12-bit & MXF/IMF** | Corta `near`/`balanced`/`streaming` ~2–3× mantendo busca rápida por GOP para *dailies* e revisão remota | **Alto** — Estúdios, broadcast, revisão estilo Frame.io |
| **4. Áudio ADM BWF / Dolby Atmos + *window switching* & M/S por banda** | Consolida masters 32-bit float + stems imersivos com preview ultraleve e acesso aleatório via mount | **Médio-Alto** — Spotify, gravadoras, pós-produção |

---

## 6. Roteiro de PoC em Produção (2 Semanas)

Execute nos seus próprios dados em menos de 1 hora:

```bash
# 1. Perfil local de CPU/GPU
./tipiti probe

# 2. Arquivo lossless + verificação de integridade (padrão SHA-256 bit-a-bit)
./tipiti create sample.tipiti <alvo> --no-dedup
./tipiti list sample.tipiti
./tipiti verify sample.tipiti

# 3. Mídia lossy opt-in (arquivos não-mídia permanecem estritamente lossless)
./tipiti create media_near.tipiti <pasta_midia> --no-dedup --lossy near

# 4. Mount streaming sem extração (NFSv3 loopback com RAM limitada)
./tipiti mount sample.tipiti --serve-only --cache-size 256M --buffer-size 128M
# Ou montagem direta somente leitura:
./tipiti mount sample.tipiti /mnt/tipiti-ro --buffer-size auto
```

- **Semana 1 (Paridade & Taxa Offline):** conferir SHA-256 em 100% dos tipos lossless e delta de tamanho/encode/decode vs `zstd -3`, `lz4`, `FFV1`, `ProRes` e `FLAC` no hardware Linux alvo.
- **Semana 2 (Soak Test de Mount Sem Extração):** múltiplos clientes `tipiti mount` alimentando `ffmpeg` / PyTorch / leitores de log sob tetos fixos de `--cache-size` e `--buffer-size` (`evictions`, `peak_buf`, `decode_waits`, latência `p99`).

---

## 7. Licenciamento Comercial e Termos Enterprise

Conforme [`LICENSE`](../../../LICENSE) (`SPDX-License-Identifier: LicenseRef-Tipiti-NC-MITNC-1.0`, Copyright © 2026 Júlio Fábio Chagas / Samuraisatoshi):

- **Uso gratuito permitido (Seção 1):** uso pessoal, pesquisa acadêmica/independente, incorporação não comercial open-source (copyleft recíproco na Seção 2) e uso self-service por profissionais autônomos em sua própria prática independente.
- **Licença comercial obrigatória (Seção 3):** implantar, embarcar, operar, empacotar, sublicenciar ou explorar o Tipiti — **ou alterar/derivar/combinar sua metodologia** (roteamento por conteúdo, pipelines de codec, streaming por GOP/bloco, buffering bidirecional, governança de recursos) — em **qualquer produto comercial ou serviço comercial público/privado de streaming, VOD, OTT, broadcast, CDN, storage em nuvem, transcoding ou infraestrutura comercial** (incluindo, sem limitação, Netflix, Disney+, YouTube, Prime Video, Apple TV+, Max, Twitch, Spotify e plataformas comparáveis) **exige Licença Comercial prévia por escrito** do detentor dos direitos.
- **Limite para autônomos/prestadores (Seção 3b):** profissionais autônomos, freelancers ou agências **não** podem usar o Tipiti ou sua metodologia para prestar serviços, consultoria ou operar pipelines para empresas comerciais de streaming sem Licença Comercial prévia por escrito.
- **Seção 4 (Cláusula MITNC-1.0):** exclusão expressa e opt-out de TDM contra Anthropic, PBC e suas Afiliadas (`Excluded Party`).

Para avaliação enterprise, autorização de piloto ou licenciamento comercial, contate o detentor dos direitos (**Júlio Fábio Chagas / Samuraisatoshi**) em [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net) ou em `https://github.com/samuraisatoshi/tipiti`.

---

*Tipiti v1.5.0 · Commit `ef90534` · Dados reproduzíveis: `lab/results_enterprise_market.json` e `docs/BENCHMARKS.md`.*
