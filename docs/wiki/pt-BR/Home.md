# Tipiti v1.5.0 — Wiki de Avaliação Enterprise

Bem-vindo à wiki técnica de avaliação do **Tipiti v1.5.0** — contêiner de compressão orientado ao conteúdo e disco virtual somente leitura sem extração (`tipiti mount` via NFSv3 loopback), escrito em Rust com **zero crates externas** (`libzstd` do sistema + Metal 4 opcional em Apple Silicon).

> **Idioma / Language:** [English (EN-US)](../Home.md) · **Português (PT-BR)**

## Documento Principal de Avaliação

- **[Avaliação de Infraestrutura Enterprise (PT-BR)](Avaliacao-Infraestrutura-Enterprise.md)** — Benchmarks reproduzíveis contra `ProRes 422 HQ`, `FFV1 L3`, `libx264`, `libx265 (HEVC)`, `SVT-AV1`, `VP9`, `FLAC`, `Opus`, `AAC`, `JPEG XL`, `PNG 16-bit`, `lz4`, `gzip`, `zstd (-1/-3/-19)`, `brotli`, `xz` e baseline `ZipNN` byte-2; modelos paramétricos de TCO; arquitetura `tipiti mount`; verificação formal (`tlc-rs`); roteiro de PoC de 2 semanas; e termos de licença comercial.

## Trilhas de Leitura por Time de Engenharia

| Perfil de Organização | Workloads Prioritários | Ir para Seção |
| --- | --- | --- |
| **Netflix / YouTube** (Vídeo, IMF, Fazendas de Transcode) | Vídeo mezzanine não comprimido (`AVI`/`Y4M`/`MOV`/`MKV`), RAW/VFX 16-bit (`TIFF`/`DNG`/`DPX`/`OpenEXR`), mount sem extração para transcode, logs de CDN/edge | [Matriz de Encaixe](Avaliacao-Infraestrutura-Enterprise.md#1-matriz-executiva-de-encaixe-onde-o-tipiti-vence-vs-onde-manter-os-codecs-atuais) · [Trilha A](Avaliacao-Infraestrutura-Enterprise.md#31-trilha-a--vídeo-mezzanine-e-entrega-netflix--youtube) · [Trilha C](Avaliacao-Infraestrutura-Enterprise.md#33-trilha-c--imagem-raw-16-bit-e-vfx-netflix-imf--estúdios) · [TCO: Vídeo](Avaliacao-Infraestrutura-Enterprise.md#41-netflix--youtube--arquivo-mezzanine-transcode-mount-e-logs-de-edge) |
| **Spotify** (Masters de Áudio, Stems, Observabilidade) | Masters 24-bit e **32-bit IEEE float** (`WAV`/`RF64`/`AIFF`/`AIFC`/`CAF`), stems 5.1 surround, MDCT-1024 lossy banda larga, logs de playback/serviço | [Trilha B](Avaliacao-Infraestrutura-Enterprise.md#32-trilha-b--áudio-master-e-streaming-spotify) · [Trilha D](Avaliacao-Infraestrutura-Enterprise.md#34-trilha-d--logs-de-nuvem-ndjson-uuid-e-structs-binárias-todos-os-times) · [TCO: Áudio](Avaliacao-Infraestrutura-Enterprise.md#42-spotify--masters-32-bit-float--24-bit-stems-e-logs-de-observabilidade) |
| **xAI** (Modelos Fundacionais, Clusters, Frota) | Checkpoints `Safetensors BF16` / `GGUF` (`Q8_0`/`MXFP4`), logs de cluster GPU, telemetria estruturada, distribuição de binários ARM64/Fat Mach-O | [Trilha D](Avaliacao-Infraestrutura-Enterprise.md#34-trilha-d--logs-de-nuvem-ndjson-uuid-e-structs-binárias-todos-os-times) · [Trilha E](Avaliacao-Infraestrutura-Enterprise.md#35-trilha-e--checkpoints-de-modelos-de-ia-xai) · [TCO: IA](Avaliacao-Infraestrutura-Enterprise.md#43-xai--checkpoints-de-modelos-logs-de-cluster-e-distribuição-de-binários) |
| **Cloud Drives** (`iCloud`, `OneDrive`, `GDrive`, `Dropbox`) | **Visualização e play sem descomprimir o arquivo inteiro em disco** direto de `.tipiti` em repouso, `store/raw` sem inflação em `HEIC`/`MP4`, dedup GPU (`56 GB/s`) | [Matriz de Encaixe](Avaliacao-Infraestrutura-Enterprise.md#1-matriz-executiva-de-encaixe-onde-o-tipiti-vence-vs-onde-manter-os-codecs-atuais) · [§4.4 Cloud Drives](Avaliacao-Infraestrutura-Enterprise.md#44-cloud-drives-e-storage-consumopro-apple-icloud-microsoft-onedrive-google-drive-dropbox) |
| **Logs Frios** (`AWS`, `GCP`, `Azure`) | Retenção de compliance/SIEM vs `gzip -6` / `zstd -3` (`14,3×` / `12,0×` menor, ingestão `4,75×` mais rápida, auditoria `909 MB/s` sem extrair) | [Trilha D](Avaliacao-Infraestrutura-Enterprise.md#34-trilha-d--logs-de-nuvem-ndjson-uuid-e-structs-binárias-todos-os-times) · [§4.5 Logs Frios](Avaliacao-Infraestrutura-Enterprise.md#45-logs-frios-em-hiperescala-e-arquivos-de-compliance-aws-gcp-azure) |
| **Plataforma / SRE / Segurança** | Supply chain (zero crates externas), proteção anti-zip-bomb, contrato lossless não-mídia, prova Spock (`tlc-rs`), limites honestos last-mile e roadmap middle-mile | [Arquitetura](Avaliacao-Infraestrutura-Enterprise.md#2-arquitetura-e-escala-de-streaming-tipiti-mount-nfsv3) · [Segurança & Spock](Avaliacao-Infraestrutura-Enterprise.md#5-segurança-supply-chain-e-verificação-formal) · [§5.1 Limites & Roadmap](Avaliacao-Infraestrutura-Enterprise.md#51-limites-honestos-no-last-mile-e-roadmap-de-engenharia-middle-mile) · [PoC 2 Semanas](Avaliacao-Infraestrutura-Enterprise.md#6-roteiro-de-poc-em-produção-2-semanas) · [Licenciamento](Avaliacao-Infraestrutura-Enterprise.md#7-licenciamento-comercial-e-termos-enterprise) |

## Referências no Repositório

- [Benchmarks Reproduzíveis Completos (`docs/BENCHMARKS.md`)](../../BENCHMARKS.md)
- [Notas de Release `v1.5.0`](../../releases/v1.5.0.md)
- [Licença (`LICENSE` — MITNC-1.0 + Cláusula Comercial)](../../../LICENSE)
- Contato para Licença Comercial: [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net)
- Vídeo animado da arquitetura de mount (`v1.4.0`): [PT-BR MP4](../../assets/tipiti-v14-streaming-mount-pt-BR.mp4) · [EN-US MP4](../../assets/tipiti-v14-streaming-mount-en-US.mp4)
- Vídeo de storytelling (`v1.5.0`, Autônomos e Indústria): [PT-BR MP4](../../assets/tipiti-v15-storytelling-pt-BR.mp4) · [EN-US MP4](../../assets/tipiti-v15-storytelling-en-US.mp4)

*Nota: a pasta `docs/wiki/` segue o formato padrão GitHub Wiki e está pronta para espelhamento em `samuraisatoshi/tipiti.wiki.git` após ativar a aba Wiki no GitHub.*
