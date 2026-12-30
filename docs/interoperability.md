# CXW Universal Interoperability, Conversion-First & Automatic Bridge (`v0.2`)

> **Zero-Python Policy**: Python bridges, CPython FFI, and Python-based conversion backends are permanently excluded (`E0901`).

## Non-Negotiable Core Policy
**NATIVE CXW CONVERSION FIRST.** Stage One always attempts native conversion (including safe per-function **partial conversion**). Stage Two (`interop/bridge`) is only invoked when conversion fails or cannot safely complete, and **every failure is recorded explicitly** with a structured diagnostic code (`E0910`–`E0924`) — never silently skipped.

## Three Honest Interoperability Levels & Four Dependency Statuses
| Level | Meaning | Dependency Status (`cxw.toml [dependency_status]`) | Verified Evidence |
| --- | --- | --- | --- |
| **Level A — Native CXW Conversion** | Pure compatible source translated directly to native `.cxw` with zero external runtime | `fully_converted` | `examples/foreign_libs/pure_math.c` matched `gcc` byte-for-byte (`92\n17\n111\n`) |
| **Level B — Partial / Native Compatibility Adapter** | Pure functions converted natively + non-convertible functions bridged via `extern "c_abi"` / `wasm` with 8-field ownership contract | `partially_converted` / `bridged` | `examples/foreign_libs/mixed_lib.c` (`mixed_add`/`mixed_triangle_sum` native CXW; `mixed_create`/`mixed_get`/`mixed_destroy` auto-bridged with `E0913`) & `stateful_vault.h/.c` |
| **Level C — Runtime-Dependent Compatibility** | Managed VM/GC languages (Java/Kotlin JVM, C# CLR, JS/TS engine, Swift/Go runtimes) | `bridged` | `examples/foreign_libs/LegacyService.java` isolated with explicit `JVM` runtime warning; never labeled native CXW |
| **Blocked** | Forbidden (Python `E0901`) or unresolvable compatibility/security failure | `blocked` | Python `.py` rejected with `E0901` |

## Failure Categories (`E0910`–`E0924`) & Bridge Architecture (`interop/bridge`)
- **15 structured failure categories**: `UnsupportedLanguageFeature` (`E0910`), `MissingSourceCode` (`E0911`), `ProprietaryRuntimeDependency` (`E0912`), `IncompatibleMemoryModel` (`E0913`), `UnsupportedReflection` (`E0914`), `DynamicRuntimeDependency` (`E0915`), `UnsupportedNativeExtension` (`E0916`), `ABIIncompatibility` (`E0917`), `MissingDependency` (`E0918`), `BehavioralMismatch` (`E0919`), `UnsupportedPlatformFeature` (`E0920`), `LicenseRestriction` (`E0921`), `UnsafeTranslation` (`E0922`), `CompilationFailure` (`E0923`), `ValidationFailure` (`E0924`).
- **7 bridge mechanisms**: `c_abi`, `native_dynamic_lib`, `wasm`, `os_ipc`, `shared_memory`, `rpc`, `runtime_adapter`.
- **11 non-Python language adapters**: C, C++, Rust, Java, Kotlin, JavaScript, TypeScript, C#, Swift, Go, WebAssembly.
- **13 unified type families & 8-field `BoundaryContract`**: ownership, allocator, deallocator, lifetime, thread safety, data layout, calling convention, error propagation.

## Structured Output Layout (`converted/`)
```text
converted/
├── source/                  -- Translated native .cxw files (full or partial)
├── modules/                 -- Public CXW wrapper modules
├── adapters/                -- Stage Two bridge wrappers (*_bridge.cxw) & 8-field specs (*_adapter.txt)
├── bindings/                -- Verified extern "c_abi" binding files
├── tests/                   -- Generated parity test templates
├── metadata/                -- hashes.txt (SHA-256), deps.txt (incl. replacements), license.txt, failures.txt
├── compatibility_report.cxw -- Structured CXW compatibility report
└── report.json              -- Machine-readable 16+ field conversion & bridge report
```

## Measured Benchmarks (Linux x86-64 VM, `phase8_directive`)
Real measurements from `cargo test -p cxw-converter --test phase8_directive -- --nocapture` (no fabricated numbers):
- C `gcc -O2` `poly_eval` tight loop (1M calls): **2.08 ns/call**
- Rust `measure_ns_per_call` closure (200k calls): **15.47 ns/call**
- Native CXW stack-slot `poly_eval` release binary (1M calls, incl. process startup): **21.78 ns/call** (honest ~10× gap vs `gcc -O2` pending register allocation)
- Full CXW compile + link + 1M-iteration execution: **94.82 ms**

## Commands
- `cxw inspect lib <path>` — discovery, level classification, license, deps, SHA-256, warnings
- `cxw bind <header> [--manifest=cxw.toml] [--out=<file.cxw>]` — allowlist-verified binding generator (`E0903`)
- `cxw convert|import <path> [--out=converted]` — conversion-first pipeline with automatic Stage Two bridge fallback
- `cxw bridge <path> [--out=converted] [--strategy=auto|c_abi|dylib|wasm|ipc|shm|rpc|runtime]` — record conversion failures and generate Stage Two bridge
- `cxw report <converted_dir> [--format=text|json|cxw]` — display the structured report
- `cxw add <path> [--approve]` — registers dependency SHA-256, `[dependency_status]`, and optional binding allowlist in `cxw.toml`
- `cxw verify <hashes.txt>` — SHA-256 integrity verification
