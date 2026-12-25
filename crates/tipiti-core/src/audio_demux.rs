// Broad uncompressed audio header probing: WAV (8/16/24/32i/32f), RF64, AIFF, AIFC, and CAF.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const MAX_CHANNELS: u16 = 8;
const PCM_SUBFORMAT_GUID: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
    0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];
const IEEE_FLOAT_GUID: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
    0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AudioContainer { Wav = 0, Rf64 = 1, Aiff = 2, Aifc = 3, Caf = 4 }

impl AudioContainer {
    pub fn label(&self) -> &'static str { ["WAV", "RF64", "AIFF", "AIFC", "CAF"][*self as usize] }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AudioSampleFmt {
    U8 = 0, I8 = 1, I16Le = 2, I16Be = 3, I24Le = 4, I24Be = 5,
    I32Le = 6, I32Be = 7, F32Le = 8, F32Be = 9,
}

impl AudioSampleFmt {
    pub fn id(self) -> u8 { self as u8 }
    pub fn from_id(id: u8) -> Option<Self> {
        Some(match id {
            0 => Self::U8, 1 => Self::I8, 2 => Self::I16Le, 3 => Self::I16Be, 4 => Self::I24Le,
            5 => Self::I24Be, 6 => Self::I32Le, 7 => Self::I32Be, 8 => Self::F32Le, 9 => Self::F32Be,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        ["u8", "i8", "i16le", "i16be", "i24le", "i24be", "i32le", "i32be", "f32le", "f32be"][self as usize]
    }
    pub fn bytes_per_sample(self) -> u8 {
        match self {
            Self::U8 | Self::I8 => 1,
            Self::I16Le | Self::I16Be => 2,
            Self::I24Le | Self::I24Be => 3,
            _ => 4,
        }
    }
    pub fn is_float(self) -> bool { matches!(self, Self::F32Le | Self::F32Be) }
    pub fn is_be(self) -> bool { matches!(self, Self::I16Be | Self::I24Be | Self::I32Be | Self::F32Be) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioTrackMeta {
    pub container: AudioContainer,
    pub sample_fmt: AudioSampleFmt,
    pub channels: u16,
    pub sample_rate: u32,
    pub data_offset: u64,
    pub data_len: u64,
}

#[inline] fn r_u16_le(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
#[inline] fn r_u32_le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[inline] fn r_u64_le(b: &[u8], o: usize) -> u64 { u64::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7]]) }
#[inline] fn r_u16_be(b: &[u8], o: usize) -> u16 { u16::from_be_bytes([b[o], b[o + 1]]) }
#[inline] fn r_u32_be(b: &[u8], o: usize) -> u32 { u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[inline] fn r_i64_be(b: &[u8], o: usize) -> i64 { i64::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7]]) }
#[inline] fn r_f64_be(b: &[u8], o: usize) -> f64 { f64::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7]]) }

fn parse_ext80_rate(b: &[u8]) -> Option<u32> {
    if b.len() < 10 { return None; }
    let exp = (i32::from(r_u16_be(b, 0) & 0x7FFF)) - 16383;
    let mant = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
    if mant == 0 || !(-32..=32).contains(&exp) { return None; }
    let sr = (mant as f64) * 2.0_f64.powi(exp - 63);
    if sr.is_finite() && (8000.0..=384000.0).contains(&sr) { Some(sr.round() as u32) } else { None }
}

fn parse_wav_fmt(body: &[u8]) -> Option<(AudioSampleFmt, u16, u32)> {
    if body.len() < 16 { return None; }
    let (afmt, ch, sr, ba, bits) = (r_u16_le(body, 0), r_u16_le(body, 2), r_u32_le(body, 4), r_u16_le(body, 12), r_u16_le(body, 14));
    let is_pcm = afmt == 1 || (afmt == 0xFFFE && body.len() >= 40 && body[24..40] == PCM_SUBFORMAT_GUID);
    let is_flt = afmt == 3 || (afmt == 0xFFFE && body.len() >= 40 && body[24..40] == IEEE_FLOAT_GUID);
    let fmt = if is_pcm {
        match bits { 8 => AudioSampleFmt::U8, 16 => AudioSampleFmt::I16Le, 24 => AudioSampleFmt::I24Le, 32 => AudioSampleFmt::I32Le, _ => return None }
    } else if is_flt && bits == 32 { AudioSampleFmt::F32Le } else { return None };
    if !(1..=MAX_CHANNELS).contains(&ch) || !(8000..=384000).contains(&sr) || usize::from(ba) != usize::from(ch) * usize::from(fmt.bytes_per_sample()) {
        return None;
    }
    Some((fmt, ch, sr))
}

fn parse_aiff_comm(body: &[u8], is_aifc: bool) -> Option<(AudioSampleFmt, u16, u32, u64)> {
    if body.len() < 18 { return None; }
    let (ch, frames, bits) = (r_u16_be(body, 0), u64::from(r_u32_be(body, 2)), r_u16_be(body, 6));
    let sr = parse_ext80_rate(&body[8..18])?;
    if !(1..=MAX_CHANNELS).contains(&ch) { return None; }
    let fmt = if is_aifc {
        if body.len() < 22 { return None; }
        match (&body[18..22], bits) {
            (b"NONE", 8) => AudioSampleFmt::I8, (b"NONE", 16) => AudioSampleFmt::I16Be,
            (b"NONE", 24) => AudioSampleFmt::I24Be, (b"NONE", 32) => AudioSampleFmt::I32Be,
            (b"sowt", 8) => AudioSampleFmt::I8, (b"sowt", 16) => AudioSampleFmt::I16Le,
            (b"sowt", 24) => AudioSampleFmt::I24Le, (b"sowt", 32) => AudioSampleFmt::I32Le,
            (b"fl32" | b"FL32", 32) => AudioSampleFmt::F32Be,
            _ => return None,
        }
    } else {
        match bits { 8 => AudioSampleFmt::I8, 16 => AudioSampleFmt::I16Be, 24 => AudioSampleFmt::I24Be, 32 => AudioSampleFmt::I32Be, _ => return None }
    };
    let data_len = frames.checked_mul(u64::from(ch))?.checked_mul(u64::from(fmt.bytes_per_sample()))?;
    Some((fmt, ch, sr, data_len))
}

fn parse_caf_desc(body: &[u8]) -> Option<(AudioSampleFmt, u16, u32)> {
    if body.len() < 32 { return None; }
    let sr_f = r_f64_be(body, 0);
    if !sr_f.is_finite() || !(8000.0..=384000.0).contains(&sr_f) || &body[8..12] != b"lpcm" { return None; }
    let (flags, bpp, fpp, ch, bits) = (r_u32_be(body, 12), r_u32_be(body, 16), r_u32_be(body, 20), r_u32_be(body, 24), r_u32_be(body, 28));
    if fpp != 1 || !(1..=u32::from(MAX_CHANNELS)).contains(&ch) { return None; }
    let (is_flt, is_le) = ((flags & 1) != 0, (flags & 2) != 0);
    let fmt = match (is_flt, is_le, bits) {
        (true, true, 32) => AudioSampleFmt::F32Le, (true, false, 32) => AudioSampleFmt::F32Be,
        (false, _, 8) => AudioSampleFmt::I8,
        (false, true, 16) => AudioSampleFmt::I16Le, (false, false, 16) => AudioSampleFmt::I16Be,
        (false, true, 24) => AudioSampleFmt::I24Le, (false, false, 24) => AudioSampleFmt::I24Be,
        (false, true, 32) => AudioSampleFmt::I32Le, (false, false, 32) => AudioSampleFmt::I32Be,
        _ => return None,
    };
    if bpp != ch * u32::from(fmt.bytes_per_sample()) { return None; }
    Some((fmt, ch as u16, sr_f.round() as u32))
}

enum AudioSrc<'a> { Slice(&'a [u8]), File(&'a mut File, u64) }
impl AudioSrc<'_> {
    fn len(&self) -> u64 { match self { Self::Slice(b) => b.len() as u64, Self::File(_, s) => *s } }
    fn read_at(&mut self, off: u64, len: usize) -> Option<Vec<u8>> {
        if len > 4 * 1024 * 1024 { return None; }
        match self {
            Self::Slice(b) => {
                let s = usize::try_from(off).ok()?;
                b.get(s..s.checked_add(len)?).map(|x| x.to_vec())
            }
            Self::File(f, fsz) => {
                if off.checked_add(len as u64)? > *fsz { return None; }
                let mut v = vec![0u8; len];
                f.seek(SeekFrom::Start(off)).ok()?;
                f.read_exact(&mut v).ok()?;
                Some(v)
            }
        }
    }
}

fn eval_audio_src(src: &mut AudioSrc<'_>, file_mode: bool) -> Option<AudioTrackMeta> {
    let fsz = src.len();
    let head = src.read_at(0, 12.min(fsz as usize))?;
    if head.len() < 12 { return None; }
    if (head.starts_with(b"RIFF") || head.starts_with(b"RF64")) && &head[8..12] == b"WAVE" {
        let is_rf64 = head.starts_with(b"RF64");
        let (mut pos, mut ds64_data, mut fmt_info) = (12u64, None, None);
        while pos + 8 <= fsz {
            let ch = src.read_at(pos, 8)?;
            let csz = u64::from(r_u32_le(&ch, 4));
            let body = pos + 8;
            if &ch[0..4] == b"ds64" && csz >= 16 {
                let b = src.read_at(body, 16)?;
                ds64_data = Some(r_u64_le(&b, 8));
            } else if &ch[0..4] == b"fmt " {
                let b = src.read_at(body, (csz as usize).min(64))?;
                fmt_info = parse_wav_fmt(&b);
                fmt_info?;
            } else if &ch[0..4] == b"data" {
                let (sample_fmt, channels, sample_rate) = fmt_info?;
                let dlen = if is_rf64 && csz == u64::from(u32::MAX) { ds64_data? } else { csz };
                if file_mode && body.checked_add(dlen)? > fsz { return None; }
                return Some(AudioTrackMeta {
                    container: if is_rf64 { AudioContainer::Rf64 } else { AudioContainer::Wav },
                    sample_fmt, channels, sample_rate, data_offset: body, data_len: dlen,
                });
            }
            if csz == u64::from(u32::MAX) { return None; }
            pos = body.checked_add(csz)?.checked_add(csz & 1)?;
        }
        return None;
    }
    if head.starts_with(b"FORM") && matches!(&head[8..12], b"AIFF" | b"AIFC") {
        let is_aifc = &head[8..12] == b"AIFC";
        let (mut pos, mut comm) = (12u64, None);
        while pos + 8 <= fsz {
            let ch = src.read_at(pos, 8)?;
            let csz = u64::from(r_u32_be(&ch, 4));
            let body = pos + 8;
            if &ch[0..4] == b"COMM" {
                let b = src.read_at(body, (csz as usize).min(64))?;
                comm = parse_aiff_comm(&b, is_aifc);
                comm?;
            } else if &ch[0..4] == b"SSND" && csz >= 8 {
                let (sample_fmt, channels, sample_rate, comm_len) = comm?;
                let sh = src.read_at(body, 8)?;
                let ssnd_off = u64::from(r_u32_be(&sh, 0));
                let doff = body.checked_add(8)?.checked_add(ssnd_off)?;
                let dlen = if comm_len > 0 { comm_len } else { csz.saturating_sub(8 + ssnd_off) };
                if file_mode && doff.checked_add(dlen)? > fsz { return None; }
                return Some(AudioTrackMeta {
                    container: if is_aifc { AudioContainer::Aifc } else { AudioContainer::Aiff },
                    sample_fmt, channels, sample_rate, data_offset: doff, data_len: dlen,
                });
            }
            pos = body.checked_add(csz)?.checked_add(csz & 1)?;
        }
        return None;
    }
    if head.starts_with(b"caff\x00\x01\x00\x00") {
        let (mut pos, mut desc) = (8u64, None);
        while pos + 12 <= fsz {
            let ch = src.read_at(pos, 12)?;
            let csz = r_i64_be(&ch, 4);
            let body = pos + 12;
            if &ch[0..4] == b"desc" && csz >= 32 {
                let b = src.read_at(body, 32)?;
                desc = parse_caf_desc(&b);
                desc?;
            } else if &ch[0..4] == b"data" && !(0..4).contains(&csz) {
                let (sample_fmt, channels, sample_rate) = desc?;
                let doff = body + 4;
                let dlen = if csz < 0 { fsz.checked_sub(doff)? } else { (csz as u64) - 4 };
                if file_mode && doff.checked_add(dlen)? > fsz { return None; }
                return Some(AudioTrackMeta {
                    container: AudioContainer::Caf, sample_fmt, channels, sample_rate, data_offset: doff, data_len: dlen,
                });
            }
            if csz < 0 { return None; }
            pos = body.checked_add(csz as u64)?;
        }
    }
    None
}

/// Fast prefix-only audio probe for `router::classify`.
pub fn parse_audio_header_prefix(head: &[u8]) -> Option<AudioTrackMeta> {
    let mut src = AudioSrc::Slice(head);
    eval_audio_src(&mut src, false)
}

/// Full-file audio probe supporting metadata chunks past 4 KiB.
pub fn probe_audio_file(file: &mut File, file_size: u64) -> Result<Option<AudioTrackMeta>, String> {
    let mut src = AudioSrc::File(file, file_size);
    Ok(eval_audio_src(&mut src, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_wav(rf64: bool, afmt: u16, bits: u16, ch: u16, dlen: usize) -> Vec<u8> {
        let mut out = if rf64 { b"RF64\xff\xff\xff\xffWAVEds64\x1c\x00\x00\x00".to_vec() } else { b"RIFF\x00\x00\x00\x00WAVE".to_vec() };
        if rf64 { out.extend_from_slice(&0u64.to_le_bytes()); out.extend_from_slice(&(dlen as u64).to_le_bytes()); out.extend_from_slice(&0u64.to_le_bytes()); out.extend_from_slice(&0u32.to_le_bytes()); }
        out.extend_from_slice(b"fmt \x10\x00\x00\x00");
        out.extend_from_slice(&afmt.to_le_bytes()); out.extend_from_slice(&ch.to_le_bytes());
        out.extend_from_slice(&48000u32.to_le_bytes());
        let ba = ch * (bits / 8);
        out.extend_from_slice(&(48000u32 * u32::from(ba)).to_le_bytes());
        out.extend_from_slice(&ba.to_le_bytes()); out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(if rf64 { u32::MAX } else { dlen as u32 }).to_le_bytes());
        out.resize(out.len() + dlen, 0);
        out
    }

    fn mk_caf(flags: u32, ch: u32, bits: u32, fcc: &[u8; 4], dlen: i64) -> Vec<u8> {
        let mut out = b"caff\x00\x01\x00\x00desc".to_vec();
        out.extend_from_slice(&32i64.to_be_bytes());
        out.extend_from_slice(&48000.0f64.to_be_bytes()); out.extend_from_slice(fcc);
        out.extend_from_slice(&flags.to_be_bytes()); out.extend_from_slice(&(ch * (bits / 8)).to_be_bytes());
        out.extend_from_slice(&1u32.to_be_bytes()); out.extend_from_slice(&ch.to_be_bytes()); out.extend_from_slice(&bits.to_be_bytes());
        out.extend_from_slice(b"data"); out.extend_from_slice(&dlen.to_be_bytes()); out.extend_from_slice(&0u32.to_be_bytes());
        out.resize(out.len() + 64, 0);
        out
    }

    #[test]
    fn test_audio_demux_all_containers_and_bailouts() {
        assert_eq!(parse_audio_header_prefix(&mk_wav(false, 1, 8, 1, 64)).unwrap().sample_fmt, AudioSampleFmt::U8);
        assert_eq!(parse_audio_header_prefix(&mk_wav(false, 1, 32, 2, 128)).unwrap().sample_fmt, AudioSampleFmt::I32Le);
        assert_eq!(parse_audio_header_prefix(&mk_wav(false, 3, 32, 2, 128)).unwrap().sample_fmt, AudioSampleFmt::F32Le);
        let rf = mk_wav(true, 1, 24, 2, 192);
        let rm = parse_audio_header_prefix(&rf).unwrap();
        assert_eq!((rm.container, rm.sample_fmt, rm.data_len), (AudioContainer::Rf64, AudioSampleFmt::I24Le, 192));
        assert!(parse_audio_header_prefix(&mk_wav(false, 6, 8, 1, 64)).is_none());
        let mut aifc = b"FORM\x00\x00\x00\x60AIFCCOMM\x00\x00\x00\x16".to_vec();
        aifc.extend_from_slice(&2u16.to_be_bytes()); aifc.extend_from_slice(&16u32.to_be_bytes()); aifc.extend_from_slice(&32u16.to_be_bytes());
        aifc.extend_from_slice(&[0x40, 0x0E, 0xBB, 0x80, 0, 0, 0, 0, 0, 0]);
        aifc.extend_from_slice(b"fl32SSND\x00\x00\x00\x88\x00\x00\x00\x00\x00\x00\x00\x00");
        assert_eq!(parse_audio_header_prefix(&aifc).unwrap().sample_fmt, AudioSampleFmt::F32Be);
        let p = std::env::temp_dir().join("tipiti_caf_test.caf");
        let caf = mk_caf(2, 2, 24, b"lpcm", -1);
        std::fs::write(&p, &caf).unwrap();
        let mut f = File::open(&p).unwrap();
        assert_eq!(probe_audio_file(&mut f, caf.len() as u64).unwrap().unwrap().data_len, 64);
        let _ = std::fs::remove_file(&p);
        assert!(parse_audio_header_prefix(&mk_caf(0, 2, 16, b"aac ", 68)).is_none());
        assert!(parse_audio_header_prefix(b"fLaC\x00\x00\x00\x22\x00\x00\x00\x00").is_none());
        assert!(parse_audio_header_prefix(b"ID3\x03\x00\x00\x00\x00\x00\x00\x00\x00").is_none());
        assert!(parse_audio_header_prefix(b"OggS\x00\x02\x00\x00\x00\x00\x00\x00").is_none());
    }
}
