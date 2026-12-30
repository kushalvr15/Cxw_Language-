# CXW (`.cxw`)

CXW is an independent, strongly typed, indentation-aware, general-purpose and AI-oriented programming language designed to own its complete compiler, runtime, intermediate representation (`.cxw.ir`), standard library, and ecosystem.

## Fundamental Rules

- **Zero Python anywhere** in the engineering foundation, compiler, runtime, build system, package manager, tests, or tooling.
- **Rust 2021 is bootstrap-only**: used exclusively to build the initial compiler infrastructure with zero external crates in Phases 1–3. Generated CXW applications will never require a Rust, Python, Node.js, or JVM runtime.
- **Honest status tracking**: components are only marked implemented or verified once backed by real code and passing tests.

## Current Status — Phase 3 Complete (Memory & Intermediate Representation)

| Component | Crate / Path | Status |
| --- | --- | --- |
| Formal Language Spec & Grammar | `docs/language-spec.md`, `docs/grammar.md` | VERIFIED |
| Memory Model & IR Specs | `docs/memory-model.md`, `docs/intermediate-representation.md` | VERIFIED |
| Diagnostics Engine | `compiler/diagnostics` | VERIFIED |
| Lexer & Indentation Processor | `compiler/lexer` | VERIFIED |
| AST & Deterministic Dump | `compiler/ast` | VERIFIED |
| Recursive-Descent + Pratt Parser | `compiler/parser` | VERIFIED |
| Resolver & Module Graph | `compiler/resolver` | VERIFIED |
| Static Type Checker & Generics | `compiler/types` | VERIFIED |
| Effect & Capability Checker | `compiler/effects` | VERIFIED |
| Hybrid Memory & Escape Analysis | `compiler/memory` | VERIFIED |
| Typed 3-Address `.cxw.ir` & Validator | `compiler/ir` | VERIFIED |
| IR Optimizer & Liveness Prep | `compiler/optimizer` | VERIFIED |
| CLI (`check`, `inspect tokens\|ast\|types\|ir`, `doctor`) | `tools/cli` | VERIFIED |
| Phases 4–8 (Native Backend, Stdlib, Interop, GPU, Self-Hosting) | — | NOT STARTED |

## Build & Test

### Linux / macOS
```bash
cargo build
cargo test
cargo run --bin cxw -- doctor
cargo run --bin cxw -- check examples/p3_memory_ir.cxw
cargo run --bin cxw -- inspect ir examples/p3_memory_ir.cxw --opt --liveness
```

### Windows PowerShell
```powershell
cargo build
cargo test
cargo run --bin cxw -- doctor
cargo run --bin cxw -- check examples\p3_memory_ir.cxw
cargo run --bin cxw -- inspect ir examples\p3_memory_ir.cxw --opt --liveness
```

> **Platform Verification Note**: Windows 11 x86-64 (PowerShell) is the primary design target. Current live CI/development verification executes on `x86_64-unknown-linux-gnu`; Windows native execution and hardware GPU execution will be verified once tested on those targets.
