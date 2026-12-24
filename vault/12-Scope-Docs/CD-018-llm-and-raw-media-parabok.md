---
card: CD-018
epic: EP-004
sprint: SP-06
status: grooming
title: Evaluate LLM tensor and 16-bit RAW media codecs with Parabok
---
# CD-018 Scope — LLM Tensor Ontology and 16-Bit RAW Media Parabok Campaigns

## Problem
Quantized LLM weights and 16-bit camera RAW images behave differently from text and structured logs.
TARL needs measured Parabok evidence for both domains before implementing specialized codecs.

## Value
Two new Parabok campaigns quantify exact lossless gains against zstd, ZipNN-style byte shuffle, FFV1, and PNG.
Results guide which domain codecs deserve pure Rust and SIMD implementation inside TARL.

## Operation
1. Create the llm-tensor-ontology and media-raw-16bit Parabok campaigns with shared size, ratio, latency, and lossless metrics.
2. Evaluate generic byte shuffle, GGUF block de-interleaving, and sign-magnitude bit-plane separation on real Q8_0 and MXFP4 tensors.
3. Generate realistic 14-bit Bayer RGGB and 16-bit RGB48 RAW frames and compare Bayer lifting plus 2D prediction against zstd, FFV1, and PNG.
4. Score every hypothesis with exact SHA-256 lossless parity and reject proven dead ends with clear motives.
5. Publish a unified five-domain portfolio report in the Vault.

## Boundaries
- Run all experiments in Python and NumPy strictly outside Git inside the ignored lab directory.
- Treat local GGUF model files as strictly read-only inputs.
- Do not modify production Rust crates during this research card.

## Deliveries
1. Run and score the llm-tensor-ontology Parabok campaign on real Q8_0 and MXFP4 GGUF tensors.
2. Run and score the media-raw-16bit Parabok campaign on 14-bit Bayer RGGB and 16-bit RGB48 frames.
3. Publish the unified domain codecs research report in the Vault.
