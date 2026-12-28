<p align="center">
  <img src="docs/assets/tipiti-banner.svg" alt="Tipiti — Contêiner de Arquivamento por Domínio sobre zstd + Mount NFSv3 Somente Leitura" width="760" />
</p>

# Tipiti

[English](README.md) · [Português](README.pt-BR.md)

> **Origem do nome:** *tipiti* (*tepytí* em **Tupi Antigo**, língua indígena clássica do Brasil da família Tupi-Guarani, ancestral do *Nheengatu* amazônico) é a prensa cilíndrica trançada usada no Amazonas e no Pará para espremer o excesso líquido preservando a essência intacta — celebrada no artesanato tradicional e na *Dança do Tipiti*.

O **Tipiti** é um **contêiner de arquivamento por domínio sobre `zstd`** com **montagem virtual NFSv3 somente leitura (`tipiti mount`)**, escrito em Rust puro (`std` + `libzstd` do sistema + aceleração opcional via Metal 4 no Apple Silicon).
Ele não tenta substituir o `zstd` como compressor genérico de bytes: o Tipiti atua acima do `libzstd`, classifica cada arquivo por magic bytes e entropia de Shannon, aplica pré-transformações reversíveis por domínio, comprime com `libzstd` (ou desvia para `STORE` via **Zero-Regret MDL**) e monta o arquivo diretamente via loopback NFSv3 com **zero extração**.

## Casos de Maior ROI Comprovado

