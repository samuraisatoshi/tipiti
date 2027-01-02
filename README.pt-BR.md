<p align="center">
  <img src="docs/assets/tipiti-banner.svg" alt="Tipiti — Esprema o excesso. Preserve a essência. Acesse sem explodir o disco." width="760" />
</p>

# Tipiti

[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.25822429.svg)](https://doi.org/10.5281/zenodo.25822429)
[![Release](https://img.shields.io/github/v/release/samuraisatoshi/tipiti)](https://github.com/samuraisatoshi/tipiti/releases/latest)
[![License: AGPL v3 + Commercial](https://img.shields.io/badge/License-AGPL--3.0%20%2B%20Commercial-1B3B6F.svg)](LICENSE)

[English](README.md) · [Português](README.pt-BR.md) · [Wiki](https://github.com/samuraisatoshi/tipiti/wiki/Home-pt-BR) · [Releases](https://github.com/samuraisatoshi/tipiti/releases/latest) · [Tour em Vídeo](https://youtu.be/EsXlo8ZpgZs) · [Artigo (DOI)](https://doi.org/10.5281/zenodo.25822429)

> **Esprema o excesso. Preserve a essência. Acesse sem explodir o disco.**
>
> *Tipiti* (*tepytí* em **Tupi Antigo**) é a prensa cilíndrica amazônica usada para espremer o excesso de líquido preservando a essência intacta — celebrada no artesanato tradicional e na folclórica *Dança do Tipiti*.

O **Tipiti** é um contêiner de arquivamento inteligente que reconhece o que cada arquivo realmente é — fotos RAW, áudio de estúdio, masters de vídeo, logs ou modelos de IA — para comprimir muito mais que ZIP/zstd **sem perder um único bit**. Melhor ainda: com `tipiti mount`, você navega, consulta, assiste ou importa arquivos direto do contêiner **sem descompactar nada para o disco**.

---

## Veja em Ação

<p align="center">
  <a href="https://youtu.be/EsXlo8ZpgZs">
    <img src="docs/assets/tipiti-youtube-thumbnail.png" alt="Assista ao tour de 10 minutos do Tipiti no YouTube" width="760" />
  </a>
  <br />
  <sub><a href="https://youtu.be/EsXlo8ZpgZs">▶ Assista ao tour de 10 minutos no YouTube</a> (áudio em inglês com legendas) — ontologia, entropia de Shannon, casos reais e tutorial ao vivo.</sub>
</p>

| Roteamento por Entropia (Zero Inflação) | `tipiti mount` ao Vivo (Zero Extração) |
| :---: | :---: |
| <img src="docs/assets/tipiti-entropy-routing.gif" alt="Demonstração de roteamento por entropia de Shannon" width="370" /> | <img src="docs/assets/tipiti-live-mount-demo.gif" alt="Importação de banco em duas janelas via NFSv3 sem descompactar" width="370" /> |
| <sub>Dados estruturados são espremidos por domínio; MP4/HEIC já comprimidos passam intactos sem inflar.</sub> | <sub>Só os blocos ativos acordam na RAM — importe bancos ou navegue em vídeos sem despejar arquivos temporários no SSD.</sub> |

<sub>Quer ver mais demonstrações? Acesse a <a href="https://github.com/samuraisatoshi/tipiti/wiki/Galeria-de-Videos-e-Demos-pt-BR">Galeria de Vídeos e Demos</a> na Wiki.</sub>

---

## Que Problema o Tipiti Resolve?

Compressores genéricos tratam um ensaio fotográfico do mesmo jeito que um log de servidor. O Tipiti atua como uma prensa inteligente adaptada a cada tipo de dado:

| Perfil | A Dor do Dia a Dia | Como o Tipiti Resolve |
| --- | --- | --- |
| **Fotógrafos & Videomakers** | *"Meu SSD lotou depois do offload dos cartões SD/CFexpress e não posso perder qualidade."* | Encolhe RAW 16-bit (`-29,8%`), vídeo broadcast lossless (menor que `FFV1 L3`) e áudio 5.1 24-bit (`-52,2%`) mantendo `SHA-256` idêntico — e abre tudo direto via `tipiti mount`. |
| **Dados, SRE & DevOps** | *"Descompactar gigabytes de logs frios ou dumps de banco para auditar/importar estoura o disco."* | Reduz logs em até **`32,7×`** (`120×` mais rápido no encode que `zstd -19` em RPi 4) e JSON aninhado em `-27%` vs `zstd -3`. Audite ou importe SQL direto do `tipiti mount`. |
| **Times de IA & ML** | *"Checkpoints `BF16` / `GGUF` / `Safetensors` devoram disco e banda, e `zstd` mal comprime."* | Detecta tensores automaticamente sem configuração (`-489 MiB` no `gpt-oss-20b`, `49×` mais rápido que `xz -6` em `smollm2_bf16`, `450–532 MB/s` em Xeon AVX2). |
| **Estúdios, Áudio & Nuvem** | *"Misturar `MP4`/`HEIC`/`JPEG` com masters brutos gasta CPU e ainda infla o pacote."* | Arquivos já comprimidos passam intactos (**zero inflação**), com deduplicação e criptografia pós-quântica opcional (`TPQE v1`). |
| **Limite Honesto** | *Entrega final ao consumidor (`AV1`, `HEVC`, `Opus` + DRM em celulares/TVs)* | Mantenha seus codecs de entrega atuais. O Tipiti brilha em masters, arquivamento frio e leitura imediata sem extração. |

---

## Instalação por Plataforma

### Homebrew (Recomendado — macOS & Linux)
Binários prontos para **macOS Apple Silicon**, **Linux `x86_64`** e **Raspberry Pi ≥ 4 (`ARM64`)** (macOS Intel compila da fonte):
```sh
brew install samuraisatoshi/tap/tipiti
tipiti --version
```

### Conda (Ambientes Python / Dados / ML)
Instale imediatamente pelo canal [`prefix.dev` (`samuraisatoshi/tap`)](https://prefix.dev/channels/@samuraisatoshi/tap) (publicado automaticamente a cada release via `rattler-build`):
```sh
conda install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
# ou com pixi
pixi global install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
tipiti --version
```
<sub>A submissão ao `conda-forge` segue em revisão em [`conda-forge/staged-recipes#36470`](https://github.com/conda-forge/staged-recipes/pull/36470) — após aprovação, `conda install -c conda-forge tipiti` funcionará sem informar a URL do canal. Veja [`packaging/conda/README.md`](packaging/conda/README.md).</sub>

### Windows (`x86_64` e `ARM64` — `.zip` Standalone, Zero DLLs)
Baixe `tipiti-v<ver>-x86_64-pc-windows-msvc.zip` ou `tipiti-v<ver>-aarch64-pc-windows-msvc.zip` em [**Releases → Latest**](https://github.com/samuraisatoshi/tipiti/releases/latest), ou use os manifestos em [`packaging/`](packaging/):
- **Scoop:** `scoop install packaging/scoop/tipiti.json`
- **Winget:** `winget install --manifest packaging/winget/samuraisatoshi.tipiti`
- **Nota de mount:** `tipiti mount --serve-only` expõe NFSv3 TCP loopback (compatível com Windows Client for NFS ou WSL2; **não usa SMB**).

### Binários Prontos (GitHub Releases)
Baixe o pacote da sua plataforma (`aarch64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` ou `aarch64-pc-windows-msvc`) junto com `SHA256SUMS` em [**Releases → Latest**](https://github.com/samuraisatoshi/tipiti/releases/latest).

> **Precisa compilar da fonte, rodar em Docker/containers ou corrigir problemas do ambiente?** Veja o [**Guia de Instalação e Fixes por Plataforma**](docs/SETUP_GUIDE.md).

---

## Guia Rápido em 5 Minutos

Siga estes cinco passos em qualquer pasta — sem precisar criar arquivo de configuração:

```sh
# 1. Veja o hardware detectado (cores de CPU, SIMD, GPU Metal/OpenCL)
tipiti probe

# 2. Comprima uma pasta automaticamente pelo conteúdo real (não pela extensão)
tipiti create ensaio.tipiti ./raw_offload/

# 3. Confira a integridade (bytes reservados, CRC32C, XXH64 e decode total)
tipiti verify ensaio.tipiti

# 4. Navegue, assista ou consulte SEM descompactar nada no disco
tipiti mount ensaio.tipiti /tmp/meu-disco

# 5. Restaure os arquivos originais bit a bit (rollback atômico em caso de erro)
tipiti extract ensaio.tipiti -C ./restaurado/
```

---

## Receitas Prontas (Copie e Cole por Caso de Uso)

<details>
<summary><b>1. Fotógrafos & Videomakers (RAW 16-bit, Y4M/AVI, mount sem extração)</b></summary>

Formatos com cabeçalho (`DNG`, `TIFF`, `PPM`, `PGM`, `EXR`, `DPX`, `Y4M`, `AVI`) são detectados automaticamente. Para `.raw` puro de sensor (sem cabeçalho), informe `--raw-geom`:
```sh
tipiti create ensaio.tipiti ./card_offload/ --profile archival
tipiti create sensor.tipiti ./dump.raw --raw-geom 4096x2160:rgb16le
tipiti mount  ensaio.tipiti /tmp/ensaio-mnt   # Abra direto no app (0 B extraídos!)
```
</details>

<details>
<summary><b>2. Times de IA & ML (GGUF, Safetensors e blobs Ollama sem extensão)</b></summary>

O Tipiti lê o cabeçalho do tensor automaticamente — mesmo em arquivos sem extensão:
```sh
tipiti inspect ./model.gguf                                # Veja o layout detectado
tipiti create model.tipiti ./model.gguf --profile balanced # Rápido (padrão)
tipiti create model.tipiti ./model.gguf --profile archival # Máxima redução
```
</details>

<details>
<summary><b>3. Busca Instantânea em Logs & NDJSON (Local e S3 / GCS)</b></summary>

Gere o índice auxiliar `.tipiti.idx` (índice invertido + zone maps + Bloom filters) e pesquise **sem descompactar o arquivo inteiro**:
```sh
tipiti create logs.tipiti ./app_logs/ --profile archival
tipiti index build logs.tipiti
tipiti search logs.tipiti "ERROR" --since 2026-12-01 --stats

# Busca remota via HTTP Range (baixa apenas os blocos relevantes!)
tipiti search s3://meu-bucket/logs.tipiti "timeout" --stats
tipiti list   gs://meu-bucket/logs.tipiti
```
<sub>Consulte o [Guia HTTP Range Remoto](docs/REMOTE_HTTP_RANGE.md) (`v1.9+` validado offline em mocks locais; ajude a testar AWS S3 e GCS reais abrindo [issues no GitHub](https://github.com/samuraisatoshi/tipiti/issues)).</sub>
</details>

<details>
<summary><b>4. Bancos SQLite, Parquet & ORC ao Vivo Sem Extrair</b></summary>

Use `--profile random-db` (blocos de 64 KiB com `zstd -1` lossless) para manter consultas aleatórias rápidas via `tipiti mount`:
```sh
tipiti create --profile random-db db.tipiti ./analytics.sqlite
tipiti mount db.tipiti /tmp/db-mnt
sqlite3 "file:/tmp/db-mnt/analytics.sqlite?mode=ro&immutable=1" "SELECT count(*) FROM events;"
```
</details>

<details>
<summary><b>5. Criptografia Híbrida Pós-Quântica (`TPQE v1`: ML-KEM-1024 + X25519)</b></summary>

Criptografa cada bloco e oculta tanto o índice central quanto o `.tipiti.idx`:
```sh
tipiti keygen -o ~/.tipiti.key                      # Gera chave privada (permissão 0600)
PUBKEY=$(tipiti keygen --pub-from ~/.tipiti.key)    # Exporta chave pública compartilhável
tipiti create --recipient "$PUBKEY" cofre.tipiti ./segredos/
tipiti mount  --identity ~/.tipiti.key cofre.tipiti /tmp/cofre
```
</details>

<details>
<summary><b>6. Workflows com Agentes LLM (Políticas determinísticas `tipiti.yaml`)</b></summary>

Dê regras determinísticas e verificadas por hash a qualquer agente LLM em vez de deixá-lo escrever scripts ad-hoc:
```sh
tipiti help yaml                                    # Exibe a spec embutida verificada por SHA-256
tipiti config init > tipiti.yaml                    # Gera arquivo inicial de política
tipiti config check tipiti.yaml                     # Bloqueia chaves inválidas e lossy fora de mídia
tipiti create --config tipiti.yaml --objective cold-archival out.tipiti ./dados/
```
</details>

> [!TIP]
> Precisa de ajuda offline? Execute `tipiti <comando> --help` (ex.: `tipiti create --help`) ou `tipiti help` para guias embutidos verificados por `SHA-256`.

---

## Explore a Wiki (Guias Completos por Tema)

Todo o aprofundamento técnico está organizado na [**Wiki do Tipiti no GitHub**](https://github.com/samuraisatoshi/tipiti/wiki/Home-pt-BR):

- **Primeiros Passos:** [Início](https://github.com/samuraisatoshi/tipiti/wiki/Home-pt-BR) · [Instalação e Primeiros Passos](https://github.com/samuraisatoshi/tipiti/wiki/Instalacao-e-Primeiros-Passos-pt-BR) · [Tutoriais e Receitas](https://github.com/samuraisatoshi/tipiti/wiki/Tutoriais-e-Receitas-pt-BR) · [Vídeos e Demos](https://github.com/samuraisatoshi/tipiti/wiki/Galeria-de-Videos-e-Demos-pt-BR)
- **Por Dentro:** [Ontologia, Entropia e Mount](https://github.com/samuraisatoshi/tipiti/wiki/Como-Funciona-Ontologia-e-Entropia-pt-BR) · [Perfis e Trade-Offs](https://github.com/samuraisatoshi/tipiti/wiki/Perfis-e-Trade-Offs-pt-BR) · [Criptografia (PQC) e YAML](https://github.com/samuraisatoshi/tipiti/wiki/Criptografia-e-Governanca-YAML-pt-BR) · [Codecs de Domínio e SIMD](https://github.com/samuraisatoshi/tipiti/wiki/Codecs-de-Dominio-e-SIMD-pt-BR)
- **Benchmarks & Enterprise:** [Benchmark Linux x86_64 AVX2 & PQC](https://github.com/samuraisatoshi/tipiti/wiki/Benchmark-Linux-x86_64-AVX2-PQC-pt-BR) · [Avaliação de Infraestrutura Enterprise](https://github.com/samuraisatoshi/tipiti/wiki/Avaliacao-Infraestrutura-Enterprise)

### Índice de Documentação por Assunto (`docs/` & `packaging/`)

| Assunto | Documento |
| --- | --- |
| **Guia de instalação e fixes por plataforma** | [docs/SETUP_GUIDE.md](docs/SETUP_GUIDE.md) *(macOS, Linux, RPi, Windows, Conda/Pixi, build via Cargo)* |
| **Guia por harness de agentes & isolamento** | [docs/AGENT_HARNESS_GUIDE.md](docs/AGENT_HARNESS_GUIDE.md) *(global vs. projeto, regras por harness, prevenção de vazamento)* |
| **Boas práticas e prompts em linguagem natural** | [docs/BEST_PRACTICES.md](docs/BEST_PRACTICES.md) *(exemplos usando `"tipiti: <pedido>"`)* |
| Arquivamento frio máximo (`--profile ultra`) | [docs/releases/v1.17.0.md](docs/releases/v1.17.0.md) *(compressão máxima fechada sem perdas, não-NFS)* |
| Artigo científico e código-fonte | [docs/paper/zenodo/v1.17.0/tipiti-preprint-v1.17.0.pdf](docs/paper/zenodo/v1.17.0/tipiti-preprint-v1.17.0.pdf) · [Pacote Zenodo](docs/paper/zenodo/v1.17.0/) · [DOI Zenodo](https://doi.org/10.5281/zenodo.25822429) |
| Tabelas completas de benchmark e script | [docs/BENCHMARKS.md](docs/BENCHMARKS.md) · [benchmarks/README.md](benchmarks/README.md) |
| Especificação binária (`TPTI v1` / `TPQE v1`) | [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) |
| HTTP Range Remoto (`https://`, `s3://`, `gs://`) | [docs/REMOTE_HTTP_RANGE.md](docs/REMOTE_HTTP_RANGE.md) |
| Índice de Busca (`.tipiti.idx`) e SQLite `random-db` | [docs/SEARCH_INDEX.md](docs/SEARCH_INDEX.md) |
| Schema `tipiti.yaml` e guia para agentes LLM | [docs/CONFIG_YAML_SPEC.md](docs/CONFIG_YAML_SPEC.md) |
| Receitas Conda e empacotamento | [packaging/conda/README.md](packaging/conda/README.md) · [packaging/](packaging/) |
| Manual de marca, paleta e SVGs oficiais | [docs/BRAND_GUIDELINES.md](docs/BRAND_GUIDELINES.md) |
| Licença comercial, suporte e CLA | [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md) · [CLA.md](CLA.md) · [CONTRIBUTING.md](CONTRIBUTING.md) |

---

## Artigo Científico e Como Citar

Leia o preprint no [**Zenodo (`10.5281/zenodo.25822429`)**](https://doi.org/10.5281/zenodo.25822429) (`v1.17.0`: [`10.5281/zenodo.25906063`](https://doi.org/10.5281/zenodo.25906063)) ou localmente em [`docs/paper/`](docs/paper/). Para citar o Tipiti em pesquisas:

```bibtex
@misc{chagas2026tipiti_paper,
  author    = {J{\'u}lio F{\'a}bio de Oliveira Chagas},
  title     = {Tipiti: Deterministic Content-Ontology Lossless Compression for Humans and LLM Agents},
  year      = {2026},
  publisher = {Zenodo},
  doi       = {10.5281/zenodo.25822429},
  url       = {https://doi.org/10.5281/zenodo.25822429}
}
```

---

## Licença

**100% Open Source Aprovado pela OSI (`AGPL-3.0-only`) + Licenciamento Duplo Comercial** — veja [LICENSE](LICENSE) e [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md):

- **Open Source (`AGPL-3.0-only`):** gratuito para uso pessoal, profissionais autônomos, pesquisa acadêmica, projetos sem fins lucrativos e open source (modificações em produtos/serviços em rede/SaaS exigem abertura do código sob AGPLv3).
- **Licença Comercial (Exceção à AGPLv3):** obrigatória para embutir em produtos fechados, distribuir binários proprietários ou operar SaaS sem abrir o código — inclui **avaliação interna de 30 dias** fora de produção.
- **Suporte Enterprise e Marca:** assinaturas opcionais (modelo Red Hat / Canonical) com SLAs, backports LTS, binários certificados e proteção da marca `"Tipiti"` — contato [contact@juliofabio.com](mailto:contact@juliofabio.com).
- **Contribuições:** PRs (incluindo contribuições independentes assistidas por IA) são bem-vindos sob [CLA.md](CLA.md) e [CONTRIBUTING.md](CONTRIBUTING.md) — você mantém seu copyright.

