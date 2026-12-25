// Pure-Rust fast O(N log N) MDCT-1024 lossy audio codec with 24 Bark bands and Mid/Side.
use crate::dct_t8::{pack_zstd_streams, pop_i16_col, push_i16_col, unpack_zstd_streams};
use std::f64::consts::PI;

pub const MDCT_N: usize = 1024;
const WIN_LEN: usize = MDCT_N * 2;
const FFT_M: usize = MDCT_N / 2;
const NBANDS: usize = 24;
const BAND_EDGES: [usize; NBANDS + 1] = [
    0, 4, 8, 12, 16, 20, 24, 32, 40, 48, 56, 68, 84, 104, 128, 160, 200, 256, 320, 400, 512, 640,
    768, 896, 1024,
];

fn fft512(re: &mut [f64; FFT_M], im: &mut [f64; FFT_M]) {
    let mut j = 0usize;
    for i in 1..FFT_M {
        let mut bit = FFT_M >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j ^= bit;
        if i < j { re.swap(i, j); im.swap(i, j); }
    }
    let mut len = 2usize;
    while len <= FFT_M {
        let half = len >> 1;
        let ang = -2.0 * PI / (len as f64);
        let (wlr, wli) = (ang.cos(), ang.sin());
        for start in (0..FFT_M).step_by(len) {
            let (mut wr, mut wi) = (1.0, 0.0);
            for k in 0..half {
                let (u, v) = (start + k, start + k + half);
                let (tr, ti) = (re[v] * wr - im[v] * wi, re[v] * wi + im[v] * wr);
                re[v] = re[u] - tr; im[v] = im[u] - ti;
                re[u] += tr; im[u] += ti;
                let nwr = wr * wlr - wi * wli;
                wi = wr * wli + wi * wlr;
                wr = nwr;
            }
        }
        len <<= 1;
    }
}

/// Fast O(N log N) Type-IV DCT of length 1024 via a 512-point complex FFT.
pub fn dct4_1024(y: &[f64; MDCT_N], out: &mut [f64; MDCT_N]) {
    let (mut re, mut im) = ([0.0f64; FFT_M], [0.0f64; FFT_M]);
    for m in 0..FFT_M {
        let a = -PI * (m as f64) / (MDCT_N as f64);
        let (c, s) = (a.cos(), a.sin());
        let (yr, yi) = (y[2 * m], y[MDCT_N - 1 - 2 * m]);
        re[m] = yr * c - yi * s;
        im[m] = yr * s + yi * c;
    }
    fft512(&mut re, &mut im);
    for k in 0..FFT_M {
        let a = -PI * ((4 * k + 1) as f64) / (4.0 * MDCT_N as f64);
        let (c, s) = (a.cos(), a.sin());
        let (vr, vi) = (re[k] * c - im[k] * s, re[k] * s + im[k] * c);
        out[2 * k] = vr;
        out[MDCT_N - 1 - 2 * k] = -vi;
    }
}

fn sine_window() -> [f64; WIN_LEN] {
    let mut w = [0.0f64; WIN_LEN];
    for (n, v) in w.iter_mut().enumerate() {
        *v = (PI * ((n as f64) + 0.5) / (WIN_LEN as f64)).sin();
    }
    w
}

fn mdct_fwd(xw: &[f64; WIN_LEN], spec: &mut [f64; MDCT_N]) {
    let mut y = [0.0f64; MDCT_N];
    let h = MDCT_N / 2;
    for m in 0..h {
        y[m] = -xw[3 * h - 1 - m] - xw[3 * h + m];
        y[h + m] = xw[m] - xw[MDCT_N - 1 - m];
    }
    dct4_1024(&y, spec);
}

fn imdct_inv(spec: &[f64; MDCT_N], out: &mut [f64; WIN_LEN]) {
    let mut v = [0.0f64; MDCT_N];
    dct4_1024(spec, &mut v);
    let sc = 2.0 / (MDCT_N as f64);
    let h = MDCT_N / 2;
    for m in 0..h {
        let va = v[h + m] * sc;
        let vb = v[h - 1 - m] * sc;
        out[m] = va;
        out[MDCT_N - 1 - m] = -va;
        out[MDCT_N + m] = -vb;
        out[WIN_LEN - 1 - m] = -vb;
    }
}

#[inline]
fn reflected_sample(ch: &[f64], idx: isize) -> f64 {
    let n = ch.len() as isize;
    if n <= 1 { return ch.first().copied().unwrap_or(0.0); }
    let mut p = idx;
    while p < 0 || p >= n {
        if p < 0 { p = -p - 1; } else { p = 2 * n - 1 - p; }
    }
    ch[p as usize]
}

