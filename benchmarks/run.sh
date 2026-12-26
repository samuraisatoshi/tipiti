#!/usr/bin/env bash
# Reproducible Tipiti benchmark runner for Linux x86_64, Linux ARM64 (Raspberry Pi 4), and macOS.
set -euo pipefail
export LC_ALL=C
export LC_NUMERIC=C

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

PROFILE="auto"
MIN_RUST_VERSION="1.88"
BENCH_USER_AGENT="${TIPITI_BENCH_UA:-Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36}"
THREADS_LIST=""
CORPORA_LIST=""
TOOLS_LIST="tipiti,lz4,zstd3,zstd19,gzip6,brotli6,xz6"
CACHE_DIR="$SCRIPT_DIR/cache"
OUT_DIR="$SCRIPT_DIR/out"
TIPITI_BIN=""
TIPITI_OBJECTIVES=""
TIPITI_CONFIG=""
NO_BUILD=0
STRICT_TOOLS=0
NO_DOWNLOAD=0
EXTRA_FILES=()

usage() {
  cat <<'EOF'
Usage: ./benchmarks/run.sh [options]

Options:
  --profile MODE            auto | standard | rpi4 | smoke (default: auto)
  --threads LIST            Comma-separated thread counts (default: 1,<CPU_CORES>)
  --corpora LIST            Comma-separated corpus IDs to run
  --tools LIST              Comma-separated tools (default: tipiti,lz4,zstd3,zstd19,gzip6,brotli6,xz6)
  --tipiti-objectives LIST  Comma-separated Tipiti profiles/objectives (e.g. balanced,max-stream,archival)
  --tipiti-config PATH      Optional tipiti.yaml config file passed via --config PATH
  --extra-file PATH         Include a local file (repeatable; e.g. custom MXFP4/Safetensors checkpoint)
  --cache-dir DIR           Download/cache directory (default: benchmarks/cache)
  --out-dir DIR             Output directory for .md and .json reports (default: benchmarks/out)
  --tipiti-bin PATH         Path to tipiti release binary (default: auto-build target/release/tipiti)
  --no-build                Skip default cargo build --release --locked (reuse existing binary)
  --strict-tools            Fail if any requested competitor CLI is missing
  --no-download             Do not download missing corpora (use cached files only)
  -h, --help                Show this help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --profile) PROFILE="$2"; shift 2 ;;
    --threads) THREADS_LIST="$2"; shift 2 ;;
    --corpora) CORPORA_LIST="$2"; shift 2 ;;
    --tools) TOOLS_LIST="$2"; shift 2 ;;
    --tipiti-objectives) TIPITI_OBJECTIVES="$2"; shift 2 ;;
    --tipiti-config) TIPITI_CONFIG="$2"; shift 2 ;;
    --extra-file) EXTRA_FILES+=("$2"); shift 2 ;;
    --cache-dir) CACHE_DIR="$2"; shift 2 ;;
    --out-dir) OUT_DIR="$2"; shift 2 ;;
    --tipiti-bin) TIPITI_BIN="$2"; shift 2 ;;
    --no-build) NO_BUILD=1; shift ;;
    --strict-tools) STRICT_TOOLS=1; shift ;;
    --no-download) NO_DOWNLOAD=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

case "$PROFILE" in
  auto|standard|rpi4|smoke) ;;
  *) echo "Invalid --profile: $PROFILE" >&2; exit 2 ;;
esac

OS_NAME="$(uname -s)"
ARCH="$(uname -m)"
if [[ "$OS_NAME" == "Darwin" ]]; then
  CPU_CORES="$(sysctl -n hw.ncpu 2>/dev/null || echo 1)"
  RAM_BYTES="$(sysctl -n hw.memsize 2>/dev/null || echo 0)"
  RAM_MB="$((RAM_BYTES / 1024 / 1024))"
  HW_MODEL="$(sysctl -n machdep.cpu.brand_string 2>/dev/null || echo "Apple Silicon")"
else
  CPU_CORES="$(nproc 2>/dev/null || getconf _NPROCESSORS_ONLN 2>/dev/null || echo 1)"
  RAM_KB="$(awk '/^MemTotal:/ {print $2; exit}' /proc/meminfo 2>/dev/null || echo 0)"
  RAM_MB="$((RAM_KB / 1024))"
  if [[ -r /proc/device-tree/model ]]; then
    HW_MODEL="$(tr -d '\0' < /proc/device-tree/model)"
  else
    HW_MODEL="$(awk -F: '/^model name[[:space:]]*:/ {gsub(/^[[:space:]]+/, "", $2); print $2; exit}' /proc/cpuinfo 2>/dev/null || echo "$ARCH")"
  fi
