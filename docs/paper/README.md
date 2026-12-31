# Tipiti Research Paper (`docs/paper/`)

Source and publication package for the Zenodo preprint:

> **Tipiti: Deterministic Content-Ontology Lossless Compression for Humans and LLM Agents**
>
> **Author:** Júlio Fábio Chagas (Independent Researcher) · `contact@juliofabio.com` · [ORCID `0009-0000-3007-5829`](https://orcid.org/0009-0000-3007-5829)

## Contents

- `main.tex` — Self-contained editable LaTeX manuscript (compatible with `tectonic` and `pdflatex`).
- `references.bib` — Complete BibTeX bibliography.
- `tipiti-preprint-v1.11.0.pdf` — Compiled 16-page PDF ready for Zenodo upload.
- `tipiti-preprint-v1.11.0-source.tar.gz` — Reproducible LaTeX source bundle (`main.tex`, `references.bib`).
- `Makefile` — Build and packaging targets (`make pdf`, `make bundle`, `make clean`).
- `README.md` — Directory overview and build/upload instructions.

## Uploading to Zenodo

1. Upload **`tipiti-preprint-v1.11.0.pdf`** (primary PDF shown in Zenodo's preview).
2. Optionally upload **`tipiti-preprint-v1.11.0-source.tar.gz`** alongside it for reproducibility (already contains `main.tex` and `references.bib`; no need to upload `main.tex` separately).
3. Recommended license: **`CC BY-NC-ND 4.0`** (Creative Commons Attribution-NonCommercial-NoDerivatives 4.0 International).
4. After editing `main.tex`, regenerate both deliverables with `make bundle`.

## Local Compilation

Using [Tectonic](https://tectonic-typesetting.github.io/) (recommended):
```sh
make pdf      # Compile tipiti-preprint-v1.11.0.pdf
make bundle   # Compile PDF + tipiti-preprint-v1.11.0-source.tar.gz
make clean    # Remove temporary build artifacts
```

Using standard TeX Live (`pdflatex` + `bibtex`):
```sh
pdflatex main && bibtex main && pdflatex main && pdflatex main
```

