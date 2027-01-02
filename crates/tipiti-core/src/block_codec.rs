// Block-level Zero-Regret MDL framing, dispatch, and verification.
use crate::audio_demux::AudioTrackMeta;
use crate::audio_media;
use crate::avi_codec::{self, AviGopSegment, AviInfo};
use crate::bin_bcj::{self, BcjSlice};
use crate::bin_homology;
use crate::checksum::xxh64;
use crate::columnar;
use crate::image_media;
use crate::image_pix::ImageMeta;
use crate::format::{
    ALGO_CM_NEURAL, ALGO_EC_DAG_REPAIR, ALGO_LF_WT_BWT, ALGO_LOSSY, ALGO_MULTIPLANE, ALGO_PIC16_CM, ALGO_STORE, ALGO_VOL3D_NLMS,
    ALGO_ZSTD, BlockRecord, TRANSFORM_AUDIO_MEDIA, TRANSFORM_BIN_HOMOLOGY, TRANSFORM_IMAGE_MEDIA,
    TRANSFORM_LOG_TEMPLATE_COL, TRANSFORM_NDJSON_V2, TRANSFORM_NONE, TRANSFORM_ONTOLOGY_COLUMNAR,
    TRANSFORM_PCM_AUDIO, TRANSFORM_RAW16_MEDIA, TRANSFORM_STRUCT_AUTO, TRANSFORM_TENSOR_AUTO,
    TRANSFORM_TEXT_TEMPLATE_V2, TRANSFORM_ULTRA_PP, TRANSFORM_VIDEO_AVI, TRANSFORM_VIDEO_MEDIA,
};
use crate::ultra_codec;
use crate::log_template;
use crate::ndjson_codec;
use crate::pcm_codec;
use crate::raw16_codec::{self, Raw16Mode};
use crate::router::{self, ContentKind};
use crate::struct_codec;
use crate::tensor_codec;
use crate::tensor_parse::TensorDtype;
use crate::text_template_v2;
use crate::video_demux::VideoTrackMeta;
use crate::video_media;
use crate::zstd_ffi;

pub struct EncodedBlock {
    pub raw_len: u32,
    pub payload: Vec<u8>,
    pub xxh64: u64,
    pub transform_id: u8,
    pub algo_id: u8,
}