fi

if [[ "$PROFILE" == "auto" ]]; then
  if [[ "$HW_MODEL" == *"Raspberry Pi"* || "$RAM_MB" -lt 6144 ]]; then
    PROFILE="rpi4"
  else
    PROFILE="standard"
  fi
fi

if [[ -z "$THREADS_LIST" ]]; then
  if [[ "$CPU_CORES" -gt 1 ]]; then
    THREADS_LIST="1,$CPU_CORES"
  else
    THREADS_LIST="1"
  fi
fi

TIPITI_PAGE_ARGS=()
if [[ "$RAM_MB" -lt 4096 ]]; then
  TIPITI_PAGE_ARGS=(--page-size 16M)
elif [[ "$RAM_MB" -lt 10240 ]]; then
  TIPITI_PAGE_ARGS=(--page-size 64M)
fi

check_msrv() {
  if ! command -v rustc >/dev/null 2>&1; then
    echo "[bench] ERROR: rustc not found. Tipiti requires Rust >= $MIN_RUST_VERSION (edition 2024); install via https://rustup.rs" >&2
    exit 1
  fi
  local ver
  ver="$(rustc --version | awk '{print $2}' | awk -F. '{print $1 "." $2}')"
  if ! awk -v v="$ver" -v m="$MIN_RUST_VERSION" 'BEGIN { split(v, a, "."); split(m, b, "."); exit !((a[1] > b[1]) || (a[1] == b[1] && a[2] >= b[2])) }'; then
    echo "[bench] ERROR: rustc $ver is below Tipiti MSRV $MIN_RUST_VERSION (edition 2024). Distro packages (e.g. Debian 13 rustc 1.85.1) are too old; install stable Rust via https://rustup.rs" >&2
    exit 1
  fi
}

if [[ -z "$TIPITI_BIN" ]]; then
  TIPITI_BIN="$REPO_ROOT/target/release/tipiti"
  if [[ "$NO_BUILD" -eq 0 ]]; then
    check_msrv
    echo "[bench] Ensuring tipiti release binary matches HEAD..." >&2
    (cd "$REPO_ROOT" && cargo build --release --locked)
  elif [[ ! -x "$TIPITI_BIN" ]]; then
    echo "[bench] ERROR: --no-build set but $TIPITI_BIN does not exist or is not executable." >&2
    exit 1
  fi
fi

if [[ -n "$TIPITI_CONFIG" ]]; then
  [[ -f "$TIPITI_CONFIG" ]] || { echo "[bench] ERROR: --tipiti-config not found: $TIPITI_CONFIG" >&2; exit 1; }
  "$TIPITI_BIN" config check "$TIPITI_CONFIG" >&2
fi

mkdir -p "$CACHE_DIR" "$OUT_DIR"
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/tipiti_bench.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

# Portable timers, RSS capture, and SHA-256 helpers.
HAVE_GNU_TIME=0
HAVE_BSD_TIME=0
if [[ -x /usr/bin/time ]]; then
  if [[ "$OS_NAME" == "Darwin" ]]; then
    HAVE_BSD_TIME=1
  elif /usr/bin/time -v true >/dev/null 2>&1; then
    HAVE_GNU_TIME=1
  fi
fi

if command -v sha256sum >/dev/null 2>&1; then
  sha256_file() { sha256sum "$1" | awk '{print $1}'; }
else
  sha256_file() { shasum -a 256 "$1" | awk '{print $1}'; }
fi

if command -v md5sum >/dev/null 2>&1; then
  md5_file() { md5sum "$1" | awk '{print $1}'; }
elif command -v md5 >/dev/null 2>&1; then
  md5_file() { md5 -q "$1"; }
else
  md5_file() { echo ""; }
fi

file_size() {
  if [[ "$OS_NAME" == "Darwin" ]]; then
    stat -f%z "$1"
  else
    stat -c%s "$1"
  fi
}

now_sec() {
  if [[ "$OS_NAME" == "Linux" ]]; then
    date +%s%N | awk '{printf "%.6f\n", $1 / 1e9}'
  elif command -v perl >/dev/null 2>&1; then
    perl -MTime::HiRes=time -e 'printf "%.6f\n", time'
  else
    date +%s
  fi
}

