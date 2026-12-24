// Universal header inspector for GGUF v2/v3, Safetensors, and NumPy .npy containers.
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const MAX_SAFETENSORS_HDR: u64 = 64 * 1024 * 1024;
const MAX_GGUF_COUNT: u64 = 1_000_000;
const MAX_GGUF_STR: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerKind {
    Gguf(u32),
    Safetensors,
    Numpy,
}

impl ContainerKind {
    pub fn label(&self) -> String {
        match self {
            ContainerKind::Gguf(v) => format!("GGUF v{v}"),
            ContainerKind::Safetensors => "Safetensors".into(),
            ContainerKind::Numpy => "NumPy .npy".into(),
        }
    }
}

#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TensorDtype {
    F32, F16, BF16, F64, I8, U8, I16, U16, I32, U32, I64, U64,
    Q4_0, Q4_1, Q8_0, Q4_K, Q5_K, Q6_K, Mxfp4, Unknown,
}

impl TensorDtype {
    pub fn id(&self) -> u8 {
        match self {
            Self::F32 => 1, Self::F16 => 2, Self::BF16 => 3, Self::F64 => 4,
            Self::I8 => 5, Self::U8 => 6, Self::I16 => 7, Self::U16 => 8,
            Self::I32 => 9, Self::U32 => 10, Self::I64 => 11, Self::U64 => 12,
            Self::Q4_0 => 13, Self::Q4_1 => 14, Self::Q8_0 => 15, Self::Q4_K => 16,
            Self::Q5_K => 17, Self::Q6_K => 18, Self::Mxfp4 => 19, Self::Unknown => 20,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        Some(match id {
            1 => Self::F32, 2 => Self::F16, 3 => Self::BF16, 4 => Self::F64,
            5 => Self::I8, 6 => Self::U8, 7 => Self::I16, 8 => Self::U16,
            9 => Self::I32, 10 => Self::U32, 11 => Self::I64, 12 => Self::U64,
            13 => Self::Q4_0, 14 => Self::Q4_1, 15 => Self::Q8_0, 16 => Self::Q4_K,
            17 => Self::Q5_K, 18 => Self::Q6_K, 19 => Self::Mxfp4, 20 => Self::Unknown,
            _ => return None,
        })
    }

    pub fn block_stride(&self) -> usize {
        match self {
            Self::F32 | Self::I32 | Self::U32 => 4,
            Self::F16 | Self::BF16 | Self::I16 | Self::U16 => 2,
            Self::F64 | Self::I64 | Self::U64 => 8,
            Self::I8 | Self::U8 | Self::Unknown => 1,
            Self::Q4_0 => 18, Self::Q4_1 => 20, Self::Q8_0 => 34,
            Self::Q4_K => 144, Self::Q5_K => 176, Self::Q6_K => 210, Self::Mxfp4 => 17,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::F32 => "F32", Self::F16 => "F16", Self::BF16 => "BF16", Self::F64 => "F64",
            Self::I8 => "I8", Self::U8 => "U8", Self::I16 => "I16", Self::U16 => "U16",
            Self::I32 => "I32", Self::U32 => "U32", Self::I64 => "I64", Self::U64 => "U64",
            Self::Q4_0 => "Q4_0", Self::Q4_1 => "Q4_1", Self::Q8_0 => "Q8_0", Self::Q4_K => "Q4_K",
            Self::Q5_K => "Q5_K", Self::Q6_K => "Q6_K", Self::Mxfp4 => "MXFP4", Self::Unknown => "UNKNOWN",
        }
    }

    pub fn strategy_hint(&self) -> &'static str {
        match self {
            Self::BF16 => "rotl16(exp8) + STORE mantissa",
            Self::F16 => "split exp5 + bitpack(s,m10)",
            Self::F32 => "rotl32(exp8) + byte planes",
            Self::F64 | Self::I64 | Self::U64 => "8B shuffle + MDL zstd/STORE",
            Self::I32 | Self::U32 => "4B shuffle + MDL zstd/STORE",
            Self::I16 | Self::U16 => "2B shuffle + MDL zstd/STORE",
            Self::Q8_0 => "34B de-interleave (sc0,sc1,qs)",
            Self::Mxfp4 => "dE8M0+max7 split+STORE signs",
            Self::Q4_0 => "18B de-interleave (d,qs)",
            Self::Q4_1 => "20B de-interleave (d,m,qs)",
            Self::Q4_K => "144B de-interleave (d,dm,sc,qs)",
            Self::Q5_K => "176B de-interleave (d,dm,sc,qh,qs)",
            Self::Q6_K => "210B de-interleave (ql,qh,sc,d)",
            Self::I8 | Self::U8 | Self::Unknown => "entropy STORE / zstd fallback",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TensorSpan {
    pub name: String,
    pub dtype: TensorDtype,
    pub abs_start: u64,
    pub byte_len: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TensorRegion {
    pub dtype: Option<TensorDtype>,
    pub byte_len: u64,
}

#[derive(Debug, Clone)]
pub struct TensorLayout {
    pub container: ContainerKind,
    pub file_size: u64,
    pub arch_hint: Option<String>,
    pub spans: Vec<TensorSpan>,
}

impl TensorLayout {
    /// Partitions [0, file_size) into contiguous gap and tensor regions.
    pub fn regions(&self) -> Vec<TensorRegion> {
        let mut out = Vec::new();
        let mut cur = 0u64;
        for sp in &self.spans {
            if sp.abs_start > cur {
                out.push(TensorRegion { dtype: None, byte_len: sp.abs_start - cur });
            }
            if sp.byte_len > 0 {
                out.push(TensorRegion { dtype: Some(sp.dtype), byte_len: sp.byte_len });
            }
            cur = sp.abs_start.saturating_add(sp.byte_len);
        }
        if cur < self.file_size {
            out.push(TensorRegion { dtype: None, byte_len: self.file_size - cur });
        }
        out
    }

    pub fn dtype_summary(&self) -> Vec<(TensorDtype, usize, u64)> {
        let mut map: BTreeMap<TensorDtype, (usize, u64)> = BTreeMap::new();
        for sp in &self.spans {
            let e = map.entry(sp.dtype).or_insert((0, 0));
            e.0 += 1;
            e.1 += sp.byte_len;
        }
        let mut v: Vec<(TensorDtype, usize, u64)> = map.into_iter().map(|(d, (c, b))| (d, c, b)).collect();
        v.sort_by(|a, b| b.2.cmp(&a.2));
        v
    }
}

pub fn inspect_file(path: &Path) -> Option<TensorLayout> {
    let mut file = File::open(path).ok()?;
    let file_size = file.metadata().ok()?.len();
    if file_size < 16 {
        return None;
    }
    let mut head = [0u8; 16];
    file.read_exact(&mut head).ok()?;
    if &head[0..4] == b"GGUF" {
        parse_gguf(file, file_size)
    } else if &head[0..6] == b"\x93NUMPY" {
        parse_npy(file, file_size, &head)
    } else {
        let hdr_len = u64::from_le_bytes(head[0..8].try_into().ok()?);
        if (16..=MAX_SAFETENSORS_HDR).contains(&hdr_len) && 8 + hdr_len <= file_size {
            crate::tensor_safetensors::parse_safetensors(file, file_size, hdr_len)
        } else {
            None
        }
    }
}

fn ggml_type_info(t: u32) -> (TensorDtype, Option<(u64, u64)>) {
    match t {
        0 => (TensorDtype::F32, Some((1, 4))),
        1 => (TensorDtype::F16, Some((1, 2))),
        2 => (TensorDtype::Q4_0, Some((32, 18))),
        3 => (TensorDtype::Q4_1, Some((32, 20))),
        6 => (TensorDtype::Unknown, Some((32, 22))),
        7 => (TensorDtype::Unknown, Some((32, 24))),
        8 => (TensorDtype::Q8_0, Some((32, 34))),
        9 => (TensorDtype::Unknown, Some((32, 36))),
        10 => (TensorDtype::Unknown, Some((256, 84))),
        11 => (TensorDtype::Unknown, Some((256, 110))),
        12 => (TensorDtype::Q4_K, Some((256, 144))),
        13 => (TensorDtype::Q5_K, Some((256, 176))),
        14 => (TensorDtype::Q6_K, Some((256, 210))),
        15 => (TensorDtype::Unknown, Some((256, 292))),
        24 => (TensorDtype::I8, Some((1, 1))),
        25 => (TensorDtype::I16, Some((1, 2))),
        26 => (TensorDtype::I32, Some((1, 4))),
        27 => (TensorDtype::I64, Some((1, 8))),
        28 => (TensorDtype::F64, Some((1, 8))),
        30 => (TensorDtype::BF16, Some((1, 2))),
        39 => (TensorDtype::Mxfp4, Some((32, 17))),
        _ => (TensorDtype::Unknown, None),
    }
}

fn read_u32<R: Read>(r: &mut R) -> Option<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b))
}

fn read_u64<R: Read>(r: &mut R) -> Option<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).ok()?;
    Some(u64::from_le_bytes(b))
}

