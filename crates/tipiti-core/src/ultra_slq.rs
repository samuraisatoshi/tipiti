// Pure-integer/IEEE-754 bijective SLQ2 lattice quotient for astronomical catalogs (PP_SLQ2 = 9).
// Uses empirical q_ra/q_dec, 1-byte mag/10 compaction, and bit-packed proper-motion residuals.

const Q_PMRA: f64 = std::f64::consts::PI / (12.0 * 36_000_000.0);
const Q_PMDEC: f64 = std::f64::consts::PI / (180.0 * 3_600_000.0);

fn rd_u32(s: &[u8], off: usize) -> Option<u32> {
    let b = s.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn rd_u64(s: &[u8], off: usize) -> Option<u64> {
    let b = s.get(off..off.checked_add(8)?)?;
    Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

fn find_best_q(vals: &[u64], q0: f64) -> f64 {
    let mut ratios = Vec::with_capacity(vals.len().min(4096));
    let step = (vals.len() / 4096).max(1);
    let mut i = 0usize;
    while i < vals.len() {
        let v = f64::from_bits(vals[i]);
        if v.is_finite() {
            let k = (v / q0).round();
            if k.abs() > 100_000.0 { ratios.push(v / k); }
        }
        i += step;
    }
    if ratios.len() < 16 { return q0; }
    ratios.sort_by(|a, b| a.total_cmp(b));
    ratios[ratios.len() / 2]
}

#[inline(always)]
fn zigzag_i64(v: i64) -> u64 { ((v << 1) ^ (v >> 63)) as u64 }
#[inline(always)]
fn unzigzag_i64(u: u64) -> i64 { ((u >> 1) as i64) ^ (-((u & 1) as i64)) }

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 { out.push(((v as u8) & 0x7F) | 0x80); v >>= 7; }
    out.push(v as u8);
}

fn get_varint(src: &[u8], pos: &mut usize) -> Result<u64, String> {
    let (mut res, mut sh) = (0u64, 0u32);
    loop {
        let b = *src.get(*pos).ok_or("SLQ2 truncated varint")?;
        *pos += 1;
        res |= u64::from(b & 0x7F) << sh;
        if b < 0x80 { return Ok(res); }
        sh += 7;
        if sh >= 64 { return Err("SLQ2 varint overflow".into()); }
    }
}

fn push_blob(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
    out.extend_from_slice(b);
}

fn pull_blob<'a>(src: &'a [u8], pos: &mut usize) -> Result<&'a [u8], String> {
    let len = rd_u32(src, *pos).ok_or("SLQ2 truncated blob len")? as usize;
    *pos = pos.checked_add(4).ok_or("SLQ2 pos overflow")?;
    let end = pos.checked_add(len).ok_or("SLQ2 blob overflow")?;
    let b = src.get(*pos..end).ok_or("SLQ2 truncated blob")?;
    *pos = end;
    Ok(b)
}

#[inline(always)]
fn quant_f64(bits: u64, q: f64) -> (i64, i64) {
    let v = f64::from_bits(bits);
    if !v.is_finite() || v.abs() > 10.0 { return (0, bits as i64); }
    let k = (v / q).round() as i64;
    let u_hat = ((k as f64) * q).to_bits();
    (k, bits.wrapping_sub(u_hat) as i64)
}

#[inline(always)]
fn unquant_f64(k: i64, r: i64, q: f64) -> u64 {
    ((k as f64) * q).to_bits().wrapping_add(r as u64)
}

#[inline(always)]
fn quant_f32(bits: u32, q: f64) -> (i64, i64) {
    let v = f32::from_bits(bits) as f64;
    if !v.is_finite() || v.abs() > 1.0 { return (0, bits as i64); }
    let k = (v / q).round() as i64;
    let u_hat = (((k as f64) * q) as f32).to_bits();
    (k, bits.wrapping_sub(u_hat) as i32 as i64)
}

#[inline(always)]
fn unquant_f32(k: i64, r: i64, q: f64) -> u32 {
    (((k as f64) * q) as f32).to_bits().wrapping_add(r as u32)
}

