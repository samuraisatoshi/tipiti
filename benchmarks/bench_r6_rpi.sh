#!/usr/bin/env bash
# Self-contained Raspberry Pi 4 validation & benchmark for Tipiti R6 (v1.10.0):
#   Phase 2: Live Linux loopback NFSv3 `tipiti mount` + sqlite3 (?mode=ro&immutable=1)
#   Phase 1: `.tipiti.idx` sidecar search (local + TPQE v1 encryption parity)
set -euo pipefail
export LC_ALL=C
export LC_NUMERIC=C
export PATH="$HOME/.cargo/bin:$HOME/.linuxbrew/bin:/usr/sbin:/sbin:$PATH"

NO_SUDO=0
for arg in "$@"; do
  case "$arg" in
    --no-sudo) NO_SUDO=1 ;;
    *) echo "ERROR: unknown argument: $arg (usage: $0 [--no-sudo])" >&2; exit 2 ;;
  esac
done
if [[ "$NO_SUDO" -eq 0 && ! -t 0 ]] && ! sudo -n true 2>/dev/null; then
  echo "==> Non-interactive shell without passwordless sudo detected; enabling --no-sudo."
  NO_SUDO=1
fi

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

TIPITI_BIN="${TIPITI_BIN:-$REPO_ROOT/target/release/tipiti}"
WORK="${WORK:-/tmp/tipiti_r6_rpi}"
MNT="$WORK/mnt"
NFS_PORT="${NFS_PORT:-12049}"
OUT_MD="${OUT_MD:-$REPO_ROOT/benchmarks/out/r6_rpi4_live_mount.md}"
SRV_PID=""

cleanup() {
  if [[ "${NO_SUDO:-0}" -eq 0 && -n "${MNT:-}" ]] && mountpoint -q "$MNT" 2>/dev/null; then
    sudo umount -l "$MNT" 2>/dev/null || true
  fi
  if [[ -n "${SRV_PID:-}" ]]; then
    kill "$SRV_PID" 2>/dev/null || true
    wait "$SRV_PID" 2>/dev/null || true
    SRV_PID=""
  fi
  if [[ -n "${WORK:-}" && -d "$WORK" ]]; then
    rm -rf "$WORK" 2>/dev/null || true
  fi
}
trap cleanup EXIT INT TERM

# --- Preflight ---
MISSING=()
for tool in sqlite3 python3; do
  command -v "$tool" >/dev/null 2>&1 || MISSING+=("$tool")
done
if [[ "$NO_SUDO" -eq 0 && ! -x /sbin/mount.nfs && ! -x /usr/sbin/mount.nfs ]]; then
  MISSING+=("nfs-common")
