# CXW (`.cxw`)

CXW is an independent, strongly typed, indentation-aware, general-purpose, AI-oriented, and 3D-game-ready programming language designed to own its complete compiler, freestanding runtime, intermediate representation (`.cxw.ir`), standard library, package manager, and cross-language toolchain.

---

## Core Engineering Rules

- **Zero Python anywhere** in the compiler, runtime, build system, package manager, tests, standard library, or tooling (enforced automatically by `enforces_zero_python_repository_policy`).
- **Rust 2021 is bootstrap-only**: used exclusively to build the initial compiler infrastructure with **zero external Rust crates** (`Cargo.toml` uses only `std`). Compiled CXW binaries require **zero Rust, Python, Node.js, or JVM runtime**.
- **Conversion-first interoperability**: when importing a foreign library, **Stage One** always attempts automatic translation into pure native CXW first. **Stage Two (ABI Bridge)** is engaged *only* if Stage One fails or the user explicitly overrides.
- **Strict honesty**: components are marked `VERIFIED` only when backed by real code and passing native execution tests; unverified targets, missing hardware (physical GPU), and incomplete phases are explicitly labeled.

---

## Current Status — v0.9.0 (54 Std Modules, 33 Game3D Modules, WASM/ARM64/x86-64 Backends)

| Component | Path | Status |
| --- | --- | --- |
| Formal Specs & Architecture Guides (16 docs) | `docs/*.md` | VERIFIED |
| Compiler Pipeline (Lex, Parse, Resolve, Type, Effect, Memory/Escape, IR, Optimizer) | `compiler/*` | VERIFIED |
| Native x86-64 Backend (SSE2 `f64`/`f32`, direct `StackAlloc`, volatile `%r10`/`%r11` + callee-saved linear-scan regalloc, leaf XMM alloc, peephole) | `compiler/backend/src/lib.rs`, `regalloc.rs` | VERIFIED (Linux x86-64) / ASM-TESTED (Win64) |
| Zero-Dep WebAssembly Backend (`.wasm` binary + WAT emitter) | `compiler/backend/src/wasm.rs` | VERIFIED (Node.js v22 live execution) |
| ARM64 AAPCS64 Assembly Backend (Android / iOS / Linux ARM64) | `compiler/backend/src/aarch64.rs` | ASM-TESTED (native link requires platform SDK/NDK) |
| Freestanding Modular Linux Runtime (`argv`, file I/O, `mmap` heap, SSE2 `f64` math/sqrt/bitcast, `i64`/`u8`/`memcpy`, `println_f64`) | `runtime/*` | VERIFIED (zero libc / zero Rust runtime) |
| Standard Library (54 `.cxw` modules, 9,680 lines) | `std/*` | VERIFIED (native ELF64 execution) |
| Game3D Engine Library (33 modules incl. PBR, IK Physics, Shadows, IBL, SSAO, TAA/AgX, SDF Raytracer, `virtual_world`, `shapes_pixel`) | `std/game3d/*` | VERIFIED (CPU ELF64; Vulkan/Metal/WebGPU shader gen verified, device execution planned) |
| UI, UX & Motion Libraries (`theme`, `layout`, `components`, `easing`, `timeline`, `effects`) | `std/ui/*`, `std/motion/*` | VERIFIED (`6/6` native checks) |
| Conversion-First Converter & ABI Bridge (`E0901`, `E0910`–`E0924`, `validate_abi_contract`, `emit_batch_bridge_shim`) | `interop/*`, `tools/converter`, `tools/bindgen` | VERIFIED |
| Package Manager (`cxw.toml`, `cxw.lock`, SHA-256), Deploy Scaffolding (`vercel`, `docker`) & Formatter | `tools/package_manager`, `tools/formatter` | VERIFIED |
| CLI Toolchain (20 commands) | `tools/cli` | VERIFIED |
| GPU Abstraction & VRAM Pool (`6144 MB` default, 256B align) | `std/gpu`, `docs/gpu.md` | VERIFIED (CPU) / `BLOCKED` (no physical GPU in VM) |
| Self-Hosting Bootstrap | `bootstrap/*`, `docs/bootstrap.md` | IN PROGRESS (`cxwc_stage1` compiles core subset; full `Stage-2 == Stage-3` NOT yet achieved) |

**Workspace Tests**: `66 passed, 0 failed, 0 warnings` (zero Python, zero external Rust crates).