/// Strictly bijective SLQ2 encoder for 28-byte fixed-stride spherical star catalogs.
pub fn slq_encode(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 28 + 28 * 1024 || !(data.len() - 28).is_multiple_of(28) { return None; }
    let nrec = rd_u32(data, 8)? as usize;
    if nrec.checked_mul(28)?.checked_add(28)? != data.len() { return None; }

    let q_ra0 = std::f64::consts::PI / (12.0 * 3_600_000.0);
    let q_dec0 = std::f64::consts::PI / (180.0 * 360_000.0);
    let mut ra_bits = Vec::with_capacity(nrec);
    let mut dec_bits = Vec::with_capacity(nrec);
    for i in 0..nrec {
        let o = 28 + i * 28;
        ra_bits.push(rd_u64(data, o)?);
        dec_bits.push(rd_u64(data, o + 8)?);
    }
    let q_ra = find_best_q(&ra_bits, q_ra0);
    let q_dec = find_best_q(&dec_bits, q_dec0);

    let probe = nrec.min(512);
    let mut hits = 0usize;
    for i in 0..probe {
        let o = 28 + i * 28;
        let pmra_b = rd_u32(data, o + 20)?;
        let pmdec_b = rd_u32(data, o + 24)?;
        if quant_f64(ra_bits[i], q_ra).1.abs() <= 16
            && quant_f64(dec_bits[i], q_dec).1.abs() <= 16
            && quant_f32(pmra_b, Q_PMRA).1.abs() <= 4
            && quant_f32(pmdec_b, Q_PMDEC).1.abs() <= 4
        { hits += 1; }
    }
    if hits * 100 < probe * 95 { return None; }

    let fl_cap = nrec.div_ceil(8);
    let (mut dk_ra, mut k_dec) = (Vec::with_capacity(nrec * 2), Vec::with_capacity(nrec * 4));
    let (mut sp_col, mut mag_col) = (Vec::with_capacity(nrec * 2), Vec::with_capacity(nrec));
    let (mut k_pmra, mut k_pmdec) = (Vec::with_capacity(nrec * 2), Vec::with_capacity(nrec * 2));
    let (mut r_ra, mut r_dec) = (Vec::with_capacity(nrec), Vec::with_capacity(nrec));
    let (mut r_pm_ra, mut r_pm_dec) = (Vec::with_capacity(fl_cap), Vec::with_capacity(fl_cap));
    let (mut esc_pm_flags, mut esc) = (Vec::with_capacity(fl_cap), Vec::new());
    let (mut pm_ra_b, mut pm_dec_b, mut esc_pm_b, mut pm_bit) = (0u8, 0u8, 0u8, 0u8);
    let mut prev_ra = 0i64;

    for i in 0..nrec {
        let o = 28 + i * 28;
        let (ra_b, dec_b) = (ra_bits[i], dec_bits[i]);
        let mag = i16::from_le_bytes([data[o + 18], data[o + 19]]);
        let pmra_b = rd_u32(data, o + 20)?;
        let pmdec_b = rd_u32(data, o + 24)?;
        let (kra, rra) = quant_f64(ra_b, q_ra);
        let (kdec, rdec) = quant_f64(dec_b, q_dec);
        let (kpra, rpra) = quant_f32(pmra_b, Q_PMRA);
        let (kpdec, rpdec) = quant_f32(pmdec_b, Q_PMDEC);

        if rra.abs() <= 126 {
            put_varint(&mut dk_ra, zigzag_i64(kra.wrapping_sub(prev_ra)));
            prev_ra = kra;
            r_ra.push((rra + 127) as u8);
        } else {
            r_ra.push(0xFF);
            esc.extend_from_slice(&ra_b.to_le_bytes());
        }
        if rdec.abs() <= 126 {
            put_varint(&mut k_dec, zigzag_i64(kdec));
            r_dec.push((rdec + 127) as u8);
        } else {
            r_dec.push(0xFF);
            esc.extend_from_slice(&dec_b.to_le_bytes());
        }
        sp_col.push(data[o + 16]);
        sp_col.push(data[o + 17]);
        if mag % 10 == 0 && (-1000..=1540).contains(&mag) {
            mag_col.push(((mag / 10) + 100) as u8);
        } else {
            mag_col.push(0xFF);
            esc.extend_from_slice(&mag.to_le_bytes());
        }
        if !((rpra == 0 || rpra == 1) && (rpdec == 0 || rpdec == 1)) {
            esc_pm_b |= 1 << pm_bit;
            esc.extend_from_slice(&pmra_b.to_le_bytes());
            esc.extend_from_slice(&pmdec_b.to_le_bytes());
        } else {
            put_varint(&mut k_pmra, zigzag_i64(kpra));
            put_varint(&mut k_pmdec, zigzag_i64(kpdec));
            if rpra == 1 { pm_ra_b |= 1 << pm_bit; }
            if rpdec == 1 { pm_dec_b |= 1 << pm_bit; }
        }
        pm_bit += 1;
        if pm_bit == 8 {
            esc_pm_flags.push(esc_pm_b);
            r_pm_ra.push(pm_ra_b);
            r_pm_dec.push(pm_dec_b);
            esc_pm_b = 0; pm_ra_b = 0; pm_dec_b = 0; pm_bit = 0;
        }
    }
    if pm_bit > 0 {
        esc_pm_flags.push(esc_pm_b);
        r_pm_ra.push(pm_ra_b);
        r_pm_dec.push(pm_dec_b);
    }

    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(b"SLQ2");
    out.extend_from_slice(&(nrec as u32).to_le_bytes());
    out.extend_from_slice(&q_ra.to_bits().to_le_bytes());
    out.extend_from_slice(&q_dec.to_bits().to_le_bytes());
    out.extend_from_slice(&data[..28]);
    for b in [
        &esc_pm_flags, &r_pm_ra, &r_pm_dec, &r_ra, &r_dec, &sp_col, &mag_col,
        &dk_ra, &k_dec, &k_pmra, &k_pmdec, &esc,
    ] {
        push_blob(&mut out, b);
    }
    Some(out)
}

