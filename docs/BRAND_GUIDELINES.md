# Tipiti Visual Communication Manual & Brand Guidelines

**Canonical Reference:** `docs/assets/tipiti-logo.svg` · `docs/assets/tipiti-banner.svg` · `LICENSE` (Section 2 — Trademark Reservation)  
**Version:** `1.0` (synced with Tipiti `v1.8.0`)

---

## 1. Brand Origin & Visual Metaphor

- **Name:** **Tipiti** (*tepytí*, Old Tupi — indigenous language of Brazil, root of Amazonian Nheengatu).
- **Meaning:** The woven cylindrical Amazonian cassava press that **squeezes out excess liquid while preserving the core intact**.
- **Cultural Visual Cue:** The colorful diagonal weave and converging 5-strand braid echo the folkloric **Dança do Tipiti** ribbons of Pará, symbolizing heterogeneous data streams braided cleanly into a compact, seekable, bit-exact container.
- **Core Tagline:** *"Squeeze the excess. Preserve the essence. Access without exploding."*

---

## 2. Canonical Color Palette

Every hex token below is extracted verbatim from [`docs/assets/tipiti-logo.svg`](assets/tipiti-logo.svg) and [`docs/assets/tipiti-banner.svg`](assets/tipiti-banner.svg). All documentation visuals, diagrams, thumbnails, slide decks, and video productions **must** use these tokens.

### 2.1 Surfaces & Borders (Deep Amazonian Night)

| Token | Hex | Role |
| --- | --- | --- |
| `surface-canvas` | `#0A1424` | Primary canvas / video background / emblem core fill |
| `surface-header` | `#0D182B` | Elevated header, footer bar, banner mid-stop |
| `surface-card` | `#0E1B31` | Inner hex frame, standard cards, chart containers |
| `surface-panel` | `#13233E` | Highlighted panels, code/YAML blocks, press body fill |
| `border-primary` | `#1E2E4A` | Outer card/banner borders, horizontal dividers |
| `border-subtle` | `#1E3354` | Inner structural outlines, grid ticks, inactive pills |

### 2.2 Typography & Neutrals

| Token | Hex | Role |
| --- | --- | --- |
| `ink-primary` | `#F8FAFC` | Wordmark (`TIPITI`), primary headlines, key KPI numerals |
| `ink-secondary` | `#CBD5E1` | Subtitles, etymology italic text, body copy |
| `ink-muted` | `#94A3B8` | Captions, footnotes, technical metadata, axis labels |

### 2.3 Folkloric *Dança do Tipiti* Accent Palette

| Token | Traditional Name | Hex | Semantic Meaning in UI / Charts / Video |
| --- | --- | --- | --- |
| `accent-indigo` | Rio Negro Indigo | `#1B3B6F` | Structural anchor, ribbon start, neutral baseline bars |
| `accent-cyan` | Tapajós Sky Cyan | `#0EA5E9` | Streams, `tipiti mount`, NFSv3 flow, interactive seeking |
| `accent-emerald` | Amazon Emerald | `#10B981` | Lossless integrity, `SHA-256` verified, primary Tipiti wins |
| `accent-gold` | Arumã Straw Gold | `#F5B041` | Woven press loops, trade-off highlights, profile badges |
| `accent-straw` | Palha Light Gold | `#FDE68A` | Fine diagonal over-weave, specular edges, subtle glow |
| `accent-pink` | Boto / Açaí Pink | `#F472B6` | AI tensors (`auto/tns`), media codecs, secondary highlight |
| `accent-crimson` | Urucum Crimson | `#E11D48` | Compression lever, bottlenecks, pain points, warnings |

### 2.4 Canonical Gradients & Ribbon Proportions

- **Edge Gradient (`tipiti-edge`, diagonal `16,12 → 112,116`):**
  - `0%` `#0EA5E9` → `50%` `#10B981` → `100%` `#F5B041`
- **Banner Background Gradient (`tipiti-banner-bg`, horizontal):**
  - `0%` `#0A1424` → `65%` `#0D182B` → `100%` `#0A1424`
- **Top 6-Segment Amazonian Ribbon (exact width shares from `760px` banner):**
  - `30%` `#1B3B6F` · `20%` `#0EA5E9` · `18%` `#10B981` · `15%` `#F5B041` · `9%` `#F472B6` · `8%` `#E11D48`

---

## 3. Logo, Banner & Morph Motion Specification

### 3.1 Master Assets & Geometry

- **Emblem (`docs/assets/tipiti-logo.svg`, `128×128` viewBox):**
  - Outer hexagon `(64,6 114,35 114,93 64,122 14,93 14,35)` filled `#0A1424`, stroked `4px` `tipiti-edge`.
  - Inner hexagon `(64,22 98,42 98,86 64,106 30,86 30,42)` filled `#0E1B31`, stroked `1.5px` `#1E3354`.
  - Four folkloric vertex nodes (`r=5`, `#0A1424` ring): top-left `#0EA5E9`, top-right `#F5B041`, bottom-left `#10B981`, bottom-right `#F472B6`.
  - Upper/lower gold tension loops (`#F5B041`), lower crimson compression lever (`#E11D48`), woven body (`#13233E` clip) with diagonal ribbons (`#0EA5E9`, `#10B981`, `#F5B041`, `#F472B6`, `#E11D48`), fine straw diamond grid (`#FDE68A`, `#F8FAFC`), and white binding collars (`#F8FAFC`).
