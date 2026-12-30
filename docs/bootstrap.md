# CXW Bootstrap & Self-Hosting Status (`Phase 8`)

> [!IMPORTANT]
> **Honest Self-Hosting Status**: CXW has verified **Stage-0 → Stage-1 compilation of core compiler components written in CXW** (`bootstrap/*.cxw`), producing a standalone static ELF64 binary with byte-identical `.cxw.ir` reproducibility. **CXW is NOT yet fully self-hosting** — a full Stage-1 → Stage-2 compiler capable of reading arbitrary `.cxw` files from disk and emitting machine code for the entire language specification without Rust is still future work.

## Verified Today (`Stage-0 → Stage-1 Subset`)
- **Stage-0**: Rust 2021 compiler (`target/release/cxw`, **0 external crates**, **0 Python**).
- **CXW-in-CXW modules (`bootstrap/`)**:
  - `bootstrap/lexer.cxw` — ASCII classification, indentation policy error codes (`104`/`105`/`106`), operator precedence table.
  - `bootstrap/ir_ops.cxw` — IR opcode IDs, integer constant-folding evaluator, balanced arena/lease validator (`703`).
  - `bootstrap/codegen_x86.cxw` — SysV64/Win64/AAPCS64 ABI register & shadow-space descriptors, 16-byte stack-frame sizing.
  - `bootstrap/pkg_policy.cxw` — Zero-Python policy gate (`901`), Level A/B/C classifier, `6144 MB` VRAM budget validation.
  - `bootstrap/driver.cxw` — Standalone self-check driver compiled into `target/cxw/bootstrap_stage1` (static ELF64, zero libc, zero Rust runtime, zero Python).
- **Reproducibility**: `bootstrap/stage0_to_stage1.sh` verifies identical SHA-256 digests across two independent `.cxw.ir` emissions.

## Remaining Prerequisites for True Stage-2 Self-Hosting
1. Freestanding OS syscalls for `open`/`read`/`write`/`close` file I/O and `argc`/`argv` CLI access.
2. Owned growable heap collections (`Vec[T]`, `String`, `Map[K, V]`) backed by CXW's `mmap` allocator/arenas.
3. SSE2 floating-point codegen and complete `choice`/`match` discriminant lowering in `compiler/backend`.
4. Porting full lexer, parser, resolver, type checker, memory analyzer, IR generator, optimizer, and x86-64 emitter into CXW.
5. Stage-2 verification: `stage1` compiles `stage2`, `stage2` compiles `stage3`, and `sha256(stage2) == sha256(stage3)`.

## Running Verification
- Linux / macOS: `./bootstrap/stage0_to_stage1.sh`
- Windows PowerShell: `.\bootstrap\stage0_to_stage1.ps1`
