// CLI subcommands for .tipiti.idx sidecar indexing and block-pruned local/remote search.
use crate::crypto_cli::{CryptoOpenArgs, parse_open_crypto_flag};
use crate::remote_cli::{self, RemoteOpenArgs, display_target, is_remote_target, open_archive_target, parse_remote_flag};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tipiti_core::{
    ArchiveCipher, ArchiveFingerprint, ArchiveReader, SearchExecOptions, SearchIndex,
    SearchIndexHeader, SearchQuery, build_search_index, execute_search_with_options, format_size,
    parse_iso8601_millis, parse_query_clauses,
};

fn next_val<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    *i += 1;
    args.get(*i).map(|s| s.as_str()).ok_or_else(|| format!("{flag} requires a value"))
}

pub fn default_sidecar_path(archive: &Path) -> PathBuf {
    let mut s = archive.as_os_str().to_os_string();
    s.push(".idx");
    PathBuf::from(s)
}

fn default_remote_sidecar_uri(archive_uri: &str) -> Result<String, String> {
    if archive_uri.contains('?') || archive_uri.contains('#') {
        return Err("remote URI has query/fragment; specify explicit --index <sidecar-url>".into());
    }
    Ok(format!("{archive_uri}.idx"))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp_path = PathBuf::from(tmp);
    fs::write(&tmp_path, bytes).map_err(|e| format!("write {}: {e}", tmp_path.display()))?;
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("rename {} -> {}: {e}", tmp_path.display(), path.display())
    })
}

fn open_local_with_known_cipher(
    archive: &Path,
    cipher: Option<Arc<dyn ArchiveCipher>>,
) -> Result<ArchiveReader, String> {
    let c = cipher.clone();
    ArchiveReader::open_with_cipher_opener(archive, tipiti_core::ReaderLimits::default(), move |_, _| {
        c.ok_or_else(|| "missing cipher to index newly encrypted archive".into())
    })
}



/// Builds `<archive>.idx` using an already-instantiated `ArchiveCipher` (supports PQC create --index).
pub fn build_index_with_cipher(
    archive: &Path,
    cipher: Option<Arc<dyn ArchiveCipher>>,
    threads: usize,
) -> Result<(), String> {
    let reader = open_local_with_known_cipher(archive, cipher)?;
    let idx_path = default_sidecar_path(archive);
    let idx = build_search_index(&reader, threads)?;
    let bytes = idx.to_bytes(reader.cipher().map(|c| c.as_ref()))?;
    write_atomic(&idx_path, &bytes)?;
    println!(
        "indexed {} ({} blocks, {} inv terms, {} B -> {})",
        idx_path.display(), idx.blocks.len(), idx.inverted.len(), bytes.len(), format_size(bytes.len() as u64)
    );
    Ok(())
}

fn read_sidecar_bytes(target: &str, remote: &RemoteOpenArgs) -> Result<Vec<u8>, String> {
    if is_remote_target(target) {
        #[cfg(feature = "remote")]
        {
            let mut cfg = tipiti_remote::RemoteConfig::default();
            if let Some(t) = remote.timeout_secs { cfg.timeout_secs = t; }
            if let Some(r) = remote.retries { cfg.retries = r; }
            if let Some(c) = remote.concurrency { cfg.concurrency = c; }
            cfg.allow_insecure_http = remote.allow_insecure_http;
            cfg.no_sign_request = remote.no_sign_request;
            cfg.s3_endpoint = remote.s3_endpoint.clone();
            cfg.s3_region = remote.s3_region.clone();
            cfg.s3_path_style = remote.s3_path_style;
            let src = tipiti_remote::open_remote_source(target, cfg)?;
            let len = usize::try_from(src.len()).map_err(|_| "remote sidecar index exceeds address space")?;
            if len > tipiti_core::search_index::DEFAULT_MAX_IDX_BYTES {
                return Err("remote sidecar index exceeds safety size limit".into());
            }
            let mut buf = vec![0u8; len];
            src.read_exact_at(0, &mut buf)?;
            Ok(buf)
        }
        #[cfg(not(feature = "remote"))]
        {
            let _ = remote;
            Err("remote sidecar URIs require tipiti built with the 'remote' feature".into())
        }
    } else {
        let _ = remote;
        fs::read(target).map_err(|e| {
            format!("read index '{target}': {e} (run `tipiti index build <archive>` or pass --no-index)")
        })
    }
}

fn parse_bound_ts(raw: &str, flag: &str) -> Result<i64, String> {
    if let Some(ms) = parse_iso8601_millis(raw) {
        return Ok(ms);
    }
    if raw.len() == 10 {
        let suffix = if flag == "--until" { "T23:59:59.999Z" } else { "T00:00:00.000Z" };
        if let Some(ms) = parse_iso8601_millis(&format!("{raw}{suffix}")) {
            return Ok(ms);
        }
    }
    Err(format!("invalid timestamp '{raw}' for {flag} (expected ISO-8601, e.g. 2026-12-28T10:00:00Z)"))
}

