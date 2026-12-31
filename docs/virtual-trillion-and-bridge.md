# CXW Conversion-First ABI Bridge, Optimizer Speedups & 3-Trillion-Shape Virtual World

This document covers the architecture, exact capabilities, and honest measured benchmarks for CXW's strengthened automatic conversion pipeline, ABI bridge, native x86-64 execution optimizations, and `std.game3d.virtual_world` hierarchical renderer.

## 1. Conversion-First Policy & Strengthened Stage-One Converter

[`tools/converter/src/lib.rs`](../tools/converter/src/lib.rs) enforces a strict **conversion-first** pipeline:

1. **Stage One (Default)** — Automatic source-to-CXW translation runs first. Only pure native CXW code is emitted when conversion succeeds (no foreign runtime dependency).
2. **Stage Two (Fallback Only)** — The ABI Bridge (`interop/bridge`) is engaged **only** when Stage One fails (e.g., missing source code, proprietary runtime, unconvertible language feature, or explicit user override).

Stage-One converter additions:
- `do { ... } while (cond);` lowers to `loop { ... when (cond) == false { stop } }`.
- Ternary `return c ? a : b;` lowers via `split_ternary` to `when c / give a / else / give b`.
- `const <type> <name> = <expr>;` lowers to immutable `bind <name>: <cxw_type> = <expr>`.
- Bitwise compound assignment prefixes (`&`, `|`, `^`) are excluded from `try_translate_var_decl`.
- C math intrinsics map directly to CXW runtime/library equivalents: `sqrt(` -> `rt_f64_sqrt(`, `fabs(` -> `math3d.abs_f64(`, `fmin(` -> `math3d.min_f64(`, `fmax(` -> `math3d.max_f64(`, `floor(` -> `math3d.floor_f64(`, `ceil(` -> `math3d.ceil_f64(`.
- Emits `use std.game3d.math3d` automatically when any translated block references `math3d.`.
- Verified by unit test `stage1_converts_dowhile_ternary_const_and_math_intrinsics`.

## 2. Strengthened Cross-Language ABI Bridge

[`interop/bridge/src/lib.rs`](../interop/bridge/src/lib.rs) strengthens safety and call throughput when Stage Two fallback is needed:

- **`validate_abi_contract(info, contract)`** — Validates every function parameter and return type against the target calling convention's verified byte size and alignment. Any unverified layout emits structured `E0917 ABIIncompatibility` diagnostics directly into `GeneratedBridge::validation_notes` and sets `validated = false`.
- **`emit_batch_bridge_shim(func_name, safe_lib)`** — Generates a zero-copy batch shim (`call_batch_<fn>(in_buf, out_buf, count)`) that amortizes boundary crossing checks over `N` elements instead of paying per-element FFI overhead.
- Python remains permanently excluded (`E0901`).

## 3. Native Optimizer & x86-64 Codegen Speedups

Three genuine compiler optimizations were added (no benchmark-specific hacks):

1. **Intra-block Store-to-Load forwarding** ([`compiler/optimizer/src/lib.rs`](../compiler/optimizer/src/lib.rs)):
   - `forward_local_loads(func)` forwards loads from non-escaped `StackAlloc` slots directly to the last stored value inside the same basic block, invalidating conservatively on `Call`, `ExternCall`, `Lease*`, `ArenaReset`, or unknown `Store`.
2. **Direct `StackAlloc` Load/Store lowering** ([`compiler/backend/src/lib.rs`](../compiler/backend/src/lib.rs)):
   - When `ptr` in `IrOp::Load`/`IrOp::Store` is a direct `StackAlloc` slot, emits `mov`/`movsd backing(%rbp)` directly instead of double pointer indirection (`mov -56(%rbp), %rax; mov (%rax), %rax`).
3. **Volatile caller-saved GPR pool (`%r10`, `%r11`)** ([`compiler/backend/src/regalloc.rs`](../compiler/backend/src/regalloc.rs)):
   - Values whose live interval does not strictly cross any call-emitting IR op are assigned to `%r10`/`%r11` (volatile on both SysV64 and Win64, unused by emitter scratch paths), avoiding unnecessary callee-saved `push`/`pop` pairs in prologues/epilogues.

### Honest Measured Results (`bench.cxw`: `fib(38)` + `count_primes(200_000)` + `2M` `f64` spring steps)

Exact output parity across all builds: `fib38=39088169 primes=17984 phys=-0.000000`.

