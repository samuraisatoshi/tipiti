// Tipiti CLI: streaming create (dedup + disk-swap), inspect, list, extract, verify, probe.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
mod args;
mod bin_stream;
mod config_hash;
mod config_yaml;
mod crypto_cli;
mod extract_par;
mod help_docs;
mod media_stream;
mod mount_cmd;
mod profile;
mod subcmd_help;
mod tensor_stream;

use args::{algo_label, transform_label, usage};
use profile::DomainType;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::UNIX_EPOCH;
use tipiti_core::format::{EncodedBlock, decode_block, encode_block_framed};
use tipiti_core::{
    ALGO_STORE, ArchiveWriter, ContentKind, DedupKey, DedupRef,
    DedupStore, ResourceConfig, TRANSFORM_NONE, Xxh64Hasher, classify, format_size,
    is_ustar_archive, validate_entry_path,
};
const VERSION: &str = "tipiti 1.8.0 (rust, tipiti-v1 pqc-hybrid + tensor-simd + pcm-lpc-v2 + agent-help + profiles-yaml + tj2-ndjson + v6-simd-video + broad-media + opt-in-lossy + streaming-mount + auto/bin + tensors + cloud-logs + metal4)";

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

/// Splits a page buffer into line-aligned chunks targeting `target_block` bytes.
fn split_blocks(buf: &[u8], kind: ContentKind, target_block: usize, is_eof: bool) -> (Vec<Vec<u8>>, usize) {
    let target = target_block.max(64 * 1024);
    let mut blocks = Vec::new();
    let mut pos = 0usize;
    while pos < buf.len() {
        let rem = buf.len() - pos;
        if rem < target && !is_eof {
            break;
        }
        let take = if rem <= target && is_eof {
            rem
        } else if matches!(kind, ContentKind::StructuredNdjson | ContentKind::CloudLog | ContentKind::TextOrCode) {
            let window = &buf[pos..pos + rem.min(target)];
            match window.iter().rposition(|&b| b == b'\n') {
                Some(nl) => nl + 1,
                None => rem.min(target),
            }
        } else {
            rem.min(target)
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
    zstd_level: i32,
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
        tipiti_hw::parallel_map(unique_raws, cores, |raw| encode_block_framed(kind, &raw, zstd_level));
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
                    let blk = enc_slots[uidx].take().ok_or("encoded block missing")?;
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
    let cipher = crypto_cli::build_create_cipher(&opts.crypto)?;
    let use_dedup = if cipher.is_some() && !opts.cli_dedup_explicit { false } else { opts.cfg.dedup };

    let mut dedup = if !use_dedup {
        DedupStore::disabled()
    } else if opts.cfg.disk_swap {
        let dir = opts.archive.parent().unwrap_or_else(|| Path::new("."));
        DedupStore::disk_swap(dir, opts.cfg.disk_swap_cache_entries())?
    } else {
        DedupStore::in_memory(opts.cfg.max_in_memory_dedup_entries())
    };

    let res = run_create_streaming(&opts, inputs, &mut dedup, cipher);
    if res.is_err() {
        let _ = fs::remove_file(&opts.archive);
    }
    res
}

fn run_create_streaming(
    opts: &args::CreateOpts,
    inputs: Vec<(String, PathBuf)>,
    dedup: &mut DedupStore,
    cipher: Option<std::sync::Arc<dyn tipiti_core::ArchiveCipher>>,
) -> Result<(), String> {
    let cores = opts.threads.unwrap_or_else(tipiti_hw::available_cores);
    let use_gpu = opts.cfg.use_gpu.unwrap_or(false);
    let encrypted = cipher.is_some();
    let mut writer = ArchiveWriter::create_with_cipher(&opts.archive, cipher)?;
    let mut total_raw = 0u64;
    let mut dedup_saved = 0u64;
    let mut dedup_hits = 0u64;
    let mut lossless_protected = 0u64;
    let mut io_buf = vec![0u8; opts.cfg.page_size.min(4 * 1024 * 1024)];
    let mut hinted_raw = false;

    let lossy_on = opts.policy.any_lossy_enabled();
    for (rel, full_path) in inputs {
        let meta = fs::metadata(&full_path).map_err(|e| format!("stat {}: {e}", full_path.display()))?;
        let mode = meta.permissions().mode();
        let mtime_ns = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64).unwrap_or(0);
        let pending = writer.begin_entry(rel.clone(), mode, mtime_ns)?;
        if let Some((fb, ch, (ft, fa))) = media_stream::try_stream_media(
            &full_path, opts.raw_geom, &opts.policy, &mut writer, cores, &opts.archive, opts.cfg.disk_headroom,
        )? { writer.finish_entry(pending, fb, ch, ft, fa); total_raw += fb; continue; }
        if let Some((fb, ch, (ft, fa))) = bin_stream::try_stream_binary(
            &full_path, &opts.policy, opts.cfg.page_size, &mut writer, cores, &opts.archive, opts.cfg.disk_headroom,
        )? {
            if lossy_on { lossless_protected += 1; }
            writer.finish_entry(pending, fb, ch, ft, fa); total_raw += fb; continue;
        }
        if let Some(layout) = tipiti_core::tensor_parse::inspect_file(&full_path) {
            if lossy_on { lossless_protected += 1; }
            let (file_bytes, chash, (ft, fa)) = tensor_stream::stream_tensor_file(
                &full_path, &layout, &opts.policy, &mut writer, dedup, opts.cfg.page_size, cores, use_gpu,
                &opts.archive, opts.cfg.disk_headroom, &mut dedup_saved, &mut dedup_hits,
            )?;
            writer.finish_entry(pending, file_bytes, chash, ft, fa); total_raw += file_bytes; continue;
        }
        if opts.raw_geom.is_none() && !hinted_raw && rel.to_ascii_lowercase().ends_with(".raw") {
            eprintln!("tipiti: note: '{}' is a headerless .raw file; pass --raw-geom WxH:MODE (e.g. 4096x2160:rgb16le) for dedicated RAW16 compression", rel);
            hinted_raw = true;
        }
        if lossy_on { lossless_protected += 1; }
        let mut file = File::open(&full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
        let mut hasher = Xxh64Hasher::new(0);
        let mut page = Vec::new();
        let mut kind: Option<ContentKind> = None;
        let mut file_bytes = 0u64;
        let mut first_meta: Option<(u8, u8)> = None;

        loop {
            let n = file.read(&mut io_buf).map_err(|e| format!("read {}: {e}", full_path.display()))?;
            let is_eof = n == 0;
            if n > 0 { hasher.update(&io_buf[..n]); page.extend_from_slice(&io_buf[..n]); file_bytes += n as u64; }
            if kind.is_none() && (page.len() >= 4096 || is_eof) { kind = Some(classify(&rel, &page)); }
            if let Some(k) = kind && (page.len() >= opts.cfg.page_size || is_eof) {
                let dom = DomainType::from_content_kind(k);
                let rp = opts.policy.resolve(dom);
                if file_bytes == 0 && is_eof {
                    flush_page_blocks(
                        &mut writer, dedup, k, rp.level, vec![Vec::new()], cores, use_gpu,
                        &opts.archive, opts.cfg.disk_headroom, &mut first_meta,
                        &mut dedup_saved, &mut dedup_hits,
                    )?;
                    break;
                }
                let tgt = rp.effective_block_size(dom, opts.cfg.page_size);
                let (blocks, consumed) = split_blocks(&page, k, tgt, is_eof);
                if !blocks.is_empty() {
                    flush_page_blocks(
                        &mut writer, dedup, k, rp.level, blocks, cores, use_gpu,
                        &opts.archive, opts.cfg.disk_headroom, &mut first_meta,
                        &mut dedup_saved, &mut dedup_hits,
                    )?;
                    page.drain(..consumed);
                }
                if is_eof { break; }
            }
        }
        let (ft, fa) = first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE));
        writer.finish_entry(pending, file_bytes, hasher.finish(), ft, fa);
        total_raw += file_bytes;
    }

    let (arch_bytes, nentries) = writer.finish()?;
    let pct = if total_raw > 0 { (arch_bytes as f64 / total_raw as f64) * 100.0 } else { 100.0 };
    let enc_tag = if encrypted { ", encrypted=pqc-hybrid" } else { "" };
    let prof_tag = if opts.policy.show_profile_tag() { format!(", profile={}", opts.policy.label) } else { String::new() };
    if lossy_on {
        println!(
            "created {} ({} entries, {} B -> {} B, {:.2}%, dedup={} hits / {} saved, lossy={}, protected={}{}{}, page={}, swap={}, {} cores)",
            opts.archive.display(), nentries, total_raw, arch_bytes, pct, dedup_hits,
            format_size(dedup_saved), opts.policy.lossy_summary(), lossless_protected, prof_tag, enc_tag,
            format_size(opts.cfg.page_size as u64), opts.cfg.disk_swap, cores
        );
    } else {
        println!(
            "created {} ({} entries, {} B -> {} B, {:.2}%, dedup={} hits / {} saved{}{}, page={}, swap={}, {} cores)",
            opts.archive.display(), nentries, total_raw, arch_bytes, pct, dedup_hits,
            format_size(dedup_saved), prof_tag, enc_tag, format_size(opts.cfg.page_size as u64), opts.cfg.disk_swap, cores
        );
    }
    Ok(())
}

