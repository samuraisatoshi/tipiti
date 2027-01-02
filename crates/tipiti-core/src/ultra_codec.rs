// Zero-Regret MDL dispatcher for Tipiti non-NFS --profile ultra archives.
use crate::block_codec::{EncodedBlock, encode_block_framed};
use crate::checksum::xxh64;
use crate::format::{
    ALGO_CM_NEURAL, ALGO_EC_DAG_REPAIR, ALGO_LF_WT_BWT, ALGO_PIC16_CM, ALGO_STORE, ALGO_VOL3D_NLMS,
    ALGO_ZSTD, BlockRecord, TRANSFORM_NONE, TRANSFORM_ULTRA_PP,
};
use crate::router::{self, ContentKind};
use crate::tensor_codec::PLANE_ENTROPY_STORE_THRESHOLD;
use crate::ultra_preproc::{self, PP_IMG2D, PP_NONE, PP_X86_BCJ};
use crate::{ultra_cm4, ultra_cm5, ultra_cm6, ultra_dag_repair, ultra_lf_wt, ultra_mrx, ultra_mt16, ultra_pic16, ultra_vol3d, zstd_ffi};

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
        .saturating_add(65_536)
        .min(zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES);
    if stage_len > max_stage { return Err("ultra_pp stage_len exceeds budget".into()); }
    Ok((pp_tag, stage_len, &payload[5..]))
}

fn consider(best: &mut (usize, u8, u8, Option<Vec<u8>>), algo: u8, trans: u8, payload: Vec<u8>) {
    if payload.len() < best.0 {
        best.0 = payload.len(); best.1 = algo; best.2 = trans; best.3 = Some(payload);
    }
}

fn high_entropy_container(raw: &[u8]) -> bool {
    if raw.len() <= 4 * 1024 * 1024 { return false; }
    let mid = raw.len() / 2;
    let end = (mid + 65_536).min(raw.len());
    router::shannon_entropy(&raw[mid..end]) > 7.65
}

