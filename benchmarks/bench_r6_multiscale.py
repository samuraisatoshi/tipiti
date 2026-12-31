#!/usr/bin/env python3
"""Multi-scale (500MB, 1GB, 3GB) R6 benchmark across JSON/ECS, SQLite 3, Parquet, and ORC."""
import http.server
import json
import os
import re
import shutil
import socketserver
import sqlite3
import subprocess
import sys
import threading
import time
from pathlib import Path

import duckdb
import pyarrow as pa
import pyarrow.compute as pc
import pyarrow.orc as pa_orc
import pyarrow.parquet as pq

REPO_ROOT = Path(__file__).resolve().parent.parent
TIPITI_BIN = Path(os.environ.get("TIPITI_BIN", str(REPO_ROOT / "target/release/tipiti")))
VFS_BIN = Path(os.environ["TIPITI_VFS_BIN"]) if os.environ.get("TIPITI_VFS_BIN") else None
WORK_ROOT = Path(os.environ.get("TIPITI_WORK", "/tmp/tipiti_multiscale"))
OUT_DIR = REPO_ROOT / "benchmarks/out"
OUT_MD = OUT_DIR / "r6_multiscale_500m_1g_3g.md"
OUT_JSON = OUT_DIR / "r6_multiscale_500m_1g_3g.json"

NEEDLE_TRACE = "deadbeef-1313-4444-8888-needle000777"
NEEDLE_CUST = "cust_vip_999888"
NEEDLE_TS = "2026-12-15T12:00:00Z"
SVCS = ("auth", "billing", "catalog", "checkout", "search", "shipping")
TIERS = [("500MB", 2_000_000), ("1GB", 4_000_000), ("3GB", 12_000_000)]
BATCH = 100_000
SCHEMA = pa.schema([
    ("id", pa.int64()), ("@type", pa.string()), ("ts", pa.string()), ("service", pa.string()),
    ("level", pa.string()), ("status", pa.int32()), ("latency_ms", pa.int32()),
    ("customer_id", pa.string()), ("trace_id", pa.string()), ("amount", pa.int32()), ("payload", pa.string()),
])


class RangeHandler(http.server.BaseHTTPRequestHandler):
    root_dir: Path = WORK_ROOT
    bytes_by_path: dict[str, int] = {}
    reqs_by_path: dict[str, int] = {}
    lock = threading.Lock()

    def log_message(self, fmt, *args):
        return

    def _resolve(self):
        rel = self.path.split("?", 1)[0].lstrip("/")
        p = (self.root_dir / rel).resolve()
        if not str(p).startswith(str(self.root_dir.resolve())) or not p.is_file():
            self.send_response(404); self.end_headers(); return None, None
        return rel, p

    def do_HEAD(self):
        _, p = self._resolve()
        if not p: return
        self.send_response(200)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(p.stat().st_size))
        self.end_headers()

    def do_GET(self):
        rel, p = self._resolve()
        if not p: return
        size = p.stat().st_size
        rng = self.headers.get("Range")
        start, end, status = 0, size - 1, 200
        if rng and rng.startswith("bytes="):
            s_part, e_part = rng[6:].split("-", 1)
            start = int(s_part) if s_part else max(0, size - int(e_part))
            end = int(e_part) if (s_part and e_part) else size - 1
            end = min(end, size - 1)
            status = 206
        length = end - start + 1
        self.send_response(status)
        self.send_header("Accept-Ranges", "bytes")
        if status == 206:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.send_header("Content-Length", str(length))
        self.end_headers()
        with self.lock:
            self.bytes_by_path[rel] = self.bytes_by_path.get(rel, 0) + length
            self.reqs_by_path[rel] = self.reqs_by_path.get(rel, 0) + 1
        with p.open("rb") as fh:
            fh.seek(start)
            rem = length
            while rem > 0:
                chunk = fh.read(min(65536, rem))
                if not chunk: break
                self.wfile.write(chunk)
                rem -= len(chunk)


