// Tipiti CLI: streaming create (dedup + disk-swap), inspect, list, extract, verify, probe.
mod args;
mod bin_stream;
mod media_stream;
mod mount_cmd;
mod tensor_stream;

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::UNIX_EPOCH;
use tipiti_core::format::{decode_block, encode_block_framed, EncodedBlock};
use tipiti_core::{ALGO_MULTIPLANE, ALGO_STORE, ArchiveReader, ArchiveWriter, ContentKind, DEFAULT_BLOCK_SIZE, DedupKey, DedupRef, DedupStore, ResourceConfig, TRANSFORM_BIN_HOMOLOGY, TRANSFORM_LOG_TEMPLATE_COL, TRANSFORM_NONE, TRANSFORM_ONTOLOGY_COLUMNAR, TRANSFORM_PCM_AUDIO, TRANSFORM_RAW16_MEDIA, TRANSFORM_STRUCT_AUTO, TRANSFORM_TENSOR_AUTO, TRANSFORM_TEXT_TEMPLATE_V2, TRANSFORM_VIDEO_AVI, Xxh64Hasher, classify, format_size, is_ustar_archive, validate_entry_path};
const VERSION: &str = "tipiti 1.4.0 (rust, tipiti-v1 streaming-mount + auto/bin + video-avi + pcm-ms + tensors + cloud-logs + tpl + struct + raw16 + metal4)";

fn usage() -> &'static str {
    "Usage: tipiti <command> [options]\n\
     \n\
     Commands:\n\
       create <archive.tipiti> <path...>      Create an indexed Tipiti v1 archive (streaming)\n\
       inspect <file>                         Inspect container format, dtypes, and strategy\n\
       list <archive>                         List entries (Tipiti v1, legacy .tarl, ustar)\n\
       extract <archive> [-C dir] [entry...]  Extract archive safely with output limits\n\
       verify <archive.tipiti>                Verify CRC32C and block XXH64 in paged batches\n\
       mount <archive> [mnt] [options]        Mount archive read-only via loopback NFSv3\n\
       probe                                  Benchmark CPU multi-core vs GPU zero-copy\n\
     \n\
     Resource & Safety Flags:\n\
       --page-size SIZE       RAM page batch size (default: auto 16M/64M/256M by RAM)\n\
       --memory-limit SIZE    Soft RAM budget for dedup index (min 16M)\n\
       --disk-swap            Persist global dedup index on disk with bounded RAM cache\n\
       --no-dedup             Disable cross-file/intra-file block deduplication\n\
       --disk-headroom SIZE   Free disk reserve required before writes (default 64M)\n\
       --max-output SIZE      Max bytes allowed during extract (default 1G)\n\
       --buffer-size SIZE     Mount streaming read-ahead buffer (default: auto)\n\
       --raw-geom WxH:MODE    16-bit raw mode (rgb16/bayer16/gray16) for headerless .raw\n\
       --gpu / --no-gpu       Force or disable Metal 4 zero-copy chunk pre-filter\n\
       -V, --version          Show version information\n\
       -h, --help             Show this help message\n"
}

fn collect_files(root: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let meta = fs::metadata(root).map_err(|e| format!("stat {}: {e}", root.display()))?;
    if meta.is_file() {
        let rel = if root == base {
            root.file_name().ok_or("missing file name")?.to_string_lossy().into_owned()
        } else {
            root.strip_prefix(base)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/")
        };
        validate_entry_path(&rel)?;
        out.push((rel, root.to_path_buf()));
        return Ok(());
    }
    if meta.is_dir() {
        let mut children: Vec<PathBuf> = fs::read_dir(root)
            .map_err(|e| format!("read_dir {}: {e}", root.display()))?
            .filter_map(|e| e.ok().map(|x| x.path()))
            .collect();
        children.sort();
        for ch in children {
            collect_files(&ch, base, out)?;
        }
    }
    Ok(())
}