---

## Key Features & Highlights

### 1. Complex Shapes, Line-to-Curve & Pixel-Level Editable Renderer (`std.game3d.shapes_pixel`)
- **2D Exact SDF Shapes**: Pentagon, Hexagon, Octagon, general Regular N-gon (`sides >= 3`), N-pointed Star, Equilateral Triangle, Circle, Ring, Rounded Box, Capsule, Arc, Heart.
- **3D Exact SDF Shapes**: Sphere, Semi-Sphere (Hemisphere), Cylinder, Rounded Cylinder, Pentagon/Hexagon/Octagon/N-gon Prisms, Star Prism, Spear/Lance (shaft + guard collar + blade), Semi-Spear (aerodynamic ogive spire/tip), Cone, Capsule, Torus, Ellipsoid, Pyramid, and **3D Tube swept along a cubic Bézier curve**.
- **Line-to-Curve Engines**: Quadratic & cubic Bézier evaluators (2D/3D), Catmull-Rom splines, 1-call straight-line-to-curve bowing (`curve_bend_line_eval_into`), distance-to-curve SDFs, and arc-length estimation.
- **Boolean CSG**: exact & smooth `union`, `subtract`, and `intersect` (`k > 0`).
- **Pixel-Level Editable Shape Canvas (`px_*`)**:
  - 48-byte header holding an editable `RGBA8` pixel buffer, per-pixel `f64` sculpt height map, dirty flag, and snapshot undo buffer (`px_save_undo` / `px_undo`).
  - Direct pixel read/write (`px_set`, `px_get_ch`, `px_get_rgba`), Porter-Duff source-over alpha blending (`px_blend`), alpha/height erasing (`px_erase`), and bilinear smoothing (`px_sample_bilinear_ch`).
  - Soft radial sculpting/painting brush (`px_stamp_brush`).
  - Anti-aliased SDF rasterizers writing directly into editable pixels: lines, bowed line-to-curves, pentagon/hexagon/octagon/N-gon (fill + border + bevel height), stars, PBR-shaded spheres & semi-spheres, cylinders, and spears/semi-spears.
  - 3×3 Gaussian-weighted smoothing (`px_smooth_blur`) and smooth PBR output rendering (`px_render_pbr_smooth`) using Sobel surface normals, Blinn-Phong specular highlights, and Fresnel rim lighting into `std.game3d.texture`.

### 2. Virtual 3-Trillion-Shape World (`std.game3d.virtual_world`)
Explicitly storing `3,000,000,000,000 × 64 B` transforms would require **192 TB of RAM**. CXW solves this the same way modern AAA engines (e.g., UE5 Nanite / hierarchical procedural instancing) do:
- `vw_new_3_trillion(seed)` represents **`3,000,000,000,000` exact `i64` addressable logical shapes** (`1000 × 1000` regions × `1000` cells × `3000` shapes) in **64 bytes**.
- Deterministic `O(1)` transform evaluation (`vw_eval_shape_transform`), Nanite-style projected-pixel LOD selection (`vw_screen_error_lod`), and hierarchical frustum + distance culling (`vw_cull_world`).
- Includes 8 extra parametric SDF primitives: `sdf_superellipsoid`, `sdf_beveled_cube`, `sdf_octahedron`, `sdf_hex_prism`, `sdf_arch_portal`, `sdf_gear`, `sdf_dome_shell`, `sdf_twisted_torus`.
- **Live measured culling benchmark** (10,000 frames, release native binary): `3,000,000,000,000` logical shapes, `64 B` RAM, `2,999,963,250,000` culled/frame (**99.9988%**), **`17.5–19.1 µs/frame`** (~52k–57k culls/sec, single thread). *Note: this measures culling & LOD cluster selection, not rasterizing 3 trillion explicit triangles.*

### 3. Cross-Language Conversion-First Pipeline & ABI Bridge
- **Stage One (`tools/converter`)**: Translates C source into pure native CXW (including `do { ... } while`, ternary `return c ? a : b`, `const` -> `bind`, bitwise compound-assign guards, and math intrinsics `sqrt`/`fabs`/`fmin`/`fmax`/`floor`/`ceil` mapped to `std.game3d.math3d` with automatic `use`).
- **Stage Two (`interop/bridge`)**: Triggered *only* when Stage One fails or is overridden. Features `validate_abi_contract` (emits `E0917` diagnostics directly into `validation_notes` and marks `validated = false` on unverified layouts/alignments) and `emit_batch_bridge_shim` (`call_batch_<fn>(in_buf, out_buf, count)` for amortized zero-copy boundary crossing).
- Python is permanently excluded (`E0901`).

