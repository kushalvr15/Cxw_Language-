# CXW (`.cxw`)

CXW is an independent, strongly typed, indentation-aware, general-purpose and AI-oriented programming language designed to own its complete compiler, runtime, intermediate representation (`.cxw.ir`), standard library, and ecosystem.

## Fundamental Rules

- **Zero Python anywhere** in the engineering foundation, compiler, runtime, build system, package manager, tests, or tooling.
- **Rust 2021 is bootstrap-only**: used exclusively to build the initial compiler infrastructure with zero external crates in Phases 1–3. Generated CXW applications will never require a Rust, Python, Node.js, or JVM runtime.
- **Honest status tracking**: components are only marked implemented or verified once backed by real code and passing tests.

## Current Status — Phase 6 Complete (Universal Interop & Library Conversion)

| Component | Crate / Path | Status |
| --- | --- | --- |
| Formal Specs (Lang, Grammar, Memory, IR, Compiler, Runtime, Interop, Security) | `docs/*.md` | VERIFIED |
| Compiler Pipeline (Phases 1–4) | `compiler/*` | VERIFIED (Linux x86-64) / ASM-TESTED (Win64) |
| Freestanding Modular Linux Runtime | `runtime/*` | VERIFIED (zero libc / zero Rust runtime) |
| Native CXW Standard Library (8 modules) | `std/*` | VERIFIED (pure `.cxw`; OS socket/thread syscalls deferred) |
| Project Manager, `cxw.toml`, SHA-256 & Formatter | `tools/package_manager`, `tools/formatter` | VERIFIED |
| Foreign Discovery, Type Mapper, Bindgen & Converter (Level A/B/C, zero Python) | `interop/c_abi`, `tools/bindgen`, `tools/converter` | VERIFIED (Level A C parity vs `gcc` + Level B C adapter + Level C JVM + `E0901` Python block) |
| CLI (all 15 commands active) | `tools/cli` | VERIFIED |
| Phases 7–8 (GPU/AI, Self-Hosting) | — | NOT STARTED |

## Build & Test

### Linux / macOS
```bash
cargo build
cargo test
cargo run --bin cxw -- doctor
cargo run --bin cxw -- inspect lib examples/foreign_libs/pure_math.c
cargo run --bin cxw -- convert examples/foreign_libs/pure_math.c --out=converted
cargo run --bin cxw -- verify converted/metadata/hashes.txt
```

### Windows PowerShell
```powershell
cargo build
cargo test
cargo run --bin cxw -- doctor
cargo run --bin cxw -- inspect lib examples\foreign_libs\stateful_vault.c
cargo run --bin cxw -- convert examples\foreign_libs\pure_math.c --out=converted
```

> **Platform Verification Note**: Windows 11 x86-64 (PowerShell) is the primary design target. Current live CI/development verification executes on `x86_64-unknown-linux-gnu`; Windows native execution and hardware GPU execution will be verified once tested on those targets.