/// Splits a page buffer into <= DEFAULT_BLOCK_SIZE chunks (line-aligned for NDJSON).
fn split_blocks(buf: &[u8], kind: ContentKind, is_eof: bool) -> (Vec<Vec<u8>>, usize) {
    let mut blocks = Vec::new();
    let mut pos = 0usize;
    while pos < buf.len() {
        let rem = buf.len() - pos;
        if rem < DEFAULT_BLOCK_SIZE && !is_eof {
            break;
        }
        let take = if rem <= DEFAULT_BLOCK_SIZE && is_eof {
            rem
        } else if matches!(kind, ContentKind::StructuredNdjson | ContentKind::CloudLog | ContentKind::TextOrCode) {
            let window = &buf[pos..pos + rem.min(DEFAULT_BLOCK_SIZE)];
            match window.iter().rposition(|&b| b == b'\n') {
                Some(nl) => nl + 1,
                None => rem.min(DEFAULT_BLOCK_SIZE),
            }
        } else {
            rem.min(DEFAULT_BLOCK_SIZE)
        };
        blocks.push(buf[pos..pos + take].to_vec());
        pos += take;
    }
    (blocks, pos)
}

#[allow(clippy::too_many_arguments)] fn flush_page_blocks(
    writer: &mut ArchiveWriter,
    dedup: &mut DedupStore,
    kind: ContentKind,
    blocks: Vec<Vec<u8>>,
    cores: usize,
    use_gpu_prefilter: bool,
    archive_path: &Path,
    headroom: u64,
    first_meta: &mut Option<(u8, u8)>,
    dedup_saved: &mut u64,
    dedup_hits: &mut u64,
) -> Result<(), String> {
    if blocks.is_empty() {
        return Ok(());
    }
    let page_bytes: usize = blocks.iter().map(|b| b.len()).sum();
    if use_gpu_prefilter && page_bytes >= 16 * 1024 * 1024 {
        let mut flat = Vec::with_capacity(page_bytes);
        for b in &blocks {
            flat.extend_from_slice(b);
        }
        let _ = tipiti_hw::gpu_dedup_prefilter(&flat);
    }

    // Resolve duplicates against global store and within this page batch.
    enum Plan {
        Reuse(u32, DedupRef),
        Encode(usize),
    }
    let mut plans = Vec::with_capacity(blocks.len());
    let mut unique_keys: Vec<DedupKey> = Vec::new();
    let mut unique_raws: Vec<Vec<u8>> = Vec::new();
    let mut batch_seen: HashMap<DedupKey, usize> = HashMap::new();
    let mut intra_refs: Vec<Option<usize>> = Vec::with_capacity(blocks.len());

    for blk in blocks {
        let raw_len = blk.len() as u32;
        if dedup.is_enabled() && raw_len > 0 {
            let key = DedupKey::from_block(&blk);
            if let Some(dref) = dedup.get(key)? {
                plans.push(Plan::Reuse(raw_len, dref));
                intra_refs.push(None);
                continue;
            }
            if let Some(&uidx) = batch_seen.get(&key) {
                plans.push(Plan::Encode(uidx));
                intra_refs.push(Some(uidx));
                continue;
            }
            let uidx = unique_raws.len();
            batch_seen.insert(key, uidx);
            unique_keys.push(key);
            unique_raws.push(blk);
            plans.push(Plan::Encode(uidx));
            intra_refs.push(None);
        } else {
            let uidx = unique_raws.len();
            unique_keys.push(DedupKey { h1: 0, h2: 0, raw_len });
            unique_raws.push(blk);
            plans.push(Plan::Encode(uidx));
            intra_refs.push(None);
        }
    }

    let est_needed: u64 = unique_raws.iter().map(|b| b.len() as u64).sum();
    tipiti_hw::check_disk_headroom(archive_path, est_needed, headroom)?;

    let encoded: Vec<Result<EncodedBlock, String>> =
        tipiti_hw::parallel_map(unique_raws, cores, |raw| encode_block_framed(kind, &raw, 3));
    let mut enc_slots: Vec<Option<EncodedBlock>> = Vec::with_capacity(encoded.len());
    for r in encoded {
        enc_slots.push(Some(r?));
    }

    let mut written_refs: Vec<Option<DedupRef>> = vec![None; enc_slots.len()];
    for (i, plan) in plans.into_iter().enumerate() {
        let rec = match plan {
            Plan::Reuse(raw_len, dref) => {
                *dedup_saved += dref.comp_len as u64;
                *dedup_hits += 1;
                writer.write_dedup_ref(raw_len, dref)
            }
            Plan::Encode(uidx) => {
                if let Some(_) = intra_refs[i]
                    && let Some(dref) = written_refs[uidx]
                {
                    *dedup_saved += dref.comp_len as u64;
                    *dedup_hits += 1;
                    writer.write_dedup_ref(unique_keys[uidx].raw_len, dref)
                } else {
                    let blk = enc_slots[uidx].take().expect("encoded block missing");
                    let rec = writer.write_encoded_block(blk)?;
                    let dref = DedupRef {
                        offset: rec.offset,
                        comp_len: rec.comp_len,
                        payload_xxh64: rec.xxh64,
                        transform_id: rec.transform_id,
                        algo_id: rec.algo_id,
                    };
                    if dedup.is_enabled() && rec.raw_len > 0 {
                        dedup.insert(unique_keys[uidx], dref)?;
                    }
                    written_refs[uidx] = Some(dref);
                    rec
                }
            }
        };
        if first_meta.is_none() {
            *first_meta = Some((rec.transform_id, rec.algo_id));
        }
    }
    Ok(())
}