class ThreadedHTTP(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True


def find_vfs_bin() -> Path:
    if VFS_BIN and VFS_BIN.is_file():
        return VFS_BIN
    cands = list((REPO_ROOT / "target/release/build/tipiti-cli").glob("*/out/random_db_profile-*"))
    cands += list((REPO_ROOT / "target/release/deps").glob("random_db_profile-*"))
    cands = sorted(cands, key=lambda p: p.stat().st_mtime, reverse=True)
    for c in cands:
        if c.is_file() and os.access(c, os.X_OK) and not c.name.endswith(".d"):
            return c
    raise RuntimeError("Release random_db_profile test binary not found; build with cargo test --release --no-run")


def fmt_mb(n: float) -> str:
    return f"{n / 1_048_576:.2f} MiB"


def run_timed(cmd: list[str], env: dict | None = None, check: bool = True) -> tuple[float, subprocess.CompletedProcess]:
    t0 = time.perf_counter()
    res = subprocess.run(cmd, env=env, capture_output=True, text=True, check=check)
    return (time.perf_counter() - t0) * 1000.0, res


def parse_search_stats(stderr: str) -> dict:
    out = {}
    for k in ("sidecar_bytes", "blocks_total", "pruned", "candidates", "decoded", "comp_bytes_read", "raw_bytes_decoded", "matches", "elapsed_ms"):
        m = re.search(rf"\b{k}=(\d+)", stderr)
        if m: out[k] = int(m.group(1))
    m_p = re.search(r"pruned=\d+\s+\(entry=(\d+)\s+inv=(\d+)\s+zone=(\d+)\s+bloom=(\d+)\)", stderr)
    if m_p:
        out["pruned_entry"], out["pruned_inv"], out["pruned_zone"], out["pruned_bloom"] = map(int, m_p.groups())
    return out


def parse_vfs_line(stdout: str) -> dict:
    for ln in stdout.splitlines():
        if ln.startswith("VFS_BENCH:"):
            d = {}
            for tok in ln.split()[1:]:
                k, v = tok.split("=", 1)
                if v.endswith("x"): d[k] = float(v[:-1])
                elif re.fullmatch(r"\d+", v): d[k] = int(v)
                elif re.fullmatch(r"\d+\.\d+", v): d[k] = float(v)
                else: d[k] = v
            return d
    raise RuntimeError(f"VFS_BENCH line missing in:\n{stdout}")


def run_vfs_bench(vfs_bin: Path, arch: Path, raw: Path, entry: str, probes: int, read_len: int) -> dict:
    env = os.environ.copy()
    env.update({
        "TIPITI_VFS_ARCH": str(arch), "TIPITI_VFS_RAW": str(raw), "TIPITI_VFS_ENTRY": entry,
        "TIPITI_VFS_PROBES": str(probes), "TIPITI_VFS_READ_LEN": str(read_len),
        "TIPITI_VFS_CACHE_BYTES": str(16 * 1024 * 1024),
    })
    _, res = run_timed([str(vfs_bin), "bench_vfs_external_file", "--ignored", "--nocapture"], env=env)
    return parse_vfs_line(res.stdout)


def make_batch(start_id: int, count: int, needle_id: int):
    mask = 0xFFFFFFFFFFFFFFFF
    a, b = 0x9E3779B97F4A7C15, 0xBF58476D1CE4E5B9
    ids = list(range(start_id, start_id + count))
    ts_l, typ_l, svc_l, lvl_l, st_l, lat_l, cust_l, tr_l, amt_l, pay_l = ([] for _ in range(10))
    for i in ids:
        if i == needle_id:
            ts_l.append(NEEDLE_TS); typ_l.append("OrderFailedEvent"); svc_l.append("billing")
            lvl_l.append("error"); st_l.append(503); lat_l.append(942); cust_l.append(NEEDLE_CUST)
            tr_l.append(NEEDLE_TRACE); amt_l.append(9999)
            pay_l.append(f"{((i * a) & mask):016x}{((i * b) & mask):016x}{((i ^ 0xA5A55A5A) & mask):016x}{(i & mask):016x}")
            continue
        day = 1 + (i % 28) if False else 1 + int((i * 29) // 12_000_000)
        ts_l.append(f"2026-12-{1 + ((i >> 14) % 29):02d}T{(i >> 8) % 24:02d}:{i % 60:02d}:{(i >> 3) % 60:02d}Z")
        typ_l.append("HeartbeatEvent")
        svc_l.append(SVCS[i % 6])
        lvl_l.append("info")
        st_l.append(200 if (i % 10 != 0) else 201)
        lat_l.append(5 + (i * 17) % 120)
        cust_l.append(f"cust_{i % 50_000:06d}")
        h1 = (i * a) & mask
        h2 = ((i + 1) * b) & mask
        tr_l.append(f"{h1:016x}{h2:016x}")
        amt_l.append(100 + (i * 37) % 9900)
        pay_l.append(f"{(h1 ^ 0x5555555555555555):016x}{(h2 ^ 0x3333333333333333):016x}{((h1 >> 7) ^ h2):016x}{((h2 >> 11) ^ h1):016x}")
    return ids, typ_l, ts_l, svc_l, lvl_l, st_l, lat_l, cust_l, tr_l, amt_l, pay_l


def generate_tier_files(tdir: Path, n_rows: int) -> dict:
    needle_id = n_rows // 2
    ndjson = tdir / "events.ndjson"
    sql_db = tdir / "events.sqlite"
    pq_paths = {c: tdir / f"events_{c}.parquet" for c in ("none", "snappy", "zstd")}
    orc_paths = {c: tdir / f"events_{c}.orc" for c in ("uncompressed", "snappy", "zstd")}

    con = sqlite3.connect(sql_db)
    con.execute("PRAGMA synchronous = OFF;")
    con.execute("PRAGMA journal_mode = OFF;")
    con.execute("PRAGMA temp_store = MEMORY;")
    con.execute("PRAGMA cache_size = -524288;")
    con.execute("PRAGMA page_size = 4096;")
    con.execute("CREATE TABLE events (id INTEGER PRIMARY KEY, type TEXT, ts TEXT, service TEXT, level TEXT, status INTEGER, latency_ms INTEGER, customer_id TEXT, trace_id TEXT, amount INTEGER, payload TEXT);")

    pq_writers = {}
    for c, p in pq_paths.items():
        kw = {"compression": c}
        if c == "zstd": kw["compression_level"] = 3
        pq_writers[c] = pq.ParquetWriter(p, SCHEMA, **kw)
    orc_writers = {c: pa_orc.ORCWriter(p, compression=c) for c, p in orc_paths.items()}

    # Use monotonic day index so Zone Maps prune cleanly on --since/--until.
    t_gen = time.perf_counter()
    with ndjson.open("w", buffering=4 * 1024 * 1024) as fj:
        for start in range(0, n_rows, BATCH):
            cnt = min(BATCH, n_rows - start)
            ids, typ_l, ts_l, svc_l, lvl_l, st_l, lat_l, cust_l, tr_l, amt_l, pay_l = make_batch(start, cnt, needle_id)
            day = 1 + (start * 29) // max(n_rows, 1)
            for idx, i in enumerate(ids):
                if i != needle_id:
                    ts_l[idx] = f"2026-12-{day:02d}T{(i >> 8) % 24:02d}:{i % 60:02d}:{(i >> 3) % 60:02d}Z"
            lines = [
                f'{{"@type":"{ty}","ts":"{ts}","service":"{sv}","level":"{lv}","status":{st},"latency_ms":{la},"customer_id":"{cu}","trace_id":"{tr}","amount":{am},"payload":"{pa_}"}}'
                for ty, ts, sv, lv, st, la, cu, tr, am, pa_ in zip(typ_l, ts_l, svc_l, lvl_l, st_l, lat_l, cust_l, tr_l, amt_l, pay_l)
            ]
            fj.write("\n".join(lines) + "\n")
            con.executemany("INSERT INTO events VALUES (?,?,?,?,?,?,?,?,?,?,?);", zip(ids, typ_l, ts_l, svc_l, lvl_l, st_l, lat_l, cust_l, tr_l, amt_l, pay_l))
            tbl = pa.table({
                "id": pa.array(ids, type=pa.int64()), "@type": pa.array(typ_l), "ts": pa.array(ts_l),
                "service": pa.array(svc_l), "level": pa.array(lvl_l), "status": pa.array(st_l, type=pa.int32()),
                "latency_ms": pa.array(lat_l, type=pa.int32()), "customer_id": pa.array(cust_l),
                "trace_id": pa.array(tr_l), "amount": pa.array(amt_l, type=pa.int32()), "payload": pa.array(pay_l),
            }, schema=SCHEMA)
            for w in pq_writers.values(): w.write_table(tbl, row_group_size=100_000)
            for w in orc_writers.values(): w.write(tbl)
    for w in pq_writers.values(): w.close()
    for w in orc_writers.values(): w.close()
    t_idx = time.perf_counter()
    con.execute("CREATE INDEX idx_cust ON events(customer_id);")
    con.commit()
    con.execute("PRAGMA journal_mode = DELETE;")
    con.close()
    return {
        "ndjson": ndjson, "sqlite": sql_db, "parquet": pq_paths, "orc": orc_paths,
        "gen_ms": (time.perf_counter() - t_gen) * 1000.0,
        "sqlite_idx_ms": (time.perf_counter() - t_idx) * 1000.0,
    }


def bench_ndjson(tdir: Path, ndjson: Path) -> dict:
    raw_b = ndjson.stat().st_size
    rg_ms, rg_res = run_timed(["rg", "-c", NEEDLE_TRACE, str(ndjson)])
    zstd_path = tdir / "events.ndjson.zst"
    z_enc_ms, _ = run_timed(["zstd", "-q", "-f", "-T0", "-3", str(ndjson), "-o", str(zstd_path)])
    z_bytes = zstd_path.stat().st_size
    t0 = time.perf_counter()
    p1 = subprocess.Popen(["zstd", "-dc", str(zstd_path)], stdout=subprocess.PIPE)
    p2 = subprocess.run(["rg", "-c", NEEDLE_TRACE], stdin=p1.stdout, capture_output=True, text=True, check=True)
    p1.stdout.close(); p1.wait()
    z_scan_ms = (time.perf_counter() - t0) * 1000.0

    arch = tdir / "events.tipiti"
    idx = tdir / "events.tipiti.idx"
    res_obj = {
        "raw_B": raw_b, "rg_ms": round(rg_ms, 1), "rg_hits": int(rg_res.stdout.strip() or 0),
        "zstd3_B": z_bytes, "zstd3_enc_ms": round(z_enc_ms, 1), "zstd3_scan_ms": round(z_scan_ms, 1),
        "zstd3_hits": int(p2.stdout.strip() or 0),
    }
    try:
        t_enc, _ = run_timed([str(TIPITI_BIN), "create", "--index", "--block-size", "1M", "--page-size", "128M", str(arch), str(ndjson)])
        res_obj["tipiti_B"] = arch.stat().st_size
        res_obj["idx_B"] = idx.stat().st_size
        res_obj["tipiti_enc_idx_ms"] = round(t_enc, 1)
    except subprocess.CalledProcessError as e:
        res_obj["index_error"] = e.stderr.strip()
        return res_obj

    queries = {
        "Q_uuid": [NEEDLE_TRACE],
        "Q_inv_zone": ["@type=OrderFailedEvent", "status>=500", "latency_ms>900"],
        "Q_time_zone": ["status>=500", "--since", "2026-12-15T00:00:00Z", "--until", "2026-12-15T23:59:59Z"],
    }
    q_res = {}
    for qname, qargs in queries.items():
        try:
            ms_i, r_i = run_timed([str(TIPITI_BIN), "search", str(arch), *qargs, "--stats"])
            st_i = parse_search_stats(r_i.stderr)
            ms_n, r_n = run_timed([str(TIPITI_BIN), "search", str(arch), *qargs, "--no-index", "--stats"])
            st_n = parse_search_stats(r_n.stderr)
            q_res[qname] = {
                "indexed_ms": round(ms_i, 1), "noindex_ms": round(ms_n, 1),
                "indexed": st_i, "noindex": st_n,
                "indexed_lines": len(r_i.stdout.splitlines()), "noindex_lines": len(r_n.stdout.splitlines()),
            }
        except subprocess.CalledProcessError as e:
            q_res[qname] = {"error": e.stderr.strip()}
    res_obj["queries"] = q_res

    RangeHandler.root_dir = tdir
    srv = ThreadedHTTP(("127.0.0.1", 0), RangeHandler)
    port = srv.server_address[1]
    th = threading.Thread(target=srv.serve_forever, daemon=True)
    th.start()
    try:
        url = f"http://127.0.0.1:{port}/events.tipiti"
        RangeHandler.bytes_by_path.clear(); RangeHandler.reqs_by_path.clear()
        ms_hi, r_hi = run_timed([str(TIPITI_BIN), "search", url, NEEDLE_TRACE, "--stats"])
        hi_bytes = dict(RangeHandler.bytes_by_path)
        hi_reqs = dict(RangeHandler.reqs_by_path)
        RangeHandler.bytes_by_path.clear(); RangeHandler.reqs_by_path.clear()
        ms_hn, r_hn = run_timed([str(TIPITI_BIN), "search", url, NEEDLE_TRACE, "--no-index", "--stats"])
        hn_bytes = dict(RangeHandler.bytes_by_path)
        res_obj["http_range"] = {
            "indexed_ms": round(ms_hi, 1), "indexed_bytes": hi_bytes, "indexed_reqs": hi_reqs,
            "indexed_stats": parse_search_stats(r_hi.stderr),
            "noindex_ms": round(ms_hn, 1), "noindex_bytes": hn_bytes,
            "noindex_stats": parse_search_stats(r_hn.stderr),
        }
    except subprocess.CalledProcessError as e:
        res_obj["http_range"] = {"error": e.stderr.strip()}
    finally:
        srv.shutdown(); srv.server_close()

    for f in (zstd_path, arch, idx):
        f.unlink(missing_ok=True)
    return res_obj


def bench_sqlite(tdir: Path, db: Path, vfs_bin: Path, n_rows: int) -> dict:
    raw_b = db.stat().st_size
    q1 = "SELECT count(*), sum(amount) FROM events WHERE customer_id = 'cust_001234';"
    q2_list = ",".join(f"'cust_{(i * 197) % 50_000:06d}'" for i in range(25))
    q2 = f"SELECT count(*), sum(amount) FROM events WHERE customer_id IN ({q2_list});"
    q3_list = ",".join(str((i * 9973 + 42) % n_rows) for i in range(25))
    q3 = f"SELECT count(*), sum(amount) FROM events WHERE id IN ({q3_list});"
    direct = {}
    for qn, q in (("Q1", q1), ("Q2", q2), ("Q3", q3)):
        ms, r = run_timed(["sqlite3", str(db), q])
        direct[qn] = {"ms": round(ms, 2), "out": r.stdout.strip()}

    profiles = {}
    for prof in ("balanced", "fast", "random-db"):
        arch = tdir / f"events_{prof}.tipiti"
        enc_ms, _ = run_timed([str(TIPITI_BIN), "create", "--profile", prof, "--no-dedup", "--page-size", "128M", str(arch), str(db)])
        vfs = run_vfs_bench(vfs_bin, arch, db, "events.sqlite", probes=100, read_len=4096)
        profiles[prof] = {"arch_B": arch.stat().st_size, "enc_ms": round(enc_ms, 1), "vfs": vfs}
        arch.unlink(missing_ok=True)
    return {"raw_B": raw_b, "direct": direct, "profiles": profiles}


def bench_columnar(tdir: Path, paths: dict[str, Path], kind: str, vfs_bin: Path) -> dict:
    out = {}
    for codec, p in paths.items():
        raw_b = p.stat().st_size
        entry = {"raw_B": raw_b}
        if kind == "parquet":
            con = duckdb.connect()
            t0 = time.perf_counter()
            r1 = con.execute(f"SELECT count(*), sum(amount) FROM read_parquet('{p}') WHERE customer_id = 'cust_001234'").fetchone()
            entry["q_cust_ms"] = round((time.perf_counter() - t0) * 1000.0, 1)
            entry["q_cust_out"] = f"{r1[0]}|{r1[1]}"
            t1 = time.perf_counter()
            r2 = con.execute(f"SELECT count(*) FROM read_parquet('{p}') WHERE trace_id = '{NEEDLE_TRACE}'").fetchone()
            entry["q_uuid_ms"] = round((time.perf_counter() - t1) * 1000.0, 1)
            entry["q_uuid_hits"] = int(r2[0])
            con.close()
        else:
            t0 = time.perf_counter()
            tbl = pa_orc.ORCFile(p).read(columns=["customer_id", "amount"])
            filt = tbl.filter(pc.equal(tbl["customer_id"], "cust_001234"))
            entry["q_cust_ms"] = round((time.perf_counter() - t0) * 1000.0, 1)
            entry["q_cust_out"] = f"{filt.num_rows}|{pc.sum(filt['amount']).as_py()}"
            t1 = time.perf_counter()
            tbl2 = pa_orc.ORCFile(p).read(columns=["trace_id"])
            entry["q_uuid_hits"] = int(pc.sum(pc.equal(tbl2["trace_id"], NEEDLE_TRACE).cast(pa.int64())).as_py() or 0)
            entry["q_uuid_ms"] = round((time.perf_counter() - t1) * 1000.0, 1)

        tip = {}
        for prof in ("balanced", "random-db"):
            arch = tdir / f"{kind}_{codec}_{prof}.tipiti"
            enc_ms, _ = run_timed([str(TIPITI_BIN), "create", "--profile", prof, "--no-dedup", "--page-size", "128M", str(arch), str(p)])
            info = {"arch_B": arch.stat().st_size, "enc_ms": round(enc_ms, 1)}
            if codec in ("none", "uncompressed", "snappy"):
                info["vfs"] = run_vfs_bench(vfs_bin, arch, p, p.name, probes=50, read_len=65536)
            tip[prof] = info
            arch.unlink(missing_ok=True)
        entry["tipiti"] = tip
        out[codec] = entry
    return out


def _sh(cmd: list[str]) -> str:
    try:
        return subprocess.check_output(cmd, text=True, stderr=subprocess.DEVNULL).strip()
    except Exception:
        return "unknown"


def collect_hardware_info() -> dict:
    uname = _sh(["uname", "-srm"])
    if sys.platform == "darwin":
        model, cpu = _sh(["sysctl", "-n", "hw.model"]), _sh(["sysctl", "-n", "machdep.cpu.brand_string"])
        cores, ram_b = _sh(["sysctl", "-n", "hw.ncpu"]), _sh(["sysctl", "-n", "hw.memsize"])
        os_ver = f"{_sh(['sw_vers', '-productName'])} {_sh(['sw_vers', '-productVersion'])} ({_sh(['sw_vers', '-buildVersion'])})"
        disk_raw = _sh(["diskutil", "info", "/"])
        storage = ", ".join(ln.split(":", 1)[1].strip() for ln in disk_raw.splitlines() if any(k in ln for k in ("Protocol:", "Disk Size:", "File System Personality:"))) or "unknown"
    else:
        model = _sh(["sh", "-c", "tr -d '\\0' </proc/device-tree/model 2>/dev/null || uname -m"])
        cpu = _sh(["sh", "-c", "awk -F: '/Model name|model name/{gsub(/^ +/,\"\",$2); print $2; exit}' /proc/cpuinfo"])
        cores = str(os.cpu_count() or 1)
        ram_kib = _sh(["sh", "-c", "awk '/MemTotal/{print $2}' /proc/meminfo"])
        ram_b = str(int(ram_kib) * 1024) if ram_kib.isdigit() else "0"
        os_ver, storage = _sh(["sh", "-c", ". /etc/os-release 2>/dev/null && echo $PRETTY_NAME || uname -o"]), _sh(["findmnt", "-n", "-o", "SOURCE,FSTYPE", "/"])
    ram_gib = f"{int(ram_b) / (1024**3):.2f} GiB" if ram_b.isdigit() and int(ram_b) > 0 else "unknown"
    probe = _sh([str(TIPITI_BIN), "probe"])
    dispatch = next((ln.split(":", 1)[1].strip() for ln in probe.splitlines() if ln.startswith("Dispatch:")), "unknown")
    return {"os": os_ver, "kernel": uname, "model": model, "cpu": cpu, "cores": cores, "ram": ram_gib, "storage": storage, "rustc": _sh(["rustc", "--version"]), "probe_dispatch": dispatch}


def render_markdown(data: dict) -> str:
    hw = data.get("hardware", {})
    lines = [
        "# Tipiti R6 (`v1.10.0`) — Multi-Scale Benchmark (`500 MB` / `1 GB` / `3 GB`)",
        "",
        f"- **Date (UTC):** `{data['date_utc']}`",
        f"- **Hardware:** `{hw.get('model','?')}` | `{hw.get('cpu','?')}` (`{hw.get('cores','?')}` cores) | `{hw.get('ram','?')}` RAM | `{hw.get('storage','?')}`",
        f"- **OS / Kernel:** `{hw.get('os','?')}` (`{hw.get('kernel','?')}`) | `{hw.get('rustc','?')}`",
        f"- **Tipiti / Dispatch:** `{data['tipiti_version']}` | `{hw.get('probe_dispatch','?')}`",
        f"- **Engines:** `duckdb {data['duckdb_version']}`, `pyarrow {data['pyarrow_version']}`, `sqlite3 {data['sqlite_version']}`",
        "",
    ]
    for tier in data["tiers"]:
        tname, nrows = tier["tier"], tier["rows"]
        lines += [f"## Tier `{tname}` (`{nrows:,}` rows)", ""]
        nd = tier["ndjson"]
        lines += [f"### JSON / Elasticsearch-style ECS NDJSON (`{fmt_mb(nd['raw_B'])}`)", ""]
        if "index_error" in nd:
            lines += [f"- **INDEX ERROR:** `{nd['index_error']}`", ""]
        else:
            lines += [
                "| Method | Stored Size (% Raw) | Sidecar `.idx` (% Raw) | Encode (ms) | `Q_uuid` Wall (ms) | Blocks / Bytes Read |",
                "| --- | ---: | ---: | ---: | ---: | --- |",
                f"| Raw `rg` | {fmt_mb(nd['raw_B'])} (100.00%) | — | — | {nd['rg_ms']} | full scan ({nd['rg_hits']} hits) |",
                f"| `zstd -3` + `rg` | {fmt_mb(nd['zstd3_B'])} ({nd['zstd3_B']/nd['raw_B']*100:.2f}%) | — | {nd['zstd3_enc_ms']} | {nd['zstd3_scan_ms']} | full stream ({nd['zstd3_hits']} hits) |",
                f"| `tipiti --no-index` | {fmt_mb(nd['tipiti_B'])} ({nd['tipiti_B']/nd['raw_B']*100:.2f}%) | — | {nd['tipiti_enc_idx_ms']} | {nd['queries']['Q_uuid']['noindex_ms']} | {nd['queries']['Q_uuid']['noindex'].get('decoded')}/{nd['queries']['Q_uuid']['noindex'].get('blocks_total')} ({fmt_mb(nd['queries']['Q_uuid']['noindex'].get('comp_bytes_read',0))}) |",
                f"| **`tipiti` + `.idx`** | {fmt_mb(nd['tipiti_B'])} ({nd['tipiti_B']/nd['raw_B']*100:.2f}%) | {fmt_mb(nd['idx_B'])} ({nd['idx_B']/nd['raw_B']*100:.2f}%) | {nd['tipiti_enc_idx_ms']} | **{nd['queries']['Q_uuid']['indexed_ms']}** | **{nd['queries']['Q_uuid']['indexed'].get('decoded')}/{nd['queries']['Q_uuid']['indexed'].get('blocks_total')}** ({fmt_mb(nd['queries']['Q_uuid']['indexed'].get('comp_bytes_read',0))}) |",
                "",
            ]
            for qn in ("Q_inv_zone", "Q_time_zone"):
                q = nd["queries"][qn]
                if "error" in q:
                    lines.append(f"- `{qn}`: ERROR `{q['error']}`")
                else:
                    lines.append(f"- **`{qn}`:** indexed `{q['indexed_ms']} ms` ({q['indexed'].get('decoded')}/{q['indexed'].get('blocks_total')} blks, {q['indexed_lines']} matches) vs `--no-index` `{q['noindex_ms']} ms`")
            hr = nd.get("http_range", {})
            if "indexed_bytes" in hr:
                arch_f = hr["indexed_bytes"].get("events.tipiti", 0)
                idx_f = hr["indexed_bytes"].get("events.tipiti.idx", 0)
                full_f = hr["noindex_bytes"].get("events.tipiti", 0)
                lines.append(f"- **HTTP Range (`Q_uuid`):** indexed archive `{arch_f:,} B` + `.idx` `{idx_f:,} B` ({hr['indexed_ms']} ms) vs `--no-index` `{full_f:,} B` ({hr['noindex_ms']} ms)")
            lines.append("")

        sq = tier["sqlite"]
        lines += [f"### SQLite 3 (`{fmt_mb(sq['raw_B'])}`, 100 Cold `4 KiB` `VirtualFs` Probes)", ""]
        lines += [f"- Direct SQLite 3: `Q1={sq['direct']['Q1']['ms']} ms` (`{sq['direct']['Q1']['out']}`), `Q2={sq['direct']['Q2']['ms']} ms`, `Q3={sq['direct']['Q3']['ms']} ms`", ""]
        lines += ["| Profile | Archive (% Raw) | Blocks | Encode (ms) | Avg Decoded | Read Amp | 100 Reads (ms) | p50 / p95 (ms) |", "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"]
        for prof in ("balanced", "fast", "random-db"):
            p = sq["profiles"][prof]; v = p["vfs"]
            lines.append(f"| `{prof}` | {fmt_mb(p['arch_B'])} ({p['arch_B']/sq['raw_B']*100:.2f}%) | {v['blocks']} | {p['enc_ms']} | {v['avg_decoded_B']:,} B | {v['read_amp']:.1f}× | {v['total_ms']} | {v['p50_ms']} / {v['p95_ms']} |")
        lines.append("")

        for kind, title in (("parquet", "Apache Parquet (DuckDB Queries)"), ("orc", "Apache ORC (PyArrow Queries)")):
            col = tier[kind]
            lines += [f"### {title}", ""]
            lines += ["| Codec | Native Size | `q_cust` (ms) | `q_uuid` (ms) | `tipiti balanced` (% Native) | `tipiti random-db` (% Native) | `random-db` vs `balanced` `64 KiB` Read Amp (p50) |", "| --- | ---: | ---: | ---: | ---: | ---: | --- |"]
            for codec, e in col.items():
                tb = e["tipiti"]["balanced"]; tr = e["tipiti"]["random-db"]
                amp_s = "—"
                if "vfs" in tr and "vfs" in tb:
                    amp_s = f"`{tr['vfs']['read_amp']:.1f}×` (`{tr['vfs']['p50_ms']} ms`) vs `{tb['vfs']['read_amp']:.1f}×` (`{tb['vfs']['p50_ms']} ms`)"
                lines.append(f"| `{codec}` | {fmt_mb(e['raw_B'])} | {e['q_cust_ms']} | {e['q_uuid_ms']} | {fmt_mb(tb['arch_B'])} ({tb['arch_B']/e['raw_B']*100:.2f}%) | {fmt_mb(tr['arch_B'])} ({tr['arch_B']/e['raw_B']*100:.2f}%) | {amp_s} |")
            lines.append("")
    return "\n".join(lines)


def main():
    vfs_bin = find_vfs_bin()
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    WORK_ROOT.mkdir(parents=True, exist_ok=True)
    only = set(os.environ["TIPITI_TIERS"].split(",")) if os.environ.get("TIPITI_TIERS") else None
    results = {
        "date_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "tipiti_version": subprocess.check_output([str(TIPITI_BIN), "--version"], text=True).strip(),
        "duckdb_version": duckdb.__version__,
        "pyarrow_version": pa.__version__,
        "sqlite_version": sqlite3.sqlite_version,
        "hardware": collect_hardware_info(),
        "tiers": [],
    }
    try:
        for tname, nrows in TIERS:
            if only and tname not in only: continue
            tdir = WORK_ROOT / tname
            shutil.rmtree(tdir, ignore_errors=True)
            tdir.mkdir(parents=True, exist_ok=True)
            print(f"==> [{tname}] Generating {nrows:,} rows...", flush=True)
            try:
                files = generate_tier_files(tdir, nrows)
                print(f"    generated in {files['gen_ms']/1000:.1f}s (sqlite idx {files['sqlite_idx_ms']/1000:.1f}s)", flush=True)
                print(f"==> [{tname}] Benchmarking JSON/ECS NDJSON...", flush=True)
                nd_res = bench_ndjson(tdir, files["ndjson"])
                print(f"==> [{tname}] Benchmarking SQLite 3...", flush=True)
                sq_res = bench_sqlite(tdir, files["sqlite"], vfs_bin, nrows)
                print(f"==> [{tname}] Benchmarking Parquet...", flush=True)
                pq_res = bench_columnar(tdir, files["parquet"], "parquet", vfs_bin)
                print(f"==> [{tname}] Benchmarking ORC...", flush=True)
                orc_res = bench_columnar(tdir, files["orc"], "orc", vfs_bin)
                results["tiers"].append({
                    "tier": tname, "rows": nrows, "gen_ms": round(files["gen_ms"], 1),
                    "sqlite_idx_ms": round(files["sqlite_idx_ms"], 1),
                    "ndjson": nd_res, "sqlite": sq_res, "parquet": pq_res, "orc": orc_res,
                })
                OUT_JSON.write_text(json.dumps(results, indent=2))
                OUT_MD.write_text(render_markdown(results))
                print(f"==> [{tname}] Done! Progress saved to {OUT_MD}", flush=True)
            finally:
                shutil.rmtree(tdir, ignore_errors=True)
    finally:
        shutil.rmtree(WORK_ROOT, ignore_errors=True)
    print(f"==> ALL TIERS COMPLETE: {OUT_MD}", flush=True)


if __name__ == "__main__":
    main()

