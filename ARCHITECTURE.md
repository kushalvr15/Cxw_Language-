# CXW Architecture

This document tracks the implemented architecture of CXW as each phase is completed.

## Phase 1 — Implemented Foundation

```text
.cxw Source
    │
    ▼
SourceMap (cxw-diagnostics)
    │
    ▼
Lexer + Indentation FSM + String Interpolation (cxw-lexer)
    │
    ▼
Token Stream (with exact byte Spans)
    │
    ▼
Recursive-Descent + Pratt Parser (cxw-parser)
    │
    ▼
Span-Annotated AST (cxw-ast) ──► Deterministic AST Dump
    │
    ▼
DiagnosticBag (Human & JSON rendering)
```

### Crate Boundaries (Zero External Dependencies)
- `compiler/diagnostics` (`cxw-diagnostics`): `SourceId`, `SourceMap`, `Span`, `LineCol`, `Severity`, `Diagnostic`, `DiagnosticBag`, human & JSON renderers.
- `compiler/lexer` (`cxw-lexer`): UTF-8/BOM check, `--` and nestable `--{ ... }--` comments, 4-space indentation FSM (`INDENT`/`DEDENT`), numeric formats with suffixes, escapes, raw/triple strings, structured string interpolation (`TextStart`/`TextMid`/`TextEnd`), keywords, operators.
- `compiler/ast` (`cxw-ast`): Complete `v0.1` AST definitions plus deterministic pretty-printer (`Program::dump`).
- `compiler/parser` (`cxw-parser`): Full grammar coverage with Pratt precedence climbing, named call arguments, error recovery, and structured diagnostics.
- `tools/cli` (`cxw-cli` → `cxw`): `check`, `inspect tokens|ast`, `doctor`, `version`, `help`.

### Phase 2 — Semantic Compiler (Implemented)
- `compiler/resolver` (`cxw-resolver`): multi-module graph (`BTreeMap`), `use` imports & aliases, `pub` visibility checks (`E0304`), missing module checks (`E0306`), 3-color DFS circular dependency detection (`E0305`), local/module/generic scopes (`E0301`–`E0303`).
- `compiler/types` (`cxw-types`): canonical `Ty` representation, local inference, strict no-implicit-conversion checks (`E0402`), explicit cast validation (`E0406`), mutability checks (`E0407`), result/`fail`/`?` checks (`E0409`), match exhaustiveness (`E0408`), generic field/method substitution & specialization tracking (`Specialization`).
- `compiler/effects` (`cxw-effects`): effect propagation (`E0501`), `extern` `unsafe_abi` boundary enforcement (`E0501`), `async`/`await` legality (`E0502`), and `cap`/`grant` method conformance (`E0503`–`E0504`).

### Phase 3 — Memory & Intermediate Representation (Implemented)
- `compiler/memory` (`cxw-memory`): 7 memory categories (`inline_primitive`, `stack`, `heap`, `arena`, `ref_managed`, `gpu_vram`, `external_lease`), move/drop/borrow tracking (`E0601`–`E0603`), nested arena escape analysis (`E0604`), external lease escape analysis (`E0605`), and deterministic `Drop` planning.
- `compiler/ir` (`cxw-ir`): typed three-address SSA-compatible IR, AST→IR lowering with explicit `ArenaEnter`/`ArenaAlloc`/`ArenaReset`, `LeaseAcquire`/`LeaseRelease`, `extern_call`, `drop`, GPU op definitions, debug `!loc`, validator (`E0701`–`E0704`), and byte-reproducible `.cxw.ir` serialization.
- `compiler/optimizer` (`cxw-optimizer`): leaf function inlining, constant folding, block-local CSE, CFG simplification + dead block removal, iterated DCE, and register-allocation liveness intervals.

### Phase 4 — Native Backend & Freestanding Runtime (Implemented — Option A)
- `compiler/backend` (`cxw-backend`): zero-dependency x86-64 AT&T assembly emitter supporting `SysV64` (live) and `Win64` (`rcx/rdx/r8/r9` + 32B shadow space), target descriptor table covering all 6 planned platforms (`E0801` for unimplemented ARM64/macOS targets), RIP-relative string pooling, recursion, loops, arenas, and leases.
- `compiler/linker` (`cxw-linker`): orchestrates host `as`, `ar`, and `ld` to produce `.s`, `.o`, `.a`, `.so`, and standalone static ELF64 executables (`-static -nostdlib`).
- `runtime/`: modular freestanding x86-64 Linux syscall runtime (`core_entry.s`, `memory/arena.s`, `allocator/heap.s`, `filesystem/io.s`, `foreign/lease.s`) — zero libc, zero Rust runtime, zero Python.

