# CXW (`.cxw`)

CXW is an independent, strongly typed, indentation-aware, general-purpose and AI-oriented programming language designed to own its complete compiler, runtime, intermediate representation (`.cxw.ir`), standard library, and ecosystem.

## Fundamental Rules

- **Zero Python anywhere** in the engineering foundation, compiler, runtime, build system, package manager, tests, or tooling.
- **Rust 2021 is bootstrap-only**: used exclusively to build the initial compiler infrastructure with zero external crates in Phases 1–3. Generated CXW applications will never require a Rust, Python, Node.js, or JVM runtime.
- **Honest status tracking**: components are only marked implemented or verified once backed by real code and passing tests.

## Current Status — Phase 5 Complete (Standard Library & Developer Ecosystem)

| Component | Crate / Path | Status |
| --- | --- | --- |
| Formal Specs (Lang, Grammar, Memory, IR, Compiler, Runtime) | `docs/*.md` | VERIFIED |
| Compiler Pipeline (Phases 1–4) | `compiler/*` | VERIFIED (Linux x86-64) / ASM-TESTED (Win64) |
| Freestanding Modular Linux Runtime | `runtime/*` | VERIFIED (zero libc / zero Rust runtime) |
| Native CXW Standard Library (8 modules) | `std/*` | VERIFIED (pure `.cxw`, compiled natively; OS socket/thread syscalls pending) |
| Project Manager & `cxw.toml` + SHA-256 | `tools/package_manager` | VERIFIED |
| Canonical Source Formatter | `tools/formatter` | VERIFIED |
| CLI (`new`, `build`, `run`, `compile`, `test`, `fmt`, `clean`, `check`, `inspect`, `doctor`) | `tools/cli` | VERIFIED |
| Phases 6–8 (Interop/Converter, GPU/AI, Self-Hosting) | — | NOT STARTED |

## Build & Test

### Linux / macOS
```bash
cargo build
cargo test
cargo run --bin cxw -- doctor
cargo run --bin cxw -- run std/core/core.cxw std/math/math.cxw std/collections/collections.cxw std/io/io.cxw std/os/os.cxw std/net/net.cxw std/data/data.cxw std/concurrency/concurrency.cxw examples/p5_stdlib_app.cxw --release
cargo run --bin cxw -- test std/core/core.cxw std/math/math.cxw std/collections/collections.cxw std/os/os.cxw std/net/net.cxw std/data/data.cxw std/concurrency/concurrency.cxw examples/p5_stdlib_tests.cxw
cargo run --bin cxw -- fmt --check std/*/*.cxw examples/p5_*.cxw
```

### Windows PowerShell
```powershell
cargo build
cargo test
cargo run --bin cxw -- doctor
cargo run --bin cxw -- new my_app
cargo run --bin cxw -- fmt --check std\core\core.cxw
```

> **Platform Verification Note**: Windows 11 x86-64 (PowerShell) is the primary design target. Current live CI/development verification executes on `x86_64-unknown-linux-gnu`; Windows native execution and hardware GPU execution will be verified once tested on those targets.