/// Encodes one independent block using content-type routing, entropy bypass, and MDL gate.
pub fn encode_block_framed(kind: ContentKind, raw: &[u8], zstd_level: i32) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "block exceeds 4 GiB")?;
    if kind == ContentKind::PreCompressed
        || (kind == ContentKind::Binary
            && raw.len() >= 4096
            && router::shannon_entropy(&raw[..4096]) > tensor_codec::PLANE_ENTROPY_STORE_THRESHOLD)
    {
        return Ok(EncodedBlock {
            raw_len,
            payload: raw.to_vec(),
            xxh64: xxh64(raw, 0),
            transform_id: TRANSFORM_NONE,
            algo_id: ALGO_STORE,
        });
    }

    let mut best_payload: Option<Vec<u8>> = None;
    let mut best_t = TRANSFORM_NONE;
    let mut best_a = ALGO_STORE;
    let mut best_len = raw.len();

    if kind == ContentKind::CloudLog
        && let Some(log_env) = log_template::encode_logs(raw, zstd_level)
        && log_env.len() < best_len
    {
        best_len = log_env.len();
        best_payload = Some(log_env);
        best_t = TRANSFORM_LOG_TEMPLATE_COL;
        best_a = ALGO_MULTIPLANE;
    }

    if matches!(kind, ContentKind::CloudLog | ContentKind::TextOrCode)
        && text_template_v2::has_structured_tokens(raw)
        && let Some(tpl_env) = text_template_v2::encode_text_v2(raw, zstd_level)
        && tpl_env.len() < best_len
    {
        best_len = tpl_env.len();
        best_payload = Some(tpl_env);
        best_t = TRANSFORM_TEXT_TEMPLATE_V2;
        best_a = ALGO_MULTIPLANE;
    }

    let is_bin_fmt = kind == ContentKind::Binary && bin_bcj::is_exec_or_font(raw);
    if kind == ContentKind::Binary
        && !is_bin_fmt
        && let Some(str_env) = struct_codec::encode_struct_block(raw, zstd_level)
        && str_env.len() < best_len
    {
        best_len = str_env.len();
        best_payload = Some(str_env);
        best_t = TRANSFORM_STRUCT_AUTO;
        best_a = ALGO_MULTIPLANE;
    }

    if kind == ContentKind::StructuredNdjson
        && let Some(col) = columnar::encode_ndjson(raw)
        && let Ok(col_len) = u32::try_from(col.len())
        && let Ok(zcol) = zstd_ffi::compress(&col, zstd_level)
        && zcol.len() + 4 < best_len
    {
        let mut framed = Vec::with_capacity(4 + zcol.len());
        framed.extend_from_slice(&col_len.to_le_bytes());
        framed.extend_from_slice(&zcol);
        best_len = framed.len();
        best_payload = Some(framed);
        best_t = TRANSFORM_ONTOLOGY_COLUMNAR;
        best_a = ALGO_ZSTD;
    }

    if kind == ContentKind::StructuredNdjson
        && let Some(jsn) = ndjson_codec::encode_ndjson_v2(raw, zstd_level)
        && jsn.len() < best_len
    {
        best_len = jsn.len();
        best_payload = Some(jsn);
        best_t = TRANSFORM_NDJSON_V2;
        best_a = ALGO_MULTIPLANE;
    }

    if let Ok(zraw) = zstd_ffi::compress(raw, zstd_level)
        && zraw.len() < best_len
    {
        best_len = zraw.len();
        best_payload = Some(zraw);
        best_t = TRANSFORM_NONE;
        best_a = ALGO_ZSTD;
    }

    if is_bin_fmt {
        let slices = bin_bcj::local_arm64_slices(raw);
        if let Some(bin_env) = bin_homology::encode_bin_block(raw, &slices, zstd_level, best_len) {
            best_payload = Some(bin_env);
            best_t = TRANSFORM_BIN_HOMOLOGY;
            best_a = ALGO_MULTIPLANE;
        }
    }

    let payload = best_payload.unwrap_or_else(|| raw.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a })
}

/// Encodes one tensor block using multi-plane auto-dispatch, entropy bypass, and MDL gate.
pub fn encode_tensor_block_framed(dtype: TensorDtype, raw: &[u8], zstd_level: i32) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "block exceeds 4 GiB")?;
    let is_generic = matches!(
        dtype,
        TensorDtype::I16 | TensorDtype::U16 | TensorDtype::I32 | TensorDtype::U32
            | TensorDtype::I64 | TensorDtype::U64 | TensorDtype::F64
    );
    let mp = tensor_codec::encode_tensor_payload(dtype, raw, zstd_level);
    if let Some(env) = mp {
        let try_raw = is_generic
            && env.len() * 100 > raw.len() * 92
            && raw.len() >= 4096
            && router::shannon_entropy(&raw[..4096]) <= tensor_codec::PLANE_ENTROPY_STORE_THRESHOLD;
        if try_raw
            && let Ok(zraw) = zstd_ffi::compress(raw, zstd_level)
            && zraw.len() < env.len()
        {
            let h = xxh64(&zraw, 0);
            return Ok(EncodedBlock { raw_len, payload: zraw, xxh64: h, transform_id: TRANSFORM_NONE, algo_id: ALGO_ZSTD });
        }
        let h = xxh64(&env, 0);
        return Ok(EncodedBlock { raw_len, payload: env, xxh64: h, transform_id: TRANSFORM_TENSOR_AUTO, algo_id: ALGO_MULTIPLANE });
    }
    if raw.len() >= 4096 && router::shannon_entropy(&raw[..4096]) > tensor_codec::PLANE_ENTROPY_STORE_THRESHOLD {
        return Ok(EncodedBlock { raw_len, payload: raw.to_vec(), xxh64: xxh64(raw, 0), transform_id: TRANSFORM_NONE, algo_id: ALGO_STORE });
    }
    if let Ok(zraw) = zstd_ffi::compress(raw, zstd_level)
        && zraw.len() < raw.len()
    {
        let h = xxh64(&zraw, 0);
        return Ok(EncodedBlock { raw_len, payload: zraw, xxh64: h, transform_id: TRANSFORM_NONE, algo_id: ALGO_ZSTD });
    }
    Ok(EncodedBlock { raw_len, payload: raw.to_vec(), xxh64: xxh64(raw, 0), transform_id: TRANSFORM_NONE, algo_id: ALGO_STORE })
}

