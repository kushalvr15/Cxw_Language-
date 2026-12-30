# CXW (`.cxw`)

CXW is an independent, strongly typed, indentation-aware, general-purpose and AI-oriented programming language designed to own its complete compiler, runtime, intermediate representation (`.cxw.ir`), standard library, and ecosystem.

## Fundamental Rules

- **Zero Python anywhere** in the engineering foundation, compiler, runtime, build system, package manager, tests, or tooling.
- **Rust 2021 is bootstrap-only**: used exclusively to build the initial compiler infrastructure with zero external crates in Phases 1–3. Generated CXW applications will never require a Rust, Python, Node.js, or JVM runtime.
- **Honest status tracking**: components are only marked implemented or verified once backed by real code and passing tests.

## Current Status — v0.8.0-phase8 (Conversion-First Bridge & Core-Subset Self-Hosting Verified)

| Component | Crate / Path | Status |
| --- | --- | --- |
| Formal Specs (Lang, Grammar, Memory, IR, Compiler, Runtime, Interop, Security, GPU, Bootstrap) | `docs/*.md` | VERIFIED |
| Compiler Pipeline (Phases 1–4 + SSE2 `f64`/`f32` + loop-aware linear-scan regalloc) | `compiler/*` | VERIFIED (Linux x86-64) / ASM-TESTED (Win64) |
| Freestanding Modular Linux Runtime (`argv`, file I/O, `i64`/`u8`/`memcpy`, `println_f64`, `f64` heap/sqrt/bitcast, `mmap` heap) | `runtime/*` | VERIFIED (zero libc / zero Rust runtime) |
| Native CXW Standard Library (14 modules + 24 `std/game3d/*` 3D engine modules) | `std/*`, `docs/game3d.md` | VERIFIED (pure `.cxw` CPU ELF64; Android/iOS/WebGPU device backends planned) |
| Project Manager, `cxw.toml` (`[dependency_status]`), SHA-256 & Formatter | `tools/package_manager`, `tools/formatter` | VERIFIED |
| Conversion-First & Automatic Language Bridge (`E0910`–`E0924`, 7 strategies, 11 adapters, partial conversion, zero Python) | `interop/c_abi`, `interop/bridge`, `tools/bindgen`, `tools/converter` | VERIFIED |
| GPU Abstraction, `vram_pool` (6144 MB), AI Autodiff/RAG & ECS | `runtime/gpu` | VERIFIED (CPU execution) / `BLOCKED` (physical GPU hardware absent in VM) |
| CLI (17 commands active, incl. `bridge` & `report`) | `tools/cli` | VERIFIED |
| Phase 8 (Bootstrap Self-Hosting) | `bootstrap/cxwc.cxw`, `bootstrap/*.cxw`, `docs/bootstrap.md` | IN PROGRESS (`cxwc_stage1` v2 30 KB static ELF64 dogfoods `byte_buf`/`vec_i64` & compiles loops/branches/locals; full `Stage-2 == Stage-3` NOT yet achieved) |

**Workspace Tests**: `63 passed, 0 failed, 0 warnings` (zero Python, zero external Rust crates).

## Build & Test

### Linux / macOS
```bash
cargo build --release
cargo test --workspace
./bootstrap/stage0_to_stage1.sh
./bootstrap/verify_self_host.sh
```

### Windows PowerShell
```powershell
cargo build --release
cargo test --workspace
.\bootstrap\stage0_to_stage1.ps1
.\bootstrap\verify_self_host.ps1
```

> **Platform Verification Note**: Windows 11 x86-64 (PowerShell) is the primary design target. Current live CI/development verification executes on `x86_64-unknown-linux-gnu`; Windows native execution, physical GPU execution, and full `Stage-2 == Stage-3` self-hosting will be marked verified only once executed on those targets.
