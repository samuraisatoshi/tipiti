<p align="center">
  <img src="docs/assets/tipiti-banner.svg" alt="Tipiti — Esprema o excesso. Preserve a essência. Acesse sem explodir o disco." width="760" />
</p>

# Tipiti

[English](README.md) · [Português](README.pt-BR.md) · [Wiki](https://github.com/samuraisatoshi/tipiti/wiki/Home-pt-BR) · [Releases](https://github.com/samuraisatoshi/tipiti/releases/latest) · [Tour em Vídeo](https://youtu.be/EsXlo8ZpgZs)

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

### Homebrew (Recomendado)
Binários prontos para **macOS Apple Silicon**, **Linux `x86_64`** e **Raspberry Pi ≥ 4 (`ARM64`)** (macOS Intel compila da fonte):
```sh
brew install samuraisatoshi/tap/tipiti
tipiti --version
```

### Windows (`x86_64` e `ARM64` — `.zip` Standalone, Zero DLLs)
Baixe `tipiti-v<ver>-x86_64-pc-windows-msvc.zip` ou `tipiti-v<ver>-aarch64-pc-windows-msvc.zip` em [**Releases → Latest**](https://github.com/samuraisatoshi/tipiti/releases/latest), ou use os manifestos em [`packaging/`](packaging/):
- **Scoop:** `scoop install packaging/scoop/tipiti.json`
- **Winget:** `winget install --manifest packaging/winget/samuraisatoshi.tipiti`
- **Nota de mount:** `tipiti mount --serve-only` expõe NFSv3 TCP loopback (compatível com Windows Client for NFS ou WSL2; **não usa SMB**).

### Binários Prontos (GitHub Releases)
Baixe o pacote da sua plataforma (`aarch64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` ou `aarch64-pc-windows-msvc`) junto com `SHA256SUMS` em [**Releases → Latest**](https://github.com/samuraisatoshi/tipiti/releases/latest).

### Compilar da Fonte (Cargo)
Requer Rust `1.88+` e `libzstd` do sistema (`brew install zstd` no macOS, `sudo apt-get install libzstd-dev` no Debian/Ubuntu):
```sh
cargo build --release
cargo test --workspace
```
*(O binário compilado fica em `./target/release/tipiti`.)*

---

## Primeiros Passos (5 Comandos do Dia a Dia)

```sh
tipiti probe                                      # Detecta cores de CPU, SIMD (NEON/AVX2) e GPU Metal
tipiti create ensaio.tipiti ./raw_offload/        # Comprime automaticamente conforme o tipo do arquivo
tipiti verify ensaio.tipiti                       # Valida bytes reservados, CRC32C, XXH64 e decode total
tipiti mount  ensaio.tipiti /tmp/meu-disco        # Monta somente leitura via NFSv3 (0 B extraídos!)
tipiti extract ensaio.tipiti -C ./restaurado/     # Restaura tudo idêntico (rollback atômico em erro)
tipiti list    s3://meu-bucket/ensaio.tipiti     # Lê o índice remoto via HTTP Range (sem baixar tudo!)
tipiti mount   gs://meu-bucket/ensaio.tipiti /mnt # Monta bucket remoto sob demanda em RAM
```

> [!TIP]
> - **Arquivos `.raw` sem cabeçalho:** formatos com cabeçalho (`DNG`, `TIFF`, `PPM`, `PGM`, `EXR`, `DPX`) são detectados automaticamente. Para `.raw` puro de sensor, passe `--raw-geom 4096x2160:rgb16le` para ativar o codec dedicado RAW 16-bit.
> - **Ajuda offline embutida:** execute `tipiti <comando> --help` (ex.: `tipiti create --help`) ou `tipiti help` para consultar guias verificados por SHA-256.
> - **Guia e aviso `s3://` / `gs://` (`v1.9+`):** leia o [Guia HTTP Range Remoto](docs/REMOTE_HTTP_RANGE.md) (validado offline com mocks locais; ajude a testar AWS S3 e GCS reais abrindo [issues no GitHub](https://github.com/samuraisatoshi/tipiti/issues)).

---

## Explore a Wiki (Guias Completos por Tema)

Todo o aprofundamento técnico está organizado na [**Wiki do Tipiti no GitHub**](https://github.com/samuraisatoshi/tipiti/wiki/Home-pt-BR):

- **Primeiros Passos:** [Início](https://github.com/samuraisatoshi/tipiti/wiki/Home-pt-BR) · [Instalação e Primeiros Passos](https://github.com/samuraisatoshi/tipiti/wiki/Instalacao-e-Primeiros-Passos-pt-BR) · [Tutoriais e Receitas](https://github.com/samuraisatoshi/tipiti/wiki/Tutoriais-e-Receitas-pt-BR) · [Vídeos e Demos](https://github.com/samuraisatoshi/tipiti/wiki/Galeria-de-Videos-e-Demos-pt-BR)
- **Por Dentro:** [Ontologia, Entropia e Mount](https://github.com/samuraisatoshi/tipiti/wiki/Como-Funciona-Ontologia-e-Entropia-pt-BR) · [Perfis e Trade-Offs](https://github.com/samuraisatoshi/tipiti/wiki/Perfis-e-Trade-Offs-pt-BR) · [Criptografia (PQC) e YAML](https://github.com/samuraisatoshi/tipiti/wiki/Criptografia-e-Governanca-YAML-pt-BR) · [Codecs de Domínio e SIMD](https://github.com/samuraisatoshi/tipiti/wiki/Codecs-de-Dominio-e-SIMD-pt-BR)
- **Benchmarks & Enterprise:** [Benchmark Linux x86_64 AVX2 & PQC](https://github.com/samuraisatoshi/tipiti/wiki/Benchmark-Linux-x86_64-AVX2-PQC-pt-BR) · [Avaliação de Infraestrutura Enterprise](https://github.com/samuraisatoshi/tipiti/wiki/Avaliacao-Infraestrutura-Enterprise)

### Índice de Documentação por Assunto (`docs/`)

| Assunto | Documento |
| --- | --- |
| Tabelas completas de benchmark e script | [docs/BENCHMARKS.md](docs/BENCHMARKS.md) · [benchmarks/README.md](benchmarks/README.md) |
| Especificação binária (`TPTI v1` / `TPQE v1`) | [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) |
| HTTP Range Remoto (`https://`, `s3://`, `gs://`) | [docs/REMOTE_HTTP_RANGE.md](docs/REMOTE_HTTP_RANGE.md) |
| Índice de Busca (`.tipiti.idx`) e SQLite `random-db` | [docs/SEARCH_INDEX.md](docs/SEARCH_INDEX.md) |
| Schema `tipiti.yaml` e guia para agentes LLM | [docs/CONFIG_YAML_SPEC.md](docs/CONFIG_YAML_SPEC.md) |
| Manual de marca, paleta e SVGs oficiais | [docs/BRAND_GUIDELINES.md](docs/BRAND_GUIDELINES.md) |
| Licença comercial, suporte e CLA | [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md) · [CLA.md](CLA.md) · [CONTRIBUTING.md](CONTRIBUTING.md) |

---

## Licença

**100% Open Source Aprovado pela OSI (`AGPL-3.0-only`) + Licenciamento Duplo Comercial** — veja [LICENSE](LICENSE) e [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md):

- **Open Source (`AGPL-3.0-only`):** gratuito para uso pessoal, profissionais autônomos, pesquisa acadêmica, projetos sem fins lucrativos e open source (modificações em produtos/serviços em rede/SaaS exigem abertura do código sob AGPLv3).
- **Licença Comercial (Exceção à AGPLv3):** obrigatória para embutir em produtos fechados, distribuir binários proprietários ou operar SaaS sem abrir o código — inclui **avaliação interna de 30 dias** fora de produção.
- **Suporte Enterprise e Marca:** assinaturas opcionais (modelo Red Hat / Canonical) com SLAs, backports LTS, binários certificados e proteção da marca `"Tipiti"` — contato [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net).
- **Contribuições:** PRs (incluindo contribuições independentes assistidas por IA) são bem-vindos sob [CLA.md](CLA.md) e [CONTRIBUTING.md](CONTRIBUTING.md) — você mantém seu copyright.