/// Strictly bounded inverse of `slq_encode` (`SLQ2`).
pub fn slq_decode(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 52 || &blob[..4] != b"SLQ2" { return Err("bad SLQ2 magic".into()); }
    let nrec = rd_u32(blob, 4).ok_or("SLQ2 bad nrec")? as usize;
    let total = nrec.checked_mul(28).and_then(|v| v.checked_add(28)).ok_or("SLQ2 size overflow")?;
    if total > max_out { return Err("SLQ2 exceeds output budget".into()); }
    let q_ra = f64::from_bits(rd_u64(blob, 8).ok_or("SLQ2 bad q_ra")?);
    let q_dec = f64::from_bits(rd_u64(blob, 16).ok_or("SLQ2 bad q_dec")?);
    let hdr = blob.get(24..52).ok_or("SLQ2 bad hdr")?;
    let mut pos = 52usize;
    let esc_pm_flags = pull_blob(blob, &mut pos)?;
    let r_pm_ra = pull_blob(blob, &mut pos)?;
    let r_pm_dec = pull_blob(blob, &mut pos)?;
    let r_ra = pull_blob(blob, &mut pos)?;
    let r_dec = pull_blob(blob, &mut pos)?;
    let sp_col = pull_blob(blob, &mut pos)?;
    let mag_col = pull_blob(blob, &mut pos)?;
    let dk_ra = pull_blob(blob, &mut pos)?;
    let k_dec = pull_blob(blob, &mut pos)?;
    let k_pmra = pull_blob(blob, &mut pos)?;
    let k_pmdec = pull_blob(blob, &mut pos)?;
    let esc = pull_blob(blob, &mut pos)?;
    let fl_len = nrec.div_ceil(8);
    if pos != blob.len() || r_ra.len() != nrec || r_dec.len() != nrec
        || sp_col.len() != nrec.saturating_mul(2) || mag_col.len() != nrec
        || esc_pm_flags.len() < fl_len || r_pm_ra.len() < fl_len || r_pm_dec.len() < fl_len
    {
        return Err("SLQ2 framing mismatch".into());
    }

    let (mut pra, mut pdec, mut ppra, mut ppdec, mut pesc) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut prev_ra = 0i64;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(hdr);

    for i in 0..nrec {
        let ra_b = if r_ra[i] == 0xFF {
            let v = rd_u64(esc, pesc).ok_or("SLQ2 esc ra")?; pesc += 8; v
        } else {
            let kra = prev_ra.wrapping_add(unzigzag_i64(get_varint(dk_ra, &mut pra)?));
            prev_ra = kra;
            unquant_f64(kra, i64::from(r_ra[i]) - 127, q_ra)
        };
        let dec_b = if r_dec[i] == 0xFF {
            let v = rd_u64(esc, pesc).ok_or("SLQ2 esc dec")?; pesc += 8; v
        } else {
            let kdec = unzigzag_i64(get_varint(k_dec, &mut pdec)?);
            unquant_f64(kdec, i64::from(r_dec[i]) - 127, q_dec)
        };
        let mag = if mag_col[i] == 0xFF {
            let s = esc.get(pesc..pesc + 2).ok_or("SLQ2 esc mag")?; pesc += 2;
            i16::from_le_bytes([s[0], s[1]])
        } else {
            (i16::from(mag_col[i]) - 100) * 10
        };
        let (bi, bt) = (i >> 3, i & 7);
        let (pmra_b, pmdec_b) = if ((esc_pm_flags[bi] >> bt) & 1) != 0 {
            let a = rd_u32(esc, pesc).ok_or("SLQ2 esc pmra")?;
            let b = rd_u32(esc, pesc + 4).ok_or("SLQ2 esc pmdec")?;
            pesc += 8;
            (a, b)
        } else {
            let kpra = unzigzag_i64(get_varint(k_pmra, &mut ppra)?);
            let kpdec = unzigzag_i64(get_varint(k_pmdec, &mut ppdec)?);
            let rpra = i64::from((r_pm_ra[bi] >> bt) & 1);
            let rpdec = i64::from((r_pm_dec[bi] >> bt) & 1);
            (unquant_f32(kpra, rpra, Q_PMRA), unquant_f32(kpdec, rpdec, Q_PMDEC))
        };
        out.extend_from_slice(&ra_b.to_le_bytes());
        out.extend_from_slice(&dec_b.to_le_bytes());
        out.push(sp_col[i * 2]);
        out.push(sp_col[i * 2 + 1]);
        out.extend_from_slice(&mag.to_le_bytes());
        out.extend_from_slice(&pmra_b.to_le_bytes());
        out.extend_from_slice(&pmdec_b.to_le_bytes());
    }
    if pesc != esc.len() || pra != dk_ra.len() || pdec != k_dec.len()
        || ppra != k_pmra.len() || ppdec != k_pmdec.len()
    {
        return Err("SLQ2 leftover stream bytes".into());
    }
    Ok(out)
}