/// Encodes one 16-bit raw image frame or strip with Zero-Regret MDL against raw zstd.
pub fn encode_raw16_block_framed(
    mode: Raw16Mode,
    w: u32,
    h: u32,
    hdr_prefix: &[u8],
    pixels: &[u8],
    zstd_level: i32,
) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(hdr_prefix.len() + pixels.len()).map_err(|_| "block exceeds 4 GiB")?;
    let mut best_payload = raw16_codec::encode_raw16_frame(mode, w, h, hdr_prefix, pixels, zstd_level);
    let mut best_t = if best_payload.is_some() { TRANSFORM_RAW16_MEDIA } else { TRANSFORM_NONE };
    let mut best_a = if best_payload.is_some() { ALGO_MULTIPLANE } else { ALGO_STORE };
    let best_len = best_payload.as_ref().map(|p| p.len()).unwrap_or(raw_len as usize);

    let full = (!hdr_prefix.is_empty()).then(|| {
        let mut f = Vec::with_capacity(raw_len as usize);
        f.extend_from_slice(hdr_prefix);
        f.extend_from_slice(pixels);
        f
    });
    let raw_slice = full.as_deref().unwrap_or(pixels);
    if let Ok(zraw) = zstd_ffi::compress(raw_slice, zstd_level)
        && zraw.len() < best_len
    {
        best_payload = Some(zraw);
        best_t = TRANSFORM_NONE;
        best_a = ALGO_ZSTD;
    }
    let payload = best_payload.unwrap_or_else(|| raw_slice.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a })
}

/// Encodes one WAV/PCM frame block with Zero-Regret MDL against raw zstd.
pub fn encode_pcm_block_framed(
    channels: u16,
    bps: u8,
    hdr_prefix: &[u8],
    pcm: &[u8],
    tail: &[u8],
    zstd_level: i32,
) -> Result<EncodedBlock, String> {
    let total = hdr_prefix.len() + pcm.len() + tail.len();
    let raw_len = u32::try_from(total).map_err(|_| "block exceeds 4 GiB")?;
    let mut best_payload = pcm_codec::encode_pcm_block(channels, bps, hdr_prefix, pcm, tail, zstd_level);
    let mut best_t = if best_payload.is_some() { TRANSFORM_PCM_AUDIO } else { TRANSFORM_NONE };
    let mut best_a = if best_payload.is_some() { ALGO_MULTIPLANE } else { ALGO_STORE };
    let best_len = best_payload.as_ref().map(|p| p.len()).unwrap_or(total);

    let full = (!hdr_prefix.is_empty() || !tail.is_empty()).then(|| {
        let mut f = Vec::with_capacity(total);
        f.extend_from_slice(hdr_prefix);
        f.extend_from_slice(pcm);
        f.extend_from_slice(tail);
        f
    });
    let raw_slice = full.as_deref().unwrap_or(pcm);
    if let Ok(zraw) = zstd_ffi::compress(raw_slice, zstd_level)
        && zraw.len() < best_len
    {
        best_payload = Some(zraw);
        best_t = TRANSFORM_NONE;
        best_a = ALGO_ZSTD;
    }
    let payload = best_payload.unwrap_or_else(|| raw_slice.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a })
}