---

## Complete Standard Library Map (`std/`, 54 Modules, 9,680 Lines)

### Core & Systems (`std/*` — 15 modules)
| Module | Highlights |
| --- | --- |
| `std/core/core.cxw` | Version metadata (`0.9.0`), `min`/`max`/`abs`/`sign`/`clamp`, `is_even`/`is_odd`, `in_range_i64`, `saturating_sub_u64`, `div_ceil_i64`, `is_pow2`/`next_pow2`, `popcount_u64`, bit helpers |
| `std/io/io.cxw` | `write_line`, `write_int`, `write_float`, `write_bool`, `write_kv_*`, tagged log levels (`DEBUG`/`INFO`/`WARN`/`ERROR`), `write_banner` |
| `std/math/math.cxw` | `gcd`, `lcm`, `pow_i64`, `isqrt`, `is_prime`, `factorial`, `fib`, `sum_range` |
| `std/ai/ai.cxw` | Integer quantized ops (`relu_i64`, `dot2/3`, `squared_err`, `clamp_i8_q`), SSE2 activations (`sigmoid`, `tanh`, `silu`, `gelu_approx`, `leaky_relu`), losses (`mse`, `mae`, `huber`), `vec_dot_f64`, `vec_l2_norm_f64`, `vec_cosine_sim_f64`, `softmax_inplace` |
| `std/gpu/gpu.cxw` | VRAM pool (`6144 MB`, 256B align), backend IDs (`CPU`/`CUDA`/`Vulkan`/`ROCm`/`Metal`/`WebGPU`), `grid_size`, `tensor_bytes`, `vram_remaining_mb`, `bytes_to_mb_ceil`, `supports_mobile_tbdr`, `supports_web_compute` |
| `std/net/net.cxw` | Protocols (`TCP`/`UDP`/`HTTP`/`WS`/`TLS`/`DNS`/`QUIC`), port/ephemeral/privileged validators, HTTP status & retryable classifiers, IPv4 pack/unpack/`is_ipv4_private`/`is_ipv4_loopback` |
| `std/os/os.cxw` | Exit codes, capability permission flags (`READ`/`WRITE`/`EXEC`/`NET`/`GPU`/`FS_CREATE`/`ENV`), platform IDs (`Linux`/`Windows`/`Android`/`iOS`/`macOS`/`WASM`), `is_sandbox_safe`, `is_mobile_platform`, `is_desktop_platform` |
| `std/data/data.cxw` | Codec IDs, FNV-1a streaming & buffer hashing (`fnv1a_bytes`), frame sizing, alignment helpers, `read_u32_le`/`write_u32_le` |
| `std/concurrency/concurrency.cxw` | Task states (incl. `CANCELLED`), `chunk_count`, `worker_slice_start`/`end`, bounded exponential backoff, channel full/empty/free-slot helpers |
| `std/graphics/graphics.cxw` | RGBA8 pack/unpack, Rec.709 luminance (`luma_rec709`), `lerp_u8`, Porter-Duff `blend_rgba_over`, 2D AABB overlap, pixel indexing |
| `std/collections/*` | `collections.cxw` (`Pair`, ring buffer, bounds), `vec_i64.cxw`, `byte_buf.cxw`, `map_i64.cxw` |
| `std/wasm/wasm.cxw` | WebAssembly bridge descriptors, canvas/WebGPU helpers, JS interop contract constants |

### UI, UX & Motion (`std/ui/*` & `std/motion/*` — 6 modules)
| Module | Highlights |
| --- | --- |
| `std/ui/theme.cxw` | Design tokens, color palettes (light/dark/accent), spacing/radius/typography scales, WCAG contrast helpers |
| `std/ui/layout.cxw` | Flex row/column layout engine, padding/gap/alignment, safe-area insets, responsive breakpoints |
| `std/ui/components.cxw` | Retained-mode UI tree: buttons, cards, sliders, toggles, inputs, progress bars, tabs, modals, hit-testing, focus/hover/pressed state |
| `std/motion/easing.cxw` | Linear, Quad, Cubic, Quart, Quint, Sine, Expo, Circ, Back, Elastic, Bounce, and cubic-Bézier easing curves |
| `std/motion/timeline.cxw` | Keyframe tracks, playback controls, loops/ping-pong, spring physics dampers |
| `std/motion/effects.cxw` | Particle emitters, ripples, glow/blur/shadow descriptors, parallax & screen shake |

