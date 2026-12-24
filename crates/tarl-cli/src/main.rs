// TARL CLI: create, list, extract, verify, probe, --version, and --help.
use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::UNIX_EPOCH;
use tarl_core::format::{decode_block, encode_block_framed, EncodedBlock};
use tarl_core::{
    ALGO_STORE, ArchiveReader, ArchiveWriter, DEFAULT_BLOCK_SIZE, TRANSFORM_ONTOLOGY_COLUMNAR,
    classify, is_ustar_archive, validate_entry_path, xxh64,
};

const VERSION: &str = "tarl 0.2.0 (rust, tarl-v1 indexed + multi-core + metal-probe + ustar detect)";

fn usage() -> &'static str {
    "Usage: tarl <command> [options]\n\
     \n\
     Commands:\n\
       create <archive.tarl> <path...>        Create an indexed TARL v1 archive\n\
       list <archive>                         List entries (footer/index seek, ustar-aware)\n\
       extract <archive> [-C dir] [entry...]  Extract archive or selected entries safely\n\
       verify <archive.tarl>                  Verify header, index CRC32C, and block XXH64\n\
       probe                                  Benchmark CPU multi-core vs GPU zero-copy\n\
     \n\
     Options:\n\
       -V, --version  Show version information\n\
       -h, --help     Show this help message\n"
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

fn cmd_create(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("usage: tarl create <archive.tarl> <path...>".into());
    }
    let archive_path = Path::new(&args[0]);
    let mut inputs = Vec::new();
    for a in &args[1..] {
        let p = Path::new(a);
        let base = if p.is_dir() { p } else { p };
        collect_files(p, base, &mut inputs)?;
    }
    if inputs.is_empty() {
        return Err("no input files found".into());
    }

    let cores = tarl_hw::available_cores();
    let mut writer = ArchiveWriter::create(archive_path)?;
    let mut total_raw = 0u64;

    for (rel, full_path) in inputs {
        let meta = fs::metadata(&full_path).map_err(|e| format!("stat {}: {e}", full_path.display()))?;
        let mode = meta.permissions().mode();
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);
        let data = fs::read(&full_path).map_err(|e| format!("read {}: {e}", full_path.display()))?;
        let raw_size = data.len() as u64;
        total_raw += raw_size;
        let content_hash = xxh64(&data, 0);
        let kind = classify(&rel, &data);

        let chunks: Vec<Vec<u8>> = if data.is_empty() {
            vec![Vec::new()]
        } else {
            data.chunks(DEFAULT_BLOCK_SIZE).map(|c| c.to_vec()).collect()
        };
        let encoded: Vec<Result<EncodedBlock, String>> = tarl_hw::parallel_map(chunks, cores, |chunk| {
            encode_block_framed(kind, &chunk, 3)
        });
        let mut blocks = Vec::with_capacity(encoded.len());
        for res in encoded {
            blocks.push(res?);
        }
        writer.add_entry_blocks(rel, mode, mtime_ns, raw_size, content_hash, blocks)?;
    }

    let (arch_bytes, nentries) = writer.finish()?;
    let pct = if total_raw > 0 { (arch_bytes as f64 / total_raw as f64) * 100.0 } else { 100.0 };
    println!(
        "created {} ({} entries, {} B -> {} B, {:.2}%, {} cores)",
        archive_path.display(), nentries, total_raw, arch_bytes, pct, cores
    );
    Ok(())
}

fn transform_label(t: u8) -> &'static str {
    match t {
        TRANSFORM_ONTOLOGY_COLUMNAR => "col",
        _ => "raw",
    }
}

fn algo_label(a: u8) -> &'static str {
    match a {
        ALGO_STORE => "store",
        _ => "zstd",
    }
}

fn cmd_list(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("usage: tarl list <archive>".into());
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
            e.raw_size,
            algo_label(e.algo_id),
            transform_label(e.transform_id),
            e.content_xxh64,
            e.path
        );
    }
    Ok(())
}

