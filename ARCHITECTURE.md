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

## Planned Stages (Phases 2–8)
- **Phase 2**: Name/module resolver, static type checker, inference, generics, effects & capabilities.
- **Phase 3**: 7-category hybrid memory model, ownership/borrow/escape analysis, arenas, leases, deterministic `.cxw.ir` three-address SSA-compatible IR & optimizer.
- **Phase 4**: Native backend, linker, modular OS-abstracted runtime.
- **Phase 5**: Native standard library, concurrency runtime, `cxw.toml` package manager, `fmt`, `test`.
- **Phase 6**: Universal foreign-library import, Level A/B/C interop & conversion (`converted/`), `cxw bind`, security/license checks (zero Python).
- **Phase 7**: GPU abstraction, `vram_pool` (6144 MB default budget), graphics/ECS, tensors & AI primitives.
- **Phase 8**: Self-hosted CXW compiler bootstrap (`Stage-0 → Stage-1 → Stage-2`).
