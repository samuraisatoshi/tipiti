// CLI tensor container inspection and bounded-RAM region-aware streaming.
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use tipiti_core::format::{
    EncodedBlock, encode_block_framed, encode_pcm_block_framed, encode_raw16_block_framed,
    encode_tensor_block_framed,
};
use tipiti_core::tensor_parse::{TensorLayout, inspect_file};
use tipiti_core::{
    ALGO_MULTIPLANE, ALGO_STORE, ArchiveWriter, ContentKind, DEFAULT_BLOCK_SIZE, DedupKey,
    DedupRef, DedupStore, Raw16Mode, TRANSFORM_NONE, TRANSFORM_PCM_AUDIO, TRANSFORM_RAW16_MEDIA,
    TRANSFORM_TENSOR_AUTO, TensorDtype, Xxh64Hasher, classify, format_size, parse_pnm16_header,
    parse_wav_pcm_header, shannon_entropy,
};

pub fn cmd_inspect(args: &[String]) -> Result<(), String> {
    let (path, raw_geom) = crate::args::parse_inspect(args)?;
    if let Some((w, h, mode)) = raw_geom {
        let size = std::fs::metadata(&path).map_err(|e| format!("stat {}: {e}", path.display()))?.len();
        println!("File:       {}", path.display());
        println!("Container:  RAW16 (--raw-geom {}x{}:{})", w, h, mode.label());
        println!("Size:       {} ({} B)", format_size(size), size);
        println!("Strategy:   YCoCg-R/Haar-G + Hybrid 4-tap/MED + MDL(k-split+zstd / Tile64 Rice)");
        return Ok(());
    }
    if let Some(layout) = inspect_file(&path) {
        print_tensor_layout(&path, &layout);
        return Ok(());
    }
    let mut f = File::open(&path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let size = f.metadata().map_err(|e| format!("stat {}: {e}", path.display()))?.len();
    let mut head = vec![0u8; size.min(4096) as usize];
    f.read_exact(&mut head).map_err(|e| format!("read {}: {e}", path.display()))?;
    let kind = classify(&path.to_string_lossy(), &head);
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
        ContentKind::RawImage => "zstd-3 (MDL)",
        ContentKind::PcmAudio => "PCM_AUDIO (Mid/Side + fixed LPC k=1..3 + byte-plane MDL)",
        ContentKind::TextOrCode => "zstd-3 (MDL)",
        ContentKind::Binary => {
            if ent > 7.85 { "STORE bypass (>7.85 bpb)" } else { "zstd-3 (MDL)" }
        }
    };
    println!("Strategy:   {}", strat);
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
            Some(d) => encode_tensor_block_framed(d, &raw, 3),
            None => encode_block_framed(ContentKind::Binary, &raw, 3),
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
                    let blk = enc_slots[uidx].take().expect("encoded block missing");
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
                (DEFAULT_BLOCK_SIZE / s).max(1) * s
            }
            None => DEFAULT_BLOCK_SIZE,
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
                    writer, dedup, jobs, cores, use_gpu, archive_path, headroom,
                    &mut first_meta, &mut used_tensor_auto, dedup_saved, dedup_hits,
                )?;
            }
        }
    }
    if !batch.is_empty() {
        flush_tensor_batch(
            writer, dedup, batch, cores, use_gpu, archive_path, headroom,
            &mut first_meta, &mut used_tensor_auto, dedup_saved, dedup_hits,
        )?;
    }
    let meta = first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE));
    Ok((file_bytes, hasher.finish(), meta))
}

