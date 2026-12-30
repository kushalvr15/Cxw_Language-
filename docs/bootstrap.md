# CXW Bootstrap & Self-Hosting Status (`Phase 8`)

> [!IMPORTANT]
> **Honest Self-Hosting Status**: CXW has verified:
> 1. **Stage-0 → Stage-1 compilation** of core compiler components written in CXW (`bootstrap/{lexer,ir_ops,codegen_x86,pkg_policy,driver}.cxw`), producing a 13 KB static ELF64 with byte-identical `.cxw.ir` reproducibility (`f84e8ada...`).
> 2. **Core-Subset Self-Hosting v2 (`bootstrap/cxwc.cxw`)**: a standalone **30 KB static ELF64** compiler written 100% in CXW — dogfooding CXW's own growable `std.collections.byte_buf` and `std.collections.vec_i64` — that reads arbitrary-size `.cxw` files from disk via `argv` + Linux syscalls (`openat`, `read`, `write`, `close`, `mmap`), compiles `unit`, `op main() -> i32`, `bind`/`var` locals (real stack slots), `=`/`+=`/`-=` assignments, `println_text("...")`, `println_i64(<expr>)`, nested `when`/`else` and `loop while` blocks (4-space indentation stack), arithmetic/comparison expressions (`+`, `-`, `*`, `<`, `<=`, `>`, `>=`, `==`, `!=`), and `give <expr>` into runnable x86-64 GAS assembly.
>
> **CXW is NOT yet fully self-hosting** — a full `Stage-2 == Stage-3` compiler capable of compiling `cxwc.cxw` itself and the entire CXW language specification without Rust is still future work.

## Verified Today (`Stage-0 → cxwc_stage1 v2 → Target ELF64`)
- **Stage-0**: Rust 2021 compiler (`target/release/cxw`, **0 external crates**, **0 Python**).
  - Now includes **loop-aware linear-scan register allocation** (`compiler/backend/src/regalloc.rs`, callee-saved `%rbx`, `%r12`–`%r15`) and **full SSE2 `f64`/`f32` floating-point codegen** (`addsd`, `subsd`, `mulsd`, `divsd`, NaN-safe `ucomisd`, `cvtsi2sd`/`cvttsd2si`, SysV64/Win64 `%xmm` ABI, and pure-syscall `cxw_rt_println_f64`).
- **Growable Owned Heap Collections (`std/collections/`)** — zero libc / zero Rust runtime / zero Python:
  - `std/collections/vec_i64.cxw` — geometric-growth `Vec` of `i64` (`vec_new`, `vec_push`, `vec_pop`, `vec_get`, `vec_set`, `vec_len`, `vec_capacity`, `vec_free`).
  - `std/collections/byte_buf.cxw` — geometric-growth NUL-terminated `ByteBuf` / `String` buffer (`sbuf_new`, `sbuf_reserve`, `sbuf_push_byte`, `sbuf_append_cstr`, `sbuf_append_i64`, `sbuf_append_slice`, `sbuf_clear`, `sbuf_free`).
  - `std/collections/map_i64.cxw` — open-addressing linear-probing `i64 -> i64` hash map with 0.7 load-factor rehash (`map_new`, `map_put`, `map_get`, `map_has`, `map_len`, `map_free`).
- **CXW-in-CXW modules (`bootstrap/`)**:
  - `bootstrap/lexer.cxw`, `bootstrap/ir_ops.cxw`, `bootstrap/codegen_x86.cxw`, `bootstrap/pkg_policy.cxw`, `bootstrap/driver.cxw` (`target/cxw/bootstrap_stage1`, 13 KB static ELF64, deterministic `.cxw.ir` SHA-256 `f84e8ada78324ed7e57bc4619b095b19abffcdc6a658c4854f108a6844459d5c`).
  - `bootstrap/cxwc.cxw` v2 (`target/cxw/cxwc_stage1`, 30 KB static ELF64, `not a dynamic executable`) verified against `bootstrap/hello_core.cxw`, `bootstrap/loop_sum_core.cxw` (`55\nLOOP_WHEN_OK`, exit `42`), and dynamic test inputs (`42\nDYNAMIC_OK_MUL`, exit `42`).
- **Freestanding Runtime Syscalls (`runtime/core_entry.s`, `runtime/filesystem/io.s`)**:
  - `cxw_rt_argc`, `cxw_rt_argv`, `cxw_rt_open_read`, `cxw_rt_open_write`, `cxw_rt_read`, `cxw_rt_write_fd`, `cxw_rt_close`, `cxw_rt_load_u8`, `cxw_rt_store_u8`, `cxw_rt_load_i64`, `cxw_rt_store_i64`, `cxw_rt_memcpy`, `cxw_rt_strlen`, `cxw_rt_streq`, `cxw_rt_buf_append_byte`, `cxw_rt_buf_append_cstr`, `cxw_rt_buf_append_i64`, `cxw_rt_println_f64`.

## Remaining Prerequisites for True Full Self-Hosting (`Stage-2 == Stage-3`)
1. `mem2reg` promotion for mutable `var` locals in `compiler/optimizer` (so hot loops keep `i`/`acc` in registers instead of `StackAlloc` + `Load`/`Store`, closing the remaining ~8–10× gap vs `gcc -O2`).
2. Multi-function user-defined `op` calls, parameter passing, module imports, structs/shapes, generics, effects, ownership checks, and `choice`/`match` discriminant lowering inside `bootstrap/cxwc.cxw`.
3. Fixed-point verification: `stage1` compiles `stage2`, `stage2` compiles `stage3`, and `sha256(stage2) == sha256(stage3)`.

## Running Verification
- Linux / macOS:
  - `./bootstrap/stage0_to_stage1.sh`
  - `./bootstrap/verify_self_host.sh`
- Windows PowerShell:
  - `.\bootstrap\stage0_to_stage1.ps1`
  - `.\bootstrap\verify_self_host.ps1`