fn cmd_create(raw_args: &[String]) -> Result<(), String> {
    let base_cfg = ResourceConfig::from_ram(tipiti_hw::total_ram_bytes());
    let opts = args::parse_create(raw_args, base_cfg)?;
    let mut inputs = Vec::new();
    for p in &opts.inputs {
        collect_files(p, p, &mut inputs)?;
    }
    if inputs.is_empty() {
        return Err("no input files found".into());
    }

    // Fail fast before creating output file if free space is below headroom.
    tipiti_hw::check_disk_headroom(&opts.archive, 0, opts.cfg.disk_headroom)?;

    let mut dedup = if !opts.cfg.dedup {
        DedupStore::disabled()
    } else if opts.cfg.disk_swap {
        let dir = opts.archive.parent().unwrap_or_else(|| Path::new("."));
        DedupStore::disk_swap(dir, opts.cfg.disk_swap_cache_entries())?
    } else {
        DedupStore::in_memory(opts.cfg.max_in_memory_dedup_entries())
    };

    let res = run_create_streaming(&opts, inputs, &mut dedup);
    if res.is_err() {
        let _ = fs::remove_file(&opts.archive);
    }
    res
}

fn run_create_streaming(
    opts: &args::CreateOpts,
    inputs: Vec<(String, PathBuf)>,
    dedup: &mut DedupStore,
) -> Result<(), String> {
    let cores = tipiti_hw::available_cores();
    let use_gpu = opts.cfg.use_gpu.unwrap_or(false);
    let mut writer = ArchiveWriter::create(&opts.archive)?;
    let mut total_raw = 0u64;
    let mut dedup_saved = 0u64;
    let mut dedup_hits = 0u64;
    let mut io_buf = vec![0u8; opts.cfg.page_size.min(4 * 1024 * 1024)];

    for (rel, full_path) in inputs {
        let meta = fs::metadata(&full_path).map_err(|e| format!("stat {}: {e}", full_path.display()))?;
        let mode = meta.permissions().mode();
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);
        let pending = writer.begin_entry(rel.clone(), mode, mtime_ns)?;
        if let Some((fb, ch, (ft, fa))) = media_stream::try_stream_media(
            &full_path, opts.raw_geom, &mut writer, cores, &opts.archive, opts.cfg.disk_headroom,
        )? { writer.finish_entry(pending, fb, ch, ft, fa); total_raw += fb; continue; }
        if let Some((fb, ch, (ft, fa))) = bin_stream::try_stream_binary(
            &full_path, &mut writer, cores, &opts.archive, opts.cfg.disk_headroom,
        )? { writer.finish_entry(pending, fb, ch, ft, fa); total_raw += fb; continue; }
        if let Some(layout) = tipiti_core::tensor_parse::inspect_file(&full_path) {
            let (file_bytes, chash, (ft, fa)) = tensor_stream::stream_tensor_file(
                &full_path, &layout, &mut writer, dedup, opts.cfg.page_size, cores, use_gpu,
                &opts.archive, opts.cfg.disk_headroom, &mut dedup_saved, &mut dedup_hits,
            )?;
            writer.finish_entry(pending, file_bytes, chash, ft, fa); total_raw += file_bytes; continue;
        }
        let mut file = File::open(&full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
        let mut hasher = Xxh64Hasher::new(0);
        let mut page = Vec::new();
        let mut kind: Option<ContentKind> = None;
        let mut file_bytes = 0u64;
        let mut first_meta: Option<(u8, u8)> = None;

        loop {
            let n = file.read(&mut io_buf).map_err(|e| format!("read {}: {e}", full_path.display()))?;
            let is_eof = n == 0;
            if n > 0 {
                hasher.update(&io_buf[..n]);
                page.extend_from_slice(&io_buf[..n]);
                file_bytes += n as u64;
            }
            if kind.is_none() && (page.len() >= 4096 || is_eof) {
                kind = Some(classify(&rel, &page));
            }
            if let Some(k) = kind
                && (page.len() >= opts.cfg.page_size || is_eof)
            {
                if file_bytes == 0 && is_eof {
                    flush_page_blocks(
                        &mut writer, dedup, k, vec![Vec::new()], cores, use_gpu,
                        &opts.archive, opts.cfg.disk_headroom, &mut first_meta,
                        &mut dedup_saved, &mut dedup_hits,
                    )?;
                    break;
                }
                let (blocks, consumed) = split_blocks(&page, k, is_eof);
                if !blocks.is_empty() {
                    flush_page_blocks(
                        &mut writer, dedup, k, blocks, cores, use_gpu,
                        &opts.archive, opts.cfg.disk_headroom, &mut first_meta,
                        &mut dedup_saved, &mut dedup_hits,
                    )?;
                    page.drain(..consumed);
                }
                if is_eof {
                    break;
                }
            }
        }

        let (ft, fa) = first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE));
        writer.finish_entry(pending, file_bytes, hasher.finish(), ft, fa);
        total_raw += file_bytes;
    }

    let (arch_bytes, nentries) = writer.finish()?;
    let pct = if total_raw > 0 { (arch_bytes as f64 / total_raw as f64) * 100.0 } else { 100.0 };
    println!(
        "created {} ({} entries, {} B -> {} B, {:.2}%, dedup={} hits / {} saved, page={}, swap={}, {} cores)",
        opts.archive.display(), nentries, total_raw, arch_bytes, pct, dedup_hits,
        format_size(dedup_saved), format_size(opts.cfg.page_size as u64), opts.cfg.disk_swap, cores
    );
    Ok(())
}