fn is_text_friendly_for_wrt3(kind: ContentKind, raw: &[u8]) -> bool {
    if raw.starts_with(b"MZ") || raw.starts_with(b"\x7FELF") { return false; }
    if kind == ContentKind::TextOrCode || !router::is_ustar_archive(raw) { return true; }
    let Some(sample) = raw.get(512..raw.len().min(65_536)) else { return false; };
    if sample.is_empty() { return false; }
    let text_ok = sample.iter().filter(|&&b| {
        matches!(b, b'\n' | b'\r' | b'\t' | 0x20..=0x7E | 0x80..=0xBF | 0xC2..=0xF4)
    }).count();
    let xml_hits = sample.iter().filter(|&&b| b == b'<').count();
    text_ok * 100 >= sample.len() * 85 && xml_hits * 100 >= sample.len()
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
            raw_len, payload: raw.to_vec(), xxh64: xxh64(raw, 0),
            transform_id: TRANSFORM_NONE, algo_id: ALGO_STORE,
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
    let skip_heavy = high_entropy_container(raw);
    let vol_geom = ultra_vol3d::probe_vol_geom(raw).filter(|g| g.bits == 16);
    let pic_geom = (!skip_heavy).then(|| ultra_pic16::probe_pic16_geom(raw)).flatten();
    let run_dag = !skip_heavy && raw.len() <= MAX_DAG_BLOCK_BYTES && raw.len() >= 4096 && pp_tag != PP_IMG2D;
    let run_wt = !skip_heavy && raw.len() >= 256;
    let run_cm = !skip_heavy && raw.len() >= 256 && raw.len() <= MAX_DAG_BLOCK_BYTES;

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

    let run_pic16 = || -> Option<(u8, u8, Vec<u8>)> {
        let g = pic_geom?;
        let mut best_p = ultra_pic16::compress_pic16(raw, g).ok()?;
        if !g.is_3d {
            if let Ok(mt) = ultra_mt16::compress_mt16(raw, g) && mt.len() < best_p.len() { best_p = mt; }
            if let Ok(m3) = ultra_mrx::compress_mrx3(raw, g) && m3.len() < best_p.len() { best_p = m3; }
        } else if let Ok(m4) = ultra_mrx::compress_mrx4(raw, g) && m4.len() < best_p.len() { best_p = m4; }
        Some((ALGO_PIC16_CM, TRANSFORM_NONE, best_p))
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

    let run_cm6 = || -> Option<(u8, u8, Vec<u8>)> {
        if !run_cm { return None; }
        if raw.starts_with(b"MZ")
            && let Some((p_tag, p_buf)) = ultra_preproc::pil2_candidate(raw)
        {
            let c = ultra_cm6::compress_cm8(&p_buf).ok()?;
            return Some((ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, wrap_pp(p_tag, p_buf.len(), c).ok()?));
        }
        if pp_tag == PP_X86_BCJ || pp_tag == PP_IMG2D {
            let c = ultra_cm6::compress_cm8(stream).ok()?;
            return Some((ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, wrap_pp(pp_tag, stream.len(), c).ok()?));
        }
        if kind == ContentKind::Binary && !router::is_ustar_archive(raw) {
            if let Some((s_tag, s_buf)) = ultra_preproc::slq2_candidate(raw) {
                let c = ultra_cm6::compress_cm8(&s_buf).ok()?;
                return Some((ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, wrap_pp(s_tag, s_buf.len(), c).ok()?));
            }
            if let Some((f2_tag, f2_buf)) = ultra_preproc::fmt2_int_candidate(raw) {
                let c = ultra_cm6::compress_cm8(&f2_buf).ok()?;
                return Some((ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, wrap_pp(f2_tag, f2_buf.len(), c).ok()?));
            }
        }
        if !router::is_ustar_archive(raw) {
            if let Some((g_tag, g_buf)) = ultra_preproc::goc2_candidate(raw) {
                let c = ultra_cm6::compress_cm8(&g_buf).ok()?;
                return Some((ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, wrap_pp(g_tag, g_buf.len(), c).ok()?));
            }
            if let Some((m_tag, m_buf)) = ultra_preproc::sgm1_candidate(raw) {
                let c = ultra_cm6::compress_cm8(&m_buf).ok()?;
                return Some((ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, wrap_pp(m_tag, m_buf.len(), c).ok()?));
            }
        }
        if is_text_friendly_for_wrt3(kind, raw)
            && let Some((wt3, w3_buf)) = ultra_preproc::wrt3_candidate(raw)
            && w3_buf.len().saturating_mul(100) < raw.len().saturating_mul(98)
        {
            let c = ultra_cm6::compress_cm8(&w3_buf).ok()?;
            return Some((ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, wrap_pp(wt3, w3_buf.len(), c).ok()?));
        }
        if router::is_ustar_archive(raw) && !is_text_friendly_for_wrt3(kind, raw) {
            if let Some((tg_tag, tg_buf)) = ultra_preproc::tgr2_candidate(raw)
                .or_else(|| ultra_preproc::tgr1_candidate(raw))
            {
                let c = ultra_cm6::compress_cm8(&tg_buf).ok()?;
                return Some((ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, wrap_pp(tg_tag, tg_buf.len(), c).ok()?));
            }
        }
        let c = ultra_cm6::compress_cm8(raw).ok()?;
        Some((ALGO_CM_NEURAL, TRANSFORM_NONE, c))
    };

    let cands: [Option<(u8, u8, Vec<u8>)>; 6] = if threads >= 2 {
        std::thread::scope(|s| {
            let hz = s.spawn(run_z22);
            let hv = s.spawn(run_vol);
            let hp = s.spawn(run_pic16);
            let hw = s.spawn(run_lfwt);
            let hd = s.spawn(run_edr);
            let hc = s.spawn(run_cm6);
            [
                hz.join().ok().flatten(), hv.join().ok().flatten(), hp.join().ok().flatten(),
                hw.join().ok().flatten(), hd.join().ok().flatten(), hc.join().ok().flatten(),
            ]
        })
    } else {
        [run_z22(), run_vol(), run_pic16(), run_lfwt(), run_edr(), run_cm6()]
    };

    for (a, t, p) in cands.into_iter().flatten() {
        consider(&mut best, a, t, p);
    }

    let payload = best.3.unwrap_or_else(|| raw.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock { raw_len, payload, xxh64: h, transform_id: best.2, algo_id: best.1 })
}

fn decode_cm_magic(body: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    if body.starts_with(b"CM8\0") || body.starts_with(b"CM7\0") || body.starts_with(b"CM6\0") {
        ultra_cm6::decompress_cm6(body, expected)
    } else if body.starts_with(b"CM5\0") {
        ultra_cm5::decompress_cm5(body, expected)
    } else {
        ultra_cm4::decompress_cm4(body, expected)
    }
}

/// Decodes a block encoded with ultra algorithms (algo 4..=8) or TRANSFORM_ULTRA_PP (18).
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
        (ALGO_PIC16_CM, TRANSFORM_NONE) => {
            if payload.starts_with(b"MRX4") {
                ultra_mrx::decompress_mrx4(payload, expected)
            } else if payload.starts_with(b"MRX3") {
                ultra_mrx::decompress_mrx3(payload, expected)
            } else if payload.starts_with(b"MT16") {
                ultra_mt16::decompress_mt16(payload, expected)
            } else {
                ultra_pic16::decompress_pic16(payload, expected)
            }
        }
        (ALGO_EC_DAG_REPAIR, TRANSFORM_NONE) => ultra_dag_repair::decompress_ec_dag_repair(payload, expected),
        (ALGO_EC_DAG_REPAIR, TRANSFORM_ULTRA_PP) => {
            let (pp_tag, stage_len, body) = unwrap_pp(payload, expected)?;
            let stage = ultra_dag_repair::decompress_ec_dag_repair(body, stage_len)?;
            let out = ultra_preproc::undo_ultra_pp(pp_tag, &stage, expected)?;
            if out.len() != expected { return Err("ultra_pp edr decoded length mismatch".into()); }
            Ok(out)
        }
        (ALGO_CM_NEURAL, TRANSFORM_NONE) => decode_cm_magic(payload, expected),
        (ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP) => {
            let (pp_tag, stage_len, body) = unwrap_pp(payload, expected)?;
            let stage = decode_cm_magic(body, stage_len)?;
            let out = ultra_preproc::undo_ultra_pp(pp_tag, &stage, expected)?;
            if out.len() != expected { return Err("ultra_pp cm decoded length mismatch".into()); }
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

        let cm4 = ultra_cm4::compress_cm4(&buf[..4096]).unwrap();
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_NONE, 4096), &cm4).unwrap(), &buf[..4096]);

        let cm5 = ultra_cm5::compress_cm5(&buf[..4096]).unwrap();
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_NONE, 4096), &cm5).unwrap(), &buf[..4096]);

        let prose = b"Alpha bravo charlie delta echo foxtrot golf hotel india juliet \
            kilo lima mike november oscar papa quebec romeo sierra tango uniform victor whiskey \
            xray yankee zulu apple berry cherry dragon ember forest galaxy harbor island jungle \
            knight lantern meadow nectar orange pepper quartz river silver timber velvet winter. ".repeat(24);
        let (wt3, w3_buf) = ultra_preproc::wrt3_candidate(&prose).unwrap();
        let cm_w3 = ultra_cm5::compress_cm5(&w3_buf).unwrap();
        let wrapped = wrap_pp(wt3, w3_buf.len(), cm_w3).unwrap();
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, prose.len()), &wrapped).unwrap(), prose);

        let pg = ultra_pic16::Pic16Geom { hdr: 0, w: 64, h_slice: 64, be: false, is_3d: false };
        let pc = ultra_pic16::compress_pic16(&buf[..8192], pg).unwrap();
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_PIC16_CM, TRANSFORM_NONE, 8192), &pc).unwrap(), &buf[..8192]);

        let mut recs = Vec::with_capacity(2048);
        for r in 0..128u32 {
            let f = (r as f64) * 0.01;
            recs.extend_from_slice(&f.to_le_bytes());
            recs.extend_from_slice(&(r as u16).to_le_bytes());
            recs.extend_from_slice(&[b'A', b'0', 0, 0, 0, 0, 0, 0]);
        }

        let fields = [(crate::ultra_fmt2::Kind::F64Le, 1), (crate::ultra_fmt2::Kind::I16Le, 1),
                      (crate::ultra_fmt2::Kind::U8, 0), (crate::ultra_fmt2::Kind::U8, 0),
                      (crate::ultra_fmt2::Kind::U8, 0), (crate::ultra_fmt2::Kind::U8, 0),
                      (crate::ultra_fmt2::Kind::U8, 0), (crate::ultra_fmt2::Kind::U8, 0)];
        let f2 = crate::ultra_fmt2::fmt2_encode_interleaved(&recs, 0, 16, &fields).unwrap();
        assert_eq!(crate::ultra_fmt2::fmt2_decode_interleaved(&f2, recs.len()).unwrap(), recs);

        let vg = ultra_vol3d::VolGeom { hdr: 0, w: 128, h_slice: 64, bits: 8, be: false, is_3d: true };
        let v3 = ultra_vol3d::compress_vol3d_rls(&buf, vg);
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_VOL3D_NLMS, TRANSFORM_NONE, buf.len()), &v3).unwrap(), buf);

        assert!(decode_ultra_block(&mk_rec(ALGO_PIC16_CM, TRANSFORM_ULTRA_PP, 8192), &pc).is_err());
        assert!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_NONE, 64), &cm5).is_err());
        assert!(decode_ultra_block(&mk_rec(ALGO_VOL3D_NLMS, TRANSFORM_ULTRA_PP, 64), &v3).is_err());
        assert!(decode_ultra_block(&mk_rec(ALGO_LF_WT_BWT, TRANSFORM_NONE, 64), &wt).is_err());

        let cm6 = ultra_cm6::compress_cm6(&buf[..4096]).unwrap();
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_NONE, 4096), &cm6).unwrap(), &buf[..4096]);
        assert!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_NONE, 64), &cm6).is_err());

        let mut tar = Vec::new();
        for (name, data) in [
            (&b"a.c"[..], &b"int main(void) { return 0; }\n"[..]),
            (&b"b.xml"[..], &b"<root><item>val</item></root>\n"[..]),
            (&b"c.txt"[..], &b"hello world notes\n"[..]),
            (&b"d.bin"[..], &[0u8, 255, 1, 254, 2, 253, 3, 252][..]),
        ] {
            let mut hdr = [0u8; 512];
            hdr[..name.len()].copy_from_slice(name);
            let sz_str = format!("{:011o}\0", data.len());
            hdr[124..136].copy_from_slice(sz_str.as_bytes());
            hdr[257..262].copy_from_slice(b"ustar");
            tar.extend_from_slice(&hdr);
            let mut blk = vec![0u8; (data.len() + 511) & !511];
            blk[..data.len()].copy_from_slice(data);
            tar.extend_from_slice(&blk);
        }
        tar.extend_from_slice(&[0u8; 1024]);
        let (tg_tag, tg_buf) = ultra_preproc::tgr1_candidate(&tar).unwrap();
        assert_eq!(ultra_preproc::undo_ultra_pp(tg_tag, &tg_buf, tar.len()).unwrap(), tar);
        assert!(ultra_preproc::undo_ultra_pp(tg_tag, &tg_buf, tar.len() - 1).is_err());
        let cm6_tg = ultra_cm6::compress_cm6(&tg_buf).unwrap();
        let wrapped_tg = wrap_pp(tg_tag, tg_buf.len(), cm6_tg).unwrap();
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_ULTRA_PP, tar.len()), &wrapped_tg).unwrap(), tar);

        let cm7 = ultra_cm6::compress_cm7(&buf[..4096]).unwrap();
        assert!(cm7.starts_with(b"CM7\0"));
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_NONE, 4096), &cm7).unwrap(), &buf[..4096]);
        assert!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_NONE, 64), &cm7).is_err());

        let mt = ultra_mt16::compress_mt16(&buf[..8192], pg).unwrap();
        assert!(mt.starts_with(b"MT16"));
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_PIC16_CM, TRANSFORM_NONE, 8192), &mt).unwrap(), &buf[..8192]);
        assert!(decode_ultra_block(&mk_rec(ALGO_PIC16_CM, TRANSFORM_NONE, 64), &mt).is_err());

        let q_ra = std::f64::consts::PI / (12.0 * 3_600_000.0);
        let q_dec = std::f64::consts::PI / (180.0 * 360_000.0);
        let mut cat = vec![0u8; 28];
        cat[8..12].copy_from_slice(&(1100u32).to_le_bytes());
        for i in 0..1100i64 {
            let ra = ((i * 5 + 1000) as f64) * q_ra;
            let dec = (((i % 200) + 500) as f64) * q_dec;
            cat.extend_from_slice(&ra.to_le_bytes());
            cat.extend_from_slice(&dec.to_le_bytes());
            cat.extend_from_slice(b"G2");
            cat.extend_from_slice(&(((i % 50) * 10) as i16).to_le_bytes());
            cat.extend_from_slice(&0.0f32.to_le_bytes());
            cat.extend_from_slice(&0.0f32.to_le_bytes());
        }
        let (slq_tag, slq_buf) = ultra_preproc::slq2_candidate(&cat).unwrap();
        assert_eq!(ultra_preproc::undo_ultra_pp(slq_tag, &slq_buf, cat.len()).unwrap(), cat);
        assert!(ultra_preproc::undo_ultra_pp(slq_tag, &slq_buf, cat.len() - 1).is_err());

        let mol = concat!(
            "mol1\n  chem\n\n  2  1  0  0  0  0  0  0  0  0999 V2000\n",
            "    0.0000   -0.0000    0.0000 C   0  0  0  0  0  0  0  0  0  0  0  0\n",
            "    1.0000    0.0000    0.0000 O   0  0  0  0  0  0  0  0  0  0  0  0\n",
            "  1  2  1  0  0  0  0\nM  END\n$$$$\n"
        );
        let sdf = mol.repeat(32).into_bytes();
        let (goc_tag, goc_buf) = ultra_preproc::goc2_candidate(&sdf).unwrap();
        assert_eq!(ultra_preproc::undo_ultra_pp(goc_tag, &goc_buf, sdf.len()).unwrap(), sdf);
        assert!(ultra_preproc::undo_ultra_pp(goc_tag, &goc_buf, sdf.len() - 1).is_err());

        let sgm_in = b"<p><hw>Alpha</hw> <pos><i>n.</i></pos> <def>alpha is alpha.</def></p>\r\n".repeat(400);
        let (sgm_tag, sgm_buf) = ultra_preproc::sgm1_candidate(&sgm_in).unwrap();
        assert_eq!(ultra_preproc::undo_ultra_pp(sgm_tag, &sgm_buf, sgm_in.len()).unwrap(), sgm_in);
        assert!(ultra_preproc::undo_ultra_pp(sgm_tag, &sgm_buf, sgm_in.len() - 1).is_err());

        let mut pe = vec![0u8; 0x800];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&(0x40u32).to_le_bytes());
        pe[0x40..0x44].copy_from_slice(b"PE\0\0");
        pe[0x44..0x46].copy_from_slice(&(0x14Cu16).to_le_bytes());
        pe[0x46..0x48].copy_from_slice(&(2u16).to_le_bytes());
        pe[0x54..0x56].copy_from_slice(&(0xE0u16).to_le_bytes());
        let opt = 0x58;
        pe[opt..opt + 2].copy_from_slice(&(0x10Bu16).to_le_bytes());
        pe[opt + 28..opt + 32].copy_from_slice(&(0x400000u32).to_le_bytes());
        pe[opt + 96 + 40..opt + 96 + 44].copy_from_slice(&(0x2000u32).to_le_bytes());
        pe[opt + 96 + 44..opt + 96 + 48].copy_from_slice(&(216u32).to_le_bytes());
        let s0 = opt + 0xE0;
        pe[s0 + 8..s0 + 12].copy_from_slice(&(0x200u32).to_le_bytes());
        pe[s0 + 12..s0 + 16].copy_from_slice(&(0x1000u32).to_le_bytes());
        pe[s0 + 16..s0 + 20].copy_from_slice(&(0x200u32).to_le_bytes());
        pe[s0 + 20..s0 + 24].copy_from_slice(&(0x200u32).to_le_bytes());
        pe[s0 + 36..s0 + 40].copy_from_slice(&(0x60000020u32).to_le_bytes());
        let s1 = s0 + 40;
        pe[s1 + 8..s1 + 12].copy_from_slice(&(0x200u32).to_le_bytes());
        pe[s1 + 12..s1 + 16].copy_from_slice(&(0x2000u32).to_le_bytes());
        pe[s1 + 16..s1 + 20].copy_from_slice(&(0x200u32).to_le_bytes());
        pe[s1 + 20..s1 + 24].copy_from_slice(&(0x400u32).to_le_bytes());
        pe[0x400..0x404].copy_from_slice(&(0x1000u32).to_le_bytes());
        pe[0x404..0x408].copy_from_slice(&(216u32).to_le_bytes());
        for k in 0..104usize {
            let entry = (3u16 << 12) | ((k * 4) as u16);
            pe[0x408 + k * 2..0x408 + k * 2 + 2].copy_from_slice(&entry.to_le_bytes());
            pe[0x200 + k * 4..0x200 + k * 4 + 4].copy_from_slice(&(0x401000u32 + k as u32 * 4).to_le_bytes());
        }
        let (pil_tag, pil_buf) = ultra_preproc::pil2_candidate(&pe).unwrap();
        assert_eq!(ultra_preproc::undo_ultra_pp(pil_tag, &pil_buf, pe.len()).unwrap(), pe);
        assert!(ultra_preproc::undo_ultra_pp(pil_tag, &pil_buf, pe.len() - 1).is_err());

        let cm8 = ultra_cm6::compress_cm8(&buf[..4096]).unwrap();
        assert!(cm8.starts_with(b"CM8\0"));
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_NONE, 4096), &cm8).unwrap(), &buf[..4096]);
        assert!(decode_ultra_block(&mk_rec(ALGO_CM_NEURAL, TRANSFORM_NONE, 64), &cm8).is_err());

        let m3 = ultra_mrx::compress_mrx3(&buf[..8192], pg).unwrap();
        assert!(m3.starts_with(b"MRX3"));
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_PIC16_CM, TRANSFORM_NONE, 8192), &m3).unwrap(), &buf[..8192]);
        assert!(decode_ultra_block(&mk_rec(ALGO_PIC16_CM, TRANSFORM_NONE, 64), &m3).is_err());

        let pg3d = ultra_pic16::Pic16Geom { hdr: 0, w: 32, h_slice: 32, be: false, is_3d: true };
        let m4 = ultra_mrx::compress_mrx4(&buf[..8192], pg3d).unwrap();
        assert!(m4.starts_with(b"MRX4"));
        assert_eq!(decode_ultra_block(&mk_rec(ALGO_PIC16_CM, TRANSFORM_NONE, 8192), &m4).unwrap(), &buf[..8192]);
        assert!(decode_ultra_block(&mk_rec(ALGO_PIC16_CM, TRANSFORM_NONE, 64), &m4).is_err());

        let mut tar2 = tar.clone();
        tar2.truncate(tar2.len() - 1024);
        let mut dup_h = [0u8; 512];
        dup_h[..6].copy_from_slice(b"dup.tx");
        dup_h[124..136].copy_from_slice(format!("{:011o}\0", b"hello world notes\n".len()).as_bytes());
        dup_h[257..262].copy_from_slice(b"ustar");
        tar2.extend_from_slice(&dup_h);
        let mut dup_b = vec![0u8; 512];
        dup_b[..18].copy_from_slice(b"hello world notes\n");
        tar2.extend_from_slice(&dup_b);
        tar2.extend_from_slice(&[0u8; 1024]);
        let (t2_tag, t2_buf) = ultra_preproc::tgr2_candidate(&tar2).unwrap();
        assert_eq!(t2_tag, ultra_preproc::PP_TGR2);
        assert_eq!(ultra_preproc::undo_ultra_pp(t2_tag, &t2_buf, tar2.len()).unwrap(), tar2);
        assert!(ultra_preproc::undo_ultra_pp(t2_tag, &t2_buf, tar2.len() - 1).is_err());
    }
}

