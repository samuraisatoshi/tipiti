// v4zip-derived 4-stream columnar byte homology ontology codec with ARM64 BCJ slices.
use crate::bin_bcj::{self, BcjSlice};
use crate::range_coder::{RcDec, RcEnc};
use crate::router::shannon_entropy;
use crate::zstd_ffi;

const FLAG_BCJ_ZSTD: u8 = 0x01;
const FLAG_HAS_SLICES: u8 = 0x02;
const MIN_HOMOLOGY_LEN: usize = 4096;
const ENTROPY_BAILOUT: f32 = 7.75;

#[derive(Clone, Copy)]
struct Anchor8 { tag: u64, pos: [u32; 8] }
impl Anchor8 {
    const EMPTY: Self = Self { tag: u64::MAX, pos: [0; 8] };
    #[inline]
    fn push(&mut self, word: u64, end_pos: u32) {
        if self.tag != word { self.tag = word; self.pos = [0; 8]; }
        if self.pos[7] == 0 { self.pos[7] = end_pos; }
        for s in (1..8).rev() { self.pos[s] = self.pos[s - 1]; }
        self.pos[0] = end_pos;
    }
}

#[derive(Clone, Copy)]
struct Cmd { kind: u8, a: u32, b: u32, c: u32 }

#[inline]
fn hash64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}
#[inline]
fn rd_k6(p: &[u8]) -> u64 {
    u64::from_le_bytes([p[0], p[1], p[2], p[3], p[4], p[5], 0, 0])
}
#[inline]
fn rd_k4(p: &[u8]) -> u64 {
    u64::from(u32::from_le_bytes([p[0], p[1], p[2], p[3]]))
}
#[inline]
fn rd_u32(b: &[u8], pos: &mut usize) -> Result<u32, String> {
    if *pos + 4 > b.len() { return Err("truncated bin homology u32".into()); }
    let v = u32::from_le_bytes([b[*pos], b[*pos + 1], b[*pos + 2], b[*pos + 3]]);
    *pos += 4;
    Ok(v)
}
#[inline]
fn put_var(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 { out.push(((v as u8) & 0x7F) | 0x80); v >>= 7; }
    out.push(v as u8);
}
#[inline]
fn rd_var(b: &[u8], pos: &mut usize) -> Result<u64, String> {
    let (mut v, mut sh) = (0u64, 0u32);
    while *pos < b.len() && sh < 64 {
        let c = b[*pos]; *pos += 1;
        v |= u64::from(c & 0x7F) << sh;
        if (c & 0x80) == 0 { return Ok(v); }
        sh += 7;
    }
    Err("truncated bin homology varint".into())
}

fn pack_mdl(out: &mut Vec<u8>, data: &[u8], lvl: i32) {
    if data.is_empty() {
        out.push(0); out.extend_from_slice(&0u32.to_le_bytes()); out.extend_from_slice(&0u32.to_le_bytes());
        return;
    }
    match zstd_ffi::compress(data, lvl) {
        Ok(z) if z.len() < data.len() => {
            out.push(1);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(z.len() as u32).to_le_bytes());
            out.extend_from_slice(&z);
        }
        _ => {
            out.push(0);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
        }
    }
}

fn unpack_mdl(b: &[u8], pos: &mut usize) -> Result<Vec<u8>, String> {
    if *pos + 9 > b.len() { return Err("truncated bin MDL header".into()); }
    let flag = b[*pos]; *pos += 1;
    let rl = rd_u32(b, pos)? as usize;
    let cl = rd_u32(b, pos)? as usize;
    let end = pos.checked_add(cl).ok_or("bin MDL overflow")?;
    if end > b.len() { return Err("truncated bin MDL payload".into()); }
    let chunk = &b[*pos..end]; *pos = end;
    if rl == 0 { return if cl == 0 { Ok(Vec::new()) } else { Err("bad empty bin MDL".into()) }; }
    match flag {
        0 if cl == rl => Ok(chunk.to_vec()),
        0 => Err("bin MDL raw length mismatch".into()),
        1 => zstd_ffi::decompress(chunk, rl),
        _ => Err("invalid bin MDL flag".into()),
    }
}