fn quality_to_mdct_rel(q: u8) -> f64 {
    const ANCHORS: [(f64, f64); 6] = [
        (1.0, 0.25), (52.0, 0.045), (68.0, 0.020), (82.0, 0.0085), (92.0, 0.0035), (99.0, 0.0012),
    ];
    let qf = (q.clamp(1, 99)) as f64;
    for w in ANCHORS.windows(2) {
        if qf <= w[1].0 {
            let t = (qf - w[0].0) / (w[1].0 - w[0].0);
            return w[0].1 + t * (w[1].1 - w[0].1);
        }
    }
    ANCHORS[5].1
}

fn band_weight(bi: usize, q: u8) -> f64 {
    if bi < 14 { 1.0 }
    else {
        let t = (bi - 13) as f64 / 10.0;
        let boost = 1.0 + 1.8 * (1.0 - (q.clamp(1, 99) as f64) / 110.0);
        1.0 + t * (boost - 1.0) * 1.4
    }
}

#[inline] fn sf_to_step(sf: u8) -> f64 { 2.0_f64.powf(((sf as f64) - 160.0) / 8.0) }

fn analyze_channel(ch: &[f64], nblocks: usize, win: &[f64; WIN_LEN]) -> Vec<[f64; MDCT_N]> {
    let mut specs = Vec::with_capacity(nblocks);
    let mut xw = [0.0f64; WIN_LEN];
    for bi in 0..nblocks {
        let base = (bi as isize - 1) * (MDCT_N as isize);
        for (i, slot) in xw.iter_mut().enumerate() {
            *slot = reflected_sample(ch, base + i as isize) * win[i];
        }
        let mut sp = [0.0f64; MDCT_N];
        mdct_fwd(&xw, &mut sp);
        specs.push(sp);
    }
    specs
}

fn synth_channel(specs: &[[f64; MDCT_N]], nframes: usize, win: &[f64; WIN_LEN]) -> Vec<f64> {
    let mut acc = vec![0.0f64; nframes];
    let mut z = [0.0f64; WIN_LEN];
    for (bi, sp) in specs.iter().enumerate() {
        imdct_inv(sp, &mut z);
        let base = (bi as isize - 1) * (MDCT_N as isize);
        for (i, &zv) in z.iter().enumerate() {
            let pos = base + i as isize;
            if pos >= 0 && (pos as usize) < nframes {
                acc[pos as usize] += zv * win[i];
            }
        }
    }
    acc
}

fn quantize_spec(sp: &mut [f64; MDCT_N], rel: f64, q: u8, sfs: &mut Vec<u8>, qm: &mut Vec<u8>, qo: &mut Vec<u8>) {
    for bi in 0..NBANDS {
        let (s0, s1) = (BAND_EDGES[bi], BAND_EDGES[bi + 1]);
        let mut mx = 0.0f64;
        for &v in &sp[s0..s1] { mx = mx.max(v.abs()); }
        let target = mx * rel * band_weight(bi, q);
        if mx < 1e-5 || target <= 0.0 {
            sfs.push(0);
            sp[s0..s1].fill(0.0);
            continue;
        }
        let min_step = mx / 32000.0;
        let raw_step = target.max(min_step);
        let sf = (raw_step.log2() * 8.0 + 160.0).ceil().clamp(1.0, 255.0) as u8;
        let step = sf_to_step(sf);
        if mx < 0.60 * step {
            sfs.push(0);
            sp[s0..s1].fill(0.0);
            continue;
        }
        sfs.push(sf);
        for v in &mut sp[s0..s1] {
            let qi = if v.abs() < 0.60 * step { 0 } else { (*v / step).round().clamp(-32767.0, 32767.0) as i32 };
            *v = (qi as f64) * step;
            push_i16_col(qm, qo, qi);
        }
    }
}

fn dequant_spec(
    sfs: &[u8],
    si: &mut usize,
    qm: &[u8],
    mi: &mut usize,
    qo: &[u8],
    oi: &mut usize,
    out: &mut [f64; MDCT_N],
) -> Result<(), String> {
    out.fill(0.0);
    for bi in 0..NBANDS {
        let sf = *sfs.get(*si).ok_or("truncated MDCT scale factors")?;
        *si += 1;
        if sf == 0 { continue; }
        let step = sf_to_step(sf);
        let (s0, s1) = (BAND_EDGES[bi], BAND_EDGES[bi + 1]);
        for v in &mut out[s0..s1] {
            let qi = pop_i16_col(qm, mi, qo, oi)?;
            *v = (qi as f64) * step;
        }
    }
    Ok(())
}

