// Adaptive per-frame LPC + partitioned Rice PCM v2 codec (inspired by IETF CELLAR RFC 9639).
// Validated against ietf-wg-cellar/flac-test-files (CC0-1.0); 100% integer decode, zero crates.
use crate::pcm_codec::{decode_v1_channel, encode_v1_channel, pull_mdl, push_mdl};
use crate::pcm_rice::{
    BitReader, BitWriter, estimate_rice_bits, read_partitioned_rice, write_partitioned_rice,
};

pub const FORMAT_VER_V2: u8 = 2;
const MINI_FRAME: usize = 32;
const FRAME_SIZE: usize = 4096;
const MAX_LPC_ORDER: usize = 12;
const MIN_LPC_FRAME: usize = 64;
const QLP_PREC: u32 = 12;
const QLP_MIN: i32 = -(1 << (QLP_PREC - 1));
const QLP_MAX: i32 = (1 << (QLP_PREC - 1)) - 1;
const MAX_SHIFT: u32 = 15;
const MAX_CHANNELS: usize = 8;
const LPC_CANDIDATES: &[usize] = &[2, 4, 6, 8, 10, 12];

#[derive(Clone, Copy)]
enum Group {
    Mono(usize),
    Pair(usize, usize),
}

fn channel_groups(ch: usize) -> Vec<Group> {
    let mut g = Vec::with_capacity(ch);
    if ch == 1 {
        g.push(Group::Mono(0));
    } else if ch < 6 {
        g.push(Group::Pair(0, 1));
        for c in 2..ch {
            g.push(Group::Mono(c));
        }
    } else {
        g.push(Group::Pair(0, 1));
        g.push(Group::Mono(2));
        g.push(Group::Mono(3));
        g.push(Group::Pair(4, 5));
        for c in 6..ch {
            g.push(Group::Mono(c));
        }
    }
    g
}

#[inline]
fn fixed_pred(order: usize, s: &[i32], n: usize) -> i64 {
    match order {
        0 => 0,
        1 => i64::from(s[n - 1]),
        2 => 2 * i64::from(s[n - 1]) - i64::from(s[n - 2]),
        3 => 3 * i64::from(s[n - 1]) - 3 * i64::from(s[n - 2]) + i64::from(s[n - 3]),
        _ => {
            4 * i64::from(s[n - 1]) - 6 * i64::from(s[n - 2]) + 4 * i64::from(s[n - 3])
                - i64::from(s[n - 4])
        }
    }
}

#[inline]
fn lpc_pred(coeffs: &[i16], shift: u32, s: &[i32], n: usize) -> i64 {
    let mut acc = 0i64;
    for (j, &c) in coeffs.iter().enumerate() {
        acc = acc.wrapping_add(i64::from(c).wrapping_mul(i64::from(s[n - 1 - j])));
    }
    acc >> shift
}

fn diff_energy(a: &[i32], b: &[i32]) -> u64 {
    let mut e = 0u64;
    for i in 1..a.len() {
        e = e.saturating_add((i64::from(a[i]) - i64::from(a[i - 1])).unsigned_abs());
        e = e.saturating_add((i64::from(b[i]) - i64::from(b[i - 1])).unsigned_abs());
    }
    e
}

fn stereo_forward(mode: u8, l: &[i32], r: &[i32]) -> (Vec<i32>, Vec<i32>, bool, bool) {
    let n = l.len();
    let mut a = Vec::with_capacity(n);
    let mut b = Vec::with_capacity(n);
    match mode {
        0 => {
            a.extend_from_slice(l);
            b.extend_from_slice(r);
            (a, b, false, false)
        }
        1 => {
            for i in 0..n {
                a.push(l[i]);
                b.push(l[i].wrapping_sub(r[i]));
            }
            (a, b, false, true)
        }
        2 => {
            for i in 0..n {
                a.push(l[i].wrapping_sub(r[i]));
                b.push(r[i]);
            }
            (a, b, true, false)
        }
        _ => {
            for i in 0..n {
                let side = l[i].wrapping_sub(r[i]);
                a.push(r[i].wrapping_add(side >> 1));
                b.push(side);
            }
            (a, b, false, true)
        }
    }
}