# Runs command, sets LAST_SEC and LAST_RSS_KIB.
LAST_SEC="0.000000"
LAST_RSS_KIB=0
run_timed() {
  local errlog="$WORK_DIR/time.log"
  local t0 t1
  t0="$(now_sec)"
  if [[ "$HAVE_GNU_TIME" -eq 1 ]]; then
    /usr/bin/time -v -o "$errlog" "$@"
    LAST_RSS_KIB="$(awk -F: '/Maximum resident set size/ {gsub(/[^0-9]/, "", $2); print $2; exit}' "$errlog")"
  elif [[ "$HAVE_BSD_TIME" -eq 1 ]]; then
    /usr/bin/time -l -o "$errlog" "$@"
    local bbytes
    bbytes="$(awk '/maximum resident set size/ {print $1; exit}' "$errlog")"
    LAST_RSS_KIB="$(( ${bbytes:-0} / 1024 ))"
  else
    "$@"
    LAST_RSS_KIB=0
  fi
  LAST_RSS_KIB="${LAST_RSS_KIB:-0}"
  t1="$(now_sec)"
  LAST_SEC="$(awk -v a="$t0" -v b="$t1" 'BEGIN { d = b - a; if (d < 0.000001) d = 0.000001; printf "%.6f", d }')"
}

run_timed_stdout() {
  local dest="$1"; shift
  local errlog="$WORK_DIR/time.log"
  local t0 t1
  t0="$(now_sec)"
  if [[ "$HAVE_GNU_TIME" -eq 1 ]]; then
    /usr/bin/time -v -o "$errlog" "$@" > "$dest"
    LAST_RSS_KIB="$(awk -F: '/Maximum resident set size/ {gsub(/[^0-9]/, "", $2); print $2; exit}' "$errlog")"
  elif [[ "$HAVE_BSD_TIME" -eq 1 ]]; then
    /usr/bin/time -l -o "$errlog" "$@" > "$dest"
    local bbytes
    bbytes="$(awk '/maximum resident set size/ {print $1; exit}' "$errlog")"
    LAST_RSS_KIB="$(( ${bbytes:-0} / 1024 ))"
  else
    "$@" > "$dest"
    LAST_RSS_KIB=0
  fi
  LAST_RSS_KIB="${LAST_RSS_KIB:-0}"
  t1="$(now_sec)"
  LAST_SEC="$(awk -v a="$t0" -v b="$t1" 'BEGIN { d = b - a; if (d < 0.000001) d = 0.000001; printf "%.6f", d }')"
}

json_escape() {
  printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'
}

fetch_url() {
  local url="$1" dest="$2" expected_md5="${3:-}" fallback_url="${4:-}"
  if [[ -s "$dest" ]]; then
    if [[ -n "$expected_md5" ]]; then
      local cur_md5
      cur_md5="$(md5_file "$dest")"
      if [[ -z "$cur_md5" || "$cur_md5" == "$expected_md5" ]]; then
        return 0
      fi
      if [[ "$NO_DOWNLOAD" -eq 1 ]]; then
        echo "[bench] Cached file MD5 mismatch ($cur_md5 != $expected_md5) and --no-download set: $dest" >&2
        return 1
      fi
      echo "[bench] Cached $(basename "$dest") MD5 mismatch ($cur_md5 != $expected_md5); re-downloading..." >&2
      rm -f "$dest"
    else
      return 0
    fi
  fi
  if [[ "$NO_DOWNLOAD" -eq 1 ]]; then
    echo "[bench] Missing cached file and --no-download set: $dest" >&2
    return 1
  fi
  echo "[bench] Downloading $(basename "$dest")..." >&2
  local tmp="${dest}.part"
  local candidate
  for candidate in "$url" "$fallback_url"; do
    [[ -z "$candidate" ]] && continue
    rm -f "$tmp"
    if curl -fL --retry 3 --retry-delay 2 -A "$BENCH_USER_AGENT" -H "Accept: */*" -o "$tmp" "$candidate"; then
      if [[ -n "$expected_md5" ]]; then
        local got_md5
        got_md5="$(md5_file "$tmp")"
        if [[ -n "$got_md5" && "$got_md5" != "$expected_md5" ]]; then
          echo "[bench] MD5 mismatch for $candidate ($got_md5 != $expected_md5)" >&2
          rm -f "$tmp"
          continue
        fi
      fi
      mv "$tmp" "$dest"
      return 0
    fi
  done
  rm -f "$tmp"
  echo "[bench] ERROR: failed to download $(basename "$dest") from all candidate URLs." >&2
  return 1
}