/// Encodes one RIFF/AVI GOP segment with Zero-Regret MDL against raw zstd.
pub fn encode_avi_gop_block_framed(
    info: &AviInfo,
    seg: &AviGopSegment,
    raw: &[u8],
    zstd_level: i32,
) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "AVI GOP segment exceeds 4 GiB")?;
    let mut best_payload = avi_codec::encode_avi_gop_block(info, seg, raw, zstd_level);
    let mut best_t = if best_payload.is_some() { TRANSFORM_VIDEO_AVI } else { TRANSFORM_NONE };
    let mut best_a = if best_payload.is_some() { ALGO_MULTIPLANE } else { ALGO_STORE };
    let best_len = best_payload.as_ref().map(|p| p.len()).unwrap_or(raw.len());
    if let Ok(zraw) = zstd_ffi::compress(raw, zstd_level)
        && zraw.len() < best_len
    {
        best_payload = Some(zraw);
        best_t = TRANSFORM_NONE;
        best_a = ALGO_ZSTD;
    }
    let payload = best_payload.unwrap_or_else(|| raw.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a })
}

/// Encodes one broad video GOP (AVI/Y4M/MOV/MKV) lossless or opt-in lossy DCT.
pub fn encode_video_media_gop_framed(
    meta: &VideoTrackMeta,
    seg: &AviGopSegment,
    raw: &[u8],
    lossy_q: Option<u8>,
    zstd_level: i32,
) -> Result<(EncodedBlock, Option<Vec<u8>>), String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "video GOP segment exceeds 4 GiB")?;
    if let Some(q) = lossy_q
        && let Some((payload, Some(rebuilt))) = video_media::encode_video_media_gop(meta, seg, raw, Some(q), zstd_level)?
    {
        let h = xxh64(&payload, 0);
        return Ok((EncodedBlock { raw_len, payload, xxh64: h, transform_id: TRANSFORM_VIDEO_MEDIA, algo_id: ALGO_LOSSY }, Some(rebuilt)));
    }
    let mut best_payload = video_media::encode_video_media_gop(meta, seg, raw, None, zstd_level)?.map(|(p, _)| p);
    let mut best_t = if best_payload.is_some() { TRANSFORM_VIDEO_MEDIA } else { TRANSFORM_NONE };
    let mut best_a = if best_payload.is_some() { ALGO_MULTIPLANE } else { ALGO_STORE };
    let best_len = best_payload.as_ref().map(|p| p.len()).unwrap_or(raw.len());
    if let Ok(zraw) = zstd_ffi::compress(raw, zstd_level) && zraw.len() < best_len {
        best_payload = Some(zraw);
        best_t = TRANSFORM_NONE;
        best_a = ALGO_ZSTD;
    }
    let payload = best_payload.unwrap_or_else(|| raw.to_vec());
    let h = xxh64(&payload, 0);
    Ok((EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a }, None))
}

