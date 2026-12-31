// Zero-Regret MDL dispatcher for Tipiti non-NFS --profile ultra archives.
use crate::block_codec::{EncodedBlock, encode_block_framed};
use crate::checksum::xxh64;
use crate::format::{
    ALGO_EC_DAG_REPAIR, ALGO_LF_WT_BWT, ALGO_STORE, ALGO_VOL3D_NLMS, ALGO_ZSTD, BlockRecord,
    TRANSFORM_NONE, TRANSFORM_ULTRA_PP,
};
use crate::router::{self, ContentKind};
use crate::tensor_codec::PLANE_ENTROPY_STORE_THRESHOLD;
use crate::ultra_dag_repair;
use crate::ultra_lf_wt;
use crate::ultra_preproc::{self, PP_IMG2D, PP_NONE};
use crate::ultra_vol3d;
use crate::zstd_ffi;

const MAX_DAG_BLOCK_BYTES: usize = 64 * 1024 * 1024;
const ULTRA_WINDOW_LOG: i32 = 27;

fn wrap_pp(pp_tag: u8, stage_len: usize, body: Vec<u8>) -> Result<Vec<u8>, String> {
    let sl = u32::try_from(stage_len).map_err(|_| "ultra stage exceeds 4 GiB")?;
    let mut out = Vec::with_capacity(5 + body.len());
    out.push(pp_tag);
    out.extend_from_slice(&sl.to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

fn unwrap_pp(payload: &[u8], expected_raw_len: usize) -> Result<(u8, usize, &[u8]), String> {
    if payload.len() < 5 { return Err("truncated ultra_pp payload".into()); }
    let pp_tag = payload[0];
    let stage_len = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]) as usize;
    let max_stage = expected_raw_len
        .saturating_mul(2)
        .saturating_add(65536)
        .min(zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES);
    if stage_len > max_stage { return Err("ultra_pp stage_len exceeds budget".into()); }
    Ok((pp_tag, stage_len, &payload[5..]))
}

fn consider(best: &mut (usize, u8, u8, Option<Vec<u8>>), algo: u8, trans: u8, payload: Vec<u8>) {
    if payload.len() < best.0 {
        best.0 = payload.len();
        best.1 = algo;
        best.2 = trans;
        best.3 = Some(payload);
    }
}