prepare_smoke_corpora() {
  local sdir="$CACHE_DIR/smoke"
  mkdir -p "$sdir"
  local f_log="$sdir/smoke_ssh.log"
  local f_ndjson="$sdir/smoke_events.ndjson"
  local f_bin="$sdir/smoke_bf16.bin"
  if [[ ! -s "$f_log" ]]; then
    awk 'BEGIN {
      for (i = 0; i < 16000; i++) {
        printf "Dec 25 12:%02d:%02d host-%02d sshd[%d]: Failed password for invalid user admin from 10.20.%d.%d port %d ssh2\n",
          int(i/60)%60, i%60, i%12, 1000+i%4000, int(i/250)%256, i%256, 20000+i%40000
      }
    }' > "$f_log"
  fi
  if [[ ! -s "$f_ndjson" ]]; then
    awk 'BEGIN {
      for (i = 0; i < 14000; i++) {
        printf "{\"ts\":%d,\"host\":\"node-%02d\",\"level\":\"info\",\"latency_ms\":%d,\"ip\":\"192.168.%d.%d\",\"ok\":true}\n",
          1735128000+i, i%16, (i*17)%500, int(i/250)%256, i%256
      }
    }' > "$f_ndjson"
  fi
  if [[ ! -s "$f_bin" ]]; then
    awk 'BEGIN {
      for (i = 0; i < 200000; i++) {
        printf "%c%c%c%c%c%c%c%c", (i%251), 63, ((i*7)%256), 64, ((i*3)%256), 63, ((i*11)%256), 62
      }
    }' > "$f_bin"
  fi
  CORPUS_IDS=("smoke_ssh" "smoke_ndjson" "smoke_bin")
  CORPUS_PATHS=("$f_log" "$f_ndjson" "$f_bin")
}

prepare_public_corpus() {
  local cid="$1"
  local path=""
  case "$cid" in
    loghub_openssh)
      local tarf="$CACHE_DIR/SSH.tar.gz"
      local out="$CACHE_DIR/loghub_openssh.log"
      if [[ ! -s "$out" ]]; then
        fetch_url \
          "https://zenodo.org/records/8196385/files/SSH.tar.gz?download=1" \
          "$tarf" \
          "a44e40b4348697dabf2bba56885e0a38" \
          "https://zenodo.org/api/records/8196385/files/SSH.tar.gz/content"
        mkdir -p "$CACHE_DIR/ssh_tmp"
        tar -xzf "$tarf" -C "$CACHE_DIR/ssh_tmp"
        local found
        found="$(find "$CACHE_DIR/ssh_tmp" -type f -name '*.log' | sort | head -n 1)"
        [[ -n "$found" ]] || { echo "No .log found inside SSH.tar.gz" >&2; return 1; }
        mv "$found" "$out"
        rm -rf "$CACHE_DIR/ssh_tmp"
      fi
      path="$out"
      ;;
    gharchive_ndjson)
      local gzf="$CACHE_DIR/gharchive_2024-01-01-12.json.gz"
      local out="$CACHE_DIR/gharchive_64m.ndjson"
      if [[ ! -s "$out" ]]; then
        fetch_url "https://data.gharchive.org/2024-01-01-12.json.gz" "$gzf"
        # Deterministic line-aligned 64 MiB slice across x86_64 and ARM64.
        (gzip -dc "$gzf" | head -c 67108864 | sed '$d' > "$out") || true
        [[ -s "$out" ]] || { echo "Failed to slice gharchive NDJSON" >&2; return 1; }
      fi
      path="$out"
      ;;
    silesia)
      local zipf="$CACHE_DIR/silesia.zip"
      local out="$CACHE_DIR/silesia.tar"
      if [[ ! -s "$out" ]]; then
        fetch_url "https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip" "$zipf"
        mkdir -p "$CACHE_DIR/silesia_tmp"
        unzip -oq "$zipf" -d "$CACHE_DIR/silesia_tmp"
        (cd "$CACHE_DIR/silesia_tmp" && LC_ALL=C ls -1 | sort > "$WORK_DIR/silesia.files" && tar -cf "$out" -T "$WORK_DIR/silesia.files")
        rm -rf "$CACHE_DIR/silesia_tmp"
      fi
      path="$out"
      ;;
    smollm2_bf16)
      local out="$CACHE_DIR/smollm2_135m_bf16.safetensors"
      fetch_url "https://huggingface.co/HuggingFaceTB/SmolLM2-135M/resolve/main/model.safetensors" "$out"
      path="$out"
      ;;
    parakeet_mxfp4)
      local out="$CACHE_DIR/parakeet_0.6b_mxfp4.gguf"
      fetch_url "https://huggingface.co/Trinity-Inference/parakeet-unified-en-0.6b-UD-MXFP4-Q6-GPTQ-GGUF/resolve/main/parakeet-unified-en-0.6b-UD-MXFP4-Q6-GPTQ-d10.gguf" "$out"
      path="$out"
      ;;
    qwen25_bf16)
      local out="$CACHE_DIR/qwen2.5_0.5b_bf16.safetensors"
      fetch_url "https://huggingface.co/Qwen/Qwen2.5-0.5B/resolve/main/model.safetensors" "$out"
      path="$out"
      ;;
    *)
      echo "[bench] Unknown corpus ID: $cid" >&2
      return 1
      ;;
  esac
  CORPUS_IDS+=("$cid")
  CORPUS_PATHS+=("$path")
}

