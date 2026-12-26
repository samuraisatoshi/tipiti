// Media container & raw sample streaming (RAW16, WAV/PCM, and parallel-GOP RIFF/AVI).
use crate::profile::{CompressionPolicy, DomainType};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use tipiti_core::audio_demux::probe_audio_file;
use tipiti_core::avi_codec::scan_avi_gop_segments;
use tipiti_core::format::{
    EncodedBlock, encode_audio_media_block_framed, encode_avi_gop_block_framed,
    encode_image_media_block_framed, encode_pcm_block_framed, encode_raw16_block_framed,
    encode_video_media_gop_framed,
};
use tipiti_core::image_demux::{meta_from_raw_geom, probe_image_file};
use tipiti_core::video_demux::scan_video_gop_segments;
use tipiti_core::{
    ALGO_LOSSY, ALGO_MULTIPLANE, ALGO_STORE, ArchiveWriter, DEFAULT_BLOCK_SIZE,
    Raw16Mode, TRANSFORM_AUDIO_MEDIA, TRANSFORM_IMAGE_MEDIA, TRANSFORM_NONE, TRANSFORM_PCM_AUDIO,
    TRANSFORM_RAW16_MEDIA, TRANSFORM_VIDEO_AVI, TRANSFORM_VIDEO_MEDIA, Xxh64Hasher,
    parse_pnm16_header, parse_wav_pcm_header,
};

pub type StreamSummary = (u64, u64, (u8, u8));

pub fn try_stream_media(
    full_path: &Path,
    raw_geom: Option<(u32, u32, Raw16Mode)>,
    policy: &CompressionPolicy,
    writer: &mut ArchiveWriter,
    cores: usize,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let ipol = policy.resolve(DomainType::Image);
    let iq = ipol.lossy.image_quality();
    if iq.is_none() {
        if let Some(s) = try_stream_raw16(full_path, raw_geom, ipol.level, writer, archive_path, headroom)? {
            return Ok(Some(s));
        }
        if let Some(s) = try_stream_broad_image(full_path, None, None, ipol.level, writer, cores, archive_path, headroom)? {
            return Ok(Some(s));
        }
    } else if let Some(s) = try_stream_broad_image(full_path, raw_geom, iq, ipol.level, writer, cores, archive_path, headroom)? {
        return Ok(Some(s));
    }
    let apol = policy.resolve(DomainType::Audio);
    let aq = apol.lossy.audio_quality();
    if aq.is_none() {
        if let Some(s) = try_stream_wav_pcm(full_path, apol.level, writer, archive_path, headroom)? {
            return Ok(Some(s));
        }
        if let Some(s) = try_stream_broad_audio(full_path, None, apol.level, writer, cores, archive_path, headroom)? {
            return Ok(Some(s));
        }
    } else if let Some(s) = try_stream_broad_audio(full_path, aq, apol.level, writer, cores, archive_path, headroom)? {
        return Ok(Some(s));
    }
    let vpol = policy.resolve(DomainType::Video);
    let vq = vpol.lossy.video_quality();
    if vq.is_none()
        && let Some(s) = try_stream_avi_video(full_path, vpol.level, writer, cores, archive_path, headroom)?
    {
        return Ok(Some(s));
    }
    try_stream_broad_video(full_path, vq, vpol.level, writer, cores, archive_path, headroom)
}

