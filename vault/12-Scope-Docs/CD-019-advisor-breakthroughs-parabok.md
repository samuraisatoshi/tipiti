---
card: CD-019
epic: EP-004
sprint: SP-07
status: grooming
title: Validate advisor breakthroughs across RAW, MXFP4, and cloud logs
---
# CD-019 Scope — Advisor-Guided Domain Breakthroughs in Parabok

## Problem
Three domain advisors identified specific mathematical flaws and unexploited invariants in our previous prototypes for RAW media, MXFP4 LLM tensors, and plain-text cloud server logs.
Each proposal needs measured, lossless Parabok verification before choosing what to implement in Rust.

## Value
Testing all three breakthroughs quantifies whether TARL can beat FFV1 level 3 on 16-bit RGB48, push MXFP4 toward the 91.0 percent Shannon wall, and shrink plain-text server logs by more than 2x versus zstd.

## Operation
1. Add a fast native C helper in lab to run YCoCg-R lifting, hybrid 4-tap smooth and edge-MED prediction, k-split escape-255, and Tile64 Golomb-Rice on media-raw-16bit.
2. Add delta-E8M0, block-max 6-or-7 splitting, and raw sign-bitplane STORE bypass on llm-tensor-ontology.
3. Build a realistic mixed plain-text server log corpus and score CLP-style LOG_TEMPLATE_COL in the cloud-logs-clp Parabok campaign.
4. Verify 100 percent SHA-256 lossless parity on every trial using PYTHONDONTWRITEBYTECODE=1.
5. Publish the unified advisor content-context matrix and measured scoreboard in the Vault.

## Boundaries
- Keep all scripts, native helpers, and corpora strictly inside the ignored lab directory.
- Do not modify production Rust crates during this research card.
- Treat local GGUF model files as strictly read-only inputs.

## Deliveries
1. Run H5 and H6 on media-raw-16bit to evaluate YCoCg-R hybrid prediction and Tile64 Rice against FFV1 level 3.
2. Run H6 on llm-tensor-ontology and run the full cloud-logs-clp Parabok campaign with SHA-256 parity.
3. Publish the unified advisor content-context matrix in the Vault.