pub type StreamSummary = (u64, u64, (u8, u8));
/// Checks if a file is a 16-bit P6/P5 image or matches explicit `--raw-geom`, and streams it.
pub fn try_stream_raw16(
    full_path: &Path,
    raw_geom: Option<(u32, u32, Raw16Mode)>,
    writer: &mut ArchiveWriter,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let file_size = f.metadata().map_err(|e| format!("stat {}: {e}", full_path.display()))?.len();
    let (mode, w, h, hdr_len) = if let Some((gw, gh, gm)) = raw_geom {
        let expected = (gw as u64) * (gh as u64) * (gm.bytes_per_pixel() as u64);
        if file_size != expected {
            return Ok(None);
        }
        (gm, gw, gh, 0usize)
    } else {
        let mut head = vec![0u8; file_size.min(4096) as usize];
        f.read_exact(&mut head).map_err(|e| format!("read {}: {e}", full_path.display()))?;
        let Some((pm, pw, ph, phdr)) = parse_pnm16_header(&head) else {
            return Ok(None);
        };
        let expected = (pw as u64) * (ph as u64) * (pm.bytes_per_pixel() as u64);
        if file_size != phdr as u64 + expected {
            return Ok(None);
        }
        (pm, pw, ph, phdr)
    };

    // Reopen from byte 0 so header prefix is preserved verbatim on strip 0.
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let mut hdr_buf = vec![0u8; hdr_len];
    if hdr_len > 0 {
        f.read_exact(&mut hdr_buf).map_err(|e| format!("read header: {e}"))?;
    }
    let row_bytes = (w as usize) * mode.bytes_per_pixel();
    let is_bayer = matches!(mode, Raw16Mode::Bayer16Le | Raw16Mode::Bayer16Be);
    let max_strip_bytes = 16usize * 1024 * 1024;
    let strip_rows = if (h as usize) * row_bytes <= max_strip_bytes {
        h
    } else {
        let r = (max_strip_bytes / row_bytes.max(1)).max(if is_bayer { 2 } else { 1 }) as u32;
        if is_bayer { (r & !1).max(2) } else { r }
    };

    let mut hasher = Xxh64Hasher::new(0);
    if hdr_len > 0 {
        hasher.update(&hdr_buf);
    }
    let mut rem_rows = h;
    let mut first_hdr = Some(hdr_buf);
    let mut first_meta: Option<(u8, u8)> = None;
    let mut used_r16 = false;
    while rem_rows > 0 {
        let take_rows = rem_rows.min(strip_rows);
        let mut pixels = vec![0u8; take_rows as usize * row_bytes];
        f.read_exact(&mut pixels).map_err(|e| format!("read pixels: {e}"))?;
        hasher.update(&pixels);
        let prefix = first_hdr.take().unwrap_or_default();
        tipiti_hw::check_disk_headroom(archive_path, (prefix.len() + pixels.len()) as u64, headroom)?;
        let blk = encode_raw16_block_framed(mode, w, take_rows, &prefix, &pixels, 3)?;
        let rec = writer.write_encoded_block(blk)?;
        if rec.transform_id == TRANSFORM_RAW16_MEDIA && rec.algo_id == ALGO_MULTIPLANE {
            used_r16 = true;
            first_meta = Some((TRANSFORM_RAW16_MEDIA, ALGO_MULTIPLANE));
        } else if !used_r16 && first_meta.is_none() {
            first_meta = Some((rec.transform_id, rec.algo_id));
        }
        rem_rows -= take_rows;
    }
    Ok(Some((file_size, hasher.finish(), first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE)))))
}

/// Streams a 16/24-bit WAV/PCM file in frame-aligned blocks while preserving header and tail.
pub fn try_stream_wav_pcm(
    full_path: &Path,
    writer: &mut ArchiveWriter,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let file_size = f.metadata().map_err(|e| format!("stat {}: {e}", full_path.display()))?.len();
    if file_size < 44 {
        return Ok(None);
    }
    let mut head = vec![0u8; file_size.min(4096) as usize];
    f.read_exact(&mut head).map_err(|e| format!("read {}: {e}", full_path.display()))?;
    let Some(info) = parse_wav_pcm_header(&head) else {
        return Ok(None);
    };
    let data_end = (info.header_len as u64).checked_add(info.data_len);
    if data_end.is_none_or(|e| e > file_size) {
        return Ok(None);
    }

    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let mut hdr_buf = vec![0u8; info.header_len];
    f.read_exact(&mut hdr_buf).map_err(|e| format!("read wav header: {e}"))?;
    let mut hasher = Xxh64Hasher::new(0);
    hasher.update(&hdr_buf);

    let frame_bytes = usize::from(info.channels) * usize::from(info.bytes_per_sample);
    let chunk_frames = (DEFAULT_BLOCK_SIZE / frame_bytes.max(1)).max(1);
    let chunk_bytes = (chunk_frames * frame_bytes) as u64;
    let tail_len = (file_size - data_end.unwrap()) as usize;
    let mut rem = info.data_len;
    let mut first_hdr = Some(hdr_buf);
    let mut first_meta: Option<(u8, u8)> = None;
    let mut used_pcm = false;

    while rem > 0 || first_hdr.is_some() {
        let take = rem.min(chunk_bytes) as usize;
        let mut pcm = vec![0u8; take];
        if take > 0 {
            f.read_exact(&mut pcm).map_err(|e| format!("read wav pcm: {e}"))?;
            hasher.update(&pcm);
        }
        rem -= take as u64;
        let tail = if rem == 0 && tail_len > 0 {
            let mut t = vec![0u8; tail_len];
            f.read_exact(&mut t).map_err(|e| format!("read wav tail: {e}"))?;
            hasher.update(&t);
            t
        } else {
            Vec::new()
        };
        let prefix = first_hdr.take().unwrap_or_default();
        let write_len = (prefix.len() + pcm.len() + tail.len()) as u64;
        tipiti_hw::check_disk_headroom(archive_path, write_len, headroom)?;
        let blk = encode_pcm_block_framed(info.channels, info.bytes_per_sample, &prefix, &pcm, &tail, 3)?;
        let rec = writer.write_encoded_block(blk)?;
        if rec.transform_id == TRANSFORM_PCM_AUDIO && rec.algo_id == ALGO_MULTIPLANE {
            used_pcm = true;
            first_meta = Some((TRANSFORM_PCM_AUDIO, ALGO_MULTIPLANE));
        } else if !used_pcm && first_meta.is_none() {
            first_meta = Some((rec.transform_id, rec.algo_id));
        }
    }
    Ok(Some((file_size, hasher.finish(), first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE)))))
}
