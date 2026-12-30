#!/usr/bin/env bash
# CXW Bootstrap Verification Script (Stage-0 -> Stage-1 subset, ZERO Python)
set -euo pipefail

CXW_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$CXW_ROOT"

echo "=== 1. Build Stage-0 Compiler (Rust 2021 bootstrap) ==="
cargo build --release --bin cxw
STAGE0="$CXW_ROOT/target/release/cxw"

echo "=== 2. Verify Zero-Python Policy & Toolchain ==="
"$STAGE0" doctor

echo "=== 3. Verify Deterministic .cxw.ir Reproducibility ==="
IR1="/tmp/cxw_boot_run1.cxw.ir"
IR2="/tmp/cxw_boot_run2.cxw.ir"
"$STAGE0" inspect ir bootstrap/lexer.cxw bootstrap/ir_ops.cxw bootstrap/codegen_x86.cxw bootstrap/pkg_policy.cxw bootstrap/driver.cxw --opt --emit-ir="$IR1"
"$STAGE0" inspect ir bootstrap/lexer.cxw bootstrap/ir_ops.cxw bootstrap/codegen_x86.cxw bootstrap/pkg_policy.cxw bootstrap/driver.cxw --opt --emit-ir="$IR2"
H1="$(sha256sum "$IR1" | awk '{print $1}')"
H2="$(sha256sum "$IR2" | awk '{print $1}')"
echo "IR SHA-256 run1: $H1"
echo "IR SHA-256 run2: $H2"
test "$H1" = "$H2"
rm -f "$IR1" "$IR2"

echo "=== 4. Compile CXW-in-CXW Bootstrap Subset (Stage-1) ==="
OUT="$CXW_ROOT/target/cxw/bootstrap_stage1"
mkdir -p "$CXW_ROOT/target/cxw"
"$STAGE0" build bootstrap/lexer.cxw bootstrap/ir_ops.cxw bootstrap/codegen_x86.cxw bootstrap/pkg_policy.cxw bootstrap/driver.cxw --release -o "$OUT"
echo "Stage-1 binary: $(ls -lh "$OUT")"
if command -v ldd >/dev/null 2>&1; then
    echo "Dynamic deps  : $(ldd "$OUT" 2>&1 || true)"
fi

echo "=== 5. Execute Stage-1 Natively (zero libc / zero Rust runtime / zero Python) ==="
"$OUT"

echo "=== 6. Run Native CXW Tests & Formatting Check ==="
"$STAGE0" fmt --check bootstrap/*.cxw
"$STAGE0" test bootstrap/lexer.cxw bootstrap/ir_ops.cxw bootstrap/codegen_x86.cxw bootstrap/pkg_policy.cxw bootstrap/driver.cxw

echo "=== Bootstrap Stage-0 -> Stage-1 Subset VERIFIED ==="
