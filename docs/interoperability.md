# CXW Universal Interoperability & Library Conversion (`v0.1`)

> **Zero-Python Policy**: Python bridges, CPython FFI, and Python-based conversion backends are permanently excluded (`E0901`).

## Three Honest Interoperability Levels
| Level | Meaning | Implemented In Phase 6 |
| --- | --- | --- |
| **Level A — Native CXW Conversion** | Pure compatible source translated directly to native `.cxw` with zero external runtime and verified via parity tests | **VERIFIED** for pure C (`examples/foreign_libs/pure_math.c` matched `gcc` byte-for-byte) |
| **Level B — Native Compatibility Adapter** | Verified `extern "c_abi"` / `wasm` bindings with explicit `lease shape` ownership contracts | **VERIFIED** for opaque-handle C (`examples/foreign_libs/stateful_vault.h/.c`) |
| **Level C — Runtime-Dependent Compatibility** | Managed VM/GC languages (Java/Kotlin JVM, C# CLR, JS/TS engine, Swift/Go runtimes) | Classified honestly with required runtime & isolation warning; never labeled native CXW |

## Structured Output Layout (`converted/`)
```text
converted/
├── source/                  -- Translated native .cxw files (Level A)
├── modules/                 -- Public CXW wrapper modules
├── adapters/                -- Level B/C adapter descriptors
├── bindings/                -- Verified extern "c_abi" binding files
├── tests/                   -- Generated parity test templates
├── metadata/                -- hashes.txt (SHA-256), deps.txt, license.txt
└── compatibility_report.cxw -- Honest structured compatibility report
```

## Cross-Language Type Mapping
Every C ABI type is mapped with explicit x86-64/LP64 byte size, alignment, and lease requirements (`interop/c_abi`). Unrecognized layouts are marked `compatible = false` and never assumed compatible by name alone.

## Commands
- `cxw inspect lib <path>` — discovery, level classification, license, deps, SHA-256, warnings
- `cxw bind <header> [--manifest=cxw.toml] [--out=<file.cxw>]` — allowlist-verified binding generator (`E0903`)
- `cxw convert <path> [--out=converted]` — automatic conversion / adapter pipeline
- `cxw add <path> [--approve]` — registers dependency SHA-256 & optional binding allowlist in `cxw.toml`
- `cxw verify <hashes.txt>` — SHA-256 integrity verification