/// Checks if a file is a 16-bit P6/P5 image or matches explicit `--raw-geom`, and streams it.
pub fn try_stream_raw16(
    full_path: &Path,
    raw_geom: Option<(u32, u32, Raw16Mode)>,
    zstd_level: i32,
    writer: &mut ArchiveWriter,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let file_size = f.metadata().map_err(|e| format!("stat {}: {e}", full_path.display()))?.len();
    let (mode, w, h, hdr_len) = if let Some((gw, gh, gm)) = raw_geom {
        let expected = (gw as u64) * (gh as u64) * (gm.bytes_per_pixel() as u64);
        if file_size != expected { return Ok(None); }
        (gm, gw, gh, 0usize)
    } else {
        let mut head = vec![0u8; file_size.min(4096) as usize];
        f.read_exact(&mut head).map_err(|e| format!("read {}: {e}", full_path.display()))?;
        let Some((pm, pw, ph, phdr)) = parse_pnm16_header(&head) else { return Ok(None); };
        let expected = (pw as u64) * (ph as u64) * (pm.bytes_per_pixel() as u64);
        if file_size != phdr as u64 + expected { return Ok(None); }
        (pm, pw, ph, phdr)
    };

    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let mut hdr_buf = vec![0u8; hdr_len];
    if hdr_len > 0 { f.read_exact(&mut hdr_buf).map_err(|e| format!("read header: {e}"))?; }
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
    if hdr_len > 0 { hasher.update(&hdr_buf); }
    let (mut rem_rows, mut first_hdr, mut first_meta, mut used_r16) = (h, Some(hdr_buf), None, false);
    while rem_rows > 0 {
        let take_rows = rem_rows.min(strip_rows);
        let mut pixels = vec![0u8; take_rows as usize * row_bytes];
        f.read_exact(&mut pixels).map_err(|e| format!("read pixels: {e}"))?;
        hasher.update(&pixels);
        let prefix = first_hdr.take().unwrap_or_default();
        tipiti_hw::check_disk_headroom(archive_path, (prefix.len() + pixels.len()) as u64, headroom)?;
        let blk = encode_raw16_block_framed(mode, w, take_rows, &prefix, &pixels, zstd_level)?;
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
    zstd_level: i32,
    writer: &mut ArchiveWriter,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let file_size = f.metadata().map_err(|e| format!("stat {}: {e}", full_path.display()))?.len();
    if file_size < 44 { return Ok(None); }
    let mut head = vec![0u8; file_size.min(4096) as usize];
    f.read_exact(&mut head).map_err(|e| format!("read {}: {e}", full_path.display()))?;
    let Some(info) = parse_wav_pcm_header(&head) else { return Ok(None); };
    let Some(data_end) = (info.header_len as u64).checked_add(info.data_len) else { return Ok(None); };
    if data_end > file_size { return Ok(None); }

    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let mut hdr_buf = vec![0u8; info.header_len];
    f.read_exact(&mut hdr_buf).map_err(|e| format!("read wav header: {e}"))?;
    let mut hasher = Xxh64Hasher::new(0);
    hasher.update(&hdr_buf);

    let frame_bytes = usize::from(info.channels) * usize::from(info.bytes_per_sample);
    let chunk_bytes = ((DEFAULT_BLOCK_SIZE / frame_bytes.max(1)).max(1) * frame_bytes) as u64;
    let tail_len = (file_size - data_end) as usize;
    let (mut rem, mut first_hdr, mut first_meta, mut used_pcm) = (info.data_len, Some(hdr_buf), None, false);

    while rem > 0 || first_hdr.is_some() {
        let take = rem.min(chunk_bytes) as usize;
        let mut pcm = vec![0u8; take];
        if take > 0 { f.read_exact(&mut pcm).map_err(|e| format!("read wav pcm: {e}"))?; hasher.update(&pcm); }
        rem -= take as u64;
        let tail = if rem == 0 && tail_len > 0 {
            let mut t = vec![0u8; tail_len];
            f.read_exact(&mut t).map_err(|e| format!("read wav tail: {e}"))?;
            hasher.update(&t);
            t
        } else { Vec::new() };
        let prefix = first_hdr.take().unwrap_or_default();
        tipiti_hw::check_disk_headroom(archive_path, (prefix.len() + pcm.len() + tail.len()) as u64, headroom)?;
        let blk = encode_pcm_block_framed(info.channels, info.bytes_per_sample, &prefix, &pcm, &tail, zstd_level)?;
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

/// Streams a RIFF/AVI (I420 + optional PCM) file encoding GOP segments in parallel across cores.
pub fn try_stream_avi_video(
    full_path: &Path,
    zstd_level: i32,
    writer: &mut ArchiveWriter,
    cores: usize,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let file_size = f.metadata().map_err(|e| format!("stat {}: {e}", full_path.display()))?.len();
    let Some((info, segs)) = scan_avi_gop_segments(&mut f, file_size)? else {
        return Ok(None);
    };

    let mut hasher = Xxh64Hasher::new(0);
    let (mut first_meta, mut used_vid) = (None, false);
    let batch_cap = if segs.is_empty() {
        1
    } else {
        let avg = ((segs[0].end - segs[0].start) as usize).max(1);
        cores.min((256 * 1024 * 1024 / avg).max(1)).clamp(1, 32)
    };
    let mut idx = 0usize;

    while idx < segs.len() {
        let end = (idx + batch_cap).min(segs.len());
        let mut jobs = Vec::with_capacity(end - idx);
        let mut est_bytes = 0u64;
        for seg in &segs[idx..end] {
            let len = (seg.end - seg.start) as usize;
            let mut raw = vec![0u8; len];
            f.seek(SeekFrom::Start(seg.start)).map_err(|e| format!("seek AVI segment: {e}"))?;
            f.read_exact(&mut raw).map_err(|e| format!("read AVI segment: {e}"))?;
            hasher.update(&raw);
            est_bytes += len as u64;
            jobs.push((seg.clone(), raw));
        }
        tipiti_hw::check_disk_headroom(archive_path, est_bytes, headroom)?;
        let encoded: Vec<Result<EncodedBlock, String>> =
            tipiti_hw::parallel_map(jobs, cores, |(seg, raw)| {
                encode_avi_gop_block_framed(&info, &seg, &raw, zstd_level)
            });
        for r in encoded {
            let rec = writer.write_encoded_block(r?)?;
            if rec.transform_id == TRANSFORM_VIDEO_AVI && rec.algo_id == ALGO_MULTIPLANE {
                used_vid = true;
                first_meta = Some((TRANSFORM_VIDEO_AVI, ALGO_MULTIPLANE));
            } else if !used_vid && first_meta.is_none() {
                first_meta = Some((rec.transform_id, rec.algo_id));
            }
        }
        idx = end;
    }
    Ok(Some((file_size, hasher.finish(), first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE)))))
}

/// Streams broad uncompressed video (AVI/Y4M/MOV/MKV) in parallel GOPs (lossless or lossy DCT).
pub fn try_stream_broad_video(
    full_path: &Path,
    lossy_q: Option<u8>,
    zstd_level: i32,
    writer: &mut ArchiveWriter,
    cores: usize,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let file_size = f.metadata().map_err(|e| format!("stat {}: {e}", full_path.display()))?.len();
    let Some((meta, segs)) = scan_video_gop_segments(&mut f, file_size)? else { return Ok(None); };

    let (mut hasher, mut first_meta, mut used_lossy, mut used_vid) = (Xxh64Hasher::new(0), None, false, false);
    let batch_cap = if segs.is_empty() {
        1
    } else {
        let avg = ((segs[0].end - segs[0].start) as usize).max(1);
        cores.min((256 * 1024 * 1024 / avg).max(1)).clamp(1, 32)
    };
    let mut idx = 0usize;
    while idx < segs.len() {
        let end = (idx + batch_cap).min(segs.len());
        let mut jobs = Vec::with_capacity(end - idx);
        let mut est_bytes = 0u64;
        for seg in &segs[idx..end] {
            let len = (seg.end - seg.start) as usize;
            let mut raw = vec![0u8; len];
            f.seek(SeekFrom::Start(seg.start)).map_err(|e| format!("seek video GOP: {e}"))?;
            f.read_exact(&mut raw).map_err(|e| format!("read video GOP: {e}"))?;
            est_bytes += len as u64;
            jobs.push((seg.clone(), raw));
        }
        tipiti_hw::check_disk_headroom(archive_path, est_bytes, headroom)?;
        type GopJobOut = Result<(EncodedBlock, Option<Vec<u8>>, Vec<u8>), String>;
        let encoded: Vec<GopJobOut> =
            tipiti_hw::parallel_map(jobs, cores, |(seg, raw)| {
                let (blk, rebuilt) = encode_video_media_gop_framed(&meta, &seg, &raw, lossy_q, zstd_level)?;
                Ok((blk, rebuilt, raw))
            });
        for r in encoded {
            let (blk, rebuilt, raw) = r?;
            hasher.update(rebuilt.as_deref().unwrap_or(&raw));
            let rec = writer.write_encoded_block(blk)?;
            if rec.algo_id == ALGO_LOSSY && rec.transform_id == TRANSFORM_VIDEO_MEDIA {
                used_lossy = true;
                first_meta = Some((TRANSFORM_VIDEO_MEDIA, ALGO_LOSSY));
            } else if !used_lossy && rec.transform_id == TRANSFORM_VIDEO_MEDIA && rec.algo_id == ALGO_MULTIPLANE {
                used_vid = true;
                first_meta = Some((TRANSFORM_VIDEO_MEDIA, ALGO_MULTIPLANE));
            } else if !used_lossy && !used_vid && first_meta.is_none() {
                first_meta = Some((rec.transform_id, rec.algo_id));
            }
        }
        idx = end;
    }
    Ok(Some((file_size, hasher.finish(), first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE)))))
}