fn cmd_list(args: &[String]) -> Result<(), String> {
    let (path, crypto) = args::parse_list(args)?;
    let mut head = [0u8; 512];
    if let Ok(mut f) = File::open(&path) {
        let n = f.read(&mut head).unwrap_or(0);
        if is_ustar_archive(&head[..n]) {
            println!("detected POSIX ustar archive: {}", path.display());
            return list_ustar(&path);
        }
    }
    let reader = crypto_cli::open_archive_with_crypto(&path, &crypto)?;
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
    let reader = crypto_cli::open_archive_with_crypto(&opts.archive, &opts.crypto)?;
    let cores = opts.threads.unwrap_or_else(tipiti_hw::available_cores);
    let targets: Vec<_> = reader
        .entries
        .iter()
        .filter(|e| opts.wanted.is_empty() || opts.wanted.iter().any(|w| w == &e.path))
        .cloned()
        .collect();
    if targets.is_empty() {
        return Err("no matching entries found in archive".into());
    }

    let mut tx = extract_par::AtomicExtractTx::new(&opts.dest)?;
    let mut remaining_budget = opts.max_output;
    for (idx, entry) in targets.iter().enumerate() {
        let res = (|| -> Result<u64, String> {
            tipiti_hw::check_disk_headroom(&opts.dest, entry.raw_size.min(remaining_budget), opts.disk_headroom)?;
            let (file, _) = tx.stage_entry(&opts.dest, &entry.path, idx, entry.mode)?;
            let mut bw = BufWriter::new(file);
            let w = extract_par::extract_entry_parallel(
                &reader, entry, &mut bw, &mut remaining_budget, cores, base_cfg.page_size,
            )?;
            bw.flush().map_err(|e| format!("flush: {e}"))?;
            Ok(w)
        })();
        match res {
            Ok(written) => tx.record_written(written),
            Err(e) => {
                tx.rollback();
                return Err(e);
            }
        }
    }
    for (rel, written) in tx.commit()? {
        println!("extracted {} ({} B)", rel, written);
    }
    Ok(())
}