fn list_ustar(path: &Path) -> Result<(), String> {
    let mut f = File::open(path).map_err(|e| format!("open ustar: {e}"))?;
    let mut hdr = [0u8; 512];
    loop {
        if f.read_exact(&mut hdr).is_err() {
            break;
        }
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = hdr[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = String::from_utf8_lossy(&hdr[..name_end]);
        let size_end = hdr[124..136].iter().position(|&b| b == 0 || b == b' ').unwrap_or(12);
        let size_str = std::str::from_utf8(&hdr[124..124 + size_end]).unwrap_or("0").trim();
        let size = u64::from_str_radix(size_str, 8).unwrap_or(0);
        println!("{:>10}  ustar       {}", size, name);
        let pad = (512 - (size % 512)) % 512;
        let skip = size + pad;
        let mut rem = skip;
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

fn cmd_extract(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("usage: tarl extract <archive.tarl> [-C dir] [entry...]".into());
    }
    let path = Path::new(&args[0]);
    let mut dest = PathBuf::from(".");
    let mut wanted: Vec<String> = Vec::new();
    let mut i = 1usize;
    while i < args.len() {
        if args[i] == "-C" {
            i += 1;
            if i >= args.len() {
                return Err("-C requires a target directory".into());
            }
            dest = PathBuf::from(&args[i]);
        } else {
            wanted.push(args[i].clone());
        }
        i += 1;
    }

    let mut reader = ArchiveReader::open(path)?;
    let targets: Vec<_> = reader
        .entries
        .iter()
        .filter(|e| wanted.is_empty() || wanted.iter().any(|w| w == &e.path))
        .cloned()
        .collect();
    if targets.is_empty() {
        return Err("no matching entries found in archive".into());
    }

    fs::create_dir_all(&dest).map_err(|e| format!("create_dir_all {}: {e}", dest.display()))?;
    for entry in targets {
        validate_entry_path(&entry.path)?;
        let bytes = reader.extract_entry(&entry)?;
        let out_path = dest.join(&entry.path);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
        }
        fs::write(&out_path, &bytes).map_err(|e| format!("write {}: {e}", out_path.display()))?;
        let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(entry.mode & 0o777));
        println!("extracted {} ({} B)", entry.path, bytes.len());
    }
    Ok(())
}

fn cmd_verify(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("usage: tarl verify <archive.tarl>".into());
    }
    let mut reader = ArchiveReader::open(Path::new(&args[0]))?;
    let cores = tarl_hw::available_cores();
    let recs = reader.blocks.clone();
    let mut jobs = Vec::with_capacity(recs.len());
    for rec in recs {
        let payload = reader.read_raw_block(&rec)?;
        jobs.push((rec, payload));
    }
    let results: Vec<Result<(), String>> = tarl_hw::parallel_map(jobs, cores, |(rec, payload)| {
        decode_block(&rec, &payload).map(|_| ())
    });
    for r in results {
        r?;
    }
    println!(
        "OK: {} ({} entries, {} blocks verified across {} cores)",
        args[0], reader.entries.len(), reader.blocks.len(), cores
    );
    Ok(())
}

fn cmd_probe() -> Result<(), String> {
    let r = tarl_hw::probe();
    println!("CPU cores:      {}", r.cpu_cores);
    match &r.gpu_name {
        Some(g) => println!(
            "GPU device:     {} (unified_memory={})",
            g, r.unified_memory
        ),
        None => println!("GPU device:     none"),
    }
    if r.dedup_bytes > 0 {
        let gb = r.dedup_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        println!(
            "Dedup 64 MiB:   CPU {:.2} ms ({:.2} GB/s)",
            r.dedup_cpu_ms,
            gb / (r.dedup_cpu_ms / 1000.0)
        );
        if let Some(gm) = r.dedup_gpu_ms {
            println!(
                "                GPU {:.2} ms ({:.2} GB/s, parity_ok={})",
                gm,
                gb / (gm / 1000.0),
                r.dedup_parity_ok
            );
        }
    }
    println!(
        "Dispatch:       dedup={} | blocks=cpu-{}c | transpose=cpu-1c",
        if r.use_gpu_for_dedup { "gpu-zerocopy" } else { "cpu" },
        r.cpu_cores
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprint!("{}", usage());
        return ExitCode::from(2);
    }
    let res = match args[0].as_str() {
        "-V" | "--version" => {
            println!("{VERSION}");
            Ok(())
        }
        "-h" | "--help" => {
            print!("{}", usage());
            Ok(())
        }
        "create" => cmd_create(&args[1..]),
        "list" => cmd_list(&args[1..]),
        "extract" => cmd_extract(&args[1..]),
        "verify" => cmd_verify(&args[1..]),
        "probe" => cmd_probe(),
        other => Err(format!("unknown command '{other}'\nRun 'tarl --help' for usage.")),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("tarl: {msg}");
            ExitCode::from(1)
        }
    }
}