struct ByteModel { c: [u16; 256], tot: u32 }
impl ByteModel {
    fn new() -> Self { Self { c: [1; 256], tot: 256 } }
    #[inline]
    fn obs(&mut self, s: usize) {
        self.c[s] += 8; self.tot += 8;
        if self.tot >= 16384 {
            let mut sum = 0u32;
            for v in &mut self.c { *v = (*v >> 1) | u16::from(*v <= 1); sum += u32::from(*v); }
            self.tot = sum;
        }
    }
    #[inline]
    fn enc(&mut self, rc: &mut RcEnc, sym: usize) {
        let mut cum = 0u32;
        for &v in &self.c[..sym] { cum += u32::from(v); }
        rc.enc_freq(cum, u32::from(self.c[sym]), self.tot);
        self.obs(sym);
    }
    #[inline]
    fn dec(&mut self, rc: &mut RcDec) -> usize {
        let t = rc.dec_target(self.tot);
        let (mut cum, mut s) = (0u32, 0usize);
        while s < 255 && cum + u32::from(self.c[s]) <= t { cum += u32::from(self.c[s]); s += 1; }
        rc.dec_consume(cum, u32::from(self.c[s]), self.tot);
        self.obs(s);
        s
    }
}

fn enc_gaps(dst: &mut Vec<u8>, gaps: &[u32], lvl: i32) {
    if gaps.is_empty() { dst.extend_from_slice(&0u32.to_le_bytes()); return; }
    let mut vb = Vec::with_capacity(gaps.len() * 2);
    let mut ovf = Vec::with_capacity(gaps.len() / 4 + 16);
    for &g in gaps { put_var(&mut vb, u64::from(g)); }
    let mut zc = vec![0u8];
    pack_mdl(&mut zc, &vb, lvl);
    let mut rc = RcEnc::with_capacity(gaps.len() + 32);
    let mut bm = ByteModel::new();
    for &g in gaps {
        if g < 255 { bm.enc(&mut rc, g as usize); }
        else { bm.enc(&mut rc, 255); put_var(&mut ovf, u64::from(g - 255)); }
    }
    let rc_bytes = rc.finish();
    let mut rcc = Vec::with_capacity(rc_bytes.len() + ovf.len() + 24);
    rcc.push(1);
    rcc.extend_from_slice(&(rc_bytes.len() as u32).to_le_bytes());
    rcc.extend_from_slice(&rc_bytes);
    pack_mdl(&mut rcc, &ovf, lvl);
    let w = if rcc.len() < zc.len() { &rcc } else { &zc };
    dst.extend_from_slice(&(w.len() as u32).to_le_bytes());
    dst.extend_from_slice(w);
}

fn dec_gaps(b: &[u8], pos: &mut usize, cnt: usize) -> Result<Vec<u32>, String> {
    let sl = rd_u32(b, pos)? as usize;
    if cnt == 0 { return if sl == 0 { Ok(Vec::new()) } else { Err("bad empty gap stream".into()) }; }
    let end = pos.checked_add(sl).ok_or("gap stream overflow")?;
    if sl < 1 || end > b.len() { return Err("truncated gap stream".into()); }
    let s = &b[*pos..end]; *pos = end;
    let mut sp = 1usize;
    let mut out = Vec::with_capacity(cnt.min(4096));
    match s[0] {
        0 => {
            let vb = unpack_mdl(s, &mut sp)?;
            let mut vp = 0usize;
            for _ in 0..cnt { out.push(rd_var(&vb, &mut vp)? as u32); }
            Ok(out)
        }
        1 => {
            let hl = rd_u32(s, &mut sp)? as usize;
            if sp.checked_add(hl).is_none_or(|e| e > s.len()) { return Err("truncated gap RC".into()); }
            let rc_slice = &s[sp..sp + hl]; sp += hl;
            let ovf = unpack_mdl(s, &mut sp)?;
            let (mut rc, mut bm, mut op) = (RcDec::new(rc_slice), ByteModel::new(), 0usize);
            for _ in 0..cnt {
                let sym = bm.dec(&mut rc);
                if sym < 255 { out.push(sym as u32); }
                else { out.push(255 + rd_var(&ovf, &mut op)? as u32); }
            }
            Ok(out)
        }
        _ => Err("invalid gap stream mode".into()),
    }
}

