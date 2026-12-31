// CLI tensor container inspection and bounded-RAM region-aware streaming.
use crate::profile::{CompressionPolicy, DomainType};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use tipiti_core::format::{EncodedBlock, encode_block_framed, encode_tensor_block_framed};
use tipiti_core::tensor_parse::{TensorLayout, inspect_file};
use tipiti_core::{
    ALGO_MULTIPLANE, ALGO_STORE, ArchiveWriter, ContentKind, DedupKey,
    DedupRef, DedupStore, TRANSFORM_NONE, TRANSFORM_TENSOR_AUTO, TensorDtype, Xxh64Hasher,
    classify, format_size, parse_avi_header_prefix, parse_pnm16_header, shannon_entropy,
};

fn inspect_tipiti_archive(path: &Path, size: u64, head: &[u8]) -> Result<(), String> {
    if size < (tipiti_core::HEADER_SIZE + tipiti_core::FOOTER_SIZE) as u64 || head.len() < tipiti_core::HEADER_SIZE {
        return Err("archive too small for Tipiti v1".into());
    }
    let stored_crc = u32::from_le_bytes([head[20], head[21], head[22], head[23]]);
    if tipiti_core::crc32c(&head[0..20]) != stored_crc {
        return Err("Tipiti v1 header CRC32C mismatch".into());
    }
    let is_legacy = &head[0..6] == tipiti_core::format::LEGACY_HEADER_MAGIC;
    let flags = u16::from_le_bytes([head[6], head[7]]);
    if (flags & tipiti_core::FLAG_ENCRYPTED) != 0 {
        if head[10..12] != [0, 0] || head[28..tipiti_core::HEADER_SIZE].iter().any(|&b| b != 0) {
            return Err("non-zero reserved bytes in Tipiti header".into());
        }
        let clen = u32::from_le_bytes([head[24], head[25], head[26], head[27]]);
        println!("File:       {}", path.display());
        println!("Container:  Tipiti v1 encrypted archive (TPQE v1 — ML-KEM-1024 + X25519 / Argon2id)");
        println!("Size:       {} ({} B)", format_size(size), size);
        println!("Header:     CRC32C OK (crypto header: {} B)", clen);
        println!("Metadata:   encrypted (filenames and sizes protected; zero leakage)");
        println!("Next:       use 'tipiti list <archive> --identity <key>' or 'tipiti verify <archive> --identity <key>'");
        return Ok(());
    }
    let reader = tipiti_core::ArchiveReader::open(path)?;
    let total_raw: u64 = reader.entries.iter().map(|e| e.raw_size).sum();
    let label = if is_legacy { "Legacy TARL v1 archive" } else { "Tipiti v1 archive (TPTI v1)" };
    println!("File:       {}", path.display());
    println!("Container:  {label}");
    println!("Size:       {} ({} B)", format_size(size), size);
    println!("Entries:    {}", reader.entries.len());
    println!("Blocks:     {}", reader.blocks.len());
    println!("Total Raw:  {} ({} B)", format_size(total_raw), total_raw);
    println!("Next:       use 'tipiti list', 'tipiti verify', or 'tipiti mount' on this archive");
    Ok(())
}