fn cmd_verify(raw_args: &[String]) -> Result<(), String> {
    let base_cfg = ResourceConfig::from_ram(tipiti_hw::total_ram_bytes());
    let opts = args::parse_verify(raw_args, &base_cfg)?;
    let mut reader = crypto_cli::open_archive_with_crypto(&opts.archive, &opts.crypto)?;
    let cores = opts.threads.unwrap_or_else(tipiti_hw::available_cores);
    let total_refs = reader.blocks.len();

    // Verify each unique physical block once, in RAM-bounded paged batches.
    let mut seen: HashSet<(u64, u32)> = HashSet::new();
    let unique_recs: Vec<_> = reader
        .blocks
        .iter()
        .filter(|r| seen.insert((r.offset, r.comp_len)))
        .cloned()
        .collect();
    reader.verify_physical_blocks(&unique_recs)?;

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
    println!("Dispatch:       dedup={} | blocks=cpu-{}c | transpose=cpu-1c | tensor_simd={}", if r.use_gpu_for_dedup { "gpu-zerocopy" } else { "cpu" }, r.cpu_cores, tipiti_core::active_tensor_simd());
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
        "-h" | "--help" => {
            if raw.len() == 1 { print!("{}", usage()); Ok(()) } else { help_docs::cmd_help(&raw[1..]) }
        }
        "help" => help_docs::cmd_help(&raw[1..]),
        cmd @ ("create" | "inspect" | "list" | "extract" | "verify" | "mount" | "config" | "keygen" | "probe") => {
            if subcmd_help::has_help_flag(&raw[1..]) {
                if let Some(txt) = subcmd_help::subcommand_help(cmd) { print!("{txt}"); }
                Ok(())
            } else {
                match cmd {
                    "create" => cmd_create(&raw[1..]),
                    "inspect" => tensor_stream::cmd_inspect(&raw[1..]),
                    "list" => cmd_list(&raw[1..]),
                    "extract" => cmd_extract(&raw[1..]),
                    "verify" => cmd_verify(&raw[1..]),
                    "mount" => mount_cmd::cmd_mount(&raw[1..]),
                    "config" => config_yaml::cmd_config(&raw[1..]),
                    "keygen" => crypto_cli::cmd_keygen(&raw[1..]),
                    "probe" => cmd_probe(),
                    other => Err(format!("unknown command '{other}'")),
                }
            }
        }
        other => Err(format!("unknown command '{other}'\nRun 'tipiti --help' for usage.")),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => { eprintln!("tipiti: {msg}"); ExitCode::from(1) }
    }
}
