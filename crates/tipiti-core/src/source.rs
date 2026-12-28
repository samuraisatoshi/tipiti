// Byte-range archive source abstraction for local files and remote HTTP Range backends.
use std::fs::File;
#[cfg(not(any(unix, windows)))]
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub type HeadTailBootstrap = (Vec<u8>, Vec<u8>);

pub trait ArchiveSource: Send + Sync {
    fn len(&self) -> u64;
    fn is_empty(&self) -> bool { self.len() == 0 }
    fn is_remote(&self) -> bool { false }
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String>;

    /// Optionally returns `(head_bytes, tail_bytes)` fetched during remote open to save RTTs.
    fn bootstrap_head_tail(
        &self,
        _head_cap: usize,
        _tail_cap: usize,
    ) -> Result<Option<HeadTailBootstrap>, String> {
        Ok(None)
    }

    /// Reads multiple `(offset, len)` byte ranges; remote sources override with coalescing and concurrency.
    fn read_ranges(&self, ranges: &[(u64, usize)]) -> Result<Vec<Vec<u8>>, String> {
        let mut out = Vec::with_capacity(ranges.len());
        for &(offset, len) in ranges {
            let mut buf = vec![0u8; len];
            self.read_exact_at(offset, &mut buf)?;
            out.push(buf);
        }
        Ok(out)
    }
}

pub struct FileSource {
    file: File,
    file_len: u64,
}

impl FileSource {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("open archive: {e}"))?;
        let file_len = file.metadata().map_err(|e| format!("stat archive: {e}"))?.len();
        Ok(Self { file, file_len })
    }
}

impl ArchiveSource for FileSource {
    fn len(&self) -> u64 { self.file_len }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        if buf.is_empty() {
            return Ok(());
        }
        let end = offset.checked_add(buf.len() as u64).ok_or("read offset overflow")?;
        if end > self.file_len {
            return Err("read range out of archive bounds".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            self.file.read_exact_at(buf, offset).map_err(|e| format!("pread archive: {e}"))
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            let mut off = 0usize;
            while off < buf.len() {
                let n = self.file.seek_read(&mut buf[off..], offset + off as u64)
                    .map_err(|e| format!("seek_read archive: {e}"))?;
                if n == 0 {
                    return Err("unexpected EOF reading archive".into());
                }
                off += n;
            }
            Ok(())
        }
        #[cfg(not(any(unix, windows)))]
        {
            let mut fh = self.file.try_clone().map_err(|e| format!("clone archive handle: {e}"))?;
            fh.seek(SeekFrom::Start(offset)).map_err(|e| format!("seek archive: {e}"))?;
            fh.read_exact(buf).map_err(|e| format!("read archive: {e}"))
        }
    }
}

pub(crate) fn read_window_or_source(
    source: &dyn ArchiveSource,
    offset: u64,
    len: usize,
    win: Option<(u64, &[u8])>,
) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; len];
    if len == 0 {
        return Ok(buf);
    }
    let req_end = offset.checked_add(len as u64).ok_or("read offset overflow")?;
    if let Some((w_start, w_bytes)) = win {
        let w_end = w_start.saturating_add(w_bytes.len() as u64);
        if offset >= w_start && req_end <= w_end {
            let s = (offset - w_start) as usize;
            buf.copy_from_slice(&w_bytes[s..s + len]);
            return Ok(buf);
        }
        if offset < w_start && req_end > w_start && req_end <= w_end {
            let prefix_len = (w_start - offset) as usize;
            source.read_exact_at(offset, &mut buf[..prefix_len])?;
            buf[prefix_len..].copy_from_slice(&w_bytes[..len - prefix_len]);
            return Ok(buf);
        }
    }
    source.read_exact_at(offset, &mut buf)?;
    Ok(buf)
}

