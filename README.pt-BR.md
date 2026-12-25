<p align="center">
  <img src="docs/assets/tipiti-banner.svg" alt="Tipiti — Motor de Compressão Lossless Consciente de Conteúdo" width="760" />
</p>

# Tipiti

[English](README.md) · [Português](README.pt-BR.md)

> **Origem do nome:** *tipiti* (*tepytí* em **Tupi Antigo**, língua indígena clássica do Brasil da família Tupi-Guarani, ancestral do *Nheengatu* amazônico) é a prensa cilíndrica trançada usada no Amazonas e no Pará para espremer o excesso líquido preservando a essência intacta — celebrada no artesanato tradicional e na *Dança do Tipiti*.

O **Tipiti** é um contêiner de compressão lossless com acesso aleatório, consciência de hardware e **disco virtual somente leitura**, escrito em Rust puro (`std` + `libzstd` do sistema + aceleração opcional via Metal 4 no Apple Silicon).

## Principais Recursos

- **Auto-Codec de Tensores de IA (`GGUF v2/v3`, `Safetensors`, `.npy`)**: sem hardcoding por nome de modelo; detecta blobs sem extensão, separa expoentes/mantissas/sinais/escalas e desvia planos de alta entropia (`> 7,85 bpb`) direto para `STORE`.
- **Mídia RAW 16-bit (`RGB48`, `Bayer RGGB`, `Gray16`)**: `YCoCg-R` / `Haar-G` em `i32` + preditor híbrido 4-tap/MED + MDL por plano entre `k`-split Escape-255 (`zstd`) e `Tile64` Golomb-Rice.
- **Codec de Homologia Binária (`BIN_HOMOLOGY` / `auto/bin`)**: BCJ ARM64 `B`/`BL`/`ADRP` por *slice* (`Mach-O arm64`, `Fat Mach-O`, `ELF aarch64`) combinado com ontologia colunar de 4 streams inspirada no `v4zip` (`tokens | snp_gaps | snp_muts | literals` + literais *phase-split* de 4 B) em janelas de 16 MiB com MDL Zero-Regret (`zstd -3` / `H1` / `H2` / `H3`) — economiza **`-4,33 MB` (`-10,1%`)** vs `zstd -3` e **`-5,79 MB` (`-13,0%`)** vs `v1.2.0` em 24 binários reais (`108,8 MB`).
- **Vídeo Broadcast Lossless (`VIDEO_AVI`/`VIDEO_MEDIA` / `auto/vid`, `v1.6.0`)**: demux/remux RIFF/AVI e Y4M exato em bytes (`I420`/`YV12`/`NV12` + PCM 16/24-bit opcional) paralelizado por GOP (`6..12` frames/GOP), com ME/MC half-pel NEON/SSE2 com borda replicada (`PaddedRef`/`HpelRef`), LOCO-I Golomb-Rice 64-bit em slices (`TAG_V6_INTRA=7`), híbrido `INTER_ST` por macrobloco (`TAG_V6_INTER=8`), `tipiti extract` paralelo em RAM limitada e retrocompatibilidade 100% com `VID1`/`VID2` H5 legados — vence **`FFV1 L3`** nos 3 clipes reais Xiph.org (**`-5,58 MB` menor**, **enc `10×–16×` mais rápido**, **extract `10×–24×` mais rápido**, **`243,1 MB/s`** streaming frio NFSv3).
- **Áudio WAV/PCM Lossless (`PCM_AUDIO` / `auto/pcm`)**: PCM padrão (`1`) e `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`) `16/24-bit` (`1..8` canais) em streaming com `Mid/Side` reversível em `FL/FR` e `BL/BR` (surround 5.1), preditor linear fixo (`k=1..3`) e planos ZigZag com MDL.
- **Structs Binários de Passo Fixo (`STRUCT_AUTO` / `auto/str`)**: sonda determinística de 32 KiB detecta `header_bytes`, `stride` (`4..=96 B`) e escolhe deltas modulares (`u64`/`u32`/`u16`), `byte_planes` ou `store`.
- **Templates de Texto Generalizados (`TEXT_TEMPLATE_V2` / `auto/tpl`)**: 16 streams globais tipados extraindo UUIDv4, hexadecimais (`>=12` chars), enums entre aspas, IPv4 e inteiros DoD ZigZag.
- **Logs de Nuvem (`LOG_TEMPLATE_COL`)**: extração de templates com promoção de zero-padding por coluna (`\x01P`), `i128` DoD ZigZag varint e 4 planos de octetos IPv4.
- **NDJSON Estruturado (`ONTOLOGY_COLUMNAR`)**: codificação colunar por esquema alinhada por linha.
- **Cobertura Ampla de Mídia & Lossy Opt-In (`v1.5.0`)**: Padrão lossless (`SHA-256` exato) em **vídeo** (`AVI`, `Y4M` 8/10/16-bit, `MOV` `v210`/`2vuy`, `MKV` raw), **imagem** (`PPM`/`PGM` 8/16-bit, `BMP`, `TGA`, `TIFF`, `DNG` Bayer16, `DPX` 10/16-bit, `OpenEXR` `HALF`/`FLOAT`, `.raw`) e **áudio** (`WAV` 8–32f, `RF64`, `AIFF`/`AIFC`, `CAF` 1–8 ch). As flags opt-in `--lossy near|high|balanced|streaming`, `--quality 1..100` e `--lossy-scope all|video|image|audio` atuam apenas em mídia não comprimida (não-mídia permanece 100% lossless; canal alpha RGBA e float32 OpenEXR fica sempre bit-exato). Entrega 1080p `lossy/vid` a **`694,1 MB/s` frio** (`4,0×` vs lossless).
- **Disco Virtual Somente Leitura (`tipiti mount v1.4.0`)**: VFS em Rust puro zero-copy (`Arc<Vec<u8>>`) + NFSv3 pipelined (`RpcPool` *round-robin* justo, `write_vectored`, `pread` lock-free) com buffer bidirecional consciente de conteúdo (`--buffer-size SIZE|auto`), múltiplos playheads (`4` cursores por `(cliente, arquivo)`), `DecodeBudget` unificado de cores/RAM, `oversized_hot` com 4 slots LRU e teto `--max-clients`. Entrega vídeo 1080p lossless a **`224,4 MB/s` frio / `2,34 GB/s` quente** e **`1.120,1 MB/s` com 6 clientes simultâneos**, sem extração nem extensões de kernel.
- **Arquivos Gigantes & Hardware**: paginação em RAM limitada, deduplicação 128-bit com `--disk-swap`, guarda `--disk-headroom`, limite anti-zip-bomb `--max-output`, paralelismo CPU e Metal 4 zero-copy (`56,05 GB/s` no Apple M5).
- **Retrocompatibilidade**: grava `tipiti v1` (`TPTI\x00\x01` / `ITPT`), lê arquivos legados `.tarl` v1 (`TARL\x00\x01` / `LRAT`) e lista arquivos POSIX `ustar`. Veja [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) para a especificação completa do formato binário.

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
| **Profissionais Autônomos & Pesquisa** *(grátis)* | Mais RAW 16-bit (`-29,75%`), `WAV 32-bit float` (`-21,25%`, onde `FLAC` falha) e vídeo mezzanine (`near`: `-25,4%` vs `ProRes 422 HQ`) no mesmo SSD — abra/reproduza via `tipiti mount` com **zero extração**. |
| **Logs Frios em Nuvem (`AWS`, `GCP`, `Azure`)** | **`14,3×` menor que `gzip -6`**, **`12,0×` menor que `zstd -3`**, ingestão **`4,75×` mais rápida** e auditoria fria a `909,5 MB/s` via `mount` sem descongelar/extrair. |
| **Cloud Drives (`iCloud`, `OneDrive`, `GDrive`, `Dropbox`)** | **Visualização e play direto de contêineres `.tipiti` em repouso sem descomprimir em disco** (`HTTP 206`/`NFSv3`, RAM limitada). `HEIC`/`MP4` seguem em `store/raw` (zero inflação) e versões deduplicam em GPU (`56 GB/s`). |
| **Origem de Streaming (`Netflix`, `YouTube`, `Spotify`)** | Supera `FFV1 L3` e `ProRes 422 HQ` em mezzanine, monta a `1,12 GB/s` em 6 workers (zero staging NVMe) e comprime masters `32-bit float`. |
| **Labs de IA (`xAI`, checkpoints & frota)** | `Safetensors BF16`: `-10%` menor que `zstd -3`, vence `zstd -19` a **`188×` a velocidade** (`995 MB/s`) e economiza `-489,4 MiB` no `gpt-oss-20b MXFP4`. |
| **Last-Mile CDN Consumidor (`AV1`, `HEVC`, `Opus`)** | **Mantenha os codecs atuais.** O modo intra/block-DCT do Tipiti prioriza acesso aleatório no mount — não bitrate inter-frame de TV/celular, decodificação ASIC em hardware nem DRM (`Widevine`/`FairPlay`). Análise completa e roadmap middle-mile: **[Wiki Enterprise](https://github.com/samuraisatoshi/tipiti/wiki/Home-pt-BR)**. |

## Topologia e Demo de Streaming (`v1.4.0`)

<p align="center">
  <a href="docs/assets/tipiti-v14-streaming-mount-pt-BR.mp4">
    <img src="docs/assets/tipiti-v14-streaming-mount-pt-BR.gif" alt="Topologia Multi-Cliente do Tipiti v1.4.0 Streaming Mount" width="760" />
  </a>
  <br />
  <sub>Clique na prévia para abrir o vídeo HD completo de 32s (<a href="docs/assets/tipiti-v14-streaming-mount-pt-BR.mp4"><code>pt-BR</code></a> · <a href="docs/assets/tipiti-v14-streaming-mount-en-US.mp4"><code>en-US</code></a>, 1280×720@30fps).</sub>
</p>

- **Vídeo Lossless 1080p (`auto/vid`):** Dual playhead (frente + reverso, `cancelled=0`), **`224,4 MB/s` frio (`2,88×` tempo real)** / **`2.345 MB/s` quente**, **`1.120,1 MB/s`** agregados em 6 clientes simultâneos (`misses=1`, single-flight).
- **Imagens RAW 16-bit (`auto/r16`):** Decodificação paralela de planos `RGB48` / `Bayer16` direto em `Arc<Vec<u8>>` zero-copy — **`599,9 MB/s` frio** / **`2.195,2 MB/s` quente**.
- **App HTML & HTTP `206`:** Serve `index.html` + proxy fMP4 ao vivo (`286,1 fps`, `11,4×` tempo real) direto do `.tipiti`; fila *round-robin* mantém leituras leves em **`p50 = 0,05 ms`** sob saturação de vídeo.
- **Logs em Tempo Real (`auto/log`):** `cloud_logs.log` (`4,64 MB → 53,1 KB`, `98,85%` econ.) lido a **`909,5 MB/s` frio / `2.087,4 MB/s` quente** com pico de `4,4 MiB`.

## Benchmarks Medidos (Apple M5, 10 cores — 100% SHA-256 OK)

Os percentuais abaixo mostram a **Economia Real de Espaço** (quanto **maior**, **melhor**). Detalhes completos em [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

| Domínio / Arquivo | Original | `zstd -T0 -3` | **`tipiti v1.6.0`** | Vantagem |
|---|---:|---:|---:|---|
| Suíte real Xiph.org Y4M (`v1.6.0` SIMD, `auto/vid`) | `518,40 MB` | — | **`228,78 MB` (`55,87%`)** | **`-5,58 MB` vs `FFV1 L3`** (`186–244 MB/s` enc, **`288–515 MB/s` ext**, **`243,1 MB/s`** NFSv3) |
| 1080p `I420` AVI (`--lossy streaming`, `lossy/vid`) | `373,30 MB` | — | **`7,54 MB` (`97,98%`)** | Mount frio NFSv3: **`694,1 MB/s`** (`4,0×` vs ll) |
| `cinema_rgb16.tiff` / `half_rgba.exr` (`auto/img` / `bal`) | `4,72 / 6,30 MB` | — | **`1,95 / 1,08 MB`** ll · **`0,01 / 0,31 MB`** bal | **`57,7 / 54,0 dB`**, **alpha `0` diff** |
| `studio_24.{rf64,aiff,caf}` / `5.1 CAF` (`auto/aud`) | `2,88 / 8,64 MB` | — | **`0,14 / 0,26 MB` (`95,0 / 97,0%`)** | MDCT banda larga `bal`: **`76,02%` (`38,3 dB`)** |
| 24 binários reais (ARM64/Fat/`.dylib`/fontes, `auto/bin`) | `108,8 MB` | `43,09 MB` (`60,39%`) | **`38,76 MB` (`64,37%`)** | **`-4,33 MB` vs `zstd -3`** / **`-5,79 MB` vs `v1.2.0`** |
| Vídeos reais Xiph.org (3 `.avi` `I420` + 5.1, `auto/vid`) | `525,00 MB` | `360,99 MB` (`31,24%`) | **`225,31 MB` (`57,08%`)** | Bate **`FFV1 L3 + FLAC`** (`236,01 MB`, **`-10,69 MB` menor**) |
| Logs `cloud_logs.log` (40k linhas, `auto/log`) | `4,64 MB` | `639,2 KB` (`86,21%`) | **`53,1 KB` (`98,85%`)** | **`12,04×` menor** (`47,8×` bloco único) |
| Logs UUID/hex `backend_uuid.log` (`auto/tpl`) | `2,64 MB` | `896,7 KB` (`66,09%`) | **`648,9 KB` (`75,46%`)** | **`-247,8 KB` menor** (+9,37 pp) |
| Structs binários `iot_telemetry.bin` (`auto/str`) | `2,40 MB` | `1,53 MB` (`36,11%`) | **`770,2 KB` (`67,91%`)** | **`1,99×` menor** (+31,80 pp) |
| Áudio `sample_24bit.wav` (`auto/pcm`) | `1,44 MB` | `6,39 KB` (`99,56%`) | **`2,97 KB` (`99,79%`)** | **`2,15×` menor** |
| Áudio real 5.1 `BigBuckBunny-surround.wav` (`auto/pcm`) | `515,3 MB` | `386,8 MB` (`24,95%`) | **`246,3 MB` (`52,20%`)** | **`-140,5 MB` menor** (FLAC: `55,12%`) |
| Foto Hasselblad 16-bit `big_building.ppm` (`auto/r16`) | `234,3 MB` | `227,4 MB` (`2,94%`) | **`170,4 MB` (`27,30%`)** | Bate **`FFV1 L3`** (`26,22%`) e **`PNG16`** (`13,94%`) |
| Suíte pública `rgb16bit` (15 arq., `imagecompression.info`) | `941,2 MB` | `828,8 MB` (`11,94%`) | **`661,3 MB` (`29,75%`)** | **`2,49×` mais economia** (`200,8 MiB` RSS) |
| NDJSON `telemetry.ndjson` (`zstd/col`) | `257,5 KB` | `40,2 KB` (`84,40%`) | **`8,1 KB` (`96,85%`)** | **`4,95×` menor** |
| Foto Kodak `kodim23_rgb16.ppm` (auto `P6`, MDL) | `2,36 MB` | `1,01 MB` (`57,37%`) | **`1,01 MB` (`57,35%`)** | Bate **`PNG16`** (`1,20 MB`) e **`FFV1 L3`** (`1,41 MB`) |
| Cinema RGB48 `cinema_rgb16.raw` (`auto/r16`) | `4,72 MB` | `4,55 MB` (`3,52%`) | **`1,95 MB` (`58,74%`)** | **`2,34×` menor**, bate **`FFV1 L3`** (`2,01 MB`) |
| Sensor Bayer 14-bit `sensor_bayer14.raw` (`auto/r16`) | `6,29 MB` | `5,33 MB` (`15,25%`) | **`2,74 MB` (`56,46%`)** | **`1,95×` menor** |
| Safetensors `BF16` (256 MiB, `auto/tns`) | `256,0 MiB` | `195,1 MiB` (`23,77%`) | **`175,8 MiB` (`31,34%`)** | **`-19,4 MiB` menor** (+32% economia) |
| GGUF `glm-ocr` (`BF16`+`F16`+`F32`, `auto/tns`) | `2,07 GiB` | `1,60 GiB` (`22,51%`) | **`1,56 GiB` (`24,70%`)** | **`-46,4 MiB` menor** |
| GGUF `embeddinggemma-300M-Q8_0.gguf` (`auto/tns`) | `318,1 MiB` | `298,7 MiB` (`6,09%`) | **`294,2 MiB` (`7,51%`)** | **`-4,5 MiB` menor** (+ `mount` ao vivo OK) |
| GGUF `gpt-oss-20b-MXFP4.gguf` (`auto/tns`) | `11,28 GiB` | `10,68 GiB` (`5,33%`) | **`10,20 GiB` (`9,57%`)** | **`-489,4 MiB` menor** (+80% economia) |

## Compilação e Uso

```sh
cargo build --release
cargo test --workspace

./target/release/tipiti inspect model.gguf
./target/release/tipiti create arquivo.tipiti caminho/ [--disk-swap] [--raw-geom LxA:rgb16|bayer16|gray16] [--lossy near|high|balanced|streaming] [--quality 1..100] [--lossy-scope all|video|image|audio]
./target/release/tipiti list arquivo.tipiti
./target/release/tipiti verify arquivo.tipiti
./target/release/tipiti extract arquivo.tipiti -C saida/
./target/release/tipiti mount arquivo.tipiti /tmp/meu-disco [--buffer-size auto|64M] [--cache-size 1G] [--workers 8] [--max-clients 64] [--serve-only]
./target/release/tipiti probe
```

## Licença

Licença Source-Available Comercial e Não Comercial Copyleft (`LicenseRef-Tipiti-NC-MITNC-1.0`) — veja [LICENSE](LICENSE):

- **Uso pessoal, profissional autônomo (autosserviço) e pesquisa:** liberado gratuitamente para uso pessoal, pesquisa e uso como autosserviço na própria atuação independente (não autorizando prestar serviços comerciais, implantações de consultoria nem revender/fornecer para empresas comerciais).
- **Avaliação técnica interna não produtiva por 90 dias:** entidades comerciais (exceto Partes Excluídas da Seção 4) podem ler, compilar, auditar e executar benchmarks internos do Tipiti em ambiente isolado de testes por até 90 dias corridos gratuitamente (estritamente sem produção, tráfego de clientes ou redistribuição).
- **Distribuição como parte de outro produto não comercial:** permitida desde que esse produto também seja disponibilizado como open source sob a mesma licença.
- **Uso comercial, royalties e reserva de patentes:** uso comercial em produção, produtos, serviços, infraestrutura de streaming/VOD/OTT/CDN/armazenamento em nuvem/arquivamento frio de logs/IA e obras derivadas comerciais do software exigem licença comercial prévia e por escrito (incluindo taxas ou royalties aplicáveis). Todos os direitos de patente são expressamente reservados. Contato: [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net).
- **Cláusula MITNC-1.0 (`NO CLAUDE`):** a Seção 4 exclui a Anthropic, PBC, suas afiliadas e sistemas/modelos associados de acessar, copiar, treinar, avaliar ou usar a Obra de qualquer forma.