fn transform_label(t: u8) -> &'static str {
    match t {
        TRANSFORM_ONTOLOGY_COLUMNAR => "col",
        TRANSFORM_RAW16_MEDIA => "r16",
        TRANSFORM_TENSOR_AUTO => "tns",
        TRANSFORM_LOG_TEMPLATE_COL => "log",
        TRANSFORM_STRUCT_AUTO => "str",
        TRANSFORM_TEXT_TEMPLATE_V2 => "tpl",
        TRANSFORM_PCM_AUDIO => "pcm",
        TRANSFORM_VIDEO_AVI => "vid",
        TRANSFORM_BIN_HOMOLOGY => "bin",
        _ => "raw",
    }
}

fn algo_label(a: u8) -> &'static str {
    match a {
        ALGO_STORE => "store",
        ALGO_MULTIPLANE => "auto",
        _ => "zstd",
    }
}

fn cmd_list(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("usage: tipiti list <archive>".into());
    }
    let path = Path::new(&args[0]);
    let mut head = [0u8; 512];
    if let Ok(mut f) = File::open(path) {
        let n = f.read(&mut head).unwrap_or(0);
        if is_ustar_archive(&head[..n]) {
            println!("detected POSIX ustar archive: {}", path.display());
            return list_ustar(path);
        }
    }
    let reader = ArchiveReader::open(path)?;
    for e in &reader.entries {
        println!(
            "{:>10}  {:>5}/{:<3}  {:016x}  {}",
            e.raw_size, algo_label(e.algo_id), transform_label(e.transform_id), e.content_xxh64, e.path
        );
    }
    Ok(())
}