CORPUS_IDS=()
CORPUS_PATHS=()
if [[ "$PROFILE" == "smoke" && -z "$CORPORA_LIST" ]]; then
  prepare_smoke_corpora
else
  if [[ -n "$CORPORA_LIST" ]]; then
    IFS=',' read -r -a REQ_CORPORA <<< "$CORPORA_LIST"
  elif [[ "$PROFILE" == "rpi4" ]]; then
    REQ_CORPORA=("loghub_openssh" "gharchive_ndjson" "silesia" "smollm2_bf16" "parakeet_mxfp4")
  else
    REQ_CORPORA=("loghub_openssh" "gharchive_ndjson" "silesia" "smollm2_bf16" "parakeet_mxfp4" "qwen25_bf16")
  fi
  for cid in "${REQ_CORPORA[@]}"; do
    prepare_public_corpus "$cid"
  done
fi

for ef in ${EXTRA_FILES[@]+"${EXTRA_FILES[@]}"}; do
  [[ -z "$ef" ]] && continue
  [[ -f "$ef" ]] || { echo "Extra file not found: $ef" >&2; exit 1; }
  CORPUS_IDS+=("$(basename "$ef")")
  CORPUS_PATHS+=("$ef")
done

# Detect competitor CLIs and multi-threading capabilities.
check_tool() {
  local tool="$1" bin=""
  case "$tool" in
    tipiti|tipiti:*) bin="$TIPITI_BIN" ;;
    lz4) bin="lz4" ;;
    zstd3|zstd19) bin="zstd" ;;
    gzip6) bin="gzip" ;;
    brotli6) bin="brotli" ;;
    xz6) bin="xz" ;;
    *) echo "Unknown tool: $tool" >&2; return 1 ;;
  esac
  if [[ "$tool" == "tipiti" || "$tool" == tipiti:* ]]; then
    [[ -x "$bin" ]] && return 0
  else
    command -v "$bin" >/dev/null 2>&1 && return 0
  fi
  if [[ "$STRICT_TOOLS" -eq 1 ]]; then
    echo "[bench] Missing required tool '$bin' for '$tool'." >&2
    exit 1
  fi
  echo "[bench] WARNING: skipping '$tool' ('$bin' not found). Install via apt-get/brew." >&2
  return 1
}