fn stereo_inverse(mode: u8, a: &[i32], b: &[i32], l_dst: &mut [i32], r_dst: &mut [i32]) {
    let n = a.len();
    match mode {
        0 => {
            l_dst.copy_from_slice(a);
            r_dst.copy_from_slice(b);
        }
        1 => {
            for i in 0..n {
                l_dst[i] = a[i];
                r_dst[i] = a[i].wrapping_sub(b[i]);
            }
        }
        2 => {
            for i in 0..n {
                l_dst[i] = b[i].wrapping_add(a[i]);
                r_dst[i] = b[i];
            }
        }
        _ => {
            for i in 0..n {
                let r = a[i].wrapping_sub(b[i] >> 1);
                l_dst[i] = r.wrapping_add(b[i]);
                r_dst[i] = r;
            }
        }
    }
}

fn levinson_durbin(samples: &[i32]) -> Vec<Vec<f64>> {
    let n = samples.len();
    let max_o = MAX_LPC_ORDER.min(n.saturating_sub(1));
    let mut win = Vec::with_capacity(n);
    let denom = (n.saturating_sub(1)).max(1) as f64;
    let two_pi = 2.0 * std::f64::consts::PI;
    for (i, &s) in samples.iter().enumerate() {
        let w = 0.5 * (1.0 - (two_pi * (i as f64) / denom).cos());
        win.push((s as f64) * w);
    }
    let mut r = vec![0.0f64; max_o + 1];
    for (lag, slot) in r.iter_mut().enumerate() {
        let mut sum = 0.0f64;
        for i in lag..n {
            sum += win[i] * win[i - lag];
        }
        *slot = sum;
    }
    if r[0] <= 1e-12 {
        return Vec::new();
    }
    let mut models = Vec::with_capacity(max_o + 1);
    models.push(Vec::new());
    let mut a = vec![0.0f64; max_o];
    let mut tmp = vec![0.0f64; max_o];
    let mut err = r[0];
    for m in 1..=max_o {
        let mut acc = r[m];
        for j in 0..(m - 1) {
            acc -= a[j] * r[m - 1 - j];
        }
        let k = acc / err;
        if !k.is_finite() || k.abs() >= 0.9999 {
            break;
        }
        tmp[m - 1] = k;
        for j in 0..(m - 1) {
            tmp[j] = a[j] - k * a[m - 2 - j];
        }
        a[..m].copy_from_slice(&tmp[..m]);
        err *= 1.0 - k * k;
        models.push(a[..m].to_vec());
        if !err.is_finite() || err <= 1e-12 {
            break;
        }
    }
    models
}

fn quantize_lpc(raw: &[f64]) -> Option<(Vec<i16>, u32)> {
    let max_abs = raw.iter().fold(0.0f64, |m, &x| m.max(x.abs()));
    if !max_abs.is_finite() {
        return None;
    }
    let mut shift = 0u32;
    if max_abs > 0.0 {
        while shift < MAX_SHIFT && max_abs * ((1u32 << (shift + 1)) as f64) <= (QLP_MAX as f64) {
            shift += 1;
        }
        while shift > 0 && max_abs * ((1u32 << shift) as f64) > (QLP_MAX as f64) {
            shift -= 1;
        }
    }
    let scale = (1u32 << shift) as f64;
    let mut coeffs = Vec::with_capacity(raw.len());
    let mut err = 0.0f64;
    for &c in raw {
        let target = c * scale + err;
        let q = target.round().clamp(f64::from(QLP_MIN), f64::from(QLP_MAX)) as i32;
        err = target - f64::from(q);
        coeffs.push(q as i16);
    }
    Some((coeffs, shift))
}

struct SubframePlan {
    is_lpc: bool,
    order: usize,
    shift: u32,
    coeffs: Vec<i16>,
    residuals: Vec<i64>,
}