fn list_ustar(path: &Path) -> Result<(), String> {
    let mut f = File::open(path).map_err(|e| format!("open ustar: {e}"))?;
    let mut hdr = [0u8; 512];
    loop {
        if f.read_exact(&mut hdr).is_err() || hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = hdr[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = String::from_utf8_lossy(&hdr[..name_end]);
        let size_end = hdr[124..136].iter().position(|&b| b == 0 || b == b' ').unwrap_or(12);
        let size_str = std::str::from_utf8(&hdr[124..124 + size_end]).unwrap_or("0").trim();
        let size = u64::from_str_radix(size_str, 8).unwrap_or(0);
        println!("{:>10}  ustar       {}", size, name);
        let mut rem = size + (512 - (size % 512)) % 512;
        let mut sink = [0u8; 4096];
        while rem > 0 {
            let take = rem.min(sink.len() as u64) as usize;
            if f.read_exact(&mut sink[..take]).is_err() {
                break;
            }
            rem -= take as u64;
        }
    }
    Ok(())
}

fn cmd_extract(raw_args: &[String]) -> Result<(), String> {
    let base_cfg = ResourceConfig::from_ram(tipiti_hw::total_ram_bytes());
    let opts = args::parse_extract(raw_args, &base_cfg)?;
    let mut reader = ArchiveReader::open(&opts.archive)?;
    let targets: Vec<_> = reader
        .entries
        .iter()
        .filter(|e| opts.wanted.is_empty() || opts.wanted.iter().any(|w| w == &e.path))
        .cloned()
        .collect();
    if targets.is_empty() {
        return Err("no matching entries found in archive".into());
    }

    fs::create_dir_all(&opts.dest).map_err(|e| format!("create_dir_all {}: {e}", opts.dest.display()))?;
    let mut remaining_budget = opts.max_output;
    for entry in targets {
        validate_entry_path(&entry.path)?;
        tipiti_hw::check_disk_headroom(&opts.dest, entry.raw_size.min(remaining_budget), opts.disk_headroom)?;
        let out_path = opts.dest.join(&entry.path);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
        }
        let file = File::create(&out_path).map_err(|e| format!("create {}: {e}", out_path.display()))?;
        let mut bw = BufWriter::new(file);
        let res = reader.extract_entry_streaming(&entry, &mut bw, &mut remaining_budget)
            .and_then(|w| bw.flush().map_err(|e| format!("flush: {e}")).map(|_| w));
        drop(bw);
        match res {
            Ok(written) => {
                let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(entry.mode & 0o777));
                println!("extracted {} ({} B)", entry.path, written);
            }
            Err(e) => {
                let _ = fs::remove_file(&out_path);
                return Err(e);
            }
        }
    }
    Ok(())
}