### Phase 5 — Standard Library & Developer Ecosystem (Implemented)
- `std/`: 8 native `.cxw` modules (`core`, `math`, `collections`, `io`, `os`, `net`, `data`, `concurrency`) compiled directly with CXW's freestanding native backend. (Raw kernel socket/TLS and OS thread-pool syscalls remain future runtime expansions.)
- `tools/package_manager` (`cxw-pkg`): first-party `cxw.toml` parser/validator/serializer, safe path validation, FIPS 180-4 SHA-256 digesting, `DEFAULT_VRAM_POOL_MB = 6144`, and `scaffold_project` (`cxw new`).
- `tools/formatter` (`cxw-fmt`): canonical 4-space LF formatter with `--check` mode and verbatim triple-quote handling.
- Native `cxw test` runner: discovers `pub op test_*() -> bool|i32`, generates a native CXW harness, compiles with the freestanding backend, executes, and reports exact pass/fail counts.

### Phase 6 — Universal Interoperability, Conversion-First & Automatic Bridge (Implemented)
- `interop/c_abi` (`cxw-c-abi`): foreign language detector (hard-blocking Python with `E0901`), license & `#include` dependency inspector, explicit LP64/x86-64 type-mapping engine (size, alignment, lease requirements), C function/prototype parser, and honest Level A/B/C classifier.
- `interop/bridge` (`cxw-bridge`): 15 structured conversion failure categories (`E0910`–`E0924`), 7 bridge mechanisms (`c_abi`, `native_dynamic_lib`, `wasm`, `os_ipc`, `shared_memory`, `rpc`, `runtime_adapter`), 11 non-Python language adapters, 13 unified type families, 8-field `BoundaryContract`, and `measure_ns_per_call`.
- `tools/bindgen` (`cxw-bindgen`): allowlist-enforced (`cxw.toml [bindings]`, `E0903`) binding generator emitting verified `extern "c_abi"` / `lease shape` `.cxw` modules.
- `tools/converter` (`cxw-converter`): mandatory conversion-first pipeline with per-function partial conversion, dependency header replacement map, automatic Stage Two bridging on failure (never silent), `metadata/failures.txt`, 16+ field `compatibility_report.cxw`, and `report.json`.
- `tools/package_manager` & `tools/cli`: `[dependency_status]` tracking (`fully_converted`, `partially_converted`, `bridged`, `blocked`) plus `cxw bridge` and `cxw report` commands (17 total CLI commands).

### Phase 7 — GPU, Graphics & AI Foundations (Implemented)
- `runtime/gpu` (`cxw-gpu`): dynamic driver discovery (CUDA, Vulkan, ROCm, Metal, explicit `CpuFallback`), configurable `VramPool` (default **6144 MB** software budget with 256B alignment, best-fit reuse, coalescing, fragmentation telemetry, double-free & OOM checks), H2D/D2H buffer staging, dense `Tensor` / `matmul` / `relu`, cosine RAG vector search, reverse-mode autodiff `Tape` (SGD training verified), and deterministic `EcsWorld`.
- `std/gpu`, `std/graphics`, `std/ai`: native `.cxw` modules compiled directly to standalone static ELF64 executables.
- Physical GPU kernel execution remains honestly marked `BLOCKED` in this CPU-only VM.

### Phase 8 — Bootstrap, Regalloc, SSE2 & Core-Subset Self-Hosting (`IN PROGRESS`)
- `compiler/backend/src/regalloc.rs` & `compiler/backend/src/lib.rs`: loop-aware linear-scan register allocator (`%rbx`, `%r12`–`%r15` with 16-byte stack alignment & callee-saved preservation) and full SSE2 `f64`/`f32` codegen (`addsd`/`subsd`/`mulsd`/`divsd`, NaN-safe `ucomisd`, `cvtsi2sd`/`cvttsd2si`, `%xmm` ABI).
- `runtime/core_entry.s` & `runtime/filesystem/io.s`: freestanding Linux x86-64 syscalls for `argc`/`argv`, `openat`/`read`/`write`/`close`, `u8`/`i64` load/store, `memcpy`, C-string length/equality, buffer append helpers, and pure-SSE2 `cxw_rt_println_f64`.
- `std/collections/{vec_i64,byte_buf,map_i64}.cxw`: owned growable heap collections backed by CXW's `mmap`/`munmap` allocator (zero libc / zero Rust runtime / zero Python).
- `bootstrap/cxwc.cxw` v2 (30 KB static ELF64): dogfoods `byte_buf` & `vec_i64` to compile `unit`, `op main() -> i32`, `bind`/`var` locals, assignments, `println_text`, `println_i64`, nested `when`/`else`, `loop while`, arithmetic/comparison ops, and `give` into runnable x86-64 ELF64 executables (`verify_self_host.sh`).
- **Full `Stage-2 == Stage-3` self-hosting is explicitly NOT yet claimed complete**; remaining prerequisites (`mem2reg` for `var` locals, user-defined multi-fn calls, full grammar port) are documented in `docs/bootstrap.md`.