fn encode_subframe(bw: &mut BitWriter, s: &[i32], sample_bits: u32) -> Result<(), String> {
    let n = s.len();
    let max_fixed = 4usize.min(n);
    let mut best_bits = usize::MAX;
    let mut best: Option<SubframePlan> = None;

    for order in 0..=max_fixed {
        let mut res = Vec::with_capacity(n - order);
        for i in order..n {
            res.push(i64::from(s[i]) - fixed_pred(order, s, i));
        }
        if let Ok(rbits) = estimate_rice_bits(&res) {
            let total = 5 + order * (sample_bits as usize) + rbits;
            if total < best_bits {
                best_bits = total;
                best = Some(SubframePlan { is_lpc: false, order, shift: 0, coeffs: Vec::new(), residuals: res });
            }
        }
    }

    if n >= MIN_LPC_FRAME {
        let models = levinson_durbin(s);
        for &order in LPC_CANDIDATES {
            if order >= models.len() || order > n {
                continue;
            }
            let Some((coeffs, shift)) = quantize_lpc(&models[order]) else {
                continue;
            };
            let mut res = Vec::with_capacity(n - order);
            for i in order..n {
                res.push(i64::from(s[i]) - lpc_pred(&coeffs, shift, s, i));
            }
            if let Ok(rbits) = estimate_rice_bits(&res) {
                let total = 5 + order * (sample_bits as usize) + 4 + order * (QLP_PREC as usize) + rbits;
                if total < best_bits {
                    best_bits = total;
                    best = Some(SubframePlan { is_lpc: true, order, shift, coeffs, residuals: res });
                }
            }
        }
    }

    let plan = best.ok_or("no valid pcm v2 subframe plan")?;
    bw.write_bits(u64::from(plan.is_lpc), 1);
    bw.write_bits(plan.order as u64, 4);
    for &w in &s[..plan.order] {
        bw.write_signed(i64::from(w), sample_bits);
    }
    if plan.is_lpc {
        bw.write_bits(u64::from(plan.shift), 4);
        for &c in &plan.coeffs {
            bw.write_signed(i64::from(c), QLP_PREC);
        }
    }
    write_partitioned_rice(bw, &plan.residuals)
}

fn decode_subframe(br: &mut BitReader<'_>, n: usize, sample_bits: u32) -> Result<Vec<i32>, String> {
    let is_lpc = br.read_bits(1)? == 1;
    let order = br.read_bits(4)? as usize;
    let valid_order = if is_lpc { (1..=MAX_LPC_ORDER).contains(&order) } else { order <= 4 };
    if !valid_order || order > n {
        return Err("invalid pcm v2 subframe order".into());
    }
    let mut s = vec![0i32; n];
    for slot in &mut s[..order] {
        *slot = br.read_signed(sample_bits)? as i32;
    }
    let (shift, coeffs) = if is_lpc {
        let sh = br.read_bits(4)? as u32;
        if sh > MAX_SHIFT {
            return Err("invalid pcm v2 lpc shift".into());
        }
        let mut cs = Vec::with_capacity(order);
        for _ in 0..order {
            cs.push(br.read_signed(QLP_PREC)? as i16);
        }
        (sh, cs)
    } else {
        (0, Vec::new())
    };
    let res = read_partitioned_rice(br, n - order)?;
    for (i, &r) in res.iter().enumerate() {
        let idx = order + i;
        let pred = if is_lpc { lpc_pred(&coeffs, shift, &s, idx) } else { fixed_pred(order, &s, idx) };
        s[idx] = pred.wrapping_add(r) as i32;
    }
    Ok(s)
}

fn frame_bounds(nframes: usize) -> Vec<(usize, usize)> {
    let mut bounds = Vec::with_capacity(nframes / FRAME_SIZE + 2);
    if nframes == 0 {
        return bounds;
    }
    let first_end = MINI_FRAME.min(nframes);
    bounds.push((0, first_end));
    let mut pos = first_end;
    while pos < nframes {
        let end = (pos + FRAME_SIZE).min(nframes);
        bounds.push((pos, end));
        pos = end;
    }
    bounds
}

