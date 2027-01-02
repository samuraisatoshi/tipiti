# Zenodo Publication Package — Tipiti v1.17.0

Pacote completo da **Nova Versão** do Zenodo (registro conceito `25822429`) com checklist de metadados, versão Markdown formatada e auxiliar de cópia/cola para o editor web do Zenodo.

**Checklist de Metadados (Zenodo):**
- **Record (Conceito):** `25822429` (`https://doi.org/10.5281/zenodo.25822429`)
- **Version DOI (`v1.17.0`):** `10.5281/zenodo.25906063` (`https://doi.org/10.5281/zenodo.25906063`)
- **Files:** remover `tipiti-preprint-v1.12.0.*` e subir **`tipiti-preprint-v1.17.0.pdf`** + **`tipiti-preprint-v1.17.0-source.tar.gz`** (ambos nesta pasta)
- **Version:** `1.17.0`
- **Publication date:** `2027-01-02`
- **Related identifier (`Describes` / `Software`):** `https://github.com/samuraisatoshi/tipiti/releases/tag/v1.17.0`
- **License:** `CC BY-NC-ND 4.0`

---

## 1. Formatted Description (Markdown Ready)

> Tipiti (v1.17.0) is a standalone, deterministic Rust lossless compression engine and active archive container — zero external crates in core/hardware, zero external weights, zero LLM calls at run time — built for both humans and LLM agents.

General-purpose lossless compressors treat every input as a flat stream of bytes. That assumption breaks down on AI weights, structured logs, 16-bit camera RAW, scientific catalogs, broadcast video, and native binaries, where predictable structure is interleaved with high-entropy noise. Tipiti inspects raw binary headers, decomposes blocks into homogeneous sub-streams across domain codecs, bypasses incompressible lanes via a Shannon entropy probe, and enforces a Zero-Regret Minimum Description Length (MDL) check so no block ever expands past zstd or raw storage.

### What's New in v1.17.0 (Surpassing arXiv:2612.43157 on Silesia)

- **Production pure-CPU ultra profile (22.54 MB):** Reaches 22.54 MB across the 10 real Silesia files (-30.09% vs xz -9e, -5.46 MB vs v1.12.0, 10/10 SHA-256 OK) with zero GPU, zero external weights, and zero libz.
- **New zero-crate deterministic codecs:** Tipiti-CM8 (Q20-EF 19-bit LM + BH22 tables), TGR2/GF2 (columnar TAR + duplicate dedup + 2D GIF palette rank), MRX3/MRX4 (exact shifted bit-depth 12b/10b medical coding), SLQ2, GOC2, SGM1/SGM2, PIL2, and WRT4.
- **Hybrid online GPU milestone (21.70 MB):** Pairing the same codecs with an online causal Block Transformer-XL (zero external weights) reaches 21.70 MB (-32.69% vs xz -9e), beating Google Research's .kolm (21.89 MB) by 193.7 KB with 10/10 SHA-256 parity.
- **Formally verified & packaged:** Checked with tlc-rs (TLA+, 7/7 invariants, 2,587,154 states, 0 errors); distributed via GitHub Releases, Homebrew, Scoop, and Conda (prefix.dev samuraisatoshi/tap).

### Silesia 10-File Real-Data Progression (150.63 MB Raw, Zero libz)

| System / Version | 10 Real Files | vs xz -9e | Notes |
| :--- | ---: | ---: | :--- |
| xz -9e | 32.24 MB | baseline | Standard LZMA2 reference |
| Tipiti v1.12.0 ultra | 28.00 MB | -13.2% | LF-WT-BWT + Vol3D + EDR |
| Tipiti v1.16.0 ultra (CPU) | 23.00 MB | -28.66% | CM7 + SLQ2/GOC2/SGM1/PIL2/MT16 |
| Tipiti v1.17.0 ultra (CPU) | 22.54 MB | -30.09% | CM8 + TGR2/GF2 + MRX3/MRX4 (0 GPU) |
| Tipiti EP-024 Hybrid vs .kolm | 21.70 MB | -32.69% | Beats Google .kolm (21.89 MB) by -193.7 KB |

### Per-File Breakdown (10/10 SHA-256 OK)

| File | xz -9e | v1.17.0 CPU | EP-024 Hybrid | SHA-256 |
| :--- | ---: | ---: | ---: | :---: |
| dickens | 2.83 MB | 2.31 MB | 2.23 MB | OK |
| mr | 2.75 MB | 1.79 MB | 1.79 MB | OK |
| nci | 1.45 MB | 0.67 MB | 0.67 MB | OK |
| ooffice | 2.43 MB | 1.76 MB | 1.67 MB | OK |
| reymont | 1.32 MB | 0.98 MB | 0.93 MB | OK |
| samba | 3.74 MB | 2.95 MB | 2.87 MB | OK |
| sao | 4.43 MB | 2.12 MB | 2.11 MB | OK |
| webster | 8.37 MB | 6.10 MB | 5.60 MB | OK |
| x-ray | 4.49 MB | 3.51 MB | 3.51 MB | OK |
| xml | 0.43 MB | 0.34 MB | 0.32 MB | OK |
| **TOTAL (10)** | **32.24 MB** | **22.54 MB** | **21.70 MB** | **10/10 OK** |

### Relation to Coding-Agent Compression (arXiv:2612.43157)