### 3D Game Engine Library (`std/game3d/*` — 33 modules)
| Group | Modules |
| --- | --- |
| **Core Math & Geometry** | `math3d.cxw`, `mesh.cxw`, `asset_loader.cxw` (OBJ loader), **`shapes_pixel.cxw`** (new!), **`virtual_world.cxw`** (new!) |
| **Materials, Textures & Lighting** | `texture.cxw`, `material.cxw`, `lighting.cxw`, `shadows.cxw`, `ibl.cxw`, `ssao.cxw`, `postfx.cxw`, `shader_gen.cxw` |
| **World, Rendering & Visibility** | `camera.cxw`, `culling.cxw`, `spatial.cxw`, `lod.cxw`, `streaming.cxw`, `environment.cxw`, `terrain.cxw`, `foliage.cxw`, `raytracer.cxw`, `pipeline.cxw` |
| **Simulation & Characters** | `ecs.cxw`, `physics.cxw`, `real_physics.cxw` (IK, friction, suspension, aerodynamics), `animation.cxw`, `humanoid.cxw`, `vehicle_bike.cxw`, `audio.cxw`, `ui.cxw` |
| **Platform Targets** | `mobile_target.cxw` (Android/iOS TBDR & ASTC/ETC2 budgets), `web3d.cxw` (WebGPU/smooth low-CPU web rendering) |

---

## CLI Commands (20 Active)

```bash
# Project Lifecycle & Dependencies
cxw new <name>                       # Scaffold cxw.toml, src/main.cxw, tests/basic.cxw
cxw install [--frozen]               # Verify cxw.toml deps, SHA-256 check, write cxw.lock
cxw add <foreign_lib> [--approve]    # Inspect and register a dependency in cxw.toml
cxw verify <hashes.txt>              # Verify SHA-256 package integrity records
cxw deploy-init vercel|docker        # Generate hosting config (no npm install on Vercel; FROM scratch Docker)

# Build, Run, Test & Format
cxw build [file.cxw...] [-o <out>] [--release|--debug] [--target=<triple>]
cxw run [file.cxw...] [--release|--debug] [-- args...]
cxw compile <file.cxw...> [-o <out>] [--emit=exe|obj|staticlib|dylib|asm] [--target=<triple>] [--release|--debug]
cxw test <file.cxw...>               # Discover and natively run 'pub op test_*()' tests
cxw fmt <file.cxw...> [--check]      # Canonical 4-space LF formatter
cxw clean                            # Remove target/cxw build artifacts

# Diagnostics, Inspection & Interop
cxw check <file.cxw...> [--syntax-only] [--diagnostics=json]
cxw inspect tokens|ast|types|ir|lib <path...>
cxw bind <header_or_lib> [--out=<file.cxw>]
cxw convert|import <foreign_lib> [--out=<converted_dir>]   # Stage One first, auto-bridge on failure
cxw bridge <foreign_lib> [--strategy=auto|c_abi|dylib|wasm|ipc|shm|rpc|runtime]
cxw report <converted_dir> [--format=text|json|cxw]

# Environment
cxw doctor                           # Check host OS, arch, toolchain, GPU, zero-Python policy
cxw version
cxw help
```

### Target Build Examples

| Use Case | Command | Status |
| --- | --- | --- |
| **Linux Native / Server / AI** | `cxw build --release src/main.cxw -o app` | VERIFIED (static ELF64, ~8.6 KB) |
| **Windows Native** | `cxw compile src/main.cxw --target=x86_64-pc-windows-msvc --emit=asm --release` | ASM-TESTED (link on Windows) |
| **Web / WebAssembly** | `cxw compile src/main.cxw --target=wasm32-unknown-unknown --release -o app.wasm` | VERIFIED (Node.js v22) |
| **Android / iOS (ARM64)** | `cxw compile src/main.cxw --target=aarch64-linux-android --emit=asm --release` | ASM-TESTED (packaging needs NDK/Xcode) |
| **Vercel / Docker Hosting** | `cxw deploy-init vercel` or `cxw deploy-init docker` | VERIFIED config generation |