/// Encodes one broad image strip (PNM/BMP/TGA/TIFF/DNG/DPX/EXR/RAW) lossless or lossy DCT.
pub fn encode_image_media_block_framed(
    meta: &ImageMeta,
    prefix: &[u8],
    body: &[u8],
    trailer: &[u8],
    lossy_q: Option<u8>,
    zstd_level: i32,
) -> Result<(EncodedBlock, Option<Vec<u8>>), String> {
    let raw_len = u32::try_from(prefix.len() + body.len() + trailer.len()).map_err(|_| "image block exceeds 4 GiB")?;
    if let Some(q) = lossy_q
        && let Some((payload, Some(rebuilt))) = image_media::encode_image_media_block(meta, prefix, body, trailer, Some(q), zstd_level)?
    {
        let h = xxh64(&payload, 0);
        return Ok((EncodedBlock { raw_len, payload, xxh64: h, transform_id: TRANSFORM_IMAGE_MEDIA, algo_id: ALGO_LOSSY }, Some(rebuilt)));
    }
    let mut best_payload = image_media::encode_image_media_block(meta, prefix, body, trailer, None, zstd_level)?.map(|(p, _)| p);
    let mut best_t = if best_payload.is_some() { TRANSFORM_IMAGE_MEDIA } else { TRANSFORM_NONE };
    let mut best_a = if best_payload.is_some() { ALGO_MULTIPLANE } else { ALGO_STORE };
    let best_len = best_payload.as_ref().map(|p| p.len()).unwrap_or(raw_len as usize);
    let full = (!prefix.is_empty() || !trailer.is_empty()).then(|| {
        let mut f = Vec::with_capacity(raw_len as usize);
        f.extend_from_slice(prefix); f.extend_from_slice(body); f.extend_from_slice(trailer);
        f
    });
    let raw_slice = full.as_deref().unwrap_or(body);
    if let Ok(zraw) = zstd_ffi::compress(raw_slice, zstd_level) && zraw.len() < best_len {
        best_payload = Some(zraw); best_t = TRANSFORM_NONE; best_a = ALGO_ZSTD;
    }
    let payload = best_payload.unwrap_or_else(|| raw_slice.to_vec());
    let h = xxh64(&payload, 0);
    Ok((EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a }, None))
}

/// Encodes one broad audio chunk (WAV/RF64/AIFF/AIFC/CAF) lossless or lossy MDCT-1024.
pub fn encode_audio_media_block_framed(
    meta: &AudioTrackMeta,
    prefix: &[u8],
    pcm: &[u8],
    trailer: &[u8],
    lossy_q: Option<u8>,
    zstd_level: i32,
) -> Result<(EncodedBlock, Option<Vec<u8>>), String> {
    let raw_len = u32::try_from(prefix.len() + pcm.len() + trailer.len()).map_err(|_| "audio block exceeds 4 GiB")?;
    if let Some(q) = lossy_q
        && let Some((payload, Some(rebuilt))) = audio_media::encode_audio_media_block(meta, prefix, pcm, trailer, Some(q), zstd_level)?
    {
        let h = xxh64(&payload, 0);
        return Ok((EncodedBlock { raw_len, payload, xxh64: h, transform_id: TRANSFORM_AUDIO_MEDIA, algo_id: ALGO_LOSSY }, Some(rebuilt)));
    }
    let mut best_payload = audio_media::encode_audio_media_block(meta, prefix, pcm, trailer, None, zstd_level)?.map(|(p, _)| p);
    let mut best_t = if best_payload.is_some() { TRANSFORM_AUDIO_MEDIA } else { TRANSFORM_NONE };
    let mut best_a = if best_payload.is_some() { ALGO_MULTIPLANE } else { ALGO_STORE };
    let best_len = best_payload.as_ref().map(|p| p.len()).unwrap_or(raw_len as usize);
    let full = (!prefix.is_empty() || !trailer.is_empty()).then(|| {
        let mut f = Vec::with_capacity(raw_len as usize);
        f.extend_from_slice(prefix); f.extend_from_slice(pcm); f.extend_from_slice(trailer);
        f
    });
    let raw_slice = full.as_deref().unwrap_or(pcm);
    if let Ok(zraw) = zstd_ffi::compress(raw_slice, zstd_level) && zraw.len() < best_len {
        best_payload = Some(zraw); best_t = TRANSFORM_NONE; best_a = ALGO_ZSTD;
    }
    let payload = best_payload.unwrap_or_else(|| raw_slice.to_vec());
    let h = xxh64(&payload, 0);
    Ok((EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a }, None))
}

