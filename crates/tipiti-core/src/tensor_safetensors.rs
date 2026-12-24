// Zero-dependency Safetensors JSON header parser returning validated tensor spans.
use crate::tensor_parse::{ContainerKind, TensorDtype, TensorLayout, TensorSpan};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

struct Json<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Json<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\r' | b'\n') {
            self.i += 1;
        }
    }
    fn expect(&mut self, b: u8) -> Option<()> {
        self.ws();
        if self.s.get(self.i) == Some(&b) {
            self.i += 1;
            Some(())
        } else {
            None
        }
    }
    fn str_val(&mut self) -> Option<String> {
        self.expect(b'"')?;
        let mut out = Vec::new();
        while self.i < self.s.len() {
            let b = self.s[self.i];
            self.i += 1;
            if b == b'"' {
                return String::from_utf8(out).ok();
            }
            if b == b'\\' {
                let esc = *self.s.get(self.i)?;
                self.i += 1;
                match esc {
                    b'"' | b'\\' | b'/' => out.push(esc),
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'u' => {
                        let hex = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
                        self.i += 4;
                        if let Some(ch) = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                    }
                    _ => out.push(esc),
                }
            } else {
                out.push(b);
            }
        }
        None
    }
    fn u64_val(&mut self) -> Option<u64> {
        self.ws();
        let start = self.i;
        while self.i < self.s.len() && self.s[self.i].is_ascii_digit() {
            self.i += 1;
        }
        if self.i == start {
            return None;
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()
    }
    fn skip(&mut self, depth: usize) -> Option<()> {
        if depth > 32 {
            return None;
        }
        self.ws();
        match *self.s.get(self.i)? {
            b'"' => {
                self.str_val()?;
            }
            b'{' => {
                self.i += 1;
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Some(());
                }
                loop {
                    self.str_val()?;
                    self.expect(b':')?;
                    self.skip(depth + 1)?;
                    self.ws();
                    match *self.s.get(self.i)? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                self.i += 1;
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Some(());
                }
                loop {
                    self.skip(depth + 1)?;
                    self.ws();
                    match *self.s.get(self.i)? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
            }
            _ => {
                while self.i < self.s.len()
                    && !matches!(self.s[self.i], b',' | b']' | b'}' | b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
        }
        Some(())
    }
}

fn map_dtype(s: &str) -> TensorDtype {
    match s {
        "BF16" => TensorDtype::BF16,
        "F16" => TensorDtype::F16,
        "F32" => TensorDtype::F32,
        "F64" => TensorDtype::F64,
        "I8" => TensorDtype::I8,
        "U8" | "F8_E4M3" | "F8_E5M2" | "BOOL" => TensorDtype::U8,
        "I16" => TensorDtype::I16,
        "U16" => TensorDtype::U16,
        "I32" => TensorDtype::I32,
        "U32" => TensorDtype::U32,
        "I64" => TensorDtype::I64,
        "U64" => TensorDtype::U64,
        _ => TensorDtype::Unknown,
    }
}

/// Parses a Safetensors file header starting at byte 8 (works on extensionless blobs).
pub fn parse_safetensors(mut file: File, file_size: u64, hdr_len: u64) -> Option<TensorLayout> {
    file.seek(SeekFrom::Start(8)).ok()?;
    let mut buf = vec![0u8; hdr_len as usize];
    file.read_exact(&mut buf).ok()?;
    let mut j = Json { s: &buf, i: 0 };
    j.expect(b'{')?;
    let data_base = 8 + hdr_len;
    let mut arch_hint: Option<String> = None;
    let mut spans = Vec::new();
    j.ws();
    if j.s.get(j.i) == Some(&b'}') {
        return None;
    }
    loop {
        let name = j.str_val()?;
        j.expect(b':')?;
        if name == "__metadata__" {
            j.expect(b'{')?;
            j.ws();
            if j.s.get(j.i) != Some(&b'}') {
                loop {
                    let mk = j.str_val()?;
                    j.expect(b':')?;
                    if (mk == "quant_type" || mk == "format") && arch_hint.is_none() {
                        j.ws();
                        if j.s.get(j.i) == Some(&b'"') {
                            arch_hint = j.str_val();
                        } else {
                            j.skip(0)?;
                        }
                    } else {
                        j.skip(0)?;
                    }
                    j.ws();
                    match *j.s.get(j.i)? {
                        b',' => j.i += 1,
                        b'}' => {
                            j.i += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
            } else {
                j.i += 1;
            }
        } else {
            j.expect(b'{')?;
            let mut dtype: Option<TensorDtype> = None;
            let mut offsets: Option<(u64, u64)> = None;
            j.ws();
            if j.s.get(j.i) != Some(&b'}') {
                loop {
                    let fk = j.str_val()?;
                    j.expect(b':')?;
                    match fk.as_str() {
                        "dtype" => dtype = Some(map_dtype(&j.str_val()?)),
                        "data_offsets" => {
                            j.expect(b'[')?;
                            let o0 = j.u64_val()?;
                            j.expect(b',')?;
                            let o1 = j.u64_val()?;
                            j.expect(b']')?;
                            offsets = Some((o0, o1));
                        }
                        _ => j.skip(0)?,
                    }
                    j.ws();
                    match *j.s.get(j.i)? {
                        b',' => j.i += 1,
                        b'}' => {
                            j.i += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
            } else {
                j.i += 1;
            }
            let (dt, (o0, o1)) = (dtype?, offsets?);
            if o1 < o0 {
                return None;
            }
            let abs_start = data_base.checked_add(o0)?;
            let abs_end = data_base.checked_add(o1)?;
            if abs_end > file_size {
                return None;
            }
            spans.push(TensorSpan { name, dtype: dt, abs_start, byte_len: o1 - o0 });
        }
        j.ws();
        match *j.s.get(j.i)? {
            b',' => j.i += 1,
            b'}' => break,
            _ => return None,
        }
    }
    if spans.is_empty() {
        return None;
    }
    spans.sort_by_key(|s| s.abs_start);
    for w in spans.windows(2) {
        if w[0].abs_start + w[0].byte_len > w[1].abs_start {
            return None;
        }
    }
    Some(TensorLayout { container: ContainerKind::Safetensors, file_size, arch_hint, spans })
}
