---
card: CD-009
epic: EP-004
status: grooming
title: Evaluate ontological and media compression hypotheses with Parabok
---
# CD-009 Scope — Parabok Evaluation of Compression Hypotheses

## Problem
TARL needs evidence before committing pure assembly effort to custom compression transforms.
Unmeasured ideas for text dictionaries, ontology modeling, and media codecs risk adding complexity without real byte or speed gains.

## Value
Parabok campaigns measure each hypothesis on real held-out data outside Git.
Every trial enforces SHA-256 lossless parity and maps the Pareto frontier across size and latency.
The results direct assembly work only toward transforms that win on real bytes.

## Operation
1. Ignore Parabok and experiment folders in Git so failed trials stay out of repository history.
2. Create three Parabok campaigns with shared size, ratio, encode time, decode time, and lossless parity metrics.
3. Build disjoint Portuguese text, NDJSON telemetry, and synthetic raw plus compressed media corpora.
4. Seed baseline compressors and record each hypothesis with its premise, assumption, and measured scores.
5. Reject proven dead ends with concrete motives and keep competing Pareto frontier variants visible.
6. Write the Vault research report and update the TARL v1 format specification with the content-type router.

## Boundaries
- This card runs evaluation code in Python and NumPy strictly outside the pure assembly source tree.
- No files under src change during this card.
- Parabok storage and temporary corpora stay outside Git history.
- Every scored hypothesis must restore the exact original bytes with matching SHA-256 checksums.

## Deliveries
1. Configure Parabok campaigns and reproducible text, structured, and media test corpora outside Git.
2. Run and score all lossless text, ontological, and media compression hypotheses in Parabok.
3. Document Pareto frontier findings in the Vault and update the TARL v1 format specification.