/// Encodes one binary executable/archive/font block with Zero-Regret MDL over zstd/BCJ/homology.
pub fn encode_bin_block_framed(
    raw: &[u8],
    slices: &[BcjSlice],
    zstd_level: i32,
) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "binary block exceeds 4 GiB")?;
    let (mut best_payload, mut best_t, mut best_a, mut best_len) =
        (None, TRANSFORM_NONE, ALGO_STORE, raw.len());
    if let Ok(zraw) = zstd_ffi::compress(raw, zstd_level)
        && zraw.len() < best_len
    {
        best_len = zraw.len();
        best_payload = Some(zraw);
        best_a = ALGO_ZSTD;
    }
    if let Some(bin_env) = bin_homology::encode_bin_block(raw, slices, zstd_level, best_len) {
        best_payload = Some(bin_env);
        best_t = TRANSFORM_BIN_HOMOLOGY;
        best_a = ALGO_MULTIPLANE;
    }
    let payload = best_payload.unwrap_or_else(|| raw.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a })
}

/// Decodes and verifies a single block payload against its stored XXH64.
pub fn decode_block(rec: &BlockRecord, payload: &[u8]) -> Result<Vec<u8>, String> {
    let actual = xxh64(payload, 0);
    if actual != rec.xxh64 {
        return Err(format!(
            "block XXH64 mismatch at offset {}: got {:016x}, expected {:016x}",
            rec.offset, actual, rec.xxh64
        ));
    }
    match rec.algo_id {
        ALGO_STORE => Ok(payload.to_vec()),
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_TENSOR_AUTO => {
            tensor_codec::decode_tensor_payload(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_LOG_TEMPLATE_COL => {
            log_template::decode_logs(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_TEXT_TEMPLATE_V2 => {
            text_template_v2::decode_text_v2(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_STRUCT_AUTO => {
            struct_codec::decode_struct_block(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_RAW16_MEDIA => {
            raw16_codec::decode_raw16_frame(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_PCM_AUDIO => {
            pcm_codec::decode_pcm_block(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_VIDEO_AVI => {
            avi_codec::decode_avi_gop_block(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_BIN_HOMOLOGY => {
            bin_homology::decode_bin_block(payload, rec.raw_len as usize)
        }
        ALGO_LOSSY | ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_VIDEO_MEDIA => {
            video_media::decode_video_media_gop(payload, rec.raw_len as usize)
        }
        ALGO_LOSSY | ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_IMAGE_MEDIA => {
            image_media::decode_image_media_block(payload, rec.raw_len as usize)
        }
        ALGO_LOSSY | ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_AUDIO_MEDIA => {
            audio_media::decode_audio_media_block(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_NDJSON_V2 => {
            ndjson_codec::decode_ndjson_v2(payload, rec.raw_len as usize)
        }
        ALGO_ZSTD if rec.transform_id == TRANSFORM_NONE => {
            zstd_ffi::decompress(payload, rec.raw_len as usize)
        }
        ALGO_ZSTD if rec.transform_id == TRANSFORM_ONTOLOGY_COLUMNAR => {
            if payload.len() < 4 {
                return Err("truncated transformed payload".into());
            }
            let expected = rec.raw_len as usize;
            let stage_len = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
            let max_stage = expected.saturating_mul(2).saturating_add(64 * 1024).min(zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES);
            if stage_len > max_stage {
                return Err("columnar stage_len exceeds budget".into());
            }
            let stage = zstd_ffi::decompress(&payload[4..], stage_len)?;
            columnar::decode_ndjson(&stage, expected)
        }
        ALGO_ZSTD if rec.transform_id == TRANSFORM_ULTRA_PP => {
            ultra_codec::decode_ultra_block(rec, payload)
        }
        ALGO_LF_WT_BWT | ALGO_VOL3D_NLMS | ALGO_EC_DAG_REPAIR | ALGO_CM_NEURAL | ALGO_PIC16_CM => {
            ultra_codec::decode_ultra_block(rec, payload)
        }
        ALGO_ZSTD => Err(format!("unsupported zstd transform_id {}", rec.transform_id)),
        other => Err(format!("unsupported block algo_id {other}")),
    }
}