fn pack_muts(out: &mut Vec<u8>, dlt: &[u8], xrs: &[u8], lvl: i32) {
    if dlt.is_empty() {
        out.push(0); out.push(0);
        out.extend_from_slice(&0u32.to_le_bytes()); out.extend_from_slice(&0u32.to_le_bytes());
        return;
    }
    let (mut bd, mut bx) = (Vec::with_capacity(dlt.len() + 16), Vec::with_capacity(xrs.len() + 16));
    pack_mdl(&mut bd, dlt, lvl);
    pack_mdl(&mut bx, xrs, lvl);
    if bd.len() <= bx.len() { out.push(0); out.extend_from_slice(&bd); }
    else { out.push(1); out.extend_from_slice(&bx); }
}

#[inline]
fn eval_approx(src: &[u8], t_pos: usize, s_pos: usize) -> (u32, u32, i32) {
    let lim = (src.len() - t_pos).min(t_pos - s_pos).min(65536);
    let (mut snps, mut best_len, mut best_snps, mut local_run) = (0u32, 0u32, 0u32, 0u32);
    let mut best_gain = 0i32;
    for off in 0..lim {
        if src[s_pos + off] != src[t_pos + off] { snps += 1; local_run += 1; } else { local_run = 0; }
        let cl = (off + 1) as u32;
        let gain = cl as i32 * 8 - snps as i32 * 16 - 44;
        if gain > best_gain { best_gain = gain; best_len = cl; best_snps = snps; }
        if local_run >= 6 || gain < best_gain - 52 { break; }
    }
    while best_len > 0 && src[s_pos + best_len as usize - 1] != src[t_pos + best_len as usize - 1] {
        best_len -= 1;
        best_snps = best_snps.saturating_sub(1);
    }
    let final_gain = best_len as i32 * 8 - best_snps as i32 * 16 - 44;
    (best_len, best_snps, final_gain)
}

#[inline]
fn find_best(
    src: &[u8], i: usize, lit_start: usize, t6: &[Anchor8], t4: &[Anchor8], mask: usize,
) -> Option<(usize, usize, u32, u32, i32)> {
    let mut best: Option<(usize, usize, u32, u32, i32)> = None;
    let has6 = i + 1 >= 6 && i + 1 - 6 >= lit_start;
    let s4 = i + 1 - 4;
    if has6 {
        let s6 = i + 1 - 6;
        let k6 = rd_k6(&src[s6..]);
        let r = &t6[(hash64(k6) as usize) & mask];
        if r.tag == k6 {
            for &pe in &r.pos {
                if pe < 6 { continue; }
                let sp = (pe - 6) as usize;
                if sp >= s6 { continue; }
                let (mut ct, mut cs, mut sn) = (s6, sp, 0u32);
                for _ in 0..32 {
                    if ct <= lit_start || cs == 0 { break; }
                    if src[cs - 1] != src[ct - 1] { sn += 1; if sn > 3 { break; } }
                    ct -= 1; cs -= 1;
                }
                while ct < s6 && src[cs] != src[ct] { ct += 1; cs += 1; }
                let (ln, snp, g) = eval_approx(src, ct, cs);
                if ln > 0 && ct + ln as usize > i && best.is_none_or(|b| g > b.4) {
                    best = Some((ct, cs, ln, snp, g));
                }
            }
        }
    }
    if best.is_none_or(|b| b.4 < 40) {
        let k4 = rd_k4(&src[s4..]);
        let r = &t4[(hash64(k4) as usize) & mask];
        if r.tag == k4 {
            for &pe in &r.pos {
                if pe < 4 { continue; }
                let sp = (pe - 4) as usize;
                if sp >= s4 { continue; }
                let (ln, snp, g) = eval_approx(src, s4, sp);
                if ln > 0 && s4 + ln as usize > i && best.is_none_or(|b| g > b.4) {
                    best = Some((s4, sp, ln, snp, g));
                }
            }
        }
    }
    best
}

#[inline]
fn index_pos(src: &[u8], end: usize, t6: &mut [Anchor8], t4: &mut [Anchor8], mask: usize) {
    if end >= 6 { let k = rd_k6(&src[end - 6..]); t6[(hash64(k) as usize) & mask].push(k, end as u32); }
    if end >= 4 { let k = rd_k4(&src[end - 4..]); t4[(hash64(k) as usize) & mask].push(k, end as u32); }
}

