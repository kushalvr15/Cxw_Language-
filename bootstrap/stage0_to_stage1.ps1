# CXW Bootstrap Verification Script (Windows PowerShell, ZERO Python)
$ErrorActionPreference = "Stop"

Write-Host "=== 1. Build Stage-0 Compiler (Rust 2021 bootstrap) ==="
cargo build --release --bin cxw
$Stage0 = Join-Path (Get-Location) "target\release\cxw.exe"

Write-Host "=== 2. Verify Zero-Python Policy & Toolchain ==="
& $Stage0 doctor

Write-Host "=== 3. Verify Deterministic .cxw.ir Reproducibility ==="
$Files = @(
    "bootstrap\lexer.cxw",
    "bootstrap\ir_ops.cxw",
    "bootstrap\codegen_x86.cxw",
    "bootstrap\pkg_policy.cxw",
    "bootstrap\driver.cxw"
)
$Ir1 = Join-Path $env:TEMP "cxw_boot_run1.cxw.ir"
$Ir2 = Join-Path $env:TEMP "cxw_boot_run2.cxw.ir"
& $Stage0 inspect ir @Files --opt "--emit-ir=$Ir1"
& $Stage0 inspect ir @Files --opt "--emit-ir=$Ir2"
$H1 = (Get-FileHash -Algorithm SHA256 $Ir1).Hash
$H2 = (Get-FileHash -Algorithm SHA256 $Ir2).Hash
Write-Host "IR SHA-256 run1: $H1"
Write-Host "IR SHA-256 run2: $H2"
if ($H1 -ne $H2) { throw "IR reproducibility check failed!" }
Remove-Item $Ir1, $Ir2 -ErrorAction SilentlyContinue

Write-Host "=== 4. Check Formatting & Emit Win64 Assembly ==="
& $Stage0 fmt --check @Files
& $Stage0 compile @Files --emit=asm --target=x86_64-pc-windows-gnu --release -o target\cxw\bootstrap_stage1.s

Write-Host "NOTE: Full Win64 PE/COFF linking requires MSVC link.exe or mingw-w64."
Write-Host "=== PowerShell Bootstrap Checks Complete ==="
