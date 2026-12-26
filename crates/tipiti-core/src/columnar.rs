// General lossless ONTOLOGY_COLUMNAR codec for compact flat NDJSON records.
// Falls back cleanly to None when input does not match the uniform schema.
use std::collections::HashMap;

const COL_MAGIC: &[u8; 4] = b"TCOL";
const KIND_INT: u8 = 1;
const KIND_ENUM: u8 = 2;
const KIND_STR: u8 = 3;

#[inline]
fn zigzag_enc(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

#[inline]
fn zigzag_dec(z: u64) -> i64 {
    ((z >> 1) as i64) ^ -((z & 1) as i64)
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(((v as u8) & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn get_varint(data: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut v = 0u64;
    let mut shift = 0u32;
    loop {
        let b = *data.get(*pos).ok_or("truncated or invalid varint in columnar stream")?;
        *pos += 1;
        if shift >= 64 || (shift == 63 && b > 1) {
            return Err("truncated or invalid varint in columnar stream".into());
        }
        v |= u64::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 {
            return Ok(v);
        }
        shift += 7;
    }
}

fn is_canonical_i64(s: &str) -> bool {
    if s == "0" {
        return true;
    }
    let digits = s.strip_prefix('-').unwrap_or(s).as_bytes();
    matches!(digits.first(), Some(b'1'..=b'9'))
        && digits.iter().all(u8::is_ascii_digit)
        && s.parse::<i64>().is_ok()
}

fn parse_flat_json(line: &str) -> Option<Vec<(&str, &str, bool)>> {
    let s = line.strip_prefix('{')?.strip_suffix('}')?;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut fields = Vec::new();
    while i < bytes.len() {
        if bytes[i] != b'"' {
            return None;
        }
        i += 1;
        let ks = i;
        while i < bytes.len() && bytes[i] != b'"' {
            if bytes[i] == b'\\' {
                return None;
            }
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let key = &s[ks..i];
        i += 1;
        if i >= bytes.len() || bytes[i] != b':' {
            return None;
        }
        i += 1;
        if i < bytes.len() && bytes[i] == b'"' {
            i += 1;
            let vs = i;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' {
                    return None;
                }
                i += 1;
            }
            if i >= bytes.len() {
                return None;
            }
            let val = &s[vs..i];
            i += 1;
            fields.push((key, val, true));
        } else {
            let vs = i;
            while i < bytes.len() && bytes[i] != b',' {
                i += 1;
            }
            let val = &s[vs..i];
            if val.is_empty() || !is_canonical_i64(val) {
                return None;
            }
            fields.push((key, val, false));
        }
        if i < bytes.len() {
            if bytes[i] != b',' {
                return None;
            }
            i += 1;
            if i >= bytes.len() {
                return None;
            }
        }
    }
    if fields.is_empty() { None } else { Some(fields) }
}

/// Encodes uniform flat compact NDJSON into schema + typed column streams.
pub fn encode_ndjson(raw: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(raw).ok()?;
    let has_trailing_nl = text.ends_with('\n');
    let body = if has_trailing_nl { &text[..text.len() - 1] } else { text };
    let lines: Vec<&str> = body.split('\n').collect();
    if lines.len() < 4 {
        return None;
    }

    let first = parse_flat_json(lines[0])?;
    let ncols = first.len();
    let keys: Vec<&str> = first.iter().map(|f| f.0).collect();
    let is_str: Vec<bool> = first.iter().map(|f| f.2).collect();

    let mut rows: Vec<Vec<&str>> = Vec::with_capacity(lines.len());
    for ln in &lines {
        let parsed = parse_flat_json(ln)?;
        if parsed.len() != ncols {
            return None;
        }
        let mut row = Vec::with_capacity(ncols);
        for (c, (k, v, st)) in parsed.into_iter().enumerate() {
            if k != keys[c] || st != is_str[c] {
                return None;
            }
            row.push(v);
        }
        rows.push(row);
    }

    let nrows = rows.len();
    let mut out = Vec::with_capacity(raw.len() / 2);
    out.extend_from_slice(COL_MAGIC);
    out.push(if has_trailing_nl { 1 } else { 0 });
    put_varint(&mut out, nrows as u64);
    put_varint(&mut out, ncols as u64);
    for &k in &keys {
        put_varint(&mut out, k.len() as u64);
        out.extend_from_slice(k.as_bytes());
    }

    let mut col_blobs: Vec<(u8, Vec<u8>)> = Vec::with_capacity(ncols);
    for c in 0..ncols {
        if !is_str[c] {
            // Integer column: delta-of-delta ZigZag varint.
            let mut blob = Vec::new();
            let mut prev = 0i64;
            let mut prev_d = 0i64;
            for (r, row) in rows.iter().enumerate() {
                let v: i64 = row[c].parse().ok()?;
                let d = v.wrapping_sub(prev);
                let dod = if r == 0 { d } else { d.wrapping_sub(prev_d) };
                put_varint(&mut blob, zigzag_enc(dod));
                prev = v;
                prev_d = d;
            }
            col_blobs.push((KIND_INT, blob));
        } else {
            // String column: dictionary enum when cardinality <= 255 and < nrows/2.
            let mut dict_map: HashMap<&str, u8> = HashMap::new();
            let mut dict_list: Vec<&str> = Vec::new();
            let mut use_enum = true;
            for row in &rows {
                let v = row[c];
                if !dict_map.contains_key(v) {
                    if dict_list.len() >= 255 {
                        use_enum = false;
                        break;
                    }
                    dict_map.insert(v, dict_list.len() as u8);
                    dict_list.push(v);
                }
            }
            if use_enum && dict_list.len() * 2 <= nrows {
                let mut blob = Vec::new();
                put_varint(&mut blob, dict_list.len() as u64);
                for &s in &dict_list {
                    put_varint(&mut blob, s.len() as u64);
                    blob.extend_from_slice(s.as_bytes());
                }
                for row in &rows {
                    blob.push(*dict_map.get(row[c])?);
                }
                col_blobs.push((KIND_ENUM, blob));
            } else {
                // High-cardinality string column: length stream + contiguous value stream.
                let mut lens = Vec::with_capacity(nrows);
                let mut vals = Vec::new();
                for row in &rows {
                    let b = row[c].as_bytes();
                    put_varint(&mut lens, b.len() as u64);
                    vals.extend_from_slice(b);
                }
                let mut blob = Vec::with_capacity(lens.len() + vals.len() + 8);
                put_varint(&mut blob, lens.len() as u64);
                blob.extend_from_slice(&lens);
                blob.extend_from_slice(&vals);
                col_blobs.push((KIND_STR, blob));
            }
        }
    }

    for (kind, blob) in col_blobs {
        out.push(kind);
        put_varint(&mut out, blob.len() as u64);
        out.extend_from_slice(&blob);
    }
    Some(out)
}

/// Decodes an ONTOLOGY_COLUMNAR payload back to exact original NDJSON bytes.
pub fn decode_ndjson(data: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if expected_raw_len > crate::zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES {
        return Err("columnar expected size exceeds limit".into());
    }
    if data.len() < 8 || data.get(0..4) != Some(COL_MAGIC) {
        return Err("invalid columnar magic".into());
    }
    let has_nl = data.get(4).copied().unwrap_or(0) != 0;
    let mut pos = 5usize;
    let nrows = usize::try_from(get_varint(data, &mut pos)?).map_err(|_| "nrows overflow")?;
    let ncols = usize::try_from(get_varint(data, &mut pos)?).map_err(|_| "ncols overflow")?;
    if nrows > expected_raw_len || ncols > expected_raw_len {
        return Err("columnar dimensions exceed output size".into());
    }
    let mut keys = Vec::with_capacity(ncols.min(4096));
    for _ in 0..ncols {
        let klen = usize::try_from(get_varint(data, &mut pos)?).map_err(|_| "klen overflow")?;
        let kend = pos.checked_add(klen).ok_or("columnar key overflow")?;
        let kbytes = data.get(pos..kend).ok_or("truncated columnar key")?;
        keys.push(std::str::from_utf8(kbytes).map_err(|e| e.to_string())?);
        pos = kend;
    }

    let mut cols: Vec<(bool, Vec<String>)> = Vec::with_capacity(ncols.min(4096));
    for _ in 0..ncols {
        let kind = *data.get(pos).ok_or("truncated columnar kind")?;
        pos += 1;
        let blen = usize::try_from(get_varint(data, &mut pos)?).map_err(|_| "blen overflow")?;
        let bend = pos.checked_add(blen).ok_or("columnar blob overflow")?;
        let blob = data.get(pos..bend).ok_or("truncated columnar blob")?;
        pos = bend;
        let mut bp = 0usize;

        match kind {
            KIND_INT => {
                let mut vals = Vec::with_capacity(nrows.min(4096));
                let mut prev = 0i64;
                let mut prev_d = 0i64;
                for r in 0..nrows {
                    let dod = zigzag_dec(get_varint(blob, &mut bp)?);
                    let d = if r == 0 { dod } else { prev_d.wrapping_add(dod) };
                    let v = prev.wrapping_add(d);
                    prev = v;
                    prev_d = d;
                    vals.push(v.to_string());
                }
                if bp != blob.len() { return Err("trailing bytes in columnar int blob".into()); }
                cols.push((false, vals));
            }
            KIND_ENUM => {
                let dlen = usize::try_from(get_varint(blob, &mut bp)?).map_err(|_| "dlen overflow")?;
                if dlen > 256 { return Err("columnar enum dict exceeds limit".into()); }
                let mut dict = Vec::with_capacity(dlen);
                for _ in 0..dlen {
                    let sl = usize::try_from(get_varint(blob, &mut bp)?).map_err(|_| "enum len overflow")?;
                    let send = bp.checked_add(sl).ok_or("enum string overflow")?;
                    let sbytes = blob.get(bp..send).ok_or("truncated enum string")?;
                    dict.push(std::str::from_utf8(sbytes).map_err(|e| e.to_string())?);
                    bp = send;
                }
                let iend = bp.checked_add(nrows).ok_or("enum indices overflow")?;
                let idxs = blob.get(bp..iend).ok_or("truncated enum indices")?;
                bp = iend;
                if bp != blob.len() { return Err("trailing bytes in columnar enum blob".into()); }
                let mut vals = Vec::with_capacity(nrows.min(4096));
                for &idx_b in idxs {
                    let s = dict.get(idx_b as usize).ok_or("enum index out of bounds")?;
                    vals.push((*s).to_string());
                }
                cols.push((true, vals));
            }
            KIND_STR => {
                let llen = usize::try_from(get_varint(blob, &mut bp)?).map_err(|_| "llen overflow")?;
                let lend = bp.checked_add(llen).ok_or("string length stream overflow")?;
                let lens_buf = blob.get(bp..lend).ok_or("truncated string length stream")?;
                bp = lend;
                let mut lp = 0usize;
                let mut vals = Vec::with_capacity(nrows.min(4096));
                for _ in 0..nrows {
                    let sl = usize::try_from(get_varint(lens_buf, &mut lp)?).map_err(|_| "str len overflow")?;
                    let send = bp.checked_add(sl).ok_or("string payload overflow")?;
                    let sbytes = blob.get(bp..send).ok_or("truncated string payload")?;
                    vals.push(std::str::from_utf8(sbytes).map_err(|e| e.to_string())?.to_string());
                    bp = send;
                }
                if lp != lens_buf.len() || bp != blob.len() {
                    return Err("trailing bytes in columnar str blob".into());
                }
                cols.push((true, vals));
            }
            _ => return Err(format!("unknown columnar kind {kind}")),
        }
    }
    if pos != data.len() {
        return Err("trailing bytes in columnar payload".into());
    }

    let mut out = Vec::with_capacity(expected_raw_len.min(65_536));
    let push = |buf: &mut Vec<u8>, bytes: &[u8]| -> Result<(), String> {
        if buf.len().checked_add(bytes.len()).is_none_or(|n| n > expected_raw_len) {
            return Err("columnar decoded output exceeds expected size".into());
        }
        buf.extend_from_slice(bytes);
        Ok(())
    };
    for r in 0..nrows {
        if r > 0 { push(&mut out, b"\n")?; }
        push(&mut out, b"{")?;
        for (c, key) in keys.iter().enumerate() {
            if c > 0 { push(&mut out, b",")?; }
            push(&mut out, b"\"")?;
            push(&mut out, key.as_bytes())?;
            push(&mut out, b"\":")?;
            let (is_s, ref vals) = *cols.get(c).ok_or("missing column")?;
            let val = vals.get(r).ok_or("missing cell")?;
            if is_s {
                push(&mut out, b"\"")?;
                push(&mut out, val.as_bytes())?;
                push(&mut out, b"\"")?;
            } else {
                push(&mut out, val.as_bytes())?;
            }
        }
        push(&mut out, b"}")?;
    }
    if has_nl { push(&mut out, b"\n")?; }
    if out.len() != expected_raw_len {
        return Err(format!("columnar length mismatch: {} != {expected_raw_len}", out.len()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_columnar_ndjson_roundtrip_and_shrink() {
        let mut s = String::new();
        let mut ts = 1_766_580_000_000_000_000i64;
        for i in 0..200 {
            ts += 10_000_000 + (i % 7) * 1000;
            let svc = ["api", "pack", "verify"][(i % 3) as usize];
            s.push_str(&format!(
                "{{\"ts\":{},\"svc\":\"{}\",\"status\":200,\"lat\":{},\"id\":\"tr-{:04}\"}}\n",
                ts, svc, 400 + (i * 13) % 500, i
            ));
        }
        let raw = s.as_bytes();
        let col = encode_ndjson(raw).expect("should encode flat ndjson");
        let dec = decode_ndjson(&col, raw.len()).expect("should decode");
        assert_eq!(dec, raw);
        let z_raw = crate::zstd_ffi::compress(raw, 3).unwrap();
        let z_col = crate::zstd_ffi::compress(&col, 3).unwrap();
        assert!(z_col.len() < z_raw.len(), "columnar+zstd should beat raw zstd");
    }
}