IFS=',' read -r -a REQ_TOOLS <<< "$TOOLS_LIST"
ACTIVE_TOOLS=()
for t in "${REQ_TOOLS[@]}"; do
  if [[ "$t" == "tipiti" && -n "$TIPITI_OBJECTIVES" ]]; then
    if check_tool "tipiti"; then
      IFS=',' read -r -a REQ_OBJS <<< "$TIPITI_OBJECTIVES"
      for obj in "${REQ_OBJS[@]}"; do
        obj="${obj#"${obj%%[![:space:]]*}"}"
        obj="${obj%"${obj##*[![:space:]]}"}"
        [[ -n "$obj" ]] && ACTIVE_TOOLS+=("tipiti:$obj")
      done
    fi
  elif check_tool "$t"; then
    ACTIVE_TOOLS+=("$t")
  fi
done

LZ4_HAS_MT=0
if command -v lz4 >/dev/null 2>&1 && lz4 --help 2>&1 | grep -qE '(^|[[:space:]])-T'; then
  LZ4_HAS_MT=1
fi
HAVE_PIGZ=0
command -v pigz >/dev/null 2>&1 && HAVE_PIGZ=1

IFS=',' read -r -a THREADS_ARR <<< "$THREADS_LIST"

MD_OUT="$OUT_DIR/results_${ARCH}_${PROFILE}.md"
JSON_OUT="$OUT_DIR/results_${ARCH}_${PROFILE}.json"
ROWS_MD="$WORK_DIR/rows.md"
ROWS_JSON="$WORK_DIR/rows.json"
: > "$ROWS_MD"
: > "$ROWS_JSON"

if [[ "$HAVE_GNU_TIME" -eq 0 && "$HAVE_BSD_TIME" -eq 0 ]]; then
  echo "[bench] NOTE: /usr/bin/time with RSS reporting not found; Max RSS reported as 0.0 (install 'time' package on Debian)." >&2
fi

FIRST_JSON=1
append_row() {
  local corpus="$1" raw_b="$2" threads="$3" eff_t="$4" tool="$5" label="$6"
  local comp_b="$7" enc_s="$8" dec_s="$9" enc_rss_kib="${10}" dec_rss_kib="${11}" sha_ok="${12}" note="${13}" objective="${14:-}"

  local raw_mb comp_mb ratio saved enc_mbs dec_mbs enc_rss_mib dec_rss_mib t_disp sha_disp
  raw_mb="$(awk -v b="$raw_b" 'BEGIN { printf "%.2f", b / 1048576.0 }')"
  comp_mb="$(awk -v b="$comp_b" 'BEGIN { printf "%.2f", b / 1048576.0 }')"
  ratio="$(awk -v r="$raw_b" -v c="$comp_b" 'BEGIN { printf "%.2f", (c > 0 ? r / c : 0) }')"
  saved="$(awk -v r="$raw_b" -v c="$comp_b" 'BEGIN { printf "%.2f", (r > 0 ? (1.0 - c / r) * 100.0 : 0) }')"
  enc_mbs="$(awk -v r="$raw_b" -v s="$enc_s" 'BEGIN { printf "%.1f", (r / 1048576.0) / s }')"
  dec_mbs="$(awk -v r="$raw_b" -v s="$dec_s" 'BEGIN { printf "%.1f", (r / 1048576.0) / s }')"
  enc_rss_mib="$(awk -v k="$enc_rss_kib" 'BEGIN { printf "%.1f", k / 1024.0 }')"
  dec_rss_mib="$(awk -v k="$dec_rss_kib" 'BEGIN { printf "%.1f", k / 1024.0 }')"
  if [[ "$eff_t" -ne "$threads" ]]; then
    t_disp="${eff_t} (req ${threads})"
  else
    t_disp="$eff_t"
  fi
  sha_disp="FAIL"
  [[ "$sha_ok" == "true" ]] && sha_disp="OK"

  printf '| `%s` | %s | %s | `%s` | %s | %s× | %s%% | %s | %s | %s | %s | %s |\n' \
    "$corpus" "$raw_mb" "$t_disp" "$label" "$comp_mb" "$ratio" "$saved" \
    "$enc_mbs" "$dec_mbs" "$enc_rss_mib" "$dec_rss_mib" "$sha_disp" >> "$ROWS_MD"

  [[ "$FIRST_JSON" -eq 0 ]] && printf ',\n' >> "$ROWS_JSON"
  FIRST_JSON=0
  printf '    {"corpus":"%s","raw_bytes":%s,"requested_threads":%s,"effective_threads":%s,"tool":"%s","objective":"%s","label":"%s","comp_bytes":%s,"ratio":%s,"saved_pct":%s,"enc_sec":%s,"dec_sec":%s,"enc_mb_s":%s,"dec_mb_s":%s,"enc_rss_mib":%s,"dec_rss_mib":%s,"sha256_ok":%s,"note":"%s"}' \
    "$(json_escape "$corpus")" "$raw_b" "$threads" "$eff_t" "$(json_escape "$tool")" "$(json_escape "$objective")" "$(json_escape "$label")" \
    "$comp_b" "$ratio" "$saved" "$enc_s" "$dec_s" "$enc_mbs" "$dec_mbs" "$enc_rss_mib" "$dec_rss_mib" \
    "$sha_ok" "$(json_escape "$note")" >> "$ROWS_JSON"
}

run_one() {
  local cid="$1" src="$2" src_bytes="$3" src_sha="$4" threads="$5" tool="$6"
  local safe_tool="${tool//[^a-zA-Z0-9_-]/_}"
  local base="$WORK_DIR/${cid}_${safe_tool}_t${threads}"
  local outf="" decf="$base.dec" dec_dir="$base.decdir"
  local label="$tool" eff_t="$threads" note="" objective="" enc_s="0" enc_rss=0 dec_s="0" dec_rss=0

  case "$tool" in
    tipiti|tipiti:*)
      outf="$base.tipiti"
      local tipiti_extra_args=()
      if [[ -n "$TIPITI_CONFIG" ]]; then
        tipiti_extra_args+=(--config "$TIPITI_CONFIG")
      else
        tipiti_extra_args+=(${TIPITI_PAGE_ARGS[@]+"${TIPITI_PAGE_ARGS[@]}"})
      fi
      if [[ "$tool" == tipiti:* ]]; then
        objective="${tool#tipiti:}"
        label="tipiti ($objective)"
        tipiti_extra_args+=(--objective "$objective")
      elif [[ -n "$TIPITI_CONFIG" ]]; then
        label="tipiti (yaml)"
      else
        label="tipiti"
      fi
      rm -rf "$dec_dir" && mkdir -p "$dec_dir"
      run_timed env TIPITI_THREADS="$threads" "$TIPITI_BIN" create "$outf" "$src" --no-dedup --threads "$threads" "${tipiti_extra_args[@]}" >/dev/null
      enc_s="$LAST_SEC"; enc_rss="$LAST_RSS_KIB"
      run_timed env TIPITI_THREADS="$threads" "$TIPITI_BIN" extract "$outf" -C "$dec_dir" --threads "$threads" --max-output 4G >/dev/null
      dec_s="$LAST_SEC"; dec_rss="$LAST_RSS_KIB"
      decf="$dec_dir/$(basename "$src")"
      ;;
    lz4)
      outf="$base.lz4"
      label="lz4 -1"
      if [[ "$threads" -gt 1 && "$LZ4_HAS_MT" -eq 1 ]]; then
        run_timed lz4 -1 "-T$threads" -f -q "$src" "$outf"
      else
        [[ "$threads" -gt 1 ]] && { eff_t=1; note="single-threaded lz4 CLI"; }
        run_timed lz4 -1 -f -q "$src" "$outf"
      fi
      enc_s="$LAST_SEC"; enc_rss="$LAST_RSS_KIB"
      run_timed lz4 -d -f -q "$outf" "$decf"
      dec_s="$LAST_SEC"; dec_rss="$LAST_RSS_KIB"
      ;;
    zstd3)
      outf="$base.zst"
      label="zstd -3"
      run_timed zstd -3 "-T$threads" -f -q "$src" -o "$outf"
      enc_s="$LAST_SEC"; enc_rss="$LAST_RSS_KIB"
      run_timed zstd -d -f -q "$outf" -o "$decf"
      dec_s="$LAST_SEC"; dec_rss="$LAST_RSS_KIB"
      ;;
    zstd19)
      outf="$base.zst"
      label="zstd -19"
      run_timed zstd -19 "-T$threads" -f -q "$src" -o "$outf"
      enc_s="$LAST_SEC"; enc_rss="$LAST_RSS_KIB"
      run_timed zstd -d -f -q "$outf" -o "$decf"
      dec_s="$LAST_SEC"; dec_rss="$LAST_RSS_KIB"
      ;;
    gzip6)
      outf="$base.gz"
      if [[ "$threads" -gt 1 && "$HAVE_PIGZ" -eq 1 ]]; then
        label="pigz -6"
        run_timed_stdout "$outf" pigz -6 -p "$threads" -c "$src"
        enc_s="$LAST_SEC"; enc_rss="$LAST_RSS_KIB"
        run_timed_stdout "$decf" pigz -d -p "$threads" -c "$outf"
        dec_s="$LAST_SEC"; dec_rss="$LAST_RSS_KIB"
      else
        label="gzip -6"
        [[ "$threads" -gt 1 ]] && { eff_t=1; note="single-threaded gzip CLI (install pigz for MT)"; }
        run_timed_stdout "$outf" gzip -6 -c "$src"
        enc_s="$LAST_SEC"; enc_rss="$LAST_RSS_KIB"
        run_timed_stdout "$decf" gzip -d -c "$outf"
        dec_s="$LAST_SEC"; dec_rss="$LAST_RSS_KIB"
      fi
      ;;
    brotli6)
      outf="$base.br"
      label="brotli -6"
      [[ "$threads" -gt 1 ]] && { eff_t=1; note="single-threaded brotli CLI"; }
      run_timed brotli -q 6 -f "$src" -o "$outf"
      enc_s="$LAST_SEC"; enc_rss="$LAST_RSS_KIB"
      run_timed brotli -d -f "$outf" -o "$decf"
      dec_s="$LAST_SEC"; dec_rss="$LAST_RSS_KIB"
      ;;
    xz6)
      outf="$base.xz"
      label="xz -6"
      run_timed_stdout "$outf" xz -6 "-T$threads" -c "$src"
      enc_s="$LAST_SEC"; enc_rss="$LAST_RSS_KIB"
      run_timed_stdout "$decf" xz -d "-T$threads" -c "$outf"
      dec_s="$LAST_SEC"; dec_rss="$LAST_RSS_KIB"
      ;;
  esac

  local comp_b dec_sha sha_ok="false"
  comp_b="$(file_size "$outf")"
  dec_sha="$(sha256_file "$decf")"
  if [[ "$dec_sha" == "$src_sha" ]]; then
    sha_ok="true"
  else
    echo "[bench] ERROR: SHA-256 mismatch for $cid / $label (t=$threads)" >&2
  fi

  append_row "$cid" "$src_bytes" "$threads" "$eff_t" "$tool" "$label" \
    "$comp_b" "$enc_s" "$dec_s" "$enc_rss" "$dec_rss" "$sha_ok" "$note" "$objective"

  rm -rf "$outf" "$decf" "$dec_dir"
  [[ "$sha_ok" == "true" ]] || exit 1
}

