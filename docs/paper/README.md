# Tipiti arXiv Research Paper (`docs/paper/`)

Source package for the arXiv preprint:

> **Design-Time Hypothesis Synthesis vs. Run-Time Code Generation: Content-Ontology Lossless Compression and Agent-Native Deterministic Tooling in Tipiti**
>
> **Author:** Júlio Fábio Chagas (Independent Researcher) · `samuraisatoshi@cryptoworld.8shield.net` · [ORCID `0009-0000-3007-5829`](https://orcid.org/0009-0000-3007-5829)

## Contents

- `main.tex` — Self-contained LaTeX manuscript (compatible with both `tectonic` and `pdflatex`).
- `references.bib` — Complete BibTeX bibliography.
- `main.bbl` — Pre-compiled bibliography required for zero-error arXiv submission.
- `main.pdf` — Compiled PDF artifact.
- `tipiti-arxiv-submission.tar.gz` — Ready-to-upload arXiv source tarball (`main.tex`, `main.bbl`, `references.bib`).
- `Makefile` — Build and packaging targets (`make pdf`, `make arxiv`, `make clean`).

## Uploading to arXiv

1. Link your ORCID (`0009-0000-3007-5829`) to your arXiv account at [arxiv.org/user](https://arxiv.org/user) (**Link ORCID iD**).
2. Upload `tipiti-arxiv-submission.tar.gz` to [arXiv Submit](https://arxiv.org/submit).
3. If you edit `main.tex`, rebuild both the PDF and submission bundle with `make arxiv`.

## Recommended arXiv Categories

- **Primary:** `cs.DC` *(Distributed, Parallel, and Cluster Computing)* or `cs.DS` *(Data Structures and Algorithms)*
- **Cross-lists:** `cs.PF` *(Performance)*, `cs.OS` *(Operating Systems)*, `cs.LG` *(Machine Learning)*, `cs.CR` *(Cryptography and Security)*

## Local Compilation

Using [Tectonic](https://tectonic-typesetting.github.io/) (recommended):
```sh
brew install tectonic
make pdf
```

Using standard TeX Live (`pdflatex` + `bibtex`):
```sh
pdflatex main && bibtex main && pdflatex main && pdflatex main
```