/// Encodes one block using all lossless ultra engines under strict Zero-Regret MDL.
pub fn encode_ultra_block_framed(
    kind: ContentKind,
    raw: &[u8],
    level: i32,
    threads: usize,
) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "block exceeds 4 GiB")?;
    if kind == ContentKind::PreCompressed
        || (kind == ContentKind::Binary
            && raw.len() >= 4096
            && router::shannon_entropy(&raw[..4096]) > PLANE_ENTROPY_STORE_THRESHOLD)
    {
        return Ok(EncodedBlock {
            raw_len,
            payload: raw.to_vec(),
            xxh64: xxh64(raw, 0),
            transform_id: TRANSFORM_NONE,
            algo_id: ALGO_STORE,
        });
    }

    let base = encode_block_framed(kind, raw, level.min(19))?;
    let mut best = (raw.len(), ALGO_STORE, TRANSFORM_NONE, None::<Vec<u8>>);
    if base.payload.len() < best.0 {
        best = (base.payload.len(), base.algo_id, base.transform_id, Some(base.payload));
    }

    let ((pp_tag, pp_buf), wrt_opt) = ultra_preproc::best_pp_candidates(raw);
    let stream = if pp_tag == PP_NONE { raw } else { pp_buf.as_slice() };
    let zlv = level.clamp(1, 22);
    let vol_geom = ultra_vol3d::probe_vol_geom(raw).filter(|g| g.bits == 16);
    let run_dag = raw.len() <= MAX_DAG_BLOCK_BYTES && raw.len() >= 4096 && pp_tag != PP_IMG2D;
    let run_wt = raw.len() >= 256;

    let run_z22 = || -> Option<(u8, u8, Vec<u8>)> {
        let mut best_z: Option<(u8, u8, Vec<u8>)> = None;
        if let Ok(c) = zstd_ffi::compress_ultra(raw, zlv, ULTRA_WINDOW_LOG, true) {
            best_z = Some((ALGO_ZSTD, TRANSFORM_NONE, c));
        }
        if pp_tag != PP_NONE
            && let Ok(c) = zstd_ffi::compress_ultra(stream, zlv, ULTRA_WINDOW_LOG, true)
            && let Ok(w) = wrap_pp(pp_tag, stream.len(), c)
            && best_z.as_ref().is_none_or(|b| w.len() < b.2.len())
        {
            best_z = Some((ALGO_ZSTD, TRANSFORM_ULTRA_PP, w));
        }
        if let Some((wt, ref wb)) = wrt_opt
            && let Ok(c) = zstd_ffi::compress_ultra(wb, zlv, ULTRA_WINDOW_LOG, true)
            && let Ok(w) = wrap_pp(wt, wb.len(), c)
            && best_z.as_ref().is_none_or(|b| w.len() < b.2.len())
        {
            best_z = Some((ALGO_ZSTD, TRANSFORM_ULTRA_PP, w));
        }
        best_z
    };

    let run_vol = || -> Option<(u8, u8, Vec<u8>)> {
        let g = vol_geom?;
        Some((ALGO_VOL3D_NLMS, TRANSFORM_NONE, ultra_vol3d::compress_vol3d_rls(raw, g)))
    };

    let run_lfwt = || -> Option<(u8, u8, Vec<u8>)> {
        if !run_wt { return None; }
        let c = ultra_lf_wt::compress_lf_wt_bwt(stream, stream.len().max(1)).ok()?;
        if pp_tag == PP_NONE {
            Some((ALGO_LF_WT_BWT, TRANSFORM_NONE, c))
        } else {
            Some((ALGO_LF_WT_BWT, TRANSFORM_ULTRA_PP, wrap_pp(pp_tag, stream.len(), c).ok()?))
        }
    };

    let run_edr = || -> Option<(u8, u8, Vec<u8>)> {
        if !run_dag { return None; }
        let c = ultra_dag_repair::compress_ec_dag_repair(stream).ok()?;
        if pp_tag == PP_NONE {
            Some((ALGO_EC_DAG_REPAIR, TRANSFORM_NONE, c))
        } else {
            Some((ALGO_EC_DAG_REPAIR, TRANSFORM_ULTRA_PP, wrap_pp(pp_tag, stream.len(), c).ok()?))
        }
    };

    let cands: [Option<(u8, u8, Vec<u8>)>; 4] = if threads >= 2 {
        std::thread::scope(|s| {
            let h_z = s.spawn(run_z22);
            let h_v = s.spawn(run_vol);
            let h_w = s.spawn(run_lfwt);
            let h_d = s.spawn(run_edr);
            [
                h_z.join().ok().flatten(),
                h_v.join().ok().flatten(),
                h_w.join().ok().flatten(),
                h_d.join().ok().flatten(),
            ]
        })
    } else {
        [run_z22(), run_vol(), run_lfwt(), run_edr()]
    };

    for (a, t, p) in cands.into_iter().flatten() {
        consider(&mut best, a, t, p);
    }

    let payload = best.3.unwrap_or_else(|| raw.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock { raw_len, payload, xxh64: h, transform_id: best.2, algo_id: best.1 })
}