fn encode_homology_body(src: &[u8], lvl: i32) -> Option<Vec<u8>> {
    let n = src.len();
    if n < MIN_HOMOLOGY_LEN || n > u32::MAX as usize { return None; }
    let tab_sz = if n > 4 * 1024 * 1024 { 1usize << 19 } else { 1usize << 18 };
    let mask = tab_sz - 1;
    let mut t6 = vec![Anchor8::EMPTY; tab_sz];
    let mut t4 = vec![Anchor8::EMPTY; tab_sz];
    let mut cmds: Vec<Cmd> = Vec::with_capacity(n / 16 + 64);
    let (mut snp_gaps, mut burst_d, mut burst_x) = (Vec::new(), Vec::new(), Vec::new());
    let (mut iso_d, mut iso_x) = (Vec::new(), Vec::new());
    let (mut lit_start, mut i) = (0usize, 0usize);

    while i < n {
        if i + 1 < 4 || i + 1 - 4 < lit_start {
            index_pos(src, i + 1, &mut t6, &mut t4, mask);
            i += 1; continue;
        }
        if let Some((bt, bs, blen, bsnps, bgain)) = find_best(src, i, lit_start, &t6, &t4, mask) {
            let ok_ex = bsnps == 0 && (blen >= 8 || (blen >= 5 && bt - bs < 4096));
            let ok_ap = bsnps > 0 && blen >= 12 && bgain >= 24;
            if ok_ex || ok_ap {
                if i + 1 < n && bgain < 120
                    && let Some((_, _, _, _, bg2)) = find_best(src, i + 1, lit_start, &t6, &t4, mask)
                    && bg2 > bgain + 16
                {
                    index_pos(src, i + 1, &mut t6, &mut t4, mask);
                    i += 1; continue;
                }
                if bt > lit_start { cmds.push(Cmd { kind: 0, a: lit_start as u32, b: (bt - lit_start) as u32, c: 0 }); }
                if bsnps == 0 {
                    cmds.push(Cmd { kind: 1, a: (bt - bs) as u32, b: blen, c: 0 });
                } else {
                    cmds.push(Cmd { kind: 3, a: (bt - bs) as u32, b: blen, c: bsnps });
                    let mut pm = 0u32;
                    for k in 0..blen as usize {
                        let (sb, tb) = (src[bs + k], src[bt + k]);
                        if sb != tb {
                            let g = k as u32 - pm;
                            snp_gaps.push(g);
                            let (dlt, xrv) = (tb.wrapping_sub(sb), tb ^ sb);
                            if g == 0 { burst_d.push(dlt); burst_x.push(xrv); }
                            else { iso_d.push(dlt); iso_x.push(xrv); }
                            pm = k as u32 + 1;
                        }
                    }
                }
                let mend = bt + blen as usize;
                for j in i..mend {
                    if ((j + 1) & 1) == 0 || j == i { index_pos(src, j + 1, &mut t6, &mut t4, mask); }
                }
                i = mend; lit_start = i; continue;
            }
        }
        index_pos(src, i + 1, &mut t6, &mut t4, mask);
        i += 1;
    }
    if n > lit_start { cmds.push(Cmd { kind: 0, a: lit_start as u32, b: (n - lit_start) as u32, c: 0 }); }

    let (mut tk, mut td, mut tl, mut ts) = (Vec::with_capacity(cmds.len()), Vec::new(), Vec::new(), Vec::new());
    let mut lits = Vec::with_capacity(n / 2);
    let mut lp: [Vec<u8>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for c in cmds {
        tk.push(c.kind);
        if c.kind == 0 {
            put_var(&mut tl, u64::from(c.b));
            let s = &src[c.a as usize..(c.a + c.b) as usize];
            lits.extend_from_slice(s);
            for (j, &b) in s.iter().enumerate() { lp[(c.a as usize + j) & 3].push(b); }
        } else if c.kind == 1 {
            put_var(&mut td, u64::from(c.a)); put_var(&mut tl, u64::from(c.b));
        } else {
            put_var(&mut td, u64::from(c.a)); put_var(&mut tl, u64::from(c.b)); put_var(&mut ts, u64::from(c.c));
        }
    }

    let mut out = Vec::with_capacity(n / 2 + 128);
    out.extend_from_slice(&(snp_gaps.len() as u32).to_le_bytes());
    pack_mdl(&mut out, &tk, lvl); pack_mdl(&mut out, &td, lvl);
    pack_mdl(&mut out, &tl, lvl); pack_mdl(&mut out, &ts, lvl);
    enc_gaps(&mut out, &snp_gaps, lvl);
    out.extend_from_slice(&(burst_d.len() as u32).to_le_bytes());
    out.extend_from_slice(&(iso_d.len() as u32).to_le_bytes());
    pack_muts(&mut out, &burst_d, &burst_x, lvl);
    pack_muts(&mut out, &iso_d, &iso_x, lvl);

    let mut l_flat = vec![0u8];
    pack_mdl(&mut l_flat, &lits, lvl);
    let mut l_ph = vec![1u8];
    for p in &lp { pack_mdl(&mut l_ph, p, lvl); }
    if l_ph.len() < l_flat.len() { out.extend_from_slice(&l_ph); } else { out.extend_from_slice(&l_flat); }
    Some(out)
}

fn decode_homology_body(b: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    if expected_len > zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES {
        return Err("bin homology expected size exceeds limit".into());
    }
    let mut pos = 0usize;
    let n_snps = rd_u32(b, &mut pos)? as usize;
    if n_snps > expected_len { return Err("bin homology SNP count exceeds output".into()); }
    let tk = unpack_mdl(b, &mut pos)?;
    let td = unpack_mdl(b, &mut pos)?;
    let tl = unpack_mdl(b, &mut pos)?;
    let ts = unpack_mdl(b, &mut pos)?;
    let gaps = dec_gaps(b, &mut pos, n_snps)?;
    let nb = rd_u32(b, &mut pos)? as usize;
    let ni = rd_u32(b, &mut pos)? as usize;
    if nb.checked_add(ni) != Some(n_snps) { return Err("bin homology SNP count mismatch".into()); }
    if pos + 1 > b.len() { return Err("truncated burst mut flag".into()); }
    let x_b = b[pos] != 0; pos += 1;
    let bmut = unpack_mdl(b, &mut pos)?;
    if pos + 1 > b.len() { return Err("truncated iso mut flag".into()); }
    let x_i = b[pos] != 0; pos += 1;
    let imut = unpack_mdl(b, &mut pos)?;
    if bmut.len() != nb || imut.len() != ni || pos >= b.len() { return Err("bin homology mut mismatch".into()); }
    let lmode = b[pos]; pos += 1;
    let (lits, lp) = match lmode {
        0 => (unpack_mdl(b, &mut pos)?, [Vec::new(), Vec::new(), Vec::new(), Vec::new()]),
        1 => (
            Vec::new(),
            [unpack_mdl(b, &mut pos)?, unpack_mdl(b, &mut pos)?, unpack_mdl(b, &mut pos)?, unpack_mdl(b, &mut pos)?],
        ),
        _ => return Err("invalid bin homology lit mode".into()),
    };

    let mut out = Vec::with_capacity(expected_len.min(65536));
    let (mut lpos, mut ppos, mut si, mut bi, mut ii) = (0usize, [0usize; 4], 0usize, 0usize, 0usize);
    let (mut dp, mut lnp, mut sp) = (0usize, 0usize, 0usize);
    for &kind in &tk {
        match kind {
            0 => {
                let ln = rd_var(&tl, &mut lnp)? as usize;
                if out.len() + ln > expected_len { return Err("lit overflow".into()); }
                if lmode == 0 {
                    if lpos + ln > lits.len() { return Err("flat lit underflow".into()); }
                    out.extend_from_slice(&lits[lpos..lpos + ln]); lpos += ln;
                } else {
                    for _ in 0..ln {
                        let ph = out.len() & 3;
                        if ppos[ph] >= lp[ph].len() { return Err("phase lit underflow".into()); }
                        out.push(lp[ph][ppos[ph]]); ppos[ph] += 1;
                    }
                }
            }
            1 | 3 => {
                let dist = rd_var(&td, &mut dp)? as usize;
                let ln = rd_var(&tl, &mut lnp)? as usize;
                let sc = if kind == 3 { rd_var(&ts, &mut sp)? as usize } else { 0 };
                if dist == 0 || dist > out.len() || out.len() + ln > expected_len { return Err("bad span".into()); }
                let start = out.len();
                let src = start - dist;
                for k in 0..ln { let v = out[src + k]; out.push(v); }
                if kind == 3 {
                    let mut cur = 0usize;
                    for _ in 0..sc {
                        if si >= gaps.len() { return Err("SNP gap underflow".into()); }
                        let g = gaps[si] as usize; si += 1;
                        cur += g;
                        if cur >= ln { return Err("SNP pos out of span".into()); }
                        let (mv, is_x) = if g == 0 { let v = bmut[bi]; bi += 1; (v, x_b) } else { let v = imut[ii]; ii += 1; (v, x_i) };
                        let rb = out[start + cur];
                        out[start + cur] = if is_x { rb ^ mv } else { rb.wrapping_add(mv) };
                        cur += 1;
                    }
                }
            }
            _ => return Err("unknown bin homology token".into()),
        }
    }
    if out.len() != expected_len || pos != b.len() { return Err("bin homology decoded size mismatch".into()); }
    Ok(out)
}

fn wrap_envelope(is_bcj_zstd: bool, slices: &[BcjSlice], body: &[u8]) -> Vec<u8> {
    let has_slices = !slices.is_empty();
    let flags = (if is_bcj_zstd { FLAG_BCJ_ZSTD } else { 0 }) | (if has_slices { FLAG_HAS_SLICES } else { 0 });
    let mut env = Vec::with_capacity(1 + if has_slices { 2 + slices.len() * 12 } else { 0 } + body.len());
    env.push(flags);
    if has_slices {
        env.extend_from_slice(&(slices.len() as u16).to_le_bytes());
        for s in slices {
            env.extend_from_slice(&s.offset.to_le_bytes());
            env.extend_from_slice(&s.len.to_le_bytes());
            env.extend_from_slice(&s.base_word.to_le_bytes());
        }
    }
    env.extend_from_slice(body);
    env
}

/// Zero-Regret MDL race over raw zstd, ARM64-BCJ+zstd (H1), homology (H2), and BCJ+homology (H3).
pub fn encode_bin_block(raw: &[u8], slices: &[BcjSlice], zstd_level: i32, raw_zstd_len: usize) -> Option<Vec<u8>> {
    if raw.len() < MIN_HOMOLOGY_LEN { return None; }
    let ent_head = shannon_entropy(&raw[..4096]);
    let ent_mid = if raw.len() >= 16384 {
        let m = raw.len() / 2;
        shannon_entropy(&raw[m..m + 4096])
    } else { ent_head };
    if ent_head > ENTROPY_BAILOUT && ent_mid > ENTROPY_BAILOUT { return None; }

    let mut best_len = raw_zstd_len.min(raw.len());
    let mut best: Option<Vec<u8>> = None;

    if !slices.is_empty() && slices.len() <= u16::MAX as usize {
        let mut work = raw.to_vec();
        if bin_bcj::apply_bcj_slices(&mut work, slices, true) {
            if let Ok(z1) = zstd_ffi::compress(&work, zstd_level) {
                let env = wrap_envelope(true, slices, &z1);
                if env.len() < best_len { best_len = env.len(); best = Some(env); }
            }
            if let Some(h3) = encode_homology_body(&work, zstd_level) {
                let env = wrap_envelope(false, slices, &h3);
                if env.len() < best_len { best = Some(env); }
            }
            return best;
        }
    }
    if let Some(h2) = encode_homology_body(raw, zstd_level) {
        let env = wrap_envelope(false, &[], &h2);
        if env.len() < best_len { best = Some(env); }
    }
    best
}

pub fn decode_bin_block(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if payload.is_empty() { return Err("empty bin homology payload".into()); }
    let flags = payload[0];
    let mut pos = 1usize;
    let slices = if (flags & FLAG_HAS_SLICES) != 0 {
        if pos + 2 > payload.len() { return Err("truncated BCJ slice count".into()); }
        let sc = u16::from_le_bytes([payload[pos], payload[pos + 1]]) as usize;
        pos += 2;
        if pos + sc * 12 > payload.len() { return Err("truncated BCJ slice table".into()); }
        let mut v = Vec::with_capacity(sc);
        for _ in 0..sc {
            v.push(BcjSlice {
                offset: rd_u32(payload, &mut pos)?,
                len: rd_u32(payload, &mut pos)?,
                base_word: rd_u32(payload, &mut pos)?,
            });
        }
        v
    } else { Vec::new() };
    let body = &payload[pos..];
    let mut out = if (flags & FLAG_BCJ_ZSTD) != 0 {
        zstd_ffi::decompress(body, expected_raw_len)?
    } else {
        decode_homology_body(body, expected_raw_len)?
    };
    if !slices.is_empty() {
        bin_bcj::apply_bcj_slices(&mut out, &slices, false);
    }
    Ok(out)
}