echo "[bench] Profile=$PROFILE | OS=$OS_NAME | Arch=$ARCH | Model=$HW_MODEL | Cores=$CPU_CORES | RAM=${RAM_MB} MiB | Threads=$THREADS_LIST" >&2

for i in "${!CORPUS_IDS[@]}"; do
  cid="${CORPUS_IDS[$i]}"
  src="${CORPUS_PATHS[$i]}"
  src_bytes="$(file_size "$src")"
  src_sha="$(sha256_file "$src")"
  echo "[bench] Corpus: $cid ($src_bytes B)" >&2
  for th in "${THREADS_ARR[@]}"; do
    for tool in "${ACTIVE_TOOLS[@]}"; do
      if [[ "$th" -gt 1 && "$tool" == "brotli6" ]]; then
        continue
      fi
      if [[ "$th" -gt 1 && "$tool" == "gzip6" && "$HAVE_PIGZ" -eq 0 ]]; then
        continue
      fi
      if [[ "$th" -gt 1 && "$tool" == "lz4" && "$LZ4_HAS_MT" -eq 0 ]]; then
        continue
      fi
      echo "  -> $tool (threads=$th)" >&2
      run_one "$cid" "$src" "$src_bytes" "$src_sha" "$th" "$tool"
    done
  done
done