/// Encodes normalized multi-channel audio (`[-1, 1]`) with MDCT-1024 + Bark bands + Mid/Side.
pub fn encode_channels_mdct(
    chans: &[Vec<f64>],
    quality: u8,
    zstd_level: i32,
) -> Result<(Vec<u8>, Vec<Vec<f64>>), String> {
    let nch = chans.len();
    let nframes = chans.first().map(Vec::len).unwrap_or(0);
    if nch == 0 || nch > 8 || nframes == 0 { return Err("invalid MDCT dimensions".into()); }
    let nblocks = nframes.div_ceil(MDCT_N) + 1;
    let win = sine_window();
    let mut all_specs: Vec<Vec<[f64; MDCT_N]>> = if nch > 1 && nframes >= 32_768 {
        std::thread::scope(|s| {
            let hs: Vec<_> = chans.iter().map(|c| s.spawn(|| analyze_channel(c, nblocks, &win))).collect();
            hs.into_iter().map(|h| h.join().map_err(|_| "mdct worker thread panicked".to_string())).collect::<Result<Vec<_>, _>>()
        })?
    } else {
        chans.iter().map(|c| analyze_channel(c, nblocks, &win)).collect()
    };

    let mut ms_flags = vec![0u8; nblocks];
    let pairs: &[(u8, usize, usize)] = match nch {
        6..=8 => &[(1, 0, 1), (2, 4, 5)],
        2..=5 => &[(1, 0, 1)],
        _ => &[],
    };
    for bi in 0..nblocks {
        for &(bit, l, r) in pairs {
            let (mut el, mut er, mut es) = (0.0f64, 0.0f64, 0.0f64);
            for k in 0..MDCT_N {
                let (lv, rv) = (all_specs[l][bi][k], all_specs[r][bi][k]);
                el += lv * lv; er += rv * rv; let d = 0.5 * (lv - rv); es += d * d;
            }
            if es < el.min(er) {
                ms_flags[bi] |= bit;
                for k in 0..MDCT_N {
                    let (lv, rv) = (all_specs[l][bi][k], all_specs[r][bi][k]);
                    all_specs[l][bi][k] = 0.5 * (lv + rv);
                    all_specs[r][bi][k] = 0.5 * (lv - rv);
                }
            }
        }
    }

    let rel = quality_to_mdct_rel(quality);
    let (mut sfs, mut qm, mut qo) = (Vec::with_capacity(nch * nblocks * NBANDS), Vec::new(), Vec::new());
    for sp_ch in &mut all_specs {
        for sp in sp_ch { quantize_spec(sp, rel, quality, &mut sfs, &mut qm, &mut qo); }
    }
    for bi in 0..nblocks {
        for &(bit, l, r) in pairs {
            if (ms_flags[bi] & bit) != 0 {
                for k in 0..MDCT_N {
                    let (m, s) = (all_specs[l][bi][k], all_specs[r][bi][k]);
                    all_specs[l][bi][k] = m + s;
                    all_specs[r][bi][k] = m - s;
                }
            }
        }
    }
    let rec: Vec<Vec<f64>> = if nch > 1 && nframes >= 32_768 {
        std::thread::scope(|s| {
            let hs: Vec<_> = all_specs.iter().map(|sp| s.spawn(|| synth_channel(sp, nframes, &win))).collect();
            hs.into_iter().map(|h| h.join().map_err(|_| "mdct worker thread panicked".to_string())).collect::<Result<Vec<_>, _>>()
        })?
    } else {
        all_specs.iter().map(|sp| synth_channel(sp, nframes, &win)).collect()
    };
    let blob = pack_zstd_streams(&[&ms_flags, &sfs, &qm, &qo], zstd_level)?;
    Ok((blob, rec))
}