fn cmd_verify(raw_args: &[String]) -> Result<(), String> {
    let base_cfg = ResourceConfig::from_ram(tipiti_hw::total_ram_bytes());
    let opts = args::parse_verify(raw_args, &base_cfg)?;
    let mut reader = ArchiveReader::open(&opts.archive)?;
    let cores = tipiti_hw::available_cores();
    let total_refs = reader.blocks.len();

    // Verify each unique physical block once, in RAM-bounded paged batches.
    let mut seen: HashSet<(u64, u32)> = HashSet::new();
    let unique_recs: Vec<_> = reader
        .blocks
        .iter()
        .filter(|r| seen.insert((r.offset, r.comp_len)))
        .cloned()
        .collect();

    let mut batch = Vec::new();
    let mut batch_bytes = 0usize;
    for rec in &unique_recs {
        let payload = reader.read_raw_block(rec)?;
        batch_bytes += payload.len();
        batch.push((rec.clone(), payload));
        if batch_bytes >= opts.page_size {
            let jobs = std::mem::take(&mut batch);
            batch_bytes = 0;
            let results: Vec<Result<(), String>> =
                tipiti_hw::parallel_map(jobs, cores, |(r, p)| decode_block(&r, &p).map(|_| ()));
            for r in results { r?; }
        }
    }
    if !batch.is_empty() {
        let results: Vec<Result<(), String>> =
            tipiti_hw::parallel_map(batch, cores, |(r, p)| decode_block(&r, &p).map(|_| ()));
        for r in results { r?; }
    }
    println!(
        "OK: {} ({} entries, {} unique / {} total blocks verified across {} cores, page={})",
        opts.archive.display(), reader.entries.len(), unique_recs.len(), total_refs, cores,
        format_size(opts.page_size as u64)
    );
    Ok(())
}

fn cmd_probe() -> Result<(), String> {
    let r = tipiti_hw::probe();
    let ram = tipiti_hw::total_ram_bytes();
    let cfg = ResourceConfig::from_ram(ram);
    println!("CPU cores:      {}", r.cpu_cores);
    println!("System RAM:     {} (auto page={}, headroom={})", format_size(ram), format_size(cfg.page_size as u64), format_size(cfg.disk_headroom));
    match &r.gpu_name {
        Some(g) => println!("GPU device:     {} (unified_memory={})", g, r.unified_memory),
        None => println!("GPU device:     none"),
    }
    if r.dedup_bytes > 0 {
        let gb = r.dedup_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        println!("Dedup 64 MiB:   CPU {:.2} ms ({:.2} GB/s)", r.dedup_cpu_ms, gb / (r.dedup_cpu_ms / 1000.0));
        if let Some(gm) = r.dedup_gpu_ms {
            println!("                GPU {:.2} ms ({:.2} GB/s, parity_ok={})", gm, gb / (gm / 1000.0), r.dedup_parity_ok);
        }
    }
    println!("Dispatch:       dedup={} | blocks=cpu-{}c | transpose=cpu-1c", if r.use_gpu_for_dedup { "gpu-zerocopy" } else { "cpu" }, r.cpu_cores);
    Ok(())
}

fn main() -> ExitCode {
    let raw: Vec<String> = env::args().skip(1).collect();
    if raw.is_empty() {
        eprint!("{}", usage());
        return ExitCode::from(2);
    }
    let res = match raw[0].as_str() {
        "-V" | "--version" => { println!("{VERSION}"); Ok(()) }
        "-h" | "--help" => { print!("{}", usage()); Ok(()) }
        "create" => cmd_create(&raw[1..]), "inspect" => tensor_stream::cmd_inspect(&raw[1..]),
        "list" => cmd_list(&raw[1..]), "extract" => cmd_extract(&raw[1..]),
        "verify" => cmd_verify(&raw[1..]), "mount" => mount_cmd::cmd_mount(&raw[1..]),
        "probe" => cmd_probe(),
        other => Err(format!("unknown command '{other}'\nRun 'tipiti --help' for usage.")),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => { eprintln!("tipiti: {msg}"); ExitCode::from(1) }
    }
}