/// Decodes a block encoded with ultra algorithms (algo 4..=6) or TRANSFORM_ULTRA_PP (18).
pub fn decode_ultra_block(rec: &BlockRecord, payload: &[u8]) -> Result<Vec<u8>, String> {
    let expected = rec.raw_len as usize;
    match (rec.algo_id, rec.transform_id) {
        (ALGO_ZSTD, TRANSFORM_ULTRA_PP) => {
            let (pp_tag, stage_len, body) = unwrap_pp(payload, expected)?;
            let stage = zstd_ffi::decompress(body, stage_len)?;
            let out = ultra_preproc::undo_ultra_pp(pp_tag, &stage, expected)?;
            if out.len() != expected { return Err("ultra_pp zstd decoded length mismatch".into()); }
            Ok(out)
        }
        (ALGO_LF_WT_BWT, TRANSFORM_NONE) => ultra_lf_wt::decompress_lf_wt_bwt(payload, expected),
        (ALGO_LF_WT_BWT, TRANSFORM_ULTRA_PP) => {
            let (pp_tag, stage_len, body) = unwrap_pp(payload, expected)?;
            let stage = ultra_lf_wt::decompress_lf_wt_bwt(body, stage_len)?;
            let out = ultra_preproc::undo_ultra_pp(pp_tag, &stage, expected)?;
            if out.len() != expected { return Err("ultra_pp lf_wt decoded length mismatch".into()); }
            Ok(out)
        }
        (ALGO_VOL3D_NLMS, TRANSFORM_NONE) => ultra_vol3d::decompress_vol3d_rls(payload, expected),
        (ALGO_EC_DAG_REPAIR, TRANSFORM_NONE) => ultra_dag_repair::decompress_ec_dag_repair(payload, expected),
        (ALGO_EC_DAG_REPAIR, TRANSFORM_ULTRA_PP) => {
            let (pp_tag, stage_len, body) = unwrap_pp(payload, expected)?;
            let stage = ultra_dag_repair::decompress_ec_dag_repair(body, stage_len)?;
            let out = ultra_preproc::undo_ultra_pp(pp_tag, &stage, expected)?;
            if out.len() != expected { return Err("ultra_pp edr decoded length mismatch".into()); }
            Ok(out)
        }
        (a, t) => Err(format!("invalid ultra block pair (algo_id={a}, transform_id={t})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_rec(algo_id: u8, transform_id: u8, raw_len: usize) -> BlockRecord {
        BlockRecord { offset: 0, raw_len: raw_len as u32, comp_len: 0, xxh64: 0, transform_id, algo_id }
    }

    #[test]
    fn ultra_codecs_roundtrip_and_bounds() {
        let mut buf = Vec::with_capacity(16384);
        for i in 0..16384u32 { buf.push(((i.wrapping_mul(17) ^ (i >> 3)) & 0x3F) as u8); }
        let wt = ultra_lf_wt::compress_lf_wt_bwt(&buf, buf.len()).unwrap();
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_LF_WT_BWT, TRANSFORM_NONE, buf.len()), &wt).unwrap(), buf);

        let edr = ultra_dag_repair::compress_ec_dag_repair(&buf).unwrap();
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_EC_DAG_REPAIR, TRANSFORM_NONE, buf.len()), &edr).unwrap(), buf);

        let vg = ultra_vol3d::VolGeom { hdr: 0, w: 128, h_slice: 64, bits: 8, be: false, is_3d: true };
        let v3 = ultra_vol3d::compress_vol3d_rls(&buf, vg);
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_VOL3D_NLMS, TRANSFORM_NONE, buf.len()), &v3).unwrap(), buf);

        let z = zstd_ffi::compress_ultra(&buf, 22, 27, true).unwrap();
        let w = wrap_pp(PP_NONE, buf.len(), z).unwrap();
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_ZSTD, TRANSFORM_ULTRA_PP, buf.len()), &w).unwrap(), buf);

        let bad_stage = wrap_pp(PP_NONE, 999_999_999, vec![0; 8]).unwrap();
        assert!(decode_ultra_block(&mk_rec(ALGO_ZSTD, TRANSFORM_ULTRA_PP, 64), &bad_stage).is_err());
        assert!(decode_ultra_block(&mk_rec(ALGO_VOL3D_NLMS, TRANSFORM_ULTRA_PP, 64), &v3).is_err());
        assert!(decode_ultra_block(&mk_rec(ALGO_LF_WT_BWT, TRANSFORM_NONE, 64), &wt).is_err());
    }
}