/// Decodes MDCT-1024 audio streams back into normalized multi-channel samples.
pub fn decode_channels_mdct(blob: &[u8], nch: usize, nframes: usize) -> Result<Vec<Vec<f64>>, String> {
    if nch == 0 || nch > 8 || nframes == 0 { return Err("invalid MDCT decode dimensions".into()); }
    let nblocks = nframes.div_ceil(MDCT_N) + 1;
    let (raw, rng) = unpack_zstd_streams(blob, 4)?;
    let ms = &raw[rng[0].0..rng[0].1];
    let sfs = &raw[rng[1].0..rng[1].1];
    let qm = &raw[rng[2].0..rng[2].1];
    let qo = &raw[rng[3].0..rng[3].1];
    if ms.len() != nblocks { return Err("MDCT ms_flags length mismatch".into()); }
    let (mut si, mut mi, mut oi) = (0usize, 0usize, 0usize);
    let mut all_specs = Vec::with_capacity(nch);
    for _ in 0..nch {
        let mut ch_sp = Vec::with_capacity(nblocks);
        for _ in 0..nblocks {
            let mut sp = [0.0f64; MDCT_N];
            dequant_spec(sfs, &mut si, qm, &mut mi, qo, &mut oi, &mut sp)?;
            ch_sp.push(sp);
        }
        all_specs.push(ch_sp);
    }
    let pairs: &[(u8, usize, usize)] = match nch {
        6..=8 => &[(1, 0, 1), (2, 4, 5)],
        2..=5 => &[(1, 0, 1)],
        _ => &[],
    };
    for bi in 0..nblocks {
        for &(bit, l, r) in pairs {
            if (ms[bi] & bit) != 0 {
                for k in 0..MDCT_N {
                    let (m, s) = (all_specs[l][bi][k], all_specs[r][bi][k]);
                    all_specs[l][bi][k] = m + s;
                    all_specs[r][bi][k] = m - s;
                }
            }
        }
    }
    let win = sine_window();
    Ok(if nch > 1 && nframes >= 32_768 {
        std::thread::scope(|s| {
            let hs: Vec<_> = all_specs.iter().map(|sp| s.spawn(|| synth_channel(sp, nframes, &win))).collect();
            hs.into_iter().map(|h| h.join().map_err(|_| "mdct worker thread panicked".to_string())).collect::<Result<Vec<_>, _>>()
        })?
    } else {
        all_specs.iter().map(|sp| synth_channel(sp, nframes, &win)).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snr(orig: &[f64], dec: &[f64]) -> f64 {
        let sig: f64 = orig.iter().map(|x| x * x).sum();
        let err: f64 = orig.iter().zip(dec).map(|(a, b)| (a - b) * (a - b)).sum();
        if err == 0.0 { 99.0 } else { 10.0 * (sig / err).log10() }
    }

    #[test]
    fn test_dct4_mdct_pr_and_snr_presets() {
        let mut y = [0.0f64; MDCT_N];
        for (i, v) in y.iter_mut().enumerate() { *v = ((i as f64) * 0.13).sin() * 0.5 + ((i as f64) * 0.41).cos() * 0.25; }
        let mut fast = [0.0f64; MDCT_N];
        dct4_1024(&y, &mut fast);
        for k in [0usize, 1, 7, 128, 511, 512, 777, 1023] {
            let ref_k: f64 = y.iter().enumerate()
                .map(|(n, &yn)| yn * (PI / MDCT_N as f64 * (n as f64 + 0.5) * (k as f64 + 0.5)).cos()).sum();
            assert!((fast[k] - ref_k).abs() < 1e-10, "k={k}: {} vs {ref_k}", fast[k]);
        }
        let win = sine_window();
        for n in [4800usize, 10000, 12345] {
            let sig: Vec<f64> = (0..n).map(|i| { let t = i as f64 / 48000.0; 0.5 * (2.0 * PI * 440.0 * t).sin() + 0.2 * (2.0 * PI * 1320.0 * t).sin() }).collect();
            let sp = analyze_channel(&sig, n.div_ceil(MDCT_N) + 1, &win);
            let rec = synth_channel(&sp, n, &win);
            let max_e = sig.iter().zip(&rec).map(|(a, b)| (a - b).abs()).fold(0.0f64, f64::max);
            assert!(max_e < 1e-11, "PR failed n={n}: max_e={max_e}");
        }
        let l: Vec<f64> = (0..12000).map(|i| { let t = i as f64 / 48000.0; 0.5 * (2.0 * PI * 220.0 * t).sin() + 0.25 * (2.0 * PI * 880.0 * t).sin() + 0.1 * (2.0 * PI * 3200.0 * t).sin() }).collect();
        let r: Vec<f64> = l.iter().enumerate().map(|(i, &v)| v * 0.92 + 0.05 * ((i as f64) * 0.07).cos()).collect();
        let mut prev = 100.0;
        for (q, min_snr) in [(92u8, 42.0), (82, 34.0), (68, 28.0), (52, 20.0)] {
            let (blob, rec_e) = encode_channels_mdct(&[l.clone(), r.clone()], q, 3).unwrap();
            let rec_d = decode_channels_mdct(&blob, 2, l.len()).unwrap();
            assert_eq!(rec_e, rec_d);
            let s = snr(&l, &rec_d[0]);
            assert!(s >= min_snr && s < prev, "q={q} snr={s:.2} min={min_snr} prev={prev:.2}");
            prev = s;
        }
    }
}