pub fn cmd_inspect(args: &[String]) -> Result<(), String> {
    let (path, raw_geom, lossy) = crate::args::parse_inspect(args)?;
    if let Some((w, h, mode)) = raw_geom {
        let size = std::fs::metadata(&path).map_err(|e| format!("stat {}: {e}", path.display()))?.len();
        println!("File:       {}", path.display());
        println!("Container:  RAW16 (--raw-geom {}x{}:{})", w, h, mode.label());
        println!("Size:       {} ({} B)", format_size(size), size);
        println!("Strategy:   YCoCg-R/Haar-G + Hybrid 4-tap/MED + MDL(k-split+zstd / Tile64 Rice)");
        if lossy.is_enabled() {
            match lossy.image_quality() {
                Some(q) => println!("Lossy:      q{q} (scope={})", lossy.scope.label()),
                None => println!("Lossy:      skipped by scope ({})", lossy.scope.label()),
            }
        }
        return Ok(());
    }
    if let Some(layout) = inspect_file(&path) {
        print_tensor_layout(&path, &layout);
        if lossy.is_enabled() {
            println!("Lossy:      protected (always 100% lossless)");
        }
        return Ok(());
    }
    let mut f = File::open(&path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let size = f.metadata().map_err(|e| format!("stat {}: {e}", path.display()))?.len();
    let mut head = vec![0u8; size.min(4096) as usize];
    f.read_exact(&mut head).map_err(|e| format!("read {}: {e}", path.display()))?;
    if head.len() >= 6
        && (&head[0..6] == tipiti_core::HEADER_MAGIC || &head[0..6] == tipiti_core::format::LEGACY_HEADER_MAGIC)
    {
        return inspect_tipiti_archive(&path, size, &head);
    }
    let name_str = path.to_string_lossy();
    let mut kind = classify(&name_str, &head);
    if let Some(db_kind) = tipiti_core::detect_random_db_kind(&head) {
        println!("File:       {}", path.display());
        println!("Container:  {db_kind} random-access database");
        println!("Size:       {} ({} B)", format_size(size), size);
        println!("Strategy:   lossless binary (auto/raw + zstd)");
        println!("Tip:        use --profile random-db (64K blocks, zstd-1) for low-latency tipiti mount queries");
        if db_kind == "sqlite3" {
            println!("Query:      sqlite3 \"file:<mount>/{}?mode=ro&immutable=1\" \"SELECT ...\"", path.file_name().unwrap_or_default().to_string_lossy());
        }
        return Ok(());
    }
    let img_meta = if kind == ContentKind::RawImage
        || (matches!(kind, ContentKind::Binary | ContentKind::PreCompressed)
            && (head.starts_with(b"II\x2A\x00") || head.starts_with(b"MM\x00\x2A")
                || head.starts_with(b"BM") || head.starts_with(b"SDPX") || head.starts_with(b"XPDS")
                || head.starts_with(b"\x76\x2F\x31\x01") || name_str.to_ascii_lowercase().ends_with(".tga")))
    {
        tipiti_core::probe_image_file(&name_str, &mut f, size).ok().flatten()
    } else {
        None
    };
    if img_meta.is_some() { kind = ContentKind::RawImage; }
    let aud_meta = if kind == ContentKind::PcmAudio
        || head.starts_with(b"RIFF") || head.starts_with(b"RF64")
        || head.starts_with(b"FORM") || head.starts_with(b"caff")
    {
        tipiti_core::probe_audio_file(&mut f, size).ok().flatten()
    } else {
        None
    };
    if aud_meta.is_some() { kind = ContentKind::PcmAudio; }
    let ent = shannon_entropy(&head);
    println!("File:       {}", path.display());
    println!("Container:  generic ({:?})", kind);
    println!("Size:       {} ({} B)", format_size(size), size);
    println!("Entropy 4K: {:.3} bits/byte", ent);
    let strat = match kind {
        ContentKind::PreCompressed => "STORE bypass",
        ContentKind::StructuredNdjson => "ONTOLOGY_COLUMNAR + zstd-3",
        ContentKind::CloudLog => "LOG_TEMPLATE_COL (zero-pad aware) + zstd-3",
        ContentKind::Raw16Image => {
            if let Some((m, w, h, _)) = parse_pnm16_header(&head) {
                println!("Geometry:   {}x{} ({})", w, h, m.label());
            }
            "YCoCg-R/Haar-G + Hybrid 4-tap/MED + MDL(k-split+zstd / Tile64 Rice)"
        }
        ContentKind::RawImage => {
            if let Some(im) = img_meta {
                println!("Image:      {}x{} {} ({})", im.width, im.height, im.pix_fmt.label(), im.container.label());
                "IMAGE_MEDIA (IMG2 YCoCg-R + hybrid/MDL lossless / opt-in HEVC-T8 DCT lossy; alpha lossless)"
            } else {
                "zstd-3 (MDL)"
            }
        }
        ContentKind::RawVideoAvi => {
            if let Some(ai) = parse_avi_header_prefix(&head) {
                println!("Video:      {}x{} I420 (AVI)", ai.video.width, ai.video.height);
                if let Some(au) = ai.audio {
                    println!("Audio:      {}ch {}-bit PCM", au.channels, u16::from(au.bytes_per_sample) * 8);
                }
            }
            "VIDEO_AVI (GOP-30 VeCtx + Hybrid Half-Pel MC + 365-ctx RC + PCM M/S)"
        }
        ContentKind::RawVideoMedia => {
            if let Some(vm) = tipiti_core::parse_video_header_prefix(&head) {
                println!("Video:      {}x{} {} ({})", vm.width, vm.height, vm.pix_fmt.label(), vm.container.label());
                if let Some(au) = vm.audio {
                    println!("Audio:      {}ch {}-bit PCM", au.channels, u16::from(au.bytes_per_sample) * 8);
                }
            }
            "VIDEO_MEDIA (VID2 GOP lossless / opt-in HEVC-T8 DCT lossy)"
        }
        ContentKind::PcmAudio => {
            if let Some(am) = aud_meta {
                println!("Audio:      {}ch {} {} Hz ({})", am.channels, am.sample_fmt.label(), am.sample_rate, am.container.label());
                "AUDIO_MEDIA (AUD2 Mid/Side + LPC/float lossless / opt-in MDCT-1024 lossy)"
            } else {
                "PCM_AUDIO (Mid/Side + fixed LPC k=1..3 + byte-plane MDL)"
            }
        }
        ContentKind::TextOrCode => "zstd-3 (MDL)",
        ContentKind::Binary => {
            if let Some(fmt) = tipiti_core::bin_bcj::detect_bin_format(&head) {
                println!("BinFormat:  {}", fmt.label());
                "BIN_HOMOLOGY (MDL: zstd-3 / ARM64-BCJ-slices / v4zip 4-stream homology)"
            } else if ent > 7.85 { "STORE bypass (>7.85 bpb)" } else { "zstd-3 (MDL)" }
        }
    };
    println!("Strategy:   {}", strat);
    if name_str.to_ascii_lowercase().ends_with(".raw")
        && img_meta.is_none()
        && aud_meta.is_none()
        && !matches!(kind, ContentKind::Raw16Image | ContentKind::RawVideoAvi | ContentKind::RawVideoMedia)
    {
        println!("Hint:       headerless .raw file; pass --raw-geom WxH:MODE (e.g. 4096x2160:rgb16le) to enable dedicated RAW16 codec (auto/r16)");
    }
    if lossy.is_enabled() {
        let status = match kind {
            ContentKind::RawVideoAvi | ContentKind::RawVideoMedia => lossy.video_quality().map_or_else(
                || format!("skipped by scope ({})", lossy.scope.label()),
                |q| format!("q{q} (scope={})", lossy.scope.label()),
            ),
            ContentKind::Raw16Image | ContentKind::RawImage => lossy.image_quality().map_or_else(
                || format!("skipped by scope ({})", lossy.scope.label()),
                |q| format!("q{q} (scope={})", lossy.scope.label()),
            ),
            ContentKind::PcmAudio => lossy.audio_quality().map_or_else(
                || format!("skipped by scope ({})", lossy.scope.label()),
                |q| format!("q{q} (scope={})", lossy.scope.label()),
            ),
            _ => "protected (always 100% lossless)".into(),
        };
        println!("Lossy:      {status}");
    }
    Ok(())
}

fn print_tensor_layout(path: &Path, layout: &TensorLayout) {
    println!("File:       {}", path.display());
    println!("Container:  {}", layout.container.label());
    println!("Size:       {} ({} B)", format_size(layout.file_size), layout.file_size);
    if let Some(hint) = &layout.arch_hint {
        println!("Hint:       {} (diagnostic only, not hardcoded)", hint);
    }
    println!("Tensors:    {}", layout.spans.len());
    println!();
    println!("{:<8} {:>7} {:>12} {:>7} {:>6}  Strategy", "Dtype", "Count", "Bytes", "Share", "Stride");
    let total = layout.file_size.max(1) as f64;
    let mut tensor_bytes = 0u64;
    for (dt, cnt, bytes) in layout.dtype_summary() {
        tensor_bytes += bytes;
        let pct = (bytes as f64 / total) * 100.0;
        println!(
            "{:<8} {:>7} {:>12} {:>6.2}% {:>5}B  {}",
            dt.label(), cnt, format_size(bytes), pct, dt.block_stride(), dt.strategy_hint()
        );
    }
    let gap = layout.file_size.saturating_sub(tensor_bytes);
    if gap > 0 {
        println!(
            "{:<8} {:>7} {:>12} {:>6.2}% {:>6}  zstd-3 / STORE",
            "HEADER", "-", format_size(gap), (gap as f64 / total) * 100.0, "-"
        );
    }
}

#[allow(clippy::too_many_arguments)] fn flush_tensor_batch(
    writer: &mut ArchiveWriter,
    dedup: &mut DedupStore,
    batch: Vec<(Option<TensorDtype>, Vec<u8>)>,
    zstd_level: i32,
    cores: usize,
    use_gpu_prefilter: bool,
    archive_path: &Path,
    headroom: u64,
    first_meta: &mut Option<(u8, u8)>,
    used_tensor_auto: &mut bool,
    dedup_saved: &mut u64,
    dedup_hits: &mut u64,
) -> Result<(), String> {
    if batch.is_empty() {
        return Ok(());
    }
    let page_bytes: usize = batch.iter().map(|(_, b)| b.len()).sum();
    if use_gpu_prefilter && page_bytes >= 16 * 1024 * 1024 {
        let mut flat = Vec::with_capacity(page_bytes);
        for (_, b) in &batch {
            flat.extend_from_slice(b);
        }
        let _ = tipiti_hw::gpu_dedup_prefilter(&flat);
    }

    enum Plan {
        Reuse(u32, DedupRef),
        Encode(usize),
    }
    let mut plans = Vec::with_capacity(batch.len());
    let mut unique_keys: Vec<DedupKey> = Vec::new();
    let mut unique_jobs: Vec<(Option<TensorDtype>, Vec<u8>)> = Vec::new();
    let mut batch_seen: HashMap<DedupKey, usize> = HashMap::new();
    let mut intra_refs: Vec<Option<usize>> = Vec::with_capacity(batch.len());

    for (dt, blk) in batch {
        let raw_len = blk.len() as u32;
        if dedup.is_enabled() && raw_len > 0 {
            let key = DedupKey::from_block(&blk);
            if let Some(dref) = dedup.get(key)? {
                plans.push(Plan::Reuse(raw_len, dref));
                intra_refs.push(None);
                continue;
            }
            if let Some(&uidx) = batch_seen.get(&key) {
                plans.push(Plan::Encode(uidx));
                intra_refs.push(Some(uidx));
                continue;
            }
            let uidx = unique_jobs.len();
            batch_seen.insert(key, uidx);
            unique_keys.push(key);
            unique_jobs.push((dt, blk));
            plans.push(Plan::Encode(uidx));
            intra_refs.push(None);
        } else {
            let uidx = unique_jobs.len();
            unique_keys.push(DedupKey { h1: 0, h2: 0, raw_len });
            unique_jobs.push((dt, blk));
            plans.push(Plan::Encode(uidx));
            intra_refs.push(None);
        }
    }

    let est_needed: u64 = unique_jobs.iter().map(|(_, b)| b.len() as u64).sum();
    tipiti_hw::check_disk_headroom(archive_path, est_needed, headroom)?;

    let encoded: Vec<Result<EncodedBlock, String>> =
        tipiti_hw::parallel_map(unique_jobs, cores, |(dt, raw)| match dt {
            Some(d) => encode_tensor_block_framed(d, &raw, zstd_level),
            None => encode_block_framed(ContentKind::Binary, &raw, zstd_level),
        });
    let mut enc_slots: Vec<Option<EncodedBlock>> = Vec::with_capacity(encoded.len());
    for r in encoded {
        enc_slots.push(Some(r?));
    }

    let mut written_refs: Vec<Option<DedupRef>> = vec![None; enc_slots.len()];
    for (i, plan) in plans.into_iter().enumerate() {
        let rec = match plan {
            Plan::Reuse(raw_len, dref) => {
                *dedup_saved += dref.comp_len as u64;
                *dedup_hits += 1;
                writer.write_dedup_ref(raw_len, dref)
            }
            Plan::Encode(uidx) => {
                if intra_refs[i].is_some()
                    && let Some(dref) = written_refs[uidx]
                {
                    *dedup_saved += dref.comp_len as u64;
                    *dedup_hits += 1;
                    writer.write_dedup_ref(unique_keys[uidx].raw_len, dref)
                } else {
                    let blk = enc_slots[uidx].take().ok_or("encoded block missing")?;
                    let rec = writer.write_encoded_block(blk)?;
                    let dref = DedupRef {
                        offset: rec.offset,
                        comp_len: rec.comp_len,
                        payload_xxh64: rec.xxh64,
                        transform_id: rec.transform_id,
                        algo_id: rec.algo_id,
                    };
                    if dedup.is_enabled() && rec.raw_len > 0 {
                        dedup.insert(unique_keys[uidx], dref)?;
                    }
                    written_refs[uidx] = Some(dref);
                    rec
                }
            }
        };
        if rec.transform_id == TRANSFORM_TENSOR_AUTO && rec.algo_id == ALGO_MULTIPLANE {
            *used_tensor_auto = true;
            *first_meta = Some((TRANSFORM_TENSOR_AUTO, ALGO_MULTIPLANE));
        } else if !*used_tensor_auto && first_meta.is_none() {
            *first_meta = Some((rec.transform_id, rec.algo_id));
        }
    }
    Ok(())
}