/// Streams broad uncompressed images (PNM/BMP/TGA/TIFF/DNG/DPX/EXR/RAW) in row-aligned strips.
#[allow(clippy::too_many_arguments)]
pub fn try_stream_broad_image(
    full_path: &Path,
    raw_geom: Option<(u32, u32, Raw16Mode)>,
    lossy_q: Option<u8>,
    zstd_level: i32,
    writer: &mut ArchiveWriter,
    cores: usize,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let file_size = f.metadata().map_err(|e| format!("stat {}: {e}", full_path.display()))?.len();
    let meta = if let Some((w, h, mode)) = raw_geom {
        match meta_from_raw_geom(w, h, mode, file_size) { Some(m) => m, None => return Ok(None) }
    } else {
        let name = full_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match probe_image_file(&name, &mut f, file_size)? { Some(m) => m, None => return Ok(None) }
    };
    let row_bytes = meta.pix_fmt.row_bytes(meta.width as usize, meta.row_stride).ok_or("bad image stride")?;
    let max_strip_bytes = 32usize * 1024 * 1024;
    let total_h = meta.height;
    let strip_rows = if (total_h as usize) * row_bytes <= max_strip_bytes {
        total_h
    } else {
        let r = (max_strip_bytes / row_bytes.max(1)).max(16) as u32;
        (r & !15).max(16)
    };
    let mut prefix = vec![0u8; meta.pix_offset as usize];
    f.seek(SeekFrom::Start(0)).map_err(|e| format!("seek image prefix: {e}"))?;
    if !prefix.is_empty() { f.read_exact(&mut prefix).map_err(|e| format!("read image prefix: {e}"))?; }
    let tail_start = meta.pix_offset + meta.pix_len;
    let tail_len = (file_size - tail_start) as usize;
    let mut trailer = vec![0u8; tail_len];
    if tail_len > 0 {
        f.seek(SeekFrom::Start(tail_start)).map_err(|e| format!("seek image trailer: {e}"))?;
        f.read_exact(&mut trailer).map_err(|e| format!("read image trailer: {e}"))?;
    }
    f.seek(SeekFrom::Start(meta.pix_offset)).map_err(|e| format!("seek image body: {e}"))?;

    let mut strips = Vec::new();
    let mut y0 = 0u32;
    while y0 < total_h {
        let take = (total_h - y0).min(strip_rows);
        strips.push((y0, take));
        y0 += take;
    }
    let (mut hasher, mut first_meta, mut used_lossy, mut used_img) = (Xxh64Hasher::new(0), None, false, false);
    let strip_bytes = (strip_rows as usize * row_bytes).max(1);
    let batch_cap = cores.min((256 * 1024 * 1024 / strip_bytes).max(1)).clamp(1, 32);
    let mut idx = 0usize;
    while idx < strips.len() {
        let end = (idx + batch_cap).min(strips.len());
        let mut jobs = Vec::with_capacity(end - idx);
        let mut est_bytes = 0u64;
        for (si, &(sy, take)) in strips[idx..end].iter().enumerate() {
            let gidx = idx + si;
            let pfx = if gidx == 0 { std::mem::take(&mut prefix) } else { Vec::new() };
            let trl = if gidx + 1 == strips.len() { std::mem::take(&mut trailer) } else { Vec::new() };
            let mut body = vec![0u8; take as usize * row_bytes];
            f.read_exact(&mut body).map_err(|e| format!("read image strip: {e}"))?;
            let mut sm = meta;
            sm.height = take;
            sm.pix_offset = pfx.len() as u64;
            sm.pix_len = body.len() as u64;
            sm.exr_y_min = meta.exr_y_min + sy as i32;
            est_bytes += (pfx.len() + body.len() + trl.len()) as u64;
            jobs.push((sm, pfx, body, trl));
        }
        tipiti_hw::check_disk_headroom(archive_path, est_bytes, headroom)?;
        type ImgStripOut = Result<(EncodedBlock, Option<Vec<u8>>, Vec<u8>, Vec<u8>, Vec<u8>), String>;
        let encoded: Vec<ImgStripOut> = tipiti_hw::parallel_map(jobs, cores, |(sm, pfx, body, trl)| {
            let (blk, rebuilt) = encode_image_media_block_framed(&sm, &pfx, &body, &trl, lossy_q, zstd_level)?;
            Ok((blk, rebuilt, pfx, body, trl))
        });
        for r in encoded {
            let (blk, rebuilt, pfx, body, trl) = r?;
            if let Some(rb) = rebuilt { hasher.update(&rb); }
            else { hasher.update(&pfx); hasher.update(&body); hasher.update(&trl); }
            let rec = writer.write_encoded_block(blk)?;
            if rec.algo_id == ALGO_LOSSY && rec.transform_id == TRANSFORM_IMAGE_MEDIA {
                used_lossy = true;
                first_meta = Some((TRANSFORM_IMAGE_MEDIA, ALGO_LOSSY));
            } else if !used_lossy && rec.transform_id == TRANSFORM_IMAGE_MEDIA && rec.algo_id == ALGO_MULTIPLANE {
                used_img = true;
                first_meta = Some((TRANSFORM_IMAGE_MEDIA, ALGO_MULTIPLANE));
            } else if !used_lossy && !used_img && first_meta.is_none() {
                first_meta = Some((rec.transform_id, rec.algo_id));
            }
        }
        idx = end;
    }
    Ok(Some((file_size, hasher.finish(), first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE)))))
}

