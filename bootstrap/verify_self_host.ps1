# CXW Core-Subset Self-Hosting Verification (Windows PowerShell companion)
# ZERO Python, ZERO libc, ZERO Rust runtime in generated executables.
# NOTE: On Windows x86-64, PE/COFF linking requires mingw-w64 or MSVC link.exe.
$ErrorActionPreference = "Stop"

$CxwRoot = Split-Path -Parent $PSScriptRoot
Set-Location $CxwRoot

Write-Host "=== 1. Build Stage-0 Compiler (Rust 2021) ==="
cargo build --release --bin cxw
$Stage0 = Join-Path $CxwRoot "target\release\cxw.exe"

Write-Host "=== 2. Check bootstrap/cxwc.cxw ==="
& $Stage0 check bootstrap/cxwc.cxw

Write-Host "=== 3. Note ==="
Write-Host "End-to-end static ELF64 linking of cxwc_stage1 -> hello_core.s -> ELF64 is verified on Linux x86-64 via bootstrap/verify_self_host.sh."
Write-Host "Full Stage-2 == Stage-3 compiler self-hosting is NOT yet complete."