See [`docs/build-and-hosting.md`](docs/build-and-hosting.md) for full packaging and hosting instructions (including why Vercel's default `npm install` must be overridden).

---

## Honest Benchmarks (`bench.cxw`: `fib(38)` + `count_primes(200_000)` + `2M` `f64` spring steps)

Exact output parity across every runtime: `fib38=39088169 primes=17984 phys=-0.000000`.

| Language / Build | Measured Wall Time | Notes |
| --- | ---: | --- |
| Rust `-O` | `203 ms` | LLVM `-O` |
| C++ (`g++ -O2`) | `231 ms` | GCC `-O2` |
| C (`gcc -O2`) | `234 ms` | GCC `-O2` |
| Go | `397 ms` | 2.2 MB binary |
| Java (JVM) | `472 ms` | HotSpot JIT |
| C (`gcc -O0`) | `552 ms` | Unoptimized GCC |
| **CXW `--release` (v4)** | **`624–649 ms`** | **8.5 KB static ELF64, zero libc, ~80 ms compile** (down from `664–672 ms` baseline; `378` asm lines vs `445`) |
| Node.js v22 (V8) | `1,042 ms` | JIT |
| Python 3.12 | `10,893 ms` | CPython interpreter |

Recent optimizer/backend wins (`compiler/optimizer`, `compiler/backend`):
- Intra-block Store-to-Load forwarding (`forward_local_loads`)
- Direct `StackAlloc` `mov`/`movsd backing(%rbp)` lowering (removes double pointer indirection)
- Volatile caller-saved `%r10`/`%r11` register pool (reduces `fib` callee-saved saves from 5 to 3)

---

## Build & Test

### Linux / macOS
```bash
cargo build --release
cargo test --workspace
./bootstrap/stage0_to_stage1.sh
./bootstrap/verify_self_host.sh
```

### Windows PowerShell
```powershell
cargo build --release
cargo test --workspace
.\bootstrap\stage0_to_stage1.ps1
.\bootstrap\verify_self_host.ps1
```

---

## Documentation Index (`docs/`)

| Document | Topic |
| --- | --- |
| [`docs/language-spec.md`](docs/language-spec.md) | Language syntax, semantics, keywords, types |
| [`docs/grammar.md`](docs/grammar.md) | Formal indentation-aware grammar |
| [`docs/memory-model.md`](docs/memory-model.md) | Ownership, borrowing, arenas, leases, escape analysis |
| [`docs/intermediate-representation.md`](docs/intermediate-representation.md) | `.cxw.ir` specification & validation |
| [`docs/compiler.md`](docs/compiler.md) | Pipeline, diagnostics, optimizer, native backends |
| [`docs/runtime.md`](docs/runtime.md) | Freestanding runtime ABI & intrinsics |
| [`docs/game3d.md`](docs/game3d.md) | 3D engine architecture & optimization theory |
| [`docs/ui-and-motion.md`](docs/ui-and-motion.md) | `std.ui` & `std.motion` architecture |
| [`docs/virtual-trillion-and-bridge.md`](docs/virtual-trillion-and-bridge.md) | Stage-1 converter, ABI bridge, optimizer speedups & 3T virtual world |
| [`docs/interoperability.md`](docs/interoperability.md) | Conversion-first rules, 7 bridge strategies, `E0910`–`E0924` |
| [`docs/build-and-hosting.md`](docs/build-and-hosting.md) | Build, install, run & Vercel/Docker hosting commands |
| [`docs/gpu.md`](docs/gpu.md) | GPU abstraction, VRAM pool & backend roadmap |
| [`docs/security.md`](docs/security.md) | Capability permissions, SHA-256 verification, zero-Python policy |
| [`docs/bootstrap.md`](docs/bootstrap.md) | Self-hosting roadmap & current stage status |
| [`docs/vs-blood.md`](docs/vs-blood.md) | Honest technical comparison with Blood |
| [`docs/roadmap.md`](docs/roadmap.md) | Completed milestones & next priorities |

> **Platform Verification Note**: Live CI/development verification currently executes on `x86_64-unknown-linux-gnu` (including live Node.js v22 `.wasm` execution). Windows native execution, Android/iOS SDK packaging, physical GPU execution, and full `Stage-2 == Stage-3` self-hosting will be marked `VERIFIED` only once executed on those targets.
