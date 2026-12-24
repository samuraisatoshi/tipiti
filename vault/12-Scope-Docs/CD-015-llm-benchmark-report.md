---
card: CD-015
epic: EP-004
sprint: SP-05
status: grooming
title: Benchmark tarl v0.3.0 on real multi-GB LLM models
---
# CD-015 Scope — Real Multi-GB LLM Benchmark and Virtual Disk Roadmap

## Problem
Synthetic tests do not prove how TARL v0.3.0 behaves on real multi-gigabyte LLM weights from Ollama and Magnitude.
The project also needs an architectural decision on read-only virtual disk mounting for huge archives.

## Value
Measured benchmarks on real 318 MiB to 23 GiB LLM files expose actual ratios, speeds, dedup hits, and peak RAM.
Findings guide per-block entropy probing, tensor codecs, and the v1.5.0 read-only virtual disk roadmap.

## Operation
1. Inspect read-only Ollama, Magnitude, and standalone GGUF model sizes without altering any original file.
2. Benchmark tarl v0.3.0 create, list, verify, and single-entry extract against zstd and lz4 baselines.
3. Measure Peak RSS and delete every temporary benchmark archive immediately after recording results.
4. Measure header versus mid-file tensor Shannon entropy on real GGUF files to identify wasted work.
5. Publish the benchmark report and read-only virtual disk design in the Vault.

## Boundaries
- Treat all model directories as strictly read-only inputs.
- Store scripts and temporary archives strictly inside the ignored lab directory and remove temp archives after each run.
- Do not modify production source files during this benchmark card.

## Deliveries
1. Run read-only multi-GB LLM benchmarks across GGUF, Magnitude, and Ollama datasets and collect measured metrics.
2. Publish the Vault LLM benchmark report and read-only virtual disk design blueprint.