fn encode_group_v2(group: Group, chans: &[Vec<i32>], bps: u8) -> Option<Vec<u8>> {
    let base_bits = u32::from(bps) * 8;
    let nframes = chans[0].len();
    let mut bw = BitWriter::with_capacity(nframes * usize::from(bps) / 2);
    let mut cand_a = BitWriter::default();
    let mut cand_b = BitWriter::default();
    for (start, end) in frame_bounds(nframes) {
        match group {
            Group::Mono(c) => {
                encode_subframe(&mut bw, &chans[c][start..end], base_bits).ok()?;
            }
            Group::Pair(l, r) => {
                let ls = &chans[l][start..end];
                let rs = &chans[r][start..end];
                let mut best_alt = (1u8, u64::MAX);
                for m in 1u8..=3u8 {
                    let (a, b, _, _) = stereo_forward(m, ls, rs);
                    let e = diff_energy(&a, &b);
                    if e < best_alt.1 {
                        best_alt = (m, e);
                    }
                }
                let (a0, b0, sa0, sb0) = stereo_forward(0, ls, rs);
                cand_a.clear();
                encode_subframe(&mut cand_a, &a0, base_bits + u32::from(sa0)).ok()?;
                encode_subframe(&mut cand_a, &b0, base_bits + u32::from(sb0)).ok()?;

                let (a1, b1, sa1, sb1) = stereo_forward(best_alt.0, ls, rs);
                cand_b.clear();
                encode_subframe(&mut cand_b, &a1, base_bits + u32::from(sa1)).ok()?;
                encode_subframe(&mut cand_b, &b1, base_bits + u32::from(sb1)).ok()?;

                if cand_b.bit_len() < cand_a.bit_len() {
                    bw.write_bits(u64::from(best_alt.0), 2);
                    bw.append_writer(&cand_b);
                } else {
                    bw.write_bits(0, 2);
                    bw.append_writer(&cand_a);
                }
            }
        }
    }
    Some(bw.finish())
}

fn encode_group_v1(group: Group, chans: &[Vec<i32>], zstd_level: i32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    match group {
        Group::Mono(c) => {
            out.push(0);
            encode_v1_channel(&mut out, &chans[c], zstd_level)?;
        }
        Group::Pair(l, r) => {
            let (m, s, _, _) = stereo_forward(3, &chans[l], &chans[r]);
            let use_ms = diff_energy(&m, &s) < diff_energy(&chans[l], &chans[r]);
            out.push(u8::from(use_ms));
            if use_ms {
                encode_v1_channel(&mut out, &m, zstd_level)?;
                encode_v1_channel(&mut out, &s, zstd_level)?;
            } else {
                encode_v1_channel(&mut out, &chans[l], zstd_level)?;
                encode_v1_channel(&mut out, &chans[r], zstd_level)?;
            }
        }
    }
    Some(out)
}

pub(crate) fn encode_pcm_v2(
    chans: &[Vec<i32>],
    bps: u8,
    hdr_prefix: &[u8],
    tail: &[u8],
    zstd_level: i32,
) -> Option<Vec<u8>> {
    let ch = chans.len();
    let nframes = chans[0].len();
    let mut out = Vec::with_capacity(hdr_prefix.len() + nframes * ch * usize::from(bps) / 2 + tail.len());
    out.push(FORMAT_VER_V2);
    out.push(ch as u8);
    out.push(bps);
    out.push(0);
    out.extend_from_slice(&u32::try_from(nframes).ok()?.to_le_bytes());
    push_mdl(&mut out, hdr_prefix, zstd_level)?;
    push_mdl(&mut out, tail, zstd_level)?;

    for group in channel_groups(ch) {
        let v1 = encode_group_v1(group, chans, zstd_level);
        let v2 = encode_group_v2(group, chans, bps);
        let (mode, data) = match (v1, v2) {
            (Some(a), Some(b)) if b.len() < a.len() => (1u8, b),
            (Some(a), _) => (0u8, a),
            (None, Some(b)) => (1u8, b),
            (None, None) => return None,
        };
        let len = u32::try_from(data.len()).ok()?;
        out.push(mode);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&data);
    }
    Some(out)
}