/// Streams broad uncompressed audio (WAV/RF64/AIFF/AIFC/CAF) in parallel frame-aligned chunks.
pub fn try_stream_broad_audio(
    full_path: &Path,
    lossy_q: Option<u8>,
    zstd_level: i32,
    writer: &mut ArchiveWriter,
    cores: usize,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let file_size = f.metadata().map_err(|e| format!("stat {}: {e}", full_path.display()))?.len();
    let Some(meta) = probe_audio_file(&mut f, file_size)? else { return Ok(None); };
    if meta.data_len == 0 { return Ok(None); }
    let fb = usize::from(meta.channels) * usize::from(meta.sample_fmt.bytes_per_sample());
    let target_frames = ((2 * 1024 * 1024) / fb.max(1)).max(1024);
    let chunk_bytes = (((target_frames / 1024).max(1) * 1024) * fb) as u64;

    let mut prefix = vec![0u8; meta.data_offset as usize];
    f.seek(SeekFrom::Start(0)).map_err(|e| format!("seek audio prefix: {e}"))?;
    if !prefix.is_empty() { f.read_exact(&mut prefix).map_err(|e| format!("read audio prefix: {e}"))?; }
    let tail_start = meta.data_offset + meta.data_len;
    let tail_len = (file_size - tail_start) as usize;
    let mut trailer = vec![0u8; tail_len];
    if tail_len > 0 {
        f.seek(SeekFrom::Start(tail_start)).map_err(|e| format!("seek audio trailer: {e}"))?;
        f.read_exact(&mut trailer).map_err(|e| format!("read audio trailer: {e}"))?;
    }
    f.seek(SeekFrom::Start(meta.data_offset)).map_err(|e| format!("seek audio data: {e}"))?;

    let mut chunks = Vec::new();
    let mut rem = meta.data_len;
    while rem > 0 {
        let take = rem.min(chunk_bytes) as usize;
        chunks.push(take);
        rem -= take as u64;
    }
    let (mut hasher, mut first_meta, mut used_lossy, mut used_aud) = (Xxh64Hasher::new(0), None, false, false);
    let batch_cap = cores.min((256 * 1024 * 1024 / (chunk_bytes as usize).max(1)).max(1)).clamp(1, 32);
    let mut idx = 0usize;
    while idx < chunks.len() {
        let end = (idx + batch_cap).min(chunks.len());
        let mut jobs = Vec::with_capacity(end - idx);
        let mut est_bytes = 0u64;
        for (ci, &take) in chunks[idx..end].iter().enumerate() {
            let gidx = idx + ci;
            let pfx = if gidx == 0 { std::mem::take(&mut prefix) } else { Vec::new() };
            let trl = if gidx + 1 == chunks.len() { std::mem::take(&mut trailer) } else { Vec::new() };
            let mut pcm = vec![0u8; take];
            f.read_exact(&mut pcm).map_err(|e| format!("read audio pcm: {e}"))?;
            est_bytes += (pfx.len() + pcm.len() + trl.len()) as u64;
            jobs.push((pfx, pcm, trl));
        }
        tipiti_hw::check_disk_headroom(archive_path, est_bytes, headroom)?;
        type AudChunkOut = Result<(EncodedBlock, Option<Vec<u8>>, Vec<u8>, Vec<u8>, Vec<u8>), String>;
        let encoded: Vec<AudChunkOut> = tipiti_hw::parallel_map(jobs, cores, |(pfx, pcm, trl)| {
            let (blk, rebuilt) = encode_audio_media_block_framed(&meta, &pfx, &pcm, &trl, lossy_q, zstd_level)?;
            Ok((blk, rebuilt, pfx, pcm, trl))
        });
        for r in encoded {
            let (blk, rebuilt, pfx, pcm, trl) = r?;
            if let Some(rb) = rebuilt { hasher.update(&rb); }
            else { hasher.update(&pfx); hasher.update(&pcm); hasher.update(&trl); }
            let rec = writer.write_encoded_block(blk)?;
            if rec.algo_id == ALGO_LOSSY && rec.transform_id == TRANSFORM_AUDIO_MEDIA {
                used_lossy = true;
                first_meta = Some((TRANSFORM_AUDIO_MEDIA, ALGO_LOSSY));
            } else if !used_lossy && rec.transform_id == TRANSFORM_AUDIO_MEDIA && rec.algo_id == ALGO_MULTIPLANE {
                used_aud = true;
                first_meta = Some((TRANSFORM_AUDIO_MEDIA, ALGO_MULTIPLANE));
            } else if !used_lossy && !used_aud && first_meta.is_none() {
                first_meta = Some((rec.transform_id, rec.algo_id));
            }
        }
        idx = end;
    }
    Ok(Some((file_size, hasher.finish(), first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE)))))
}