pub fn cmd_index(args: &[String]) -> Result<(), String> {
    let sub = args.first().map(|s| s.as_str()).ok_or("usage: tipiti index <build|info> ...")?;
    match sub {
        "build" => cmd_index_build(&args[1..]),
        "info" => cmd_index_info(&args[1..]),
        other => Err(format!("unknown index subcommand '{other}' (expected build|info)")),
    }
}

fn cmd_index_build(args: &[String]) -> Result<(), String> {
    let mut out_path: Option<PathBuf> = None;
    let mut threads: Option<usize> = None;
    let mut crypto = CryptoOpenArgs::default();
    let mut pos = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => out_path = Some(PathBuf::from(next_val(args, &mut i, "-o")?)),
            "--threads" => {
                let n: usize = next_val(args, &mut i, "--threads")?.parse().map_err(|_| "invalid --threads")?;
                if n == 0 { return Err("--threads must be >= 1".into()); }
                threads = Some(n);
            }
            f @ ("--identity" | "--passphrase" | "--passphrase-file") => {
                parse_open_crypto_flag(f, next_val(args, &mut i, f)?, &mut crypto)?;
            }
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for index build")),
            p => pos.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if pos.len() != 1 {
        return Err("usage: tipiti index build <archive.tipiti> [-o <out.idx>] [--threads N]".into());
    }
    let archive = pos.remove(0);
    let target = out_path.unwrap_or_else(|| default_sidecar_path(&archive));
    let reader = crate::crypto_cli::open_archive_with_crypto(&archive, &crypto)?;
    let cores = threads.unwrap_or_else(|| tipiti_hw::available_cores().max(1));
    let t0 = std::time::Instant::now();
    let idx = build_search_index(&reader, cores)?;
    let bytes = idx.to_bytes(reader.cipher().map(|c| c.as_ref()))?;
    write_atomic(&target, &bytes)?;
    let enc_lbl = if reader.is_encrypted() { ", encrypted=tpqe-v1" } else { "" };
    println!(
        "indexed {} -> {} ({} / {} blocks, {} inv terms, {} zone fields, {} B ({}){}, {} ms, {} cores)",
        archive.display(), target.display(), idx.blocks.len(), reader.blocks.len(),
        idx.inverted.len(), idx.field_names.len(), bytes.len(), format_size(bytes.len() as u64),
        enc_lbl, t0.elapsed().as_millis(), cores
    );
    Ok(())
}