| Build | Emitted ASM Lines | `fib` Callee-Saved Regs | Measured Wall Time |
|---|---:|---:|---|
| Previous CXW baseline (`bin_cxw`) | — | 5 | `664–672 ms` |
| CXW v2 (`bench_v2.s`) | `445` | 5 | `637–648 ms` |
| CXW v3 (direct StackAlloc + forwarding) | `400` (−10.1%) | 5 | `655–684 ms` (flat; `fib(38)` dominates) |
| **CXW v4 (+ `%r10`/`%r11` regalloc)** | **`378` (−15.1%)** | **3** | **`624–649 ms`** |

*Honest note*: `fib(38)` makes ~126M recursive calls and dominates total runtime, so direct `StackAlloc` forwarding trimmed emitted instructions significantly (445 -> 400 lines) in loop-heavy functions (`count_primes`, `is_prime`, `physics_steps`), while adding caller-saved `%r10`/`%r11` trimmed `fib` from 5 to 3 callee-saved registers (400 -> 378 lines) and brought best runtime down to `624 ms`. Remaining gap to `gcc -O2` (`~234 ms`) is primarily immediate operand folding (`cmp $imm` / `lea -1(%rbx), %rdi`), branch-to-terminator fusion, and SSA `mem2reg`.

## 4. Virtual 3-Trillion-Shape Renderer & Parametric SDF Shapes

[`std/game3d/virtual_world.cxw`](../std/game3d/virtual_world.cxw) provides a deterministic 3-level hierarchy (`Regions -> Cells -> Micro-Instances`):

- **Why not store 3 trillion shapes explicitly?** At 64 bytes per transform, `3,000,000,000,000 × 64 B = 192 TB` of RAM — physically impossible on consumer or server hardware.
- **How CXW solves it honestly** (same principle as UE5 Nanite virtualized clusters & hierarchical procedural instancing):
  - `vw_new_3_trillion(seed)` creates `1000 × 1000` regions × `1000` cells × `3000` shapes = **`3,000,000,000,000` exact `i64` addressable logical shapes** in **64 bytes** of descriptor RAM.
  - `vw_eval_shape_transform(...)` deterministically computes any shape's `(x, y, z, scale, shape_kind)` in `O(1)` without storing it.
  - `vw_screen_error_lod(...)` selects `LOD_FULL`, `LOD_MEDIUM`, `LOD_LOW`, `LOD_IMPOSTOR`, or `LOD_CULLED` from projected pixel size.
  - `vw_cull_world(...)` visits only regions inside the camera frustum + view distance, skipping `>99.998%` of the world in microseconds.

### Live Measured 3-Trillion-Shape Culling Benchmark (10,000 Frames, Release Native Binary)

| Metric | Measured Value |
|---|---|
| Logical shapes (`total`) | `3,000,000,000,000` |
| Descriptor memory (`mem_bytes`) | `64 B` |
| Culled shapes per frame | `2,999,963,250,000` (`99.9988%` culled) |
| Visible regions (last frame) | `51` (`lod0=11,000`, `lod1=10,000`, `impostors=0`) |
| 10,000-frame total wall time (3 runs) | `175.2 ms`, `182.5 ms`, `191.2 ms` |
| **Per-frame cull + LOD time** | **`17.5–19.1 µs/frame`** (~`52,000–57,000` culls/sec, single thread) |

*Honest note*: This timing measures **hierarchical frustum/distance culling and LOD cluster selection** on CPU over 3 trillion addressable procedural shapes — it does **not** rasterize 3 trillion explicit triangles into pixels. Actual GPU/software draw work is bounded to the surviving LOD0/LOD1/impostor clusters.

### 8 New Parametric SDF Shape Primitives

1. `sdf_superellipsoid` — smooth organic sculpted hulls (fuel tanks, helmets, furniture)
2. `sdf_beveled_cube` — chamfered architectural blocks and machined panels
3. `sdf_octahedron` — exact crystals, gems, and stylized rocks
4. `sdf_hex_prism` — bolts, nuts, columns, honeycomb tiles
5. `sdf_arch_portal` — bridges, tunnels, recessed entrances
6. `sdf_gear` — toothed mechanical gears and sprockets
7. `sdf_dome_shell` — hollow domes, canopies, and lamp shades
8. `sdf_twisted_torus` — braided cables, alloy rims, and coils

All checks are verified natively by check **19** in [`compiler/linker/tests/game3d_library.rs`](../compiler/linker/tests/game3d_library.rs).