fn read_gguf_str<R: Read + Seek>(r: &mut R) -> Option<String> {
    let len = read_u64(r)?;
    if len > MAX_GGUF_STR {
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn skip_gguf_bytes<R: Seek>(r: &mut R, n: u64) -> Option<()> {
    r.seek(SeekFrom::Current(i64::try_from(n).ok()?)).ok()?;
    Some(())
}

fn skip_gguf_val<R: Read + Seek>(r: &mut R, vtype: u32, depth: usize) -> Option<()> {
    if depth > 8 {
        return None;
    }
    match vtype {
        0 | 1 | 7 => skip_gguf_bytes(r, 1),
        2 | 3 => skip_gguf_bytes(r, 2),
        4 | 5 | 6 => skip_gguf_bytes(r, 4),
        10 | 11 | 12 => skip_gguf_bytes(r, 8),
        8 => {
            let len = read_u64(r)?;
            if len > MAX_GGUF_STR { return None; }
            skip_gguf_bytes(r, len)
        }
        9 => {
            let et = read_u32(r)?;
            let cnt = read_u64(r)?;
            if cnt > 100_000_000 { return None; }
            match et {
                0 | 1 | 7 => skip_gguf_bytes(r, cnt),
                2 | 3 => skip_gguf_bytes(r, cnt.checked_mul(2)?),
                4 | 5 | 6 => skip_gguf_bytes(r, cnt.checked_mul(4)?),
                10 | 11 | 12 => skip_gguf_bytes(r, cnt.checked_mul(8)?),
                _ => {
                    for _ in 0..cnt { skip_gguf_val(r, et, depth + 1)?; }
                    Some(())
                }
            }
        }
        _ => None,
    }
}

fn parse_gguf(mut file: File, file_size: u64) -> Option<TensorLayout> {
    file.seek(SeekFrom::Start(4)).ok()?;
    let mut r = BufReader::with_capacity(64 * 1024, file);
    let version = read_u32(&mut r)?;
    if version != 2 && version != 3 { return None; }
    let tensor_count = read_u64(&mut r)?;
    let kv_count = read_u64(&mut r)?;
    if tensor_count > MAX_GGUF_COUNT || kv_count > MAX_GGUF_COUNT { return None; }

    let mut alignment: u64 = 32;
    let mut arch_hint: Option<String> = None;
    for _ in 0..kv_count {
        let key = read_gguf_str(&mut r)?;
        let vt = read_u32(&mut r)?;
        if key == "general.alignment" && vt == 4 {
            let a = read_u32(&mut r)? as u64;
            if a >= 1 && a.is_power_of_two() { alignment = a; }
        } else if key == "general.alignment" && vt == 10 {
            let a = read_u64(&mut r)?;
            if a >= 1 && a.is_power_of_two() { alignment = a; }
        } else if key == "general.architecture" && vt == 8 {
            arch_hint = read_gguf_str(&mut r);
        } else {
            skip_gguf_val(&mut r, vt, 0)?;
        }
    }

    struct RawTensor { name: String, dtype: TensorDtype, elems: u64, geom: Option<(u64, u64)>, rel_off: u64 }
    let mut raw = Vec::with_capacity(tensor_count as usize);
    for _ in 0..tensor_count {
        let name = read_gguf_str(&mut r)?;
        let ndims = read_u32(&mut r)?;
        if ndims > 16 { return None; }
        let mut elems = 1u64;
        for _ in 0..ndims {
            elems = elems.checked_mul(read_u64(&mut r)?)?;
        }
        let gtype = read_u32(&mut r)?;
        let rel_off = read_u64(&mut r)?;
        let (dtype, geom) = ggml_type_info(gtype);
        raw.push(RawTensor { name, dtype, elems, geom, rel_off });
    }

    let pos = r.stream_position().ok()?;
    let data_start = (pos + alignment - 1) & !(alignment - 1);
    if data_start > file_size { return None; }
    raw.sort_by_key(|t| t.rel_off);

    let mut spans = Vec::with_capacity(raw.len());
    for i in 0..raw.len() {
        let abs_start = data_start.checked_add(raw[i].rel_off)?;
        if abs_start > file_size { return None; }
        let next_start = if i + 1 < raw.len() {
            data_start.checked_add(raw[i + 1].rel_off)?
        } else {
            file_size
        };
        if next_start < abs_start || next_start > file_size { return None; }
        let byte_len = match raw[i].geom {
            Some((be, bb)) if raw[i].elems % be == 0 => {
                let exact = (raw[i].elems / be).checked_mul(bb)?;
                exact.min(next_start - abs_start)
            }
            _ => next_start - abs_start,
        };
        spans.push(TensorSpan { name: raw[i].name.clone(), dtype: raw[i].dtype, abs_start, byte_len });
    }
    Some(TensorLayout { container: ContainerKind::Gguf(version), file_size, arch_hint, spans })
}

fn parse_npy(mut file: File, file_size: u64, head: &[u8; 16]) -> Option<TensorLayout> {
    let major = head[6];
    let (hdr_off, hdr_len) = match major {
        1 => (10u64, u16::from_le_bytes(head[8..10].try_into().ok()?) as u64),
        2 | 3 => (12u64, u32::from_le_bytes(head[8..12].try_into().ok()?) as u64),
        _ => return None,
    };
    let data_start = hdr_off.checked_add(hdr_len)?;
    if hdr_len > 1024 * 1024 || data_start > file_size { return None; }
    file.seek(SeekFrom::Start(hdr_off)).ok()?;
    let mut buf = vec![0u8; hdr_len as usize];
    file.read_exact(&mut buf).ok()?;
    let text = std::str::from_utf8(&buf).ok()?;
    let dtype = extract_npy_descr(text).map(|d| match d {
        "<f2" => TensorDtype::F16, "<f4" => TensorDtype::F32, "<f8" => TensorDtype::F64,
        "<i1" | "|i1" => TensorDtype::I8, "<u1" | "|u1" => TensorDtype::U8,
        "<i2" => TensorDtype::I16, "<u2" => TensorDtype::U16,
        "<i4" => TensorDtype::I32, "<u4" => TensorDtype::U32,
        "<i8" => TensorDtype::I64, "<u8" => TensorDtype::U64,
        _ => TensorDtype::Unknown,
    }).unwrap_or(TensorDtype::Unknown);
    let span = TensorSpan { name: "array".into(), dtype, abs_start: data_start, byte_len: file_size - data_start };
    Some(TensorLayout { container: ContainerKind::Numpy, file_size, arch_hint: None, spans: vec![span] })
}

fn extract_npy_descr(text: &str) -> Option<&str> {
    let idx = text.find("'descr'").or_else(|| text.find("\"descr\""))?;
    let after_colon = text[idx..].find(':')? + idx + 1;
    let rest = text[after_colon..].trim_start();
    let quote = rest.bytes().next()?;
    if quote != b'\'' && quote != b'"' { return None; }
    let inner = &rest[1..];
    let end = inner.find(quote as char)?;
    Some(&inner[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("tipiti-tp-{name}-{ns}"));
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn push_gs(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u64).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    #[test]
    fn test_gguf_v3_and_unknown_dtype() {
        let mut b = Vec::new();
        b.extend_from_slice(b"GGUF");
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&3u64.to_le_bytes());
        b.extend_from_slice(&2u64.to_le_bytes());
        push_gs(&mut b, "general.architecture"); b.extend_from_slice(&8u32.to_le_bytes()); push_gs(&mut b, "demo");
        push_gs(&mut b, "general.alignment"); b.extend_from_slice(&4u32.to_le_bytes()); b.extend_from_slice(&32u32.to_le_bytes());
        // t0: BF16 32 elems = 64B @0, t1: Q8_0 32 elems = 34B @64, t2: unknown 99 @128
        push_gs(&mut b, "t0"); b.extend_from_slice(&1u32.to_le_bytes()); b.extend_from_slice(&32u64.to_le_bytes());
        b.extend_from_slice(&30u32.to_le_bytes()); b.extend_from_slice(&0u64.to_le_bytes());
        push_gs(&mut b, "t1"); b.extend_from_slice(&1u32.to_le_bytes()); b.extend_from_slice(&32u64.to_le_bytes());
        b.extend_from_slice(&8u32.to_le_bytes()); b.extend_from_slice(&64u64.to_le_bytes());
        push_gs(&mut b, "t2"); b.extend_from_slice(&1u32.to_le_bytes()); b.extend_from_slice(&16u64.to_le_bytes());
        b.extend_from_slice(&99u32.to_le_bytes()); b.extend_from_slice(&128u64.to_le_bytes());
        while b.len() % 32 != 0 { b.push(0); }
        b.resize(b.len() + 192, 0);
        let p = tmp("gguf", &b);
        let lay = inspect_file(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(lay.container, ContainerKind::Gguf(3));
        assert_eq!(lay.arch_hint.as_deref(), Some("demo"));
        assert_eq!(lay.spans[0].dtype, TensorDtype::BF16);
        assert_eq!(lay.spans[1].dtype, TensorDtype::Q8_0);
        assert_eq!(lay.spans[2].dtype, TensorDtype::Unknown);
        assert_eq!(lay.regions().iter().map(|r| r.byte_len).sum::<u64>(), lay.file_size);
    }

    #[test]
    fn test_safetensors_and_npy_and_malformed() {
        let hdr = br#"{"__metadata__":{"quant_type":"nvfp4"},"a":{"dtype":"BF16","shape":[8],"data_offsets":[0,16]},"b":{"dtype":"U32","shape":[4],"data_offsets":[16,32]}}"#;
        let mut st = Vec::new();
        st.extend_from_slice(&(hdr.len() as u64).to_le_bytes());
        st.extend_from_slice(hdr);
        st.resize(st.len() + 32, 1);
        let p = tmp("st", &st);
        let lay = inspect_file(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(lay.container, ContainerKind::Safetensors);
        assert_eq!(lay.arch_hint.as_deref(), Some("nvfp4"));
        assert_eq!(lay.spans.len(), 2);
        assert_eq!(lay.regions().iter().map(|r| r.byte_len).sum::<u64>(), lay.file_size);

        let nh = b"{'descr': '<f4', 'fortran_order': False, 'shape': (8,), }      \n";
        let mut npy = vec![0x93, b'N', b'U', b'M', b'P', b'Y', 1, 0];
        npy.extend_from_slice(&(nh.len() as u16).to_le_bytes());
        npy.extend_from_slice(nh);
        npy.resize(npy.len() + 32, 2);
        let pn = tmp("npy", &npy);
        let ln = inspect_file(&pn).unwrap();
        let _ = std::fs::remove_file(&pn);
        assert_eq!(ln.container, ContainerKind::Numpy);
        assert_eq!(ln.spans[0].dtype, TensorDtype::F32);
        assert_eq!(ln.regions().iter().map(|r| r.byte_len).sum::<u64>(), ln.file_size);

        let pb = tmp("bad", b"not a tensor container at all 123456");
        assert!(inspect_file(&pb).is_none());
        let _ = std::fs::remove_file(&pb);
    }
}