TIPITI_VER="$("$TIPITI_BIN" --version 2>/dev/null | head -n 1 || echo "unknown")"
TIPITI_TENSOR_SIMD="$("$TIPITI_BIN" probe 2>/dev/null | sed -n 's/.*tensor_simd=\([^ ]*\).*/\1/p' | head -n 1 || true)"
[[ -z "$TIPITI_TENSOR_SIMD" ]] && TIPITI_TENSOR_SIMD="unknown"
RUN_TS="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
PAGE_LABEL="${TIPITI_PAGE_ARGS[*]:-auto}"
[[ -n "$TIPITI_CONFIG" ]] && PAGE_LABEL="from-yaml"

cat > "$MD_OUT" <<EOF
# Tipiti Reproducible Benchmark Report

- **Timestamp (UTC):** \`$RUN_TS\`
- **Platform:** \`$OS_NAME\` · \`$ARCH\` · \`$HW_MODEL\`
- **Hardware:** \`$CPU_CORES\` CPU cores · \`$RAM_MB\` MiB RAM
- **Profile:** \`$PROFILE\` · **Threads:** \`$THREADS_LIST\`
- **Tipiti:** \`$TIPITI_VER\` (\`--no-dedup\`, tensor_simd: \`$TIPITI_TENSOR_SIMD\`, page args: \`$PAGE_LABEL\`, config: \`${TIPITI_CONFIG:-none}\`, objectives: \`${TIPITI_OBJECTIVES:-default}\`)

| Corpus | Raw (MB) | Threads | Tool | Comp (MB) | Ratio | Saved (%) | Enc (MB/s) | Dec (MB/s) | Enc RSS (MiB) | Dec RSS (MiB) | SHA-256 |
| --- | ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
$(cat "$ROWS_MD")

> *Notes:* Multi-threaded runs (\`N > 1\`) execute for tools that expose multi-threading (\`tipiti\`, \`zstd\`, \`xz\`, plus \`pigz\` for \`gzip -6\` and \`lz4 -T\` when supported). Inherently single-threaded CLIs (\`brotli\`, plain \`gzip\`, older \`lz4\`) are measured once at \`1\` thread to avoid misleading duplicate rows. Every decompressed output is verified byte-for-byte via SHA-256.
EOF

cat > "$JSON_OUT" <<EOF
{
  "timestamp_utc": "$(json_escape "$RUN_TS")",
  "system": {
    "os": "$(json_escape "$OS_NAME")",
    "arch": "$(json_escape "$ARCH")",
    "model": "$(json_escape "$HW_MODEL")",
    "cpu_cores": $CPU_CORES,
    "ram_mb": $RAM_MB
  },
  "profile": "$(json_escape "$PROFILE")",
  "threads": "$(json_escape "$THREADS_LIST")",
  "tipiti_version": "$(json_escape "$TIPITI_VER")",
  "tipiti_tensor_simd": "$(json_escape "$TIPITI_TENSOR_SIMD")",
  "tipiti_config": "$(json_escape "$TIPITI_CONFIG")",
  "tipiti_objectives": "$(json_escape "$TIPITI_OBJECTIVES")",
  "results": [
$(cat "$ROWS_JSON")
  ]
}
EOF

echo "[bench] Wrote Markdown: $MD_OUT" >&2
echo "[bench] Wrote JSON:     $JSON_OUT" >&2
