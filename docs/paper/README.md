# Tipiti Research Paper (`docs/paper/`)

Source and publication package for the Zenodo preprint:

> **Tipiti: Deterministic Content-Ontology Lossless Compression for Humans and LLM Agents**
>
> **Author:** Júlio Fábio Chagas (Independent Researcher) · `contact@juliofabio.com` · [ORCID `0009-0000-3007-5829`](https://orcid.org/0009-0000-3007-5829)
>
> **Zenodo DOIs:** v1 (`https://doi.org/10.5281/zenodo.25822430`) · Concept DOI (`https://doi.org/10.5281/zenodo.25822429`)

## Contents

- `main.tex` — Editable LaTeX manuscript (Revision 2, rewritten for clarity and human readability).
- `references.bib` — Complete BibTeX bibliography.
- `tipiti-preprint-v1.11.0-rev2.pdf` — Compiled PDF ready for Zenodo Revision 2 upload.
- `tipiti-preprint-v1.11.0-rev2-source.tar.gz` — Reproducible LaTeX source bundle (`main.tex`, `references.bib`).
- `Makefile` — Build and packaging targets (`make pdf`, `make bundle`, `make clean`).
- `README.md` — Directory overview and build/upload instructions.

## Uploading Revision 2 to Zenodo

1. Open the published record `25822430` and click **New version**.
2. Remove the v1 files, upload **`tipiti-preprint-v1.11.0-rev2.pdf`**, and optionally upload **`tipiti-preprint-v1.11.0-rev2-source.tar.gz`** for reproducibility.
3. Update the Description/Abstract with the Revision 2 text and publish (license: `CC BY-NC-ND 4.0`).
4. After editing `main.tex`, regenerate both deliverables with `make bundle`.

## Local Compilation

Using [Tectonic](https://tectonic-typesetting.github.io/) (recommended):
```sh
make pdf      # Compile tipiti-preprint-v1.11.0-rev2.pdf
make bundle   # Compile PDF + tipiti-preprint-v1.11.0-rev2-source.tar.gz
make clean    # Remove temporary build artifacts
```

Using standard TeX Live (`pdflatex` + `bibtex`):
```sh
pdflatex main && bibtex main && pdflatex main && pdflatex main
```