fi
if [[ ${#MISSING[@]} -gt 0 ]]; then
  echo "ERROR: missing required tools: ${MISSING[*]}" >&2
  echo "Install on Debian/Raspberry Pi OS: sudo apt-get update && sudo apt-get install -y sqlite3 nfs-common python3" >&2
  exit 1
fi

if [[ "$NO_SUDO" -eq 0 ]]; then
  echo "==> Requesting sudo credentials once for NFSv3 loopback mount and drop_caches..."
  sudo -v
else
  echo "==> Running in --no-sudo mode (live sudo mount -t nfs & drop_caches skipped)."
fi

if [[ ! -x "$TIPITI_BIN" ]]; then
  echo "==> Building tipiti release binary (-j 4)..."
  cargo build --release -j 4
fi

mkdir -p "$WORK" "$MNT" "$(dirname "$OUT_MD")"

HOST_INFO="$(uname -srm)"
SQLITE_VER="$(sqlite3 --version | awk '{print $1}')"
TIPITI_VER="$("$TIPITI_BIN" --version)"
CPU_MODEL="$(awk -F: '/Model|model name/{gsub(/^ +/,"",$2); print $2; exit}' /proc/cpuinfo || echo unknown)"
CPU_MAX_MHZ="$(lscpu 2>/dev/null | awk -F: '/CPU max MHz/{gsub(/^ +/,"",$2); print $2 " MHz"; exit}' || echo unknown)"
RAM_MIB="$(awk '/MemTotal/{printf "%.0f", $2/1024}' /proc/meminfo)"
STORAGE_INFO="$(findmnt -n -o SOURCE,FSTYPE / 2>/dev/null || echo unknown)"
RUSTC_VER="$(rustc --version 2>/dev/null || echo unknown)"
PROBE_DISPATCH="$("$TIPITI_BIN" probe 2>/dev/null | awk -F': ' '/^Dispatch:/{print $2; exit}' || echo unknown)"

echo "==> Host: $HOST_INFO | $CPU_MODEL | ${RAM_MIB} MiB RAM | max ${CPU_MAX_MHZ} | ${STORAGE_INFO} | sqlite3 $SQLITE_VER"
echo "==> Toolchain: $RUSTC_VER | $PROBE_DISPATCH"
echo "==> Binary: $TIPITI_VER"

# --- Generate 250,000-row SQLite 3 database (~26.5 MiB) ---
DB="$WORK/orders.sqlite"
echo "==> Generating 250,000-row SQLite 3 database at $DB..."
python3 - "$DB" <<'PY'
import sqlite3, sys
db_path = sys.argv[1]
con = sqlite3.connect(db_path)
con.execute("PRAGMA page_size = 4096;")
con.execute("PRAGMA journal_mode = DELETE;")
con.execute("CREATE TABLE orders (id INTEGER PRIMARY KEY, customer_id TEXT, amount INTEGER, payload TEXT);")
rows = []
for i in range(250_000):
    cid = f"cust_{i % 5000:06d}"
    amt = 100 + ((i * 37) % 9900)
    h = ((i * 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF)
    pad = f"{h:032x}{(i ^ 0xA5A55A5A):032x}"
    rows.append((i, cid, amt, pad))
    if len(rows) >= 10_000:
        con.executemany("INSERT INTO orders VALUES (?, ?, ?, ?);", rows)
        rows.clear()
if rows:
    con.executemany("INSERT INTO orders VALUES (?, ?, ?, ?);", rows)
con.execute("CREATE INDEX idx_cust ON orders(customer_id);")
con.commit()
con.close()
PY

DB_BYTES="$(stat -c%s "$DB")"
echo "==> SQLite DB size: $DB_BYTES B ($(python3 -c "print(f'{$DB_BYTES/1048576:.2f}')") MiB)"

echo "==> Checking tipiti inspect output on SQLite 3 DB..."
INSPECT_OUT="$("$TIPITI_BIN" inspect "$DB")"
echo "$INSPECT_OUT"
echo "$INSPECT_OUT" | grep -q "sqlite3"
echo "$INSPECT_OUT" | grep -q "random-db"
echo "$INSPECT_OUT" | grep -q "immutable=1"

# --- Define SQLite benchmark queries ---
Q1="SELECT count(*), sum(amount) FROM orders WHERE customer_id = 'cust_001234';"
Q2_LIST="$(python3 -c "print(','.join(f\"'cust_{i*197%5000:06d}'\" for i in range(25)))")"
Q2="SELECT count(*), sum(amount) FROM orders WHERE customer_id IN ($Q2_LIST);"
Q3_LIST="$(python3 -c "print(','.join(str((i*9973+42)%250000) for i in range(25)))")"
Q3="SELECT count(*), sum(amount) FROM orders WHERE id IN ($Q3_LIST);"

time_ms() {
  python3 - "$1" "$2" <<'PY'
import subprocess, sys, time
t0 = time.perf_counter()
r = subprocess.run(["sqlite3", sys.argv[1], sys.argv[2]], capture_output=True, text=True, check=True)
ms = (time.perf_counter() - t0) * 1000.0
print(f"{ms:.2f}|{r.stdout.strip()}")
PY
}

drop_caches() {
  [[ "${NO_SUDO:-0}" -eq 1 ]] && return 0
  sync
  echo 3 | sudo tee /proc/sys/vm/drop_caches >/dev/null
}

wait_tcp() {
  python3 - "$1" <<'PY'
import socket, sys, time
port = int(sys.argv[1])
for _ in range(50):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=0.2):
            sys.exit(0)
    except OSError:
        time.sleep(0.1)
sys.exit(1)
PY
}

# --- Direct uncompressed SQLite 3 baseline ---
echo "==> Running direct uncompressed sqlite3 baseline..."
drop_caches
DIR_Q1="$(time_ms "$DB" "$Q1")"; DIR_Q1_MS="${DIR_Q1%%|*}"; DIR_Q1_OUT="${DIR_Q1#*|}"
DIR_Q2="$(time_ms "$DB" "$Q2")"; DIR_Q2_MS="${DIR_Q2%%|*}"; DIR_Q2_OUT="${DIR_Q2#*|}"
DIR_Q3="$(time_ms "$DB" "$Q3")"; DIR_Q3_MS="${DIR_Q3%%|*}"; DIR_Q3_OUT="${DIR_Q3#*|}"
echo "  direct cold: Q1=${DIR_Q1_MS}ms (${DIR_Q1_OUT}) | Q2=${DIR_Q2_MS}ms (${DIR_Q2_OUT}) | Q3=${DIR_Q3_MS}ms (${DIR_Q3_OUT})"

# --- Prepare Markdown report ---
{
  if [[ "$NO_SUDO" -eq 1 ]]; then
    echo "# Tipiti R6 (\`v1.10.0\`) — Raspberry Pi Headless ARM64 Validation & Search Report"
  else
    echo "# Tipiti R6 (\`v1.10.0\`) — Raspberry Pi Live NFSv3 Mount & Search Report"
  fi
  echo
  echo "- **Host:** \`$HOST_INFO\` — $CPU_MODEL (\`${RAM_MIB} MiB\` RAM, CPU max \`${CPU_MAX_MHZ}\`, storage \`${STORAGE_INFO}\`)"
  echo "- **Toolchain / Probe:** \`${RUSTC_VER}\` | \`${PROBE_DISPATCH}\`"
  echo "- **Binary:** \`$TIPITI_VER\`"
  echo "- **SQLite:** \`$SQLITE_VER\` — \`orders.sqlite\` (\`$DB_BYTES B\`, 250,000 rows + \`idx_cust\`)"
  echo "- **Mode:** \`$([[ "$NO_SUDO" -eq 1 ]] && echo "no-sudo (serve-only + VirtualFs)" || echo "live sudo mount -t nfs + drop_caches")\`"
  echo "- **Date (UTC):** \`$(date -u '+%Y-%m-%dT%H:%M:%SZ')\`"
  echo
  if [[ "$NO_SUDO" -eq 1 ]]; then
    echo "## 1. Phase 2 — ARM64 Packing & \`tipiti mount --serve-only\` Listener Check"
    echo
    echo "> Live kernel \`sudo mount -t nfs\` + \`drop_caches\` skipped in headless mode. Run UKAR Runbook \`rpi4-r6-live-mount-bench\` for interactive NFSv3 mount timings."
    echo
    echo "| Profile | Block / Level | Archive Size (Ratio) | Encode (ms) | \`--serve-only\` TCP | Parity |"
    echo "| --- | --- | ---: | ---: | :---: | :---: |"
    echo "| direct *(uncompressed)* | raw \`4 KiB\` pages | $((DB_BYTES / 1048576)) MiB (100.00%) | — | — | baseline (Q1=${DIR_Q1_MS}ms, Q2=${DIR_Q2_MS}ms, Q3=${DIR_Q3_MS}ms) |"
  else
    echo "## 1. Phase 2 — Live Loopback NFSv3 \`tipiti mount\` + \`sqlite3 ?mode=ro&immutable=1\`"
    echo
    echo "| Profile | Block / Level | Archive Size (Ratio) | Encode (ms) | Q1 Cold / Warm (ms) | Q2 Cold / Warm (ms) | Q3 Cold / Warm (ms) | Parity |"
    echo "| --- | --- | ---: | ---: | ---: | ---: | ---: | :---: |"
    echo "| direct *(uncompressed)* | raw \`4 KiB\` pages | $((DB_BYTES / 1048576)) MiB (100.00%) | — | ${DIR_Q1_MS} / — | ${DIR_Q2_MS} / — | ${DIR_Q3_MS} / — | baseline |"
  fi
} > "$OUT_MD"

# --- Benchmark each compression profile ---
for PROF in balanced fast random-db; do
  ARCH="$WORK/orders_${PROF}.tipiti"
  echo "==> Packing --profile $PROF..."
  ENC_MS="$(python3 - "$TIPITI_BIN" "$PROF" "$ARCH" "$DB" <<'PY'
import subprocess, sys, time
t0 = time.perf_counter()
subprocess.run([sys.argv[1], "create", "--profile", sys.argv[2], "--no-dedup", "--page-size", "64M", "--threads", "4", sys.argv[3], sys.argv[4]], check=True, stdout=subprocess.DEVNULL)
print(f"{(time.perf_counter()-t0)*1000.0:.1f}")
PY
)"
  ARCH_BYTES="$(stat -c%s "$ARCH")"
  RATIO="$(python3 -c "print(f'{$ARCH_BYTES/$DB_BYTES*100:.2f}%')")"
  ARCH_MIB="$(python3 -c "print(f'{$ARCH_BYTES/1048576:.2f} MiB')")"

  echo "==> Starting tipiti mount --serve-only for $PROF on port $NFS_PORT..."
  "$TIPITI_BIN" mount --serve-only --port "$NFS_PORT" --cache-size 16M --workers 4 "$ARCH" >"$WORK/srv_${PROF}.log" 2>&1 &
  SRV_PID=$!
  wait_tcp "$NFS_PORT"

  DESC="16 MiB / zstd-3"
  [[ "$PROF" == "fast" ]] && DESC="1 MiB / zstd-1"
  [[ "$PROF" == "random-db" ]] && DESC="64 KiB / zstd-1"

  if [[ "$NO_SUDO" -eq 1 ]]; then
    kill "$SRV_PID" 2>/dev/null || true
    wait "$SRV_PID" 2>/dev/null || true
    SRV_PID=""
    echo "  $PROF: arch=$ARCH_MIB ($RATIO) enc=${ENC_MS}ms | serve-only TCP 127.0.0.1:$NFS_PORT OK"
    echo "| \`$PROF\` | \`$DESC\` | $ARCH_MIB ($RATIO) | $ENC_MS | PASS (\`127.0.0.1:$NFS_PORT\`) | deferred (\`sudo\`) |" >> "$OUT_MD"
    continue
  fi

  sudo mount -t nfs -o "nolock,soft,vers=3,tcp,rsize=65536,actimeo=300,port=${NFS_PORT},mountport=${NFS_PORT},ro" "127.0.0.1:/tipiti-${NFS_PORT}" "$MNT"
  URI="file:${MNT}/orders.sqlite?mode=ro&immutable=1"

  drop_caches
  C1="$(time_ms "$URI" "$Q1")"; C1_MS="${C1%%|*}"; C1_OUT="${C1#*|}"
  C2="$(time_ms "$URI" "$Q2")"; C2_MS="${C2%%|*}"; C2_OUT="${C2#*|}"
  C3="$(time_ms "$URI" "$Q3")"; C3_MS="${C3%%|*}"; C3_OUT="${C3#*|}"

  W1="$(time_ms "$URI" "$Q1")"; W1_MS="${W1%%|*}"; W1_OUT="${W1#*|}"
  W2="$(time_ms "$URI" "$Q2")"; W2_MS="${W2%%|*}"; W2_OUT="${W2#*|}"
  W3="$(time_ms "$URI" "$Q3")"; W3_MS="${W3%%|*}"; W3_OUT="${W3#*|}"

  if [[ "$C1_OUT" != "$DIR_Q1_OUT" || "$C2_OUT" != "$DIR_Q2_OUT" || "$C3_OUT" != "$DIR_Q3_OUT" || "$W1_OUT" != "$DIR_Q1_OUT" || "$W2_OUT" != "$DIR_Q2_OUT" || "$W3_OUT" != "$DIR_Q3_OUT" ]]; then
    echo "ERROR: SQLite output mismatch for profile $PROF!" >&2
    echo "  expected: Q1=$DIR_Q1_OUT Q2=$DIR_Q2_OUT Q3=$DIR_Q3_OUT" >&2
    echo "  got cold: Q1=$C1_OUT Q2=$C2_OUT Q3=$C3_OUT" >&2
    echo "  got warm: Q1=$W1_OUT W2=$W2_OUT W3=$W3_OUT" >&2
    exit 1
  fi

  sudo umount "$MNT"
  kill "$SRV_PID" 2>/dev/null || true
  wait "$SRV_PID" 2>/dev/null || true
  SRV_PID=""

  echo "  $PROF: arch=$ARCH_MIB ($RATIO) enc=${ENC_MS}ms | Q1=${C1_MS}/${W1_MS}ms | Q2=${C2_MS}/${W2_MS}ms | Q3=${C3_MS}/${W3_MS}ms | PARITY OK"
  echo "| \`$PROF\` | \`$DESC\` | $ARCH_MIB ($RATIO) | $ENC_MS | $C1_MS / $W1_MS | $C2_MS / $W2_MS | $C3_MS / $W3_MS | OK |" >> "$OUT_MD"
done

if [[ "$NO_SUDO" -eq 1 ]]; then
  echo "==> Running ARM64 VirtualFs cold random-read benchmark (TIPITI_SKIP_OS_MOUNT=1)..."
  VFS_OUT="$(TIPITI_SKIP_OS_MOUNT=1 cargo test --release -j 4 -p tipiti-cli --test random_db_profile bench_phase2_sqlite_profiles -- --ignored --nocapture 2>&1)"
  echo "$VFS_OUT"
  {
    echo
    echo "### 1b. ARM64 \`VirtualFs\` Cold Random 4 KiB Reads (100 probes, 250k-row SQLite 3)"
    echo
    echo '```text'
    echo "$VFS_OUT" | grep -E '^(SQLITE_DB:|PROFILE=|DIRECT_SQLITE3:|MOUNT_SQLITE3:)' || echo "$VFS_OUT"
    echo '```'
  } >> "$OUT_MD"
fi

# --- Phase 1: .tipiti.idx ARM64 smoke & benchmark ---
echo "==> Running Phase 1 .tipiti.idx search benchmark..."
CORPUS="$WORK/p1_corpus"
mkdir -p "$CORPUS"
python3 - "$CORPUS" <<'PY'
import hashlib, pathlib, random
c = pathlib.Path(__import__("sys").argv[1])
rng = random.Random(42)
svcs = ["auth", "billing", "catalog", "checkout", "search", "shipping"]
with (c / "events.jsonld").open("w") as fn, (c / "app.log").open("w") as fl, (c / "dump.sql").open("w") as fs:
    fs.write("-- PostgreSQL dump\nCREATE TABLE orders (id bigint, customer_id text, payload text, ts text);\n")
    for b in range(16):
        ts = f"2026-12-{1+b:02d}T10:00:00Z"
        for i in range(2800):
            tid = hashlib.blake2b(f"nd-{b}-{i}".encode(), digest_size=16).hexdigest()
            if b == 7 and i == 123:
                fn.write(f'{{"@type":"OrderFailedEvent","@id":"urn:ord:{b}:{i}","ts":"{ts}","level":"error","status":503,"latency_ms":942,"trace_id":"deadbeef-1313-4444-8888-needle000777"}}\n')
            else:
                fn.write(f'{{"@type":"HeartbeatEvent","@id":"urn:ord:{b}:{i}","ts":"{ts}","level":"info","status":200,"latency_ms":{10+rng.randint(0,90)},"trace_id":"{tid}"}}\n')
        for i in range(2400):
            tok = hashlib.blake2b(f"lg-{b}-{i}".encode(), digest_size=12).hexdigest()
            if b == 12 and i == 99:
                fl.write(f"{ts} ERROR service=billing status=502 latency_ms=880 req=logneedle-19321 tok={tok}\n")
            else:
                fl.write(f"{ts} INFO service={svcs[i%6]} status=200 latency_ms={5+rng.randint(0,40)} req=ok tok={tok}\n")
        for i in range(1800):
            pay = hashlib.blake2b(f"sq-{b}-{i}".encode(), digest_size=14).hexdigest()
            cust = "cust_vip_778899" if (b == 9 and i == 333) else f"c_{pay[:10]}"
            fs.write(f"INSERT INTO orders (id, customer_id, payload, ts) VALUES ({b*10000+i}, '{cust}', '{pay}', '{ts}');\n")
PY

P1_ARCH="$WORK/p1.tipiti"
P1_IDX="$WORK/p1.tipiti.idx"
"$TIPITI_BIN" create --index --block-size 1M --page-size 64M --threads 4 "$P1_ARCH" "$CORPUS"
P1_ARCH_B="$(stat -c%s "$P1_ARCH")"
P1_IDX_B="$(stat -c%s "$P1_IDX")"

{
  echo
  echo "## 2. Phase 1 — \`.tipiti.idx\` Search (ARM64)"
  echo
  echo "- Archive: \`$P1_ARCH_B B\` | Sidecar \`.tipiti.idx\`: \`$P1_IDX_B B\`"
  echo
  echo "| Query | Mode | Matches | Wall (ms) | Telemetry |"
  echo "| --- | --- | ---: | ---: | --- |"
} >> "$OUT_MD"

run_p1_q() {
  local label="$1"; shift
  local mode="$1"; shift
  local res out err ms cnt
  res="$(python3 - "$TIPITI_BIN" "$P1_ARCH" "$@" <<'PY'
import subprocess, sys, time
t0 = time.perf_counter()
r = subprocess.run([sys.argv[1], "search", sys.argv[2]] + sys.argv[3:] + ["--stats"], capture_output=True, text=True, check=True)
ms = (time.perf_counter() - t0) * 1000.0
cnt = len(r.stdout.splitlines())
print(f"{ms:.1f}|{cnt}|{r.stderr.strip()}")
PY
)"
  ms="${res%%|*}"; rest="${res#*|}"
  cnt="${rest%%|*}"; err="${rest#*|}"
  echo "  P1 $label [$mode]: matches=$cnt wall=${ms}ms | $err"
  echo "| \`$label\` | $mode | $cnt | $ms | \`$err\` |" >> "$OUT_MD"
}

run_p1_q "bloom_uuid" "indexed" "deadbeef-1313-4444-8888-needle000777"
run_p1_q "bloom_uuid" "no-index" "deadbeef-1313-4444-8888-needle000777" "--no-index"
run_p1_q "inv_jsonld_zone" "indexed" "@type=OrderFailedEvent" "status>=500" "latency_ms>500"
run_p1_q "inv_jsonld_zone" "no-index" "@type=OrderFailedEvent" "status>=500" "latency_ms>500" "--no-index"
run_p1_q "sql_table_id" "indexed" "sql:table=orders" "cust_vip_778899"
run_p1_q "sql_table_id" "no-index" "sql:table=orders" "cust_vip_778899" "--no-index"
run_p1_q "log_level_req" "indexed" "level=error" "logneedle-19321"
run_p1_q "log_level_req" "no-index" "level=error" "logneedle-19321" "--no-index"

# Quick TPQE v1 encrypted sidecar smoke test
ENC_ARCH="$WORK/p1_enc.tipiti"
ENC_IDX="$WORK/p1_enc.tipiti.idx"
"$TIPITI_BIN" create --index --block-size 1M --page-size 64M --threads 4 --passphrase "rpi-smoke-pw" "$ENC_ARCH" "$CORPUS" >/dev/null
if grep -qa "deadbeef-1313-4444-8888-needle000777" "$ENC_IDX"; then
  echo "ERROR: plaintext leak detected inside encrypted .tipiti.idx!" >&2
  exit 1
fi
ENC_HIT="$("$TIPITI_BIN" search "$ENC_ARCH" "deadbeef-1313-4444-8888-needle000777" --passphrase "rpi-smoke-pw")"
echo "$ENC_HIT" | grep -q "OrderFailedEvent"
echo "  P1 TPQE v1 encrypted sidecar: ZERO LEAK & SEARCH OK"
echo >> "$OUT_MD"
echo "- **\`TPQE v1\` encrypted sidecar smoke:** PASS (zero plaintext leak, search matched \`OrderFailedEvent\`)." >> "$OUT_MD"

echo
echo "==> DONE! Report saved to: $OUT_MD"
cat "$OUT_MD"
