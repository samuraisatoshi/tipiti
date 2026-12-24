#!/usr/bin/env bash
set -euo pipefail

BIN="${1:-bin/tarl-darwin-arm64}"
PASS=0

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

ok() {
    PASS=$((PASS + 1))
    echo "PASS: $1"
}

# 1. Pure assembly check: zero C/C++/Go/Rust source files under src/.
NON_ASM=$(find src -type f \( -name '*.c' -o -name '*.cc' -o -name '*.cpp' -o -name '*.go' -o -name '*.rs' \))
if [ -n "$NON_ASM" ]; then
    fail "non-assembly sources found: $NON_ASM"
fi
ok "zero non-assembly sources under src/"

# 2. Binary architecture check.
FILE_INFO=$(file "$BIN")
echo "$FILE_INFO" | grep -q "Mach-O 64-bit executable arm64" || fail "unexpected file output: $FILE_INFO"
ok "Mach-O 64-bit executable arm64"

# 3. Linked library check: libSystem only.
LIBS=$(otool -L "$BIN" | tail -n +2 | awk '{print $1}')
if [ "$LIBS" != "/usr/lib/libSystem.B.dylib" ]; then
    fail "unexpected linked libraries: $LIBS"
fi
ok "links only /usr/lib/libSystem.B.dylib"

# 4. --version (exit 0, stdout contains tarl 0.1.0).
OUT=$("$BIN" --version) || fail "--version exited non-zero"
echo "$OUT" | grep -q "tarl 0.1.0" || fail "--version unexpected output: $OUT"
ok "--version -> exit 0, tarl 0.1.0"

# 5. -V (exit 0, stdout contains tarl 0.1.0).
OUT=$("$BIN" -V) || fail "-V exited non-zero"
echo "$OUT" | grep -q "tarl 0.1.0" || fail "-V unexpected output: $OUT"
ok "-V -> exit 0, tarl 0.1.0"

# 6. --help (exit 0, stdout contains Usage: tarl).
OUT=$("$BIN" --help) || fail "--help exited non-zero"
echo "$OUT" | grep -q "Usage: tarl" || fail "--help unexpected output: $OUT"
ok "--help -> exit 0, Usage: tarl"

# 7. -h (exit 0, stdout contains Usage: tarl).
OUT=$("$BIN" -h) || fail "-h exited non-zero"
echo "$OUT" | grep -q "Usage: tarl" || fail "-h unexpected output: $OUT"
ok "-h -> exit 0, Usage: tarl"

# 8. No arguments (exit 2, stderr contains Usage: tarl).
set +e
ERR=$("$BIN" 2>&1 >/dev/null)
RC=$?
set -e
[ "$RC" -eq 2 ] || fail "no-arg exit code expected 2, got $RC"
echo "$ERR" | grep -q "Usage: tarl" || fail "no-arg unexpected stderr: $ERR"
ok "no args -> exit 2, stderr Usage: tarl"

# 9. Invalid flag --bogus (exit 1, stderr contains unknown argument).
set +e
ERR=$("$BIN" --bogus 2>&1 >/dev/null)
RC=$?
set -e
[ "$RC" -eq 1 ] || fail "--bogus exit code expected 1, got $RC"
echo "$ERR" | grep -q "unknown argument" || fail "--bogus unexpected stderr: $ERR"
ok "--bogus -> exit 1, stderr unknown argument"

echo "ALL $PASS SMOKE CHECKS PASSED ($BIN)"