/// Streams a tensor container region-by-region with stride-aligned chunks and bounded RAM.
#[allow(clippy::too_many_arguments)] pub fn stream_tensor_file(
    full_path: &Path,
    layout: &TensorLayout,
    policy: &CompressionPolicy,
    writer: &mut ArchiveWriter,
    dedup: &mut DedupStore,
    page_size: usize,
    cores: usize,
    use_gpu: bool,
    archive_path: &Path,
    headroom: u64,
    dedup_saved: &mut u64,
    dedup_hits: &mut u64,
) -> Result<(u64, u64, (u8, u8)), String> {
    let tpol = policy.resolve(DomainType::Tensors);
    let target_block = tpol.effective_block_size(DomainType::Tensors, page_size);
    let mut file = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let mut hasher = Xxh64Hasher::new(0);
    let mut file_bytes = 0u64;
    let mut batch: Vec<(Option<TensorDtype>, Vec<u8>)> = Vec::new();
    let mut batch_bytes = 0usize;
    let mut first_meta: Option<(u8, u8)> = None;
    let mut used_tensor_auto = false;

    for reg in layout.regions() {
        let chunk_size = match reg.dtype {
            Some(dt) => {
                let s = dt.block_stride().max(1);
                (target_block / s).max(1) * s
            }
            None => target_block,
        } as u64;
        let mut rem = reg.byte_len;
        while rem > 0 {
            let take = rem.min(chunk_size) as usize;
            let mut buf = vec![0u8; take];
            file.read_exact(&mut buf).map_err(|e| format!("read {}: {e}", full_path.display()))?;
            hasher.update(&buf);
            file_bytes += take as u64;
            batch_bytes += take;
            batch.push((reg.dtype, buf));
            rem -= take as u64;
            if batch_bytes >= page_size {
                let jobs = std::mem::take(&mut batch);
                batch_bytes = 0;
                flush_tensor_batch(
                    writer, dedup, jobs, tpol.level, cores, use_gpu, archive_path, headroom,
                    &mut first_meta, &mut used_tensor_auto, dedup_saved, dedup_hits,
                )?;
            }
        }
    }
    if !batch.is_empty() {
        flush_tensor_batch(
            writer, dedup, batch, tpol.level, cores, use_gpu, archive_path, headroom,
            &mut first_meta, &mut used_tensor_auto, dedup_saved, dedup_hits,
        )?;
    }
    let meta = first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE));
    Ok((file_bytes, hasher.finish(), meta))
}