pub(crate) fn decode_pcm_v2(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if payload.len() < 8 || payload[0] != FORMAT_VER_V2 || payload[3] != 0 {
        return Err("invalid pcm v2 block header".into());
    }
    let (ch, bps) = (usize::from(payload[1]), usize::from(payload[2]));
    let nframes = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
    if !(1..=MAX_CHANNELS).contains(&ch) || !(bps == 2 || bps == 3) {
        return Err("invalid pcm v2 parameters".into());
    }
    let mut pos = 8usize;
    let hdr = pull_mdl(payload, &mut pos)?;
    let tail = pull_mdl(payload, &mut pos)?;
    let pcm_len = nframes.checked_mul(ch).and_then(|n| n.checked_mul(bps)).ok_or("pcm v2 size overflow")?;
    let total_len = hdr.len().checked_add(pcm_len).and_then(|n| n.checked_add(tail.len())).ok_or("pcm v2 total overflow")?;
    if total_len != expected_raw_len {
        return Err(format!("pcm v2 decoded length mismatch: {total_len} != {expected_raw_len}"));
    }

    let base_bits = (bps as u32) * 8;
    let mut chans = vec![vec![0i32; nframes]; ch];
    for group in channel_groups(ch) {
        if pos + 5 > payload.len() {
            return Err("truncated pcm v2 group header".into());
        }
        let mode = payload[pos];
        let glen = u32::from_le_bytes([payload[pos + 1], payload[pos + 2], payload[pos + 3], payload[pos + 4]]) as usize;
        pos += 5;
        let end = pos.checked_add(glen).ok_or("pcm v2 group overflow")?;
        if end > payload.len() {
            return Err("truncated pcm v2 group payload".into());
        }
        let gbuf = &payload[pos..end];
        pos = end;
        match mode {
            0 => decode_group_v1(group, gbuf, &mut chans, nframes)?,
            1 => decode_group_v2(group, gbuf, &mut chans, nframes, base_bits)?,
            _ => return Err("invalid pcm v2 group mode".into()),
        }
    }
    if pos != payload.len() {
        return Err("trailing bytes in pcm v2 payload".into());
    }
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&hdr);
    for f in 0..nframes {
        for c in &chans {
            let b = c[f].to_le_bytes();
            out.extend_from_slice(&b[..bps]);
        }
    }
    out.extend_from_slice(&tail);
    Ok(out)
}

fn decode_group_v1(group: Group, gbuf: &[u8], chans: &mut [Vec<i32>], nframes: usize) -> Result<(), String> {
    if gbuf.is_empty() {
        return Err("empty pcm v2 v1-fallback group".into());
    }
    let ms = gbuf[0];
    let mut gp = 1usize;
    match group {
        Group::Mono(c) if ms == 0 => chans[c] = decode_v1_channel(gbuf, &mut gp, nframes)?,
        Group::Pair(l, r) if ms <= 1 => {
            let a = decode_v1_channel(gbuf, &mut gp, nframes)?;
            let b = decode_v1_channel(gbuf, &mut gp, nframes)?;
            let mode = if ms == 1 { 3 } else { 0 };
            let (lo, hi) = chans.split_at_mut(r); stereo_inverse(mode, &a, &b, &mut lo[l], &mut hi[0]);
        }
        _ => return Err("invalid pcm v2 fallback mask".into()),
    }
    if gp != gbuf.len() {
        return Err("trailing bytes in pcm v2 fallback group".into());
    }
    Ok(())
}

fn decode_group_v2(
    group: Group,
    gbuf: &[u8],
    chans: &mut [Vec<i32>],
    nframes: usize,
    base_bits: u32,
) -> Result<(), String> {
    let mut br = BitReader::new(gbuf);
    for (start, end) in frame_bounds(nframes) {
        let flen = end - start;
        match group {
            Group::Mono(c) => {
                let s = decode_subframe(&mut br, flen, base_bits)?;
                chans[c][start..end].copy_from_slice(&s);
            }
            Group::Pair(l, r) => {
                let mode = br.read_bits(2)? as u8;
                let sa = u32::from(mode == 2);
                let sb = u32::from(mode == 1 || mode == 3);
                let a = decode_subframe(&mut br, flen, base_bits + sa)?;
                let b = decode_subframe(&mut br, flen, base_bits + sb)?;
                let (lo, hi) = chans.split_at_mut(r); stereo_inverse(mode, &a, &b, &mut lo[l][start..end], &mut hi[0][start..end]);
            }
        }
    }
    br.finish_checked()
}
