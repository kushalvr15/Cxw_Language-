#!/usr/bin/env bash
# CXW Core-Subset Self-Hosting Verification v2 (Stage-0 -> cxwc_stage1 -> target ELF64)
# ZERO Python, ZERO libc, ZERO Rust runtime in generated executables.
# Honestly scoped: verifies multi-construct imperative CXW compilation from disk via cxwc.cxw v2,
# NOT full Stage-2 == Stage-3 compiler self-hosting.
set -euo pipefail

CXW_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$CXW_ROOT"

echo "=== 1. Build Stage-0 Compiler (Rust 2021) ==="
cargo build --release --bin cxw
STAGE0="$CXW_ROOT/target/release/cxw"

echo "=== 2. Compile bootstrap/cxwc.cxw v2 (dogfooding std.collections.{byte_buf,vec_i64}) ==="
mkdir -p "$CXW_ROOT/target/cxw"
"$STAGE0" build std/collections/byte_buf.cxw std/collections/vec_i64.cxw bootstrap/cxwc.cxw --release -o "$CXW_ROOT/target/cxw/cxwc_stage1"
ls -lh "$CXW_ROOT/target/cxw/cxwc_stage1"
if command -v ldd >/dev/null 2>&1; then
    echo "cxwc_stage1 dynamic deps: $(ldd "$CXW_ROOT/target/cxw/cxwc_stage1" 2>&1 || true)"
fi

RT_O_DIR="/tmp/cxw_rt_objs_$$"
mkdir -p "$RT_O_DIR"
trap 'rm -rf "$RT_O_DIR" /tmp/cxw_hello_core.* /tmp/cxw_loop_sum.* /tmp/cxw_dyn_test.*' EXIT
as runtime/core_entry.s -o "$RT_O_DIR/core_entry.o"
as runtime/memory/arena.s -o "$RT_O_DIR/arena.o"
as runtime/allocator/heap.s -o "$RT_O_DIR/heap.o"
as runtime/filesystem/io.s -o "$RT_O_DIR/io.o"
as runtime/foreign/lease.s -o "$RT_O_DIR/lease.o"

compile_and_link() {
    local in_cxw="$1"
    local prefix="$2"
    "$CXW_ROOT/target/cxw/cxwc_stage1" "$in_cxw" "${prefix}.s"
    as "${prefix}.s" -o "${prefix}.o"
    ld -static "$RT_O_DIR/core_entry.o" "$RT_O_DIR/arena.o" "$RT_O_DIR/heap.o" "$RT_O_DIR/io.o" "$RT_O_DIR/lease.o" "${prefix}.o" -o "$prefix"
}

echo "=== 3. cxwc_stage1 compiles bootstrap/hello_core.cxw ==="
compile_and_link bootstrap/hello_core.cxw /tmp/cxw_hello_core
set +e
APP_OUT="$(/tmp/cxw_hello_core)"
APP_EC=$?
set -e
echo "stdout   : $APP_OUT"
echo "exit code: $APP_EC (expected 42)"
echo "$APP_OUT" | grep -q "Hello from CXW compiled by cxwc.cxw"
test "$APP_EC" -eq 42

echo "=== 4. cxwc_stage1 compiles bootstrap/loop_sum_core.cxw (var/bind/loop while/when/else/println_i64) ==="
compile_and_link bootstrap/loop_sum_core.cxw /tmp/cxw_loop_sum
set +e
LOOP_OUT="$(/tmp/cxw_loop_sum)"
LOOP_EC=$?
set -e
echo "stdout   :"
echo "$LOOP_OUT"
echo "exit code: $LOOP_EC (expected 42)"
test "$LOOP_OUT" = "$(printf '55\nLOOP_WHEN_OK')"
test "$LOOP_EC" -eq 42

echo "=== 5. Dynamic Input Verification (nested conditionals & multiplication) ==="
cat > /tmp/cxw_dyn_test.cxw <<'EOF'
unit dyn.check

op main() -> i32
    var x: i64 = 6
    var y: i64 = 7
    bind p: i64 = x * y
    println_i64(p)
    when p > 40
        println_text("DYNAMIC_OK_MUL")
        give p
    else
        give 0
EOF
compile_and_link /tmp/cxw_dyn_test.cxw /tmp/cxw_dyn_test
set +e
DYN_OUT="$(/tmp/cxw_dyn_test)"
DYN_EC=$?
set -e
echo "dyn stdout   :"
echo "$DYN_OUT"
echo "dyn exit code: $DYN_EC (expected 42)"
test "$DYN_OUT" = "$(printf '42\nDYNAMIC_OK_MUL')"
test "$DYN_EC" -eq 42

echo "=== Core-Subset Self-Hosting v2 VERIFIED (Stage-0 -> cxwc_stage1 -> ELF64) ==="
echo "HONEST SCOPE: Full Stage-2 == Stage-3 compiler self-hosting (compiling cxwc.cxw and the full CXW grammar with itself) is NOT yet complete."
