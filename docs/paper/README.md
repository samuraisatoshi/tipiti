# Tipiti Research Paper (`docs/paper/`)

Source and publication package for the Zenodo preprint:

> **Tipiti: Deterministic Content-Ontology Lossless Compression for Humans and LLM Agents**
>
> **Author:** Júlio Fábio de Oliveira Chagas (Independent Researcher) · `contact@juliofabio.com` · [ORCID `0009-0000-3007-5829`](https://orcid.org/0009-0000-3007-5829)
>
> **Zenodo DOIs:** v1.17.0 ([`10.5281/zenodo.25906063`](https://doi.org/10.5281/zenodo.25906063)) · v1 (`https://doi.org/10.5281/zenodo.25822430`) · Concept DOI ([`10.5281/zenodo.25822429`](https://doi.org/10.5281/zenodo.25822429))

## Contents

- `main.tex` — Editable LaTeX manuscript (updated for Tipiti `v1.17.0`, Wave 1–3 pure-CPU codecs, and `EP-024` 21.70 MB hybrid milestone).
- `references.bib` — Complete BibTeX bibliography.
- `zenodo/v1.17.0/` — Ready-to-upload Zenodo release package:
  - `tipiti-preprint-v1.17.0.pdf` — Compiled PDF ready for Zenodo new version upload.
  - `tipiti-preprint-v1.17.0-source.tar.gz` — Reproducible LaTeX source bundle (`main.tex`, `references.bib`).
  - `description.md` — Metadata checklist, formatted Markdown description, and Zenodo WYSIWYG copy-paste helper (including TSV tables).
- `Makefile` — Build and packaging targets (`make pdf`, `make bundle`, `make clean`).
- `README.md` — Directory overview and build/upload instructions.

## Uploading Revised Manuscript to Zenodo

1. Open the concept record `25822429` (or latest published version) and click **New version**.
2. Remove previous PDF/source files, upload **`zenodo/v1.17.0/tipiti-preprint-v1.17.0.pdf`**, and optionally upload **`zenodo/v1.17.0/tipiti-preprint-v1.17.0-source.tar.gz`**.
3. Update Version to `1.17.0`, copy the formatted Description/tables from **`zenodo/v1.17.0/description.md`**, and publish (license: `CC BY-NC-ND 4.0`).
4. After editing `main.tex`, regenerate both deliverables with `make bundle`.

## Local Compilation

Using [Tectonic](https://tectonic-typesetting.github.io/) (recommended):
```sh
make pdf      # Compile zenodo/v1.17.0/tipiti-preprint-v1.17.0.pdf
make bundle   # Compile PDF + zenodo/v1.17.0/tipiti-preprint-v1.17.0-source.tar.gz
make clean    # Remove temporary build artifacts
```

Using standard TeX Live (`pdflatex` + `bibtex`):
```sh
pdflatex main && bibtex main && pdflatex main && pdflatex main
```