fn cmd_index_info(args: &[String]) -> Result<(), String> {
    let mut archive: Option<PathBuf> = None;
    let mut crypto = CryptoOpenArgs::default();
    let mut pos = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--archive" => archive = Some(PathBuf::from(next_val(args, &mut i, "--archive")?)),
            f @ ("--identity" | "--passphrase" | "--passphrase-file") => {
                parse_open_crypto_flag(f, next_val(args, &mut i, f)?, &mut crypto)?;
            }
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for index info")),
            p => pos.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if pos.len() != 1 {
        return Err("usage: tipiti index info <file.tipiti.idx> [--archive <archive.tipiti>]".into());
    }
    let idx_path = pos.remove(0);
    let raw = fs::read(&idx_path).map_err(|e| format!("read {}: {e}", idx_path.display()))?;
    let hdr = SearchIndexHeader::parse(&raw)?;
    println!("Index:          {} ({} B)", idx_path.display(), raw.len());
    println!("Format:         TIDX v1 (encrypted={}, zstd={})", hdr.is_encrypted(), (hdr.flags & tipiti_core::FLAG_IDX_ZSTD) != 0);
    println!("Indexed blocks: {} / {} archive blocks ({} entries)", hdr.indexed_block_count, hdr.fingerprint.block_count, hdr.fingerprint.entry_count);
    println!("Payload:        {} B raw -> {} B stored", hdr.payload_raw_len, hdr.payload_stored_len);
    println!("Bound fp:       len={} hcrc=0x{:08x} icrc=0x{:08x}", hdr.fingerprint.file_len, hdr.fingerprint.header_crc32c, hdr.fingerprint.index_crc32c);
    if let Some(arch_path) = archive {
        let reader = crate::crypto_cli::open_archive_with_crypto(&arch_path, &crypto)?;
        let fp: ArchiveFingerprint = reader.fingerprint();
        let status = if fp == hdr.fingerprint { "MATCH" } else { "DRIFT (rebuild required)" };
        println!("Archive check:  {status}");
        if fp != hdr.fingerprint {
            return Err("sidecar fingerprint does not match archive".into());
        }
    }
    Ok(())
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

pub fn cmd_search(args: &[String]) -> Result<(), String> {
    let mut index_target: Option<String> = None;
    let mut since_ms: Option<i64> = None;
    let mut until_ms: Option<i64> = None;
    let mut entry_filter: Option<String> = None;
    let mut limit: Option<usize> = None;
    let mut threads: Option<usize> = None;
    let mut mem_limit: Option<u64> = None;
    let (mut count_only, mut json_out, mut show_stats, mut no_index) = (false, false, false, false);
    let mut crypto = CryptoOpenArgs::default();
    let mut remote = RemoteOpenArgs::default();
    let mut pos = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--index" => index_target = Some(next_val(args, &mut i, "--index")?.to_string()),
            "--since" => since_ms = Some(parse_bound_ts(next_val(args, &mut i, "--since")?, "--since")?),
            "--until" => until_ms = Some(parse_bound_ts(next_val(args, &mut i, "--until")?, "--until")?),
            "--entry" => entry_filter = Some(next_val(args, &mut i, "--entry")?.to_string()),
            "--limit" => {
                let n: usize = next_val(args, &mut i, "--limit")?.parse().map_err(|_| "invalid --limit")?;
                limit = Some(n);
            }
            "--threads" => {
                let n: usize = next_val(args, &mut i, "--threads")?.parse().map_err(|_| "invalid --threads")?;
                if n == 0 { return Err("--threads must be >= 1".into()); }
                threads = Some(n);
            }
            "--memory-limit" => {
                let m = tipiti_core::parse_size(next_val(args, &mut i, "--memory-limit")?)?;
                if m < 1024 * 1024 { return Err("--memory-limit must be >= 1M".into()); }
                mem_limit = Some(m);
            }
            "--count" => count_only = true,
            "--json" => json_out = true,
            "--stats" => show_stats = true,
            "--no-index" => no_index = true,
            f @ ("--identity" | "--passphrase" | "--passphrase-file") => {
                parse_open_crypto_flag(f, next_val(args, &mut i, f)?, &mut crypto)?;
            }
            f if parse_remote_flag(f, args, &mut i, &mut remote)? => {}
            "--" => { pos.extend(args[i + 1..].iter().cloned()); break; }
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for search")),
            p => pos.push(p.to_string()),
        }
        i += 1;
    }
    if pos.is_empty() {
        return Err("usage: tipiti search <archive|uri> [query...] [--since ISO] [--until ISO] [--threads N] [--memory-limit SIZE] [--no-index]".into());
    }
    let archive_target = pos.remove(0);
    let clauses = parse_query_clauses(&pos)?;
    if clauses.is_empty() && since_ms.is_none() && until_ms.is_none() && entry_filter.is_none() {
        return Err("search requires at least one query token, --since/--until, or --entry".into());
    }
    let plan = tipiti_hw::governor::active_plan(&tipiti_hw::governor::UserLimits {
        max_threads: threads,
        max_ram: mem_limit,
        ..Default::default()
    });
    let eff_threads = plan.effective_threads;
    let eff_mem = mem_limit.unwrap_or_else(|| (plan.effective_ram_budget / 2).max(16 * 1024 * 1024));
    if remote.concurrency.is_none() && eff_threads > 1 {
        remote.concurrency = Some(eff_threads.min(8));
    }
    let query = SearchQuery { clauses, since_ms, until_ms, entry_filter, limit };
    let reader = open_archive_target(&archive_target, &crypto, &remote)?;
    let mut sidecar_bytes_fetched = 0usize;
    let index = if no_index {
        None
    } else {
        let idx_loc = match index_target {
            Some(explicit) => explicit,
            None if is_remote_target(&archive_target) => default_remote_sidecar_uri(&archive_target)?,
            None => default_sidecar_path(Path::new(&archive_target)).to_string_lossy().into_owned(),
        };
        let raw = read_sidecar_bytes(&idx_loc, &remote)?;
        sidecar_bytes_fetched = raw.len();
        let fp = reader.fingerprint();
        Some(SearchIndex::from_bytes(&raw, &fp, reader.cipher().map(|c| c.as_ref()))?)
    };

    let report = execute_search_with_options(
        &reader, index.as_ref(), &query,
        SearchExecOptions { threads: eff_threads, memory_limit: eff_mem },
    )?;
    if count_only {
        println!("{}", report.stats.total_matches);
    } else if json_out {
        for m in &report.matches {
            println!(
                "{{\"entry\":\"{}\",\"block\":{},\"line\":\"{}\"}}",
                json_escape(&m.entry), m.block_idx, json_escape(&m.line)
            );
        }
    } else {
        for m in &report.matches {
            println!("{}: {}", m.entry, m.line);
        }
    }
    if show_stats {
        let s = &report.stats;
        let pruned_total = s.pruned_entry + s.pruned_inverted + s.pruned_zonemap + s.pruned_bloom;
        eprintln!(
            "stats: target={} index={} sidecar_bytes={} blocks_total={} indexed={} pruned={} (entry={} inv={} zone={} bloom={}) candidates={} decoded={} comp_bytes_read={} raw_bytes_decoded={} matches={} threads={} elapsed_ms={}",
            display_target(&archive_target), s.used_index, sidecar_bytes_fetched,
            s.total_blocks, s.indexed_blocks, pruned_total,
            s.pruned_entry, s.pruned_inverted, s.pruned_zonemap, s.pruned_bloom,
            s.candidate_blocks, s.blocks_decoded, s.compressed_bytes_read, s.raw_bytes_decoded,
            s.total_matches, eff_threads, s.elapsed_ms
        );
    }
    let _ = remote_cli::is_remote_target(&archive_target);
    Ok(())
}