1. **Logs Frios & NDJSON Estruturado (Observabilidade e Arquivamento de Longo Prazo):** `LOG_TEMPLATE_COL`, `TEXT_TEMPLATE_V2`, `ONTOLOGY_COLUMNAR` e `TJ2\x01` zero-DOM (`TRANSFORM_NDJSON_V2`) separam templates repetidos, timestamps, octetos IPv4, IDs UUID/hex e esquemas JSON planos ou profundamente aninhados antes do `libzstd`. No corpus público `loghub_openssh` (`70,02 MB`, Raspberry Pi 4 ARM64, [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §1.1), o Tipiti reduz os logs para **`2,91 MB` (`95,84%` de economia)** vs `4,88 MB` (`zstd -3`) e `3,30 MB` (`xz -6`), com **encode `123×` mais rápido** que `zstd -19`. No público `gharchive_ndjson` (`63,98 MB`, Apple M5, §1.2), o `TJ2\x01` compacta JSON aninhado para **`4,19 MB` (`15,27×`, `93,45%` de economia)** — vencendo `zstd -3` (`5,74 MB`) em **`-1,55 MB` (`-27,0%`)** a `219,0 / 1.417,3 MB/s` (8T) — e mantém os dados auditáveis diretamente via `tipiti mount`, sem extrair para disco.
2. **Checkpoints de IA (`BF16` / `Safetensors` / `MXFP4` / `GGUF`):** `TENSOR_AUTO` faz o parse automático de cabeçalhos `GGUF v2/v3`, `Safetensors` e `.npy` (sem hardcoding por nome de modelo), separa expoentes, mantissas, sinais e escalas antes do `libzstd` e desvia planos quantizados de alta entropia (`> 7,85 bpb`) direto para `STORE`. Em checkpoints públicos ([docs/BENCHMARKS.md](docs/BENCHMARKS.md)), `smollm2_bf16` (`256,60 MB` Safetensors `BF16`) cai para **`180,77 MB` (`29,55%` de economia)** — menor que `zstd -3` (`200,70 MB`), `zstd -19` (`194,35 MB`) e `xz -6` (`182,28 MB`), com **encode `50×` mais rápido** que `xz -6`; `parakeet_mxfp4` (`356,35 MB`) cai para **`334,27 MB`** (`-6,37 MB` vs o melhor concorrente, mais rápido no encode que `zstd -3`); e `gpt-oss-20b-MXFP4.gguf` (`11,28 GiB`) economiza **`-489,4 MiB`** vs `zstd -3`.

## Como Funciona: Pipeline e Mount sem Extração

```text
Arquivos ─▶ Roteador (magic bytes + entropia de Shannon)
              ├─▶ Alta entropia / já comprimido ─────────────▶ STORE (Zero-Regret)
              └─▶ Pré-transformação reversível por domínio  ─▶ libzstd (ou coder do domínio)
                  (logs / NDJSON / tensores / RAW16 /          └─▶ fallback MDL para zstd/STORE
                   PCM / vídeo / binários / structs)                │
                                                                    ▼
                                                     Contêiner indexado TPTI v1 (.tipiti)
                                                                    │
                                                                    ▼
                                               tipiti mount ──▶ Loopback NFSv3 somente leitura
                                                (pread aleatório, zero extração)
```

- **Roteamento por magic bytes + entropia (`router.rs`):** inspeciona cabeçalhos e mede a entropia de Shannon para classificar cada payload automaticamente, sem depender de nomes de arquivo fixos.
- **Pré-transformações reversíveis por domínio:** expõe a estrutura interna (templates de log, colunas JSON, planos de bits de tensores, preditores de imagem/vídeo, BCJ ARM64 + homologia) para ampliar a compressão do `libzstd`.
- **`libzstd` + Zero-Regret MDL:** cada bloco transformado é comparado contra `libzstd` puro e `STORE`, gravando sempre a menor saída lossless para evitar inflação em dados incompressíveis.
- **`tipiti mount` sem extração:** o servidor NFSv3 loopback em Rust puro expõe o contêiner `TPTI v1` como disco virtual somente leitura com `pread` aleatório, cache LRU em RAM limitada e zero extensões de kernel — inspecione, audite ou faça streaming sem descomprimir o arquivo antes.

## Principais Recursos

- **Logs de Nuvem (`LOG_TEMPLATE_COL`) e Templates Generalizados (`TEXT_TEMPLATE_V2`)**: extração de templates com promoção de zero-padding por coluna (`\x01P`), `i128` DoD ZigZag varint, 4 planos de octetos IPv4 e 16 streams globais tipados extraindo UUIDv4, hexadecimais (`>=12` chars), enums entre aspas e inteiros.
- **NDJSON Estruturado (`ONTOLOGY_COLUMNAR` & `TJ2\x01` / `auto/jsn`)**: codificação colunar por esquema para JSON plano e `TRANSFORM_NDJSON_V2` zero-DOM (`TJ2\x01`) para JSON heterogêneo aninhado em blocos de `4 MiB` alinhados a linha (com roteamento por conteúdo `looks_like_ndjson`).
- **Auto-Codec de Tensores de IA (`GGUF v2/v3`, `Safetensors`, `.npy`)**: sem hardcoding por nome de modelo; detecta blobs sem extensão, separa expoentes/mantissas/sinais/escalas e desvia planos de alta entropia (`> 7,85 bpb`) direto para `STORE`.
- **Disco Virtual Somente Leitura (`tipiti mount v1.4.0`)**: VFS em Rust puro zero-copy (`Arc<Vec<u8>>`) + NFSv3 pipelined (`RpcPool` *round-robin* justo, `write_vectored`, `pread` lock-free) com buffer bidirecional consciente de conteúdo (`--buffer-size SIZE|auto`), múltiplos playheads (`4` cursores por `(cliente, arquivo)`), `DecodeBudget` unificado de cores/RAM, `oversized_hot` com 4 slots LRU e teto `--max-clients`. Entrega o clipe público Xiph.org `ducks_720p50.y4m` a **`243,1 MB/s` frio** via loopback NFSv3, sem extração nem extensões de kernel (veja [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §6 para o *stress sweep* multi-cliente da `v1.4.0`).
- **Mídia RAW 16-bit (`RGB48`, `Bayer RGGB`, `Gray16`)**: `YCoCg-R` / `Haar-G` em `i32` + preditor híbrido 4-tap/MED + MDL por plano entre `k`-split Escape-255 (`zstd`) e `Tile64` Golomb-Rice.
- **Codec de Homologia Binária (`BIN_HOMOLOGY` / `auto/bin`)**: BCJ ARM64 `B`/`BL`/`ADRP` por *slice* (`Mach-O arm64`, `Fat Mach-O`, `ELF aarch64`) combinado com ontologia colunar de 4 streams inspirada no `v4zip` (`tokens | snp_gaps | snp_muts | literals` + literais *phase-split* de 4 B) em janelas de 16 MiB com MDL Zero-Regret (`zstd -3` / `H1` / `H2` / `H3`) — economiza **`-4,33 MB` (`-10,1%`)** vs `zstd -3` e **`-5,79 MB` (`-13,0%`)** vs `v1.2.0` em 24 binários (`108,8 MB`, suíte local macOS ARM64/Fat; veja [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §8).
- **Vídeo Broadcast Lossless (`VIDEO_AVI`/`VIDEO_MEDIA` / `auto/vid`, `v1.6.0`)**: demux/remux RIFF/AVI e Y4M exato em bytes (`I420`/`YV12`/`NV12` + PCM 16/24-bit opcional) paralelizado por GOP (`6..12` frames/GOP), com ME/MC half-pel NEON/SSE2 com borda replicada (`PaddedRef`/`HpelRef`), LOCO-I Golomb-Rice 64-bit em slices (`TAG_V6_INTRA=7`), híbrido `INTER_ST` por macrobloco (`TAG_V6_INTER=8`), `tipiti extract` paralelo em RAM limitada e retrocompatibilidade 100% com `VID1`/`VID2` H5 legados — vence **`FFV1 L3`** nos 3 clipes reais Xiph.org (**`-5,58 MB` menor**, **enc `10×–16×` mais rápido**, **extract `10×–24×` mais rápido**, **`243,1 MB/s`** streaming frio NFSv3).
- **Áudio WAV/PCM Lossless (`PCM_AUDIO` / `auto/pcm`)**: PCM padrão (`1`) e `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`) `16/24-bit` (`1..8` canais) em streaming. `fast`/`balanced` usam v1 (`Mid/Side`, preditor fixo `k=1..3`, planos ZigZag MDL) por velocidade; `max-stream`/`archival` ativam v2 com LPC adaptativo por frame (`1..=12`) + Rice particionado + estéreo 4 modos + MDL por grupo contra v1 (decode inteiro puro, inspirado na [RFC 9639](https://www.rfc-editor.org/rfc/rfc9639) do IETF CELLAR).
- **Structs Binários de Passo Fixo (`STRUCT_AUTO` / `auto/str`)**: sonda determinística de 32 KiB detecta `header_bytes`, `stride` (`4..=96 B`) e escolhe deltas modulares (`u64`/`u32`/`u16`), `byte_planes` ou `store`.
- **Cobertura Ampla de Mídia & Lossy Opt-In (`v1.5.0`)**: Padrão lossless (`SHA-256` exato) em **vídeo** (`AVI`, `Y4M` 8/10/16-bit, `MOV` `v210`/`2vuy`, `MKV` raw), **imagem** (`PPM`/`PGM` 8/16-bit, `BMP`, `TGA`, `TIFF`, `DNG` Bayer16, `DPX` 10/16-bit, `OpenEXR` `HALF`/`FLOAT`, `.raw`) e **áudio** (`WAV` 8–32f, `RF64`, `AIFF`/`AIFC`, `CAF` 1–8 ch). As flags opt-in `--lossy near|high|balanced|streaming`, `--quality 1..100` e `--lossy-scope all|video|image|audio` atuam apenas em mídia não comprimida (não-mídia permanece 100% lossless; canal alpha RGBA e float32 OpenEXR fica sempre bit-exato). Na suíte pública Xiph.org de 3 clipes (`518,40 MB`, [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §2.3), `near` economiza `67,99%` (`49,03 dB` Y-PSNR, `0,996` SSIM) e `streaming` economiza `93,02%` (`38,04 dB`, `516,5 MB/s` decode).
- **Arquivos Gigantes & Hardware**: paginação em RAM limitada, deduplicação 128-bit com `--disk-swap`, guarda `--disk-headroom`, limite anti-zip-bomb `--max-output`, paralelismo CPU e Metal 4 zero-copy (`56,05 GB/s` no Apple M5).
- **Retrocompatibilidade e Segurança**: grava `tipiti v1` (`TPTI\x00\x01` / `ITPT`), lê arquivos legados `.tarl` v1 (`TARL\x00\x01` / `LRAT`) e lista arquivos POSIX `ustar`. Veja [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) para a especificação completa do formato binário e [SECURITY.md](SECURITY.md) para a política de divulgação e cobertura de fuzzing.

## Storytelling e Visão Geral (`v1.5.0`)

<p align="center">
  <a href="docs/assets/tipiti-v15-storytelling-pt-BR.mp4">
    <img src="docs/assets/tipiti-v15-storytelling-pt-BR.gif" alt="Tipiti v1.5.0 — Storytelling para Profissionais Autônomos e Indústria" width="760" />
  </a>
  <br />
  <sub>Clique para abrir o vídeo HD narrado completo (<a href="docs/assets/tipiti-v15-storytelling-pt-BR.mp4"><code>pt-BR</code></a> · <a href="docs/assets/tipiti-v15-storytelling-en-US.mp4"><code>en-US</code></a>, 1280×720@30fps).</sub>
</p>

## Onde o Tipiti se Encaixa — e Onde Não

| Segmento | Benefício Real / Limite Honesto |
| --- | --- |
| **Profissionais Autônomos & Pesquisa** *(grátis)* | Mais fotografia RAW 16-bit (`29,75%` de economia na suíte pública de 15 fotos `rgb16bit`), áudio cinema 5.1 24-bit (`52,20%` em `BigBuckBunny-surround.wav`) e vídeo broadcast lossless (`-5,58 MB` vs `FFV1 L3` no Xiph.org Y4M) no mesmo SSD — abra/reproduza via `tipiti mount` com **zero extração**. |
| **Logs Frios em Nuvem (`AWS`, `GCP`, `Azure`)** | No corpus público `loghub_openssh` (`70,02 MB`), **`2,91 MB` (`95,84%` de economia)** vs `4,88 MB` (`zstd -3`) e `3,30 MB` (`xz -6`), **encode `123×` mais rápido** que `zstd -19` (Raspberry Pi 4 ARM64, 4T) e auditoria somente leitura direta via `tipiti mount` sem extrair/descongelar. |
| **Cloud Drives (`iCloud`, `OneDrive`, `GDrive`, `Dropbox`)** | **Visualização e play direto de contêineres `.tipiti` em repouso sem descomprimir em disco** (`HTTP 206`/`NFSv3`, RAM limitada). `HEIC`/`MP4` seguem em `store/raw` (zero inflação) e versões deduplicam em GPU (`56,05 GB/s` no Apple M5). |
| **Origem de Streaming (`Netflix`, `YouTube`, `Spotify`)** | Supera `FFV1 L3` em vídeo lossless público Xiph.org (`-5,58 MB`, `243,1 MB/s` frio NFSv3 em `ducks_720p50.y4m`), oferece presets mezzanine intra/block-DCT opt-in (`near`: `49,03 dB` Y-PSNR) e suporta masters PCM 8–32-bit float. |
| **Labs de IA (checkpoints & frota)** | No corpus público `smollm2_bf16` (`256,60 MB`), **`180,77 MB` (`29,55%` de economia)** — vencendo `zstd -3`, `zstd -19` e `xz -6` com **encode `50×` mais rápido** que `xz -6` (RPi 4 ARM64); economiza `-6,37 MB` em `parakeet_mxfp4` e **`-489,4 MiB`** em `gpt-oss-20b-MXFP4.gguf`. |
| **Last-Mile CDN Consumidor (`AV1`, `HEVC`, `Opus`)** | **Mantenha os codecs atuais.** O modo intra/block-DCT do Tipiti prioriza acesso aleatório no mount — não bitrate inter-frame de TV/celular, decodificação ASIC em hardware nem DRM (`Widevine`/`FairPlay`). Análise completa e roadmap middle-mile: **[Wiki Enterprise](https://github.com/samuraisatoshi/tipiti/wiki/Home-pt-BR)**. |

## Topologia e Demo de Streaming (`v1.4.0`)

<p align="center">
  <a href="docs/assets/tipiti-v14-streaming-mount-pt-BR.mp4">
    <img src="docs/assets/tipiti-v14-streaming-mount-pt-BR.gif" alt="Topologia Multi-Cliente do Tipiti v1.4.0 Streaming Mount" width="760" />
  </a>
  <br />
  <sub>Clique na prévia para abrir o vídeo HD completo de 32s (<a href="docs/assets/tipiti-v14-streaming-mount-pt-BR.mp4"><code>pt-BR</code></a> · <a href="docs/assets/tipiti-v14-streaming-mount-en-US.mp4"><code>en-US</code></a>, 1280×720@30fps).</sub>
</p>

*Nota: a demonstração `v1.4.0` acima usa um pacote local multi-arquivo ([docs/BENCHMARKS.md](docs/BENCHMARKS.md) §6.2–§6.4); o clipe público real Xiph.org `ducks_720p50.y4m` faz streaming a **`243,1 MB/s` frio via NFSv3** na `v1.6.0` ([docs/BENCHMARKS.md](docs/BENCHMARKS.md) §2.1 / §6.1).*

- **Vídeo Lossless 1080p (`auto/vid`, demo local):** Dual playhead (frente + reverso, `cancelled=0`), **`224,4 MB/s` frio (`2,88×` tempo real)** / **`2.345 MB/s` quente**, **`1.120,1 MB/s`** agregados em 6 clientes simultâneos (`misses=1`, single-flight).
- **Imagens RAW 16-bit (`auto/r16`, demo local):** Decodificação paralela de planos `RGB48` / `Bayer16` direto em `Arc<Vec<u8>>` zero-copy — **`599,9 MB/s` frio** / **`2.195,2 MB/s` quente**.
- **App HTML & HTTP `206` (demo local):** Serve `index.html` + proxy fMP4 ao vivo (`286,1 fps`, `11,4×` tempo real) direto do `.tipiti`; fila *round-robin* mantém leituras leves em **`p50 = 0,05 ms`** sob saturação de vídeo.
- **Streaming de Logs Frios (`auto/log`, demo local):** Contêineres de logs frios fazem streaming direto via loopback NFSv3 com RAM limitada e zero extração (pico de `4,4 MiB` de buffer no benchmark local de mount da `v1.4.0`).

## Benchmarks (Corpora Públicos e Reproduzíveis — 100% SHA-256 OK)

Os percentuais abaixo mostram a **Economia Real de Espaço** (quanto **maior**, **melhor**). Script reproduzível: [benchmarks/run.sh](benchmarks/run.sh) ([benchmarks/README.md](benchmarks/README.md)). Registro histórico completo (incluindo binários locais, testes sintéticos e presets lossy): [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

### Suíte Pública Reproduzível (Linux ARM64, Raspberry Pi 4 — `./benchmarks/run.sh`)

Verificado `SHA-256` exato (`--no-dedup`, `--page-size 64M`, 4× Cortex-A72, `7.819 MiB` RAM; concorrentes `2026-12-25`, `tipiti` pós-`TJ2` `2026-12-26 @ c1267fb` + perfis `@ b851c31`; veja [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §1.1 e §1.4):

| Corpus Público | Original | `zstd -3` *(baseline)* | `zstd -19` *(enc 4T)* | **`tipiti balanced`** *(padrão)* | **`Δ vs zstd -3`** | **`tipiti max-stream`** *(`L15, 4M`)* | **`tipiti archival`** *(`L19, 16M`)* |
|---|---:|---:|---:|---:|---:|---:|---:|
| `loghub_openssh` (SSH logs) | `70,02 MB` | `4,88 MB` (`126,3 MB/s`) | `2,86 MB` (`0,4 MB/s`) | **`2,91 MB`** (`48,0 / 160,3 MB/s`) | **`-1,97 MB`** (`-40,4%`) | **`2,42 MB`** (`9,3 / 162,5 MB/s`) | **`2,14 MB`** (`0,9 / 152,4 MB/s`) |
| `gharchive_ndjson` (`auto/jsn`) | `63,98 MB` | `5,74 MB` (`74,0 MB/s`) | `3,82 MB` (`1,6 MB/s`) | **`4,19 MB`** (`18,4 / 139,1 MB/s`) | **`-1,55 MB`** (`-27,0%`) | **`3,72 MB`** (`4,1 / 142,0 MB/s`) | **`3,37 MB`** (`2,6 / 143,4 MB/s`) |
| `smollm2_bf16` (`BF16`) | `256,60 MB` | `200,70 MB` (`84,2 MB/s`) | `194,35 MB` (`1,6 MB/s`) | **`180,77 MB`** (`28,8 / 135,6 MB/s`) | **`-19,93 MB`** (`-9,9%`) | — | — |
| `parakeet_mxfp4` (`MXFP4`) | `356,35 MB` | `341,44 MB` (`64,2 MB/s`) | `341,06 MB` (`2,0 MB/s`) | **`334,27 MB`** (`80,0 / 91,6 MB/s`) | **`-7,17 MB`** (`-2,1%`) | — | — |
| `silesia` (genérico) | `202,14 MB` | `63,15 MB` (`25,1 MB/s`) | `50,39 MB` (`1,2 MB/s`) | **`63,10 MB`** (`18,0 / 165,3 MB/s`) | `-0,05 MB` (`0,0%`) | — | — |

*Comparativo completo de `gharchive_ndjson` (incluindo `lz4`, `gzip`, `brotli`, `xz` e `--block-size 32M`/`64M`, veja [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §1.4):* `balanced` (`4,19 MB`, `238,1 / 1.282,6 MB/s` M5 8T) já supera `lz4 -1` (`12,99 MB`), `gzip -6` (`9,08 MB`) e `zstd -3` (`5,74 MB`); **`max-stream` (`3,72 MB`, 17 blocos `4M` montáveis)** supera `brotli -6` (`4,07 MB`), `xz -6` (`3,96 MB`) e **`zstd -19` (`3,82 MB`)**; e **`archival --block-size 64M` (`3,00 MB`, `21,32×`, M5 8T)** vence `zstd -19` em **`-21,5%`** com decode de `787,2 MB/s`.

### Corpora Públicos de Mídia e Modelos Grandes (Apple M5, 10 cores — 100% SHA-256 OK)

| Corpus Público / Peso | Original | Concorrente de Referência | **`tipiti v1.6.0`** | Vantagem / Notas |
|---|---:|---:|---:|---|
| Suíte real Xiph.org Derf Y4M (3 clipes, `auto/vid`) | `518,40 MB` | `FFV1 L3`: `234,38 MB` (`54,79%`) | **`228,78 MB` (`55,87%`)** | **`-5,58 MB` vs `FFV1 L3`** (`186–244 MB/s` enc, `288–515 MB/s` ext, `243,1 MB/s` NFSv3 frio) |
| Vídeos reais Xiph.org AVI + BigBuckBunny 5.1 (`auto/vid`) | `525,00 MB` | `FFV1 L3 + FLAC`: `236,01 MB` (`55,05%`) | **`225,31 MB` (`57,08%`)** | **`-10,69 MB` menor** (`zstd -3`: `360,99 MB`) |
| `BigBuckBunny-surround.wav` (5.1 24-bit, `auto/pcm`) | `515,3 MB` | `zstd -3`: `386,8 MB` (`24,95%`) · `FLAC`: `231,3 MB` (`55,12%`) | **`246,3 MB` (`52,20%`)** | **`-140,5 MB` vs `zstd -3`** (a 2,9 pp do `FLAC`) |
| Suíte pública `rgb16bit` (15 fotos, `imagecompression.info`) | `941,2 MB` | `zstd -3`: `828,8 MB` (`11,94%`) | **`661,3 MB` (`29,75%`)** | **`-167,5 MB` vs `zstd -3`** (`200,8 MiB` RSS); `big_building.ppm` vence `FFV1 L3` (`27,30%` vs `26,22%`) |
| Kodak `kodim23_rgb16.ppm` (`P6` expandido, MDL) | `2,36 MB` | `PNG16`: `1,20 MB` · `FFV1 L3`: `1,41 MB` | **`1,01 MB` (`57,35%`)** | Zero-Regret MDL escolhe `zstd/raw`, vencendo `PNG16` e `FFV1 L3` |
| `gpt-oss-20b-MXFP4.gguf` (GGUF `MXFP4`, `auto/tns`) | `11,28 GiB` | `zstd -3`: `10,68 GiB` (`5,33%`) | **`10,20 GiB` (`9,57%`)** | **`-489,4 MiB` menor** |
| `glm-ocr` (GGUF `BF16`+`F16`+`F32`, `auto/tns`) | `2,07 GiB` | `zstd -3`: `1,60 GiB` (`22,51%`) | **`1,56 GiB` (`24,70%`)** | **`-46,4 MiB` menor** |
| `embeddinggemma-300M-Q8_0.gguf` (GGUF `Q8_0`, `auto/tns`) | `318,1 MiB` | `zstd -3`: `298,7 MiB` (`6,09%`) | **`294,2 MiB` (`7,51%`)** | **`-4,5 MiB` menor** (+ `mount` ao vivo OK) |

## Trade-Offs de Velocidade e Roadmap

### Status Atual de SIMD e Trade-Offs de Throughput

Na `v1.8.0`, SIMD explícito sem dependências externas via `std::arch` está implementado **tanto** na estimação de movimento e interpolação half-pel de vídeo lossless em [`crates/tipiti-core/src/video_simd.rs`](crates/tipiti-core/src/video_simd.rs) (`ARM64` NEON e baseline `x86_64` SSE2) **quanto** nas pré-transformações de tensores de IA (`BF16`/`F32`/`MXFP4` + shuffle stride-2/stride-4) em [`crates/tipiti-core/src/tensor_simd.rs`](crates/tipiti-core/src/tensor_simd.rs) e [`crates/tipiti-core/src/tensor_simd_x86.rs`](crates/tipiti-core/src/tensor_simd_x86.rs) (`ARM64` NEON, `x86_64` SSE2 e dispatch em runtime para **`AVX2`**). Todas as demais pré-transformações por domínio (logs/NDJSON, RAW 16-bit, áudio PCM, homologia binária, structs e DCT/MDCT) rodam em **Rust escalar** antes do `libzstd` (que usa suas próprias rotinas em C/assembly na etapa final; no Apple Silicon há ainda Metal 4 opcional para fingerprinting de deduplicação).

| Domínio | Motor de Pré-Transformação (`v1.8.0`) | Throughput Enc / Dec | Onde a Economia Compensa |
| --- | --- | --- | --- |
| **Logs Frios (`auto/log`, `auto/tpl`)** | Rust escalar + `libzstd` | `49,2 / 170,9 MB/s` *(RPi 4 4T, `loghub_openssh`)* | Alto ROI para arquivamento frio (`123×` mais rápido no enc que `zstd -19`, vence `xz -6`) |
| **Checkpoints de IA (`auto/tns`)** | `std::arch` NEON/SSE2/`AVX2` em runtime (`tensor_simd*.rs`) + `libzstd` | `450–532 / 433–655 MB/s` *(Xeon 8T `AVX2`, `+16,2%` enc / `+16,9%`–`+45,8%` dec)* | Alto ROI (`47×` mais rápido no enc que `xz -6` em `qwen25_bf16`; kernels M5 `9,1×–13,3×`; RPi 4 até `-21,8%` dec) |
| **Vídeo Lossless (`auto/vid`)** | `std::arch` NEON/SSE2 (`video_simd.rs`) + slices paralelos | `186–244 / 288–515 MB/s` *(M5 10c, Xiph.org)* | Vence `FFV1 L3` em tamanho e velocidade de decode (`243,1 MB/s` NFSv3 frio) |
| **Áudio PCM (`auto/pcm` v1/v2)** | Rust escalar (`v1` padrão; `v2` LPC adaptativo + Rice em `max-stream`/`archival`) | `165,6 / 292,5` (v1) · `4,9 / 144,1 MiB/s` (v2) *(M5 1T, subset 56 faixas)* | `v2` economiza `-10,09%` vs `v1` (vence `v1` `56/56`, `< FLAC -8` `52/56`) mantendo blocos buscáveis |
| **RAW 16-bit (`auto/r16`)** | Rust escalar + `libzstd` | `~56–63 / 216–696 MB/s` *(M5 10c, `rgb16bit`)* | Forte economia (`29,75%` vs `11,94%` `zstd -3`); encode limitado por lifting/MED escalar |
| **Binários (`auto/bin`)** | Rust escalar + `libzstd` | `11,7 / 192,2 MB/s` *(M5 10c, suíte local 24 binários)* | Indicado para arquivo frio de releases/artefatos (`-10,1%` vs `zstd -3`), não caches quentes de build |
| **NDJSON Aninhado (`auto/jsn`, `TJ2\x01`)** | Rust escalar + `libzstd` | `219,0 / 1.417,3 MB/s` *(M5 8T, `gharchive_ndjson`)* | **`-27,0%` menor** que `zstd -3` (`15,27×` vs `11,15×`), próximo de `brotli -6` |
| **Genérico (`silesia`)** | Sonda MDL escalar + `libzstd` | `18,2 / 165,8 MB/s` *(RPi 4 4T)* | MDL Zero-Regret adiciona overhead no encode genérico mantendo paridade com `zstd -3` |

### Roadmap de Otimização SIMD (`x86_64` AVX2/AVX-512 & `ARM64` NEON)

- **Structs & Tensores `AVX-512` (`struct_codec.rs`, `tensor_simd_x86.rs`):** SIMD NEON/SSE2/`AVX2` em runtime para `BF16`/`F32`/`MXFP4` + shuffle stride-2/4 entregue na `v1.8.0` (`CD-111`/`CD-113`); estender com dispatch `AVX-512` e vetorizar o shuffle de planos de bytes em `struct_codec.rs`.
- **Logs & NDJSON Aninhado (`log_template.rs`, `ndjson_codec.rs`):** varredura SIMD de delimitadores/tokens (`NEON`/`AVX2`) para acelerar a ingestão escalar de `TJ2\x01` e templates de log em grandes frotas.
- **Mídia, Binários & Vídeo AVX2 (`raw16_codec.rs`, `pcm_codec.rs`, `pcm_lpc.rs`, `bin_homology.rs`, `video_simd.rs`):** evoluir `video_simd.rs` além do baseline SSE2 com dispatch em runtime `AVX2`/`AVX-512`; vetorizar lifting `YCoCg-R`/MED 16-bit, planos ZigZag/LPC de PCM e varredura das janelas de homologia.

### Publicação de `tipiti-core` como Crate de Biblioteca Rust

[`crates/tipiti-core`](crates/tipiti-core/Cargo.toml) já é agnóstica a SO/GPU, não possui dependências externas do crates.io (`std` + `libzstd` do sistema), aplica `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]` e expõe `ArchiveReader`, `ArchiveWriter`, `ReaderLimits`, `router::classify`, `vfs` e os codecs de domínio. O próximo passo planejado é estabilizar e documentar a API pública em SemVer (além de avaliar um modo opcional `vendored-zstd`) para que sistemas Rust de storage, observabilidade e IA incorporem contêineres `TPTI v1` e o VFS somente leitura diretamente, sem invocar a CLI, sob os termos de [LICENSE](LICENSE).

## Perfis de Compressão, Tamanhos de Bloco e Config YAML

Escolha o trade-off entre velocidade, densidade e seek aleatório com `--profile` (ou sobrescreva direto com `--level 1..19` e `--block-size 64K..128M`, limitado a `--page-size`):

| Perfil | Padrões | Melhor Para | Trade-Off |
| --- | --- | --- | --- |
| `fast` | `level 1`, `block 1M` | Ingestão rápida, seek fino | Gravação mais rápida, arquivo um pouco maior |
| `balanced` *(padrão)* | `level 3`, `1M` (`4M` NDJSON, `16M` bin) | Uso geral + `tipiti mount` | Equilíbrio entre taxa, velocidade e acesso aleatório |
| `max-stream` | `level 15`, `block 4M` | Gravar 1×, montar/ler muitas vezes | Encode mais lento; vence `zstd -19` em logs/NDJSON mantendo seek `4M` e decode rápido |
| `archival` | `level 19`, `block 16M` *(até `64M`)* | Backup / transferência fria | Densidade máxima (`-21,5%` vs `zstd -19` em `64M`), encode lento, seek grosso |

Para pipelines recorrentes com regras por tipo (`logs`, `ndjson`, `tensors`, `video`, `image`, `audio`, `binary`, `generic`), gere e passe um YAML explícito (sem auto-descoberta; também aceita a variável `TIPITI_CONFIG`):

```sh
./target/release/tipiti config init tipiti.yaml
./target/release/tipiti config hash tipiti.yaml
./target/release/tipiti config check tipiti.yaml [--sha256 <HEX>] [--md5 <HEX>]
./target/release/tipiti create backup.tipiti /data --config tipiti.yaml --objective cold-audit [--config-sha256 <HEX>] [--config-md5 <HEX>]
# Precedência: flags CLI > regra por tipo no objetivo > base do objetivo > defaults > balanced.
# Regras lossy em tipos não-mídia são rejeitadas na validação. Prefira SHA-256 ao MD5 legado.
```

Especificação estrita do esquema YAML e manual para LLM agents: [docs/CONFIG_YAML_SPEC.md](docs/CONFIG_YAML_SPEC.md).

Os binários standalone também trazem toda a documentação para agentes embutida (`agent`, `yaml`, `profiles`, `crypto`, `mount`, `format`) com **hash SHA-256 gerado no build e verificação em tempo constante no runtime** (além de bloqueio de caracteres invisíveis/BiDi/escape) para evitar adulteração em memória/binário e *prompt injection*:

```sh
./target/release/tipiti help                    # índice de tópicos + manifest_sha256
./target/release/tipiti help yaml               # (ou: ./target/release/tipiti --help yaml)
./target/release/tipiti help --manifest         # tabela SHA-256 completa por tópico
./target/release/tipiti help yaml --expect-manifest <64-HEX>   # fixa o manifesto externo
```

## Instalação (Homebrew e Binários Prontos)

Instale em outros computadores sem clonar o repositório nem compilar Rust localmente:

```sh
# macOS (binário pronto em Apple Silicon; Intel compila da fonte) e Linux (x86_64 e ARM64 / Raspberry Pi >= 4 prontos)
brew install samuraisatoshi/tap/tipiti
tipiti --version
tipiti probe
```

Binários prontos (`aarch64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`) e `SHA256SUMS` também estão disponíveis em [GitHub Releases](https://github.com/samuraisatoshi/tipiti/releases/latest).

## Compilação a partir da Fonte e Uso

Requer **Rust `1.88+`** (`edition = "2024"`; instale via [`rustup`](https://rustup.rs) — pacotes de distro como `rustc 1.85.1` do Debian 13 ficam abaixo da MSRV) e `libzstd` do sistema (`brew install zstd` no macOS, `sudo apt-get install libzstd-dev` no Ubuntu/Debian).

```sh
cargo build --release
cargo test --workspace

./target/release/tipiti inspect model.gguf
./target/release/tipiti create arquivo.tipiti caminho/ [--profile fast|balanced|max-stream|archival] [--level 1..19] [--block-size 4M] [--config tipiti.yaml --objective cold-audit] [--config-sha256 HEX] [--config-md5 HEX] [--disk-swap] [--raw-geom LxA:rgb16|bayer16|gray16] [--lossy near|high|balanced|streaming] [--quality 1..100] [--lossy-scope all|video|image|audio]
./target/release/tipiti config init [tipiti.yaml] [--force]
./target/release/tipiti config hash tipiti.yaml
./target/release/tipiti config check tipiti.yaml [--sha256 HEX] [--md5 HEX]
./target/release/tipiti list arquivo.tipiti
./target/release/tipiti verify arquivo.tipiti
./target/release/tipiti extract arquivo.tipiti -C saida/
./target/release/tipiti mount arquivo.tipiti /tmp/meu-disco [--buffer-size auto|64M] [--cache-size 1G] [--workers 8] [--max-clients 64] [--serve-only]
./target/release/tipiti probe
```
> **Dica para RAW:** Formatos com cabeçalho (`DNG`, `TIFF`, `PPM`, `PGM`, `EXR`, `DPX`) são detectados automaticamente. Arquivos `.raw` sem cabeçalho precisam de `--raw-geom LxA:MODO` (ex.: `4096x2160:rgb16le`) para ativar o codec dedicado `auto/r16`.

## Criptografia Híbrida Pós-Quântica (`ML-KEM-1024` + `X25519` + `ChaCha20-Poly1305`)

Proteja arquivos `.tipiti` com **Compress-then-Encrypt** (envelope `TPQE v1`, AEAD por bloco, metadados de bloco zerados em disco, Índice Central criptografado e `tipiti mount` direto na RAM sem extração), isolado em `crates/tipiti-crypto` com crates auditadas RustCrypto (mantendo `tipiti-core` com zero dependências externas):

```sh
./target/release/tipiti keygen -o backup.key > backup.pub      # identidade 0600 + tipiti1pub:...
./target/release/tipiti create cofre.tipiti /data --recipient backup.pub [--passphrase-file pass.txt]
./target/release/tipiti list cofre.tipiti --identity backup.key
./target/release/tipiti verify cofre.tipiti --identity backup.key
./target/release/tipiti extract cofre.tipiti -C saida/ --identity backup.key
./target/release/tipiti mount cofre.tipiti /tmp/meu-disco --identity backup.key
```
Suporta múltiplos destinatários (`--recipient`), senha forte `Argon2id` (`--passphrase-file` / `--encrypt` com `TIPITI_PASSPHRASE`) e `TIPITI_IDENTITY`. A deduplicação padrão é desativada automaticamente em arquivos criptografados (exceto se `--dedup` for passado explicitamente).

## Licença

Licença Source-Available (Uso Pessoal, Pesquisa e Profissional Autônomo + Cláusula `MITNC-1.0`) e Licenciamento Comercial (`LicenseRef-Tipiti-MITNC-1.0`) — veja [LICENSE](LICENSE):

- **Gratuito para uso pessoal, pesquisa e profissional autônomo (+ teste de 30 dias para empresas):** pessoas físicas — incluindo uso acadêmico/educacional, organizações sem fins lucrativos e **profissional autônomo** (atuação estritamente individual, sem equipe ou funcionários, usando o Tipiti no próprio fluxo de trabalho) — podem usar, modificar e distribuir o Tipiti gratuitamente. Empresas podem realizar um **período único de avaliação interna de 30 dias** (proibido deploy em produção, uso operacional real ou atendimento a clientes/usuários finais).
- **Licenciamento comercial obrigatório após o teste ou em produção:** empresas, sociedades, estúdios ou agências com equipe, provedores SaaS/nuvem, serviços gerenciados, órgãos empresariais governamentais e produtos comerciais exigem **Licença Comercial paga** em contrato separado (ou devem remover suas cópias ao término dos 30 dias de avaliação). **Assinaturas de Suporte Enterprise** opcionais (modelo inspirado em Red Hat / Canonical Ubuntu: SLAs de produção, backports de segurança LTS, binários certificados, atestação PQC/compliance, engenharia de codecs sob medida, indenização e licenciamento oficial da marca) também estão disponíveis — contato [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net).
- **Reserva de marca:** o nome "Tipiti", logotipos e identidade visual oficial são reservados; forks modificados ou distribuições comerciais de terceiros não podem sugerir origem ou certificação oficial sem autorização por escrito.
- **Cláusula `MITNC-1.0` (`NO CLAUDE`) contra scraping/treinamento:** a Seção 4 impede a Anthropic, PBC, suas afiliadas e crawlers/pipelines associados de fazer scraping, ingestão, treinamento ou avaliação sobre a Obra. Usuários e contribuidores independentes **podem** usar suas ferramentas de IA (incluindo Claude/Opus com *opt-out* de treinamento) para fins não-Anthropic e contribuir via PR (`inbound = outbound`, sem CLA separado).
