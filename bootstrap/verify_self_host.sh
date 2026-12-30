#!/usr/bin/env bash
# CXW Core-Subset Self-Hosting Verification (Stage-0 -> cxwc_stage1 -> target ELF64)
# ZERO Python, ZERO libc, ZERO Rust runtime in generated executables.
# Honestly scoped: verifies core-subset compilation from disk via cxwc.cxw, NOT full Stage-2==Stage-3 compiler self-hosting.
set -euo pipefail

CXW_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$CXW_ROOT"

echo "=== 1. Build Stage-0 Compiler (Rust 2021) ==="
cargo build --release --bin cxw
STAGE0="$CXW_ROOT/target/release/cxw"

echo "=== 2. Compile bootstrap/cxwc.cxw -> target/cxw/cxwc_stage1 ==="
mkdir -p "$CXW_ROOT/target/cxw"
"$STAGE0" build bootstrap/cxwc.cxw --release -o "$CXW_ROOT/target/cxw/cxwc_stage1"
ls -lh "$CXW_ROOT/target/cxw/cxwc_stage1"
if command -v ldd >/dev/null 2>&1; then
    echo "cxwc_stage1 dynamic deps: $(ldd "$CXW_ROOT/target/cxw/cxwc_stage1" 2>&1 || true)"
fi

echo "=== 3. cxwc_stage1 compiles bootstrap/hello_core.cxw -> /tmp/cxw_hello_core.s ==="
OUT_S="/tmp/cxw_hello_core.s"
OUT_O="/tmp/cxw_hello_core.o"
OUT_BIN="/tmp/cxw_hello_core"
RT_O_DIR="/tmp/cxw_rt_objs_$$"
mkdir -p "$RT_O_DIR"
trap 'rm -rf "$RT_O_DIR" /tmp/cxw_hello_core.s /tmp/cxw_hello_core.o /tmp/cxw_hello_core /tmp/cxw_dyn_test.cxw /tmp/cxw_dyn_test.s /tmp/cxw_dyn_test.o /tmp/cxw_dyn_test' EXIT

"$CXW_ROOT/target/cxw/cxwc_stage1" bootstrap/hello_core.cxw "$OUT_S"
echo "--- Generated Assembly ($OUT_S) ---"
cat "$OUT_S"

echo "=== 4. Assemble & Link Static ELF64 with Freestanding CXW Runtime ==="
as "$OUT_S" -o "$OUT_O"
as runtime/core_entry.s -o "$RT_O_DIR/core_entry.o"
as runtime/memory/arena.s -o "$RT_O_DIR/arena.o"
as runtime/allocator/heap.s -o "$RT_O_DIR/heap.o"
as runtime/filesystem/io.s -o "$RT_O_DIR/io.o"
as runtime/foreign/lease.s -o "$RT_O_DIR/lease.o"
ld -static "$RT_O_DIR/core_entry.o" "$RT_O_DIR/arena.o" "$RT_O_DIR/heap.o" "$RT_O_DIR/io.o" "$RT_O_DIR/lease.o" "$OUT_O" -o "$OUT_BIN"

echo "=== 5. Execute cxwc-Compiled Binary & Verify Output + Exit Code ==="
set +e
APP_OUT="$("$OUT_BIN")"
APP_EC=$?
set -e
echo "stdout   : $APP_OUT"
echo "exit code: $APP_EC (expected 42)"
echo "$APP_OUT" | grep -q "Hello from CXW compiled by cxwc.cxw"
test "$APP_EC" -eq 42

echo "=== 6. Dynamic Input Verification (proves cxwc parses arbitrary source, not hardcoded) ==="
cat > /tmp/cxw_dyn_test.cxw <<'EOF'
unit dyn.check

op main() -> i32
    println_text("DYNAMIC_OK_MUL")
    give 6 * 7
EOF
"$CXW_ROOT/target/cxw/cxwc_stage1" /tmp/cxw_dyn_test.cxw /tmp/cxw_dyn_test.s
as /tmp/cxw_dyn_test.s -o /tmp/cxw_dyn_test.o
ld -static "$RT_O_DIR/core_entry.o" "$RT_O_DIR/arena.o" "$RT_O_DIR/heap.o" "$RT_O_DIR/io.o" "$RT_O_DIR/lease.o" /tmp/cxw_dyn_test.o -o /tmp/cxw_dyn_test
set +e
DYN_OUT="$(/tmp/cxw_dyn_test)"
DYN_EC=$?
set -e
echo "dyn stdout   : $DYN_OUT"
echo "dyn exit code: $DYN_EC (expected 42)"
test "$DYN_OUT" = "DYNAMIC_OK_MUL"
test "$DYN_EC" -eq 42

echo "=== Core-Subset Self-Hosting VERIFIED (Stage-0 -> cxwc_stage1 -> ELF64) ==="
echo "HONEST SCOPE: Full Stage-2 == Stage-3 compiler self-hosting (compiling cxwc.cxw and the full CXW grammar with itself) is NOT yet complete."
