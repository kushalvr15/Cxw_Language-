# CXW Bootstrap & Self-Hosting Status (`Phase 8`)

> [!IMPORTANT]
> **Honest Self-Hosting Status**: CXW has verified:
> 1. **Stage-0 → Stage-1 compilation** of core compiler components written in CXW (`bootstrap/{lexer,ir_ops,codegen_x86,pkg_policy,driver}.cxw`), producing a 13 KB static ELF64 with byte-identical `.cxw.ir` reproducibility (`f84e8ada...`).
> 2. **Core-Subset Self-Hosting (`bootstrap/cxwc.cxw`)**: a standalone 21 KB static ELF64 compiler written 100% in CXW that reads arbitrary `.cxw` files from disk via `argv` + Linux syscalls (`openat`, `read`, `write`, `close`, `mmap`), parses the core subset (`unit`, `op main() -> i32`, `println_text("...")`, `give <int> [(+|-|*) <int>]`), emits real runnable x86-64 GAS assembly to disk, links with the freestanding CXW runtime, and executes natively with exact stdout and exit code (`42`).
>
> **CXW is NOT yet fully self-hosting** — a full `Stage-2 == Stage-3` compiler capable of compiling `cxwc.cxw` itself and the entire CXW language specification without Rust is still future work.

## Verified Today (`Stage-0 → cxwc_stage1 → Target ELF64`)
- **Stage-0**: Rust 2021 compiler (`target/release/cxw`, **0 external crates**, **0 Python**).
- **CXW-in-CXW modules (`bootstrap/`)**:
  - `bootstrap/lexer.cxw` — ASCII classification, indentation policy error codes (`104`/`105`/`106`), operator precedence table.
  - `bootstrap/ir_ops.cxw` — IR opcode IDs, integer constant-folding evaluator, balanced arena/lease validator (`703`).
  - `bootstrap/codegen_x86.cxw` — SysV64/Win64/AAPCS64 ABI register & shadow-space descriptors, 16-byte stack-frame sizing.
  - `bootstrap/pkg_policy.cxw` — Zero-Python policy gate (`901`), Level A/B/C classifier, `6144 MB` VRAM budget validation.
  - `bootstrap/driver.cxw` — Standalone self-check driver compiled into `target/cxw/bootstrap_stage1` (13 KB static ELF64).
  - `bootstrap/cxwc.cxw` — Real file-reading core-subset compiler compiled into `target/cxw/cxwc_stage1` (21 KB static ELF64, `not a dynamic executable`).
  - `bootstrap/hello_core.cxw` — Sample `.cxw` program compiled natively by `cxwc_stage1` (verified stdout + exit code `42`).
- **Freestanding Runtime Syscalls Added (`runtime/core_entry.s`, `runtime/filesystem/io.s`)**:
  - `cxw_rt_argc`, `cxw_rt_argv`, `cxw_rt_open_read`, `cxw_rt_open_write`, `cxw_rt_read`, `cxw_rt_write_fd`, `cxw_rt_close`, `cxw_rt_load_u8`, `cxw_rt_store_u8`, `cxw_rt_strlen`, `cxw_rt_streq`, `cxw_rt_buf_append_byte`, `cxw_rt_buf_append_cstr`, `cxw_rt_buf_append_i64` (plus `cxw_rt_heap_alloc` / `cxw_rt_heap_free`).
- **Reproducibility**: `bootstrap/stage0_to_stage1.sh` verifies identical SHA-256 digests (`f84e8ada78324ed7e57bc4619b095b19abffcdc6a658c4854f108a6844459d5c`) across independent `.cxw.ir` emissions.

## Remaining Prerequisites for True Full Self-Hosting (`Stage-2 == Stage-3`)
1. Owned growable heap collections (`Vec[T]`, `String`, `Map[K, V]`) backed by CXW's `mmap` allocator/arenas.
2. SSE2 floating-point codegen, register allocation (closing the measured ~10× gap vs `gcc -O2`), and complete `choice`/`match` discriminant lowering in `compiler/backend`.
3. Expanding `bootstrap/cxwc.cxw` to parse and compile the full CXW grammar (modules, types, generics, effects, ownership, full expressions).
4. Fixed-point verification: `stage1` compiles `stage2`, `stage2` compiles `stage3`, and `sha256(stage2) == sha256(stage3)`.

## Running Verification
- Linux / macOS:
  - `./bootstrap/stage0_to_stage1.sh`
  - `./bootstrap/verify_self_host.sh`
- Windows PowerShell:
  - `.\bootstrap\stage0_to_stage1.ps1`
  - `.\bootstrap\verify_self_host.ps1`