We compare build-time codec synthesis against run-time per-file code generation (arXiv:2612.43157). Tipiti (public since December 24, 2026) delivers in production the portable, single-machine, LLM-free domain codecs outlined as future work at the close of that paper — while now also surpassing its reported 21.89 MB Silesia density in our verified online causal hybrid mode (21.70 MB, -193.7 KB, zero external weights, zero arbitrary code execution).

---

## 2. Zenodo Web Editor Copy-Paste Helper (Toolbar + Tables)

O editor de `Description` do Zenodo é WYSIWYG (não interpreta Markdown colado diretamente). Mapeie os blocos da Seção 1 usando os botões da toolbar:

1. **Abertura** → botão `"` (**Quote**)
2. **Introdução** → **Paragraph**
3. **Subtítulos (`What's New...`, `Silesia 10-File...`, `Per-File Breakdown...`, `Relation to Coding-Agent...`)** → **Heading 3**
4. **Lista de novidades** → **Bulleted list** *(clique em **B** antes dos dois-pontos)*
5. **Tabelas** → botão **Table** (4×6 para Tabela 1 e 5×12 para Tabela 2), preenchendo com o Formato A ou colando o Formato B (TSV)

### Tabela 1 — Silesia Progression (4 colunas × 6 linhas)

#### Formato A — Célula a célula

**Linha 1 (Cabeçalho):** `System / Version` | `10 Real Files` | `vs xz -9e` | `Notes`
**Linha 2:** `xz -9e` | `32.24 MB` | `baseline` | `Standard LZMA2 reference`
**Linha 3:** `Tipiti v1.12.0 ultra` | `28.00 MB` | `-13.2%` | `LF-WT-BWT + Vol3D + EDR`
**Linha 4:** `Tipiti v1.16.0 ultra (CPU)` | `23.00 MB` | `-28.66%` | `CM7 + SLQ2/GOC2/SGM1/PIL2/MT16`
**Linha 5:** `Tipiti v1.17.0 ultra (CPU)` | `22.54 MB` | `-30.09%` | `CM8 + TGR2/GF2 + MRX3/MRX4 (0 GPU)`
**Linha 6:** `Tipiti EP-024 Hybrid vs .kolm` | `21.70 MB` | `-32.69%` | `Beats Google .kolm (21.89 MB) by -193.7 KB`

#### Formato B — TSV (Google Sheets / Numbers / Excel)

```tsv
System / Version	10 Real Files	vs xz -9e	Notes
xz -9e	32.24 MB	baseline	Standard LZMA2 reference
Tipiti v1.12.0 ultra	28.00 MB	-13.2%	LF-WT-BWT + Vol3D + EDR
Tipiti v1.16.0 ultra (CPU)	23.00 MB	-28.66%	CM7 + SLQ2/GOC2/SGM1/PIL2/MT16
Tipiti v1.17.0 ultra (CPU)	22.54 MB	-30.09%	CM8 + TGR2/GF2 + MRX3/MRX4 (0 GPU)
Tipiti EP-024 Hybrid vs .kolm	21.70 MB	-32.69%	Beats Google .kolm (21.89 MB) by -193.7 KB
```

### Tabela 2 — Per-File Breakdown (5 colunas × 12 linhas)

#### Formato A — Célula a célula

**Linha 1:** `File` | `xz -9e` | `v1.17.0 CPU` | `EP-024 Hybrid` | `SHA-256`
**Linha 2:** `dickens` | `2.83 MB` | `2.31 MB` | `2.23 MB` | `OK`
**Linha 3:** `mr` | `2.75 MB` | `1.79 MB` | `1.79 MB` | `OK`
**Linha 4:** `nci` | `1.45 MB` | `0.67 MB` | `0.67 MB` | `OK`
**Linha 5:** `ooffice` | `2.43 MB` | `1.76 MB` | `1.67 MB` | `OK`
**Linha 6:** `reymont` | `1.32 MB` | `0.98 MB` | `0.93 MB` | `OK`
**Linha 7:** `samba` | `3.74 MB` | `2.95 MB` | `2.87 MB` | `OK`
**Linha 8:** `sao` | `4.43 MB` | `2.12 MB` | `2.11 MB` | `OK`
**Linha 9:** `webster` | `8.37 MB` | `6.10 MB` | `5.60 MB` | `OK`
**Linha 10:** `x-ray` | `4.49 MB` | `3.51 MB` | `3.51 MB` | `OK`
**Linha 11:** `xml` | `0.43 MB` | `0.34 MB` | `0.32 MB` | `OK`
**Linha 12:** `TOTAL (10)` | `32.24 MB` | `22.54 MB` | `21.70 MB` | `10/10 OK`

#### Formato B — TSV (Google Sheets / Numbers / Excel)

```tsv
File	xz -9e	v1.17.0 CPU	EP-024 Hybrid	SHA-256
dickens	2.83 MB	2.31 MB	2.23 MB	OK
mr	2.75 MB	1.79 MB	1.79 MB	OK
nci	1.45 MB	0.67 MB	0.67 MB	OK
ooffice	2.43 MB	1.76 MB	1.67 MB	OK
reymont	1.32 MB	0.98 MB	0.93 MB	OK
samba	3.74 MB	2.95 MB	2.87 MB	OK
sao	4.43 MB	2.12 MB	2.11 MB	OK
webster	8.37 MB	6.10 MB	5.60 MB	OK
x-ray	4.49 MB	3.51 MB	3.51 MB	OK
xml	0.43 MB	0.34 MB	0.32 MB	OK
TOTAL (10)	32.24 MB	22.54 MB	21.70 MB	10/10 OK
```