- **Banner (`docs/assets/tipiti-banner.svg`, `760×180` viewBox):**
  - Rounded card (`rx=16`) over `tipiti-banner-bg` with `#1E2E4A` border, `5px` top 6-segment Amazonian ribbon, left emblem (`translate(54,28) scale(0.96875)`), wide-tracked `TIPITI` wordmark, etymology line, Old Tupi subtitle, monospace capability line, and 5 converging *Dança do Tipiti* strands ending in a `#F8FAFC`/`#F5B041` braided node.

### 3.2 Clearspace, Minimum Sizes & Trademark Use

- **Clearspace:** maintain at least `0.25×` emblem width around the hexagon and `24px` equivalent padding around the banner.
- **Minimum Sizes:** emblem `24×24 px` (digital); banner `320 px` width (digital). Never stretch, recolor the 6-ribbon sequence, or place the dark emblem on low-contrast backgrounds.
- **Trademark Reservation:** per [`LICENSE`](../LICENSE) Section 2, the "Tipiti" name, wordmarks, logos, and official branding remain reserved (Red Hat / Canonical Ubuntu model). Modified forks must not imply official origin or certification without written authorization.

### 3.3 Canonical Logo → Banner Morph Choreography

When opening video productions or keynote decks, animate the emblem into the banner in 5 eased phases (`cubic ease-out`):
1. **Press Contraction (`0.00–0.22`):** diagonal *arumã* ribbons subtly tighten vertically as the tension loops glow `#F5B041` and the `#E11D48` lever engages.
2. **Slide & Scale (`0.22–0.52`):** emblem translates from center to the left banner anchor and settles into the banner scale.
3. **Card Expand (`0.35–0.70`):** rounded `#0D182B` banner frame expands rightward with `#1E2E4A` border.
4. **Ribbon & Braid Draw (`0.50–0.85`):** the 6-segment top Amazonian ribbon sweeps left-to-right; the 5 converging *Dança do Tipiti* strands draw into the right braided node.
5. **Wordmark Reveal (`0.65–1.00`):** `TIPITI` fades and settles, followed by *tepytí* etymology and capability line.

---

## 4. Typography Hierarchy

| Role | Preferred Family | Weight / Style | Tracking / Notes |
| --- | --- | --- | --- |
| Wordmark | System Sans / Inter / SF Pro | ExtraBold (`800`) | Wide tracking (`+0.16em`), uppercase `TIPITI` |
| Video / Slide Title | System Sans / Inter / SF Pro | Bold (`700`) | Crisp `#F8FAFC` on `#0A1424`/`#0D182B` |
| Section Subtitle | System Sans / Inter / SF Pro | Medium/SemiBold (`500–600`) | `#CBD5E1` or semantic accent |
| Etymology | System Sans / Inter / SF Pro | Italic (`400`) | `tepytí — "woven Amazonian press..."` |
| Metrics, CLI, YAML | SF Mono / Menlo / Consolas | Medium/Bold (`500–700`) | Tabular alignment for benchmark tables & KPI cards |

---

## 5. Video & Audio Production Standards

- **Canvas & Delivery:** Full HD **`1920×1080`**, 16:9, **`30 fps`**, `H.264 High`, `CRF 18`, `yuv420p`, `+faststart`.
- **Safe Margins:** keep primary content inside `x: 72..1848`, `y: 96..984`; reserve the final 15 s right/bottom quadrants clear for YouTube end-screen cards.
- **Audio & Loudness:** `48 kHz` mono/stereo `AAC 192 kbps`, normalized to **`-16 LUFS` integrated / `-1.5 dBTP` true peak / `LRA 11`**.
- **Voiceover Separation Rule (`Ollama Phonon`):** every narration script **must** keep two distinct text fields per beat:
  - `caption_text` — exact technical spelling for on-screen labels and `.srt` subtitles (`AWS`, `GCP`, `YAML`, `NFSv3`, `SHA-256`, `AVX2`, `BF16`, `FLAC`, `zstd`).
  - `tts_text` — **100% phonetic spelling** for neural TTS (`A W S`, `Google Cloud`, `yammel`, `N F S version three`, `shaw two fifty-six`, `A V X two`, `B-float sixteen`, `flack`, `zee-standard`) with zero unexpanded acronyms.
- **Data Integrity Rule:** every chart and KPI displayed on screen must cite verified numbers from [`docs/BENCHMARKS.md`](BENCHMARKS.md) and active release notes, explicitly labeling platform, thread count, and honest trade-offs.
