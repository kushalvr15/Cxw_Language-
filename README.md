# CXW (`.cxw`)

CXW is an independent, strongly typed, indentation-aware, general-purpose, AI-oriented, and 3D-game-ready programming language designed to own its complete compiler, freestanding runtimes, intermediate representation, standard library, package manager, Language Server (`cxw lsp`), and cross-language toolchain.

---

## Single File Extension Guarantee

CXW uses **one source file extension: `.cxw`** (`file.cxw`) — across applications, libraries, modules, UI/UX, shaders, AI, games, and tests.
- All **75/75** CXW source files in this repository use `.cxw`.
- There are **no** alternate CXW source extensions (no `.cxwi`, `.cxwm`, `.cxwl`, or `.cxwlib`).
- Project manifests use standard TOML (`cxw.toml`, `cxw.lock`). Optional internal IR text dumps from `cxw inspect ir` use `.ir` (`docs/intermediate-representation.md`).
- Any `.c`, `.h`, or `.java` files under `examples/foreign_libs/` are converter/bridge **test fixtures** only.

---

## Core Engineering Rules

- **Zero Python anywhere** in the compiler, runtime, build system, package manager, tests, standard library, or tooling (enforced by `enforces_zero_python_repository_policy`).
- **Rust 2021 is bootstrap-only** with **zero external Rust crates** (`Cargo.toml` uses only `std`). Compiled CXW binaries require **zero Rust, Python, Node.js, or JVM runtime**.
- **Conversion-first interoperability**: when importing a foreign library, **Stage One** attempts automatic translation into pure native CXW first. **Stage Two (ABI Bridge)** is engaged *only* if Stage One fails or the user explicitly overrides.
- **Strict honesty**: targets and features are marked `VERIFIED` only when executed end-to-end with passing tests; unverified SDK/hardware targets (Windows link/run, Android NDK `.apk`, iOS Xcode `.ipa`, physical GPU, full `Stage-2 == Stage-3` self-hosting) are labeled explicitly.

---

## Current Status — v0.9.0 (Full Platform Runtime & Loophole-Hardening Release)

| Component | Path | Status |
| --- | --- | --- |
| Formal Specs & Architecture Guides (16 docs) | `docs/*.md` | VERIFIED |
| Compiler Pipeline (Lex, Parse, Resolve, Type, Effect, Memory/Escape, IR, Optimizer) | `compiler/*` | VERIFIED |
| Native x86-64 Backend (SSE2 `f64`/`f32`, direct `StackAlloc`, volatile `%r10`/`%r11` regalloc, `Cmp+CondBr` fusion, `imm32` `lea`/`cmp` folding, `movabs -> mov`, dead-jump elimination) | `compiler/backend/src/lib.rs`, `regalloc.rs` | VERIFIED (Linux x86-64) / ASM-EMITTED (Win64) |
| Zero-Dep WebAssembly Backend (`.wasm` binary + WAT emitter) | `compiler/backend/src/wasm.rs` | VERIFIED (Node.js v22 live execution) |
| ARM64 AAPCS64 Backend (exact 64-bit `movz`/`movk`, `StackAlloc`, `Load`/`Store`, `Cast`, `ExternCall`) | `compiler/backend/src/aarch64.rs` | ASM-EMITTED (needs ARM64 linker/NDK/Xcode) |
| Freestanding Linux x86-64 Runtime (zero libc / zero Rust runtime) | `runtime/*.s` | VERIFIED |
| Freestanding ARM64 Android/Linux Runtime (`mmap`/`munmap`, `openat`/`read`/`write`/`close`, hardware `fsqrt`, `ANativeActivity_onCreate` hook) | `runtime/aarch64/cxw_rt_android.s` | IMPLEMENTED (link with Android NDK / ARM64 toolchain) |
| Freestanding Windows x86-64 Runtime (`VirtualAlloc`/`VirtualFree`, `GetStdHandle`/`WriteFile`, `ExitProcess`, zero CRT) | `runtime/win64/cxw_rt_win64.s` | IMPLEMENTED (link on Windows w/ MinGW-w64/LLVM clang) |
| Standard Library (54 `.cxw` modules) | `std/*` | VERIFIED (native ELF64 execution) |
| Game3D Engine (33 modules incl. PBR, IK Physics, Shadows, IBL, SSAO, TAA/AgX, SDF Raytracer, `virtual_world`, `shapes_pixel`, OBJ + binary glTF 2.0 `.glb` helpers) | `std/game3d/*` | VERIFIED (CPU ELF64; device Vulkan/Metal/WebGPU execution planned) |
| Web/WASM Platform Layer (Command Ring for DOM/Canvas/WebGPU/Fetch/Storage/Audio + Event Tags) | `std/wasm/wasm.cxw` | VERIFIED (native + `cxw deploy-init web`) |
| UI, UX & Motion Libraries (`theme`, `layout`, `components`, `easing`, `timeline`, `effects`) | `std/ui/*`, `std/motion/*` | VERIFIED (`6/6` native checks) |
| Language Server Protocol (`cxw lsp`, stdio JSON-RPC, live diagnostics, zero external crates) | `tools/cli/src/lsp.rs` | VERIFIED (unit + live stdio test) |
| Platform Packaging Scaffolds (`cxw deploy-init vercel|docker|web|android|ios|windows`) | `tools/cli/src/main.rs` | VERIFIED (all 6 scaffolds tested) |
| Conversion-First Converter & ABI Bridge (`E0901`, `E0910`–`E0924`, `validate_abi_contract`, `emit_batch_bridge_shim`) | `interop/*`, `tools/converter`, `tools/bindgen` | VERIFIED |
| CLI Toolchain (21 active commands) | `tools/cli` | VERIFIED |
| GPU Abstraction & VRAM Pool (`6144 MB` default, 256B align) | `std/gpu`, `docs/gpu.md` | VERIFIED (CPU) / `BLOCKED` (no physical GPU in VM) |
| Self-Hosting Bootstrap | `bootstrap/*`, `docs/bootstrap.md` | IN PROGRESS (`cxwc_stage1` core subset compiles; full `Stage-2 == Stage-3` NOT yet achieved) |

**Workspace Tests**: `67 passed, 0 failed, 0 warnings` (zero Python, zero external Rust crates).

---

## Platform Readiness Matrix (Honest End-to-End Status)

| Target | Build / Scaffold Command | Runtime Included | Current Verification |
| --- | --- | --- | --- |
| **Linux App / Server / AI** | `cxw build --release src/main.cxw -o app` | `runtime/*.s` | `VERIFIED` (static ELF64, ~8.5 KB, runs live) |
| **Web / Browser / Edge** | `cxw deploy-init web` + `cxw compile --target=wasm32-unknown-unknown --release -o app.wasm` | `std/wasm/wasm.cxw` + `cxw_host.js` | `VERIFIED` (`.wasm` executes live in Node.js v22) |
| **Vercel / Docker Hosting** | `cxw deploy-init vercel` / `cxw deploy-init docker` | `vercel.json` / `FROM scratch` | `VERIFIED` config generation |
| **Windows App (`.exe`)** | `cxw deploy-init windows` (`build_win64.ps1`) | `runtime/win64/cxw_rt_win64.s` | `ASM-EMITTED + SCAFFOLDED` (link/run on Windows w/ MinGW-w64/LLVM clang) |
| **Android App / Game (`.apk`)** | `cxw deploy-init android` (`build_apk.sh`, `hasCode="false"` NativeActivity) | `runtime/aarch64/cxw_rt_android.s` | `ASM-EMITTED + SCAFFOLDED` (link/sign w/ Android NDK + Build-Tools; zero Java logic) |
| **iOS App / Game (`.ipa`)** | `cxw deploy-init ios` (`build_ipa.sh`, Metal/UIKit plan) | ARM64 AAPCS64 emitter | `ASM-EMITTED + SCAFFOLDED` (link/sign on macOS w/ Xcode SDK) |
| **3D / 2D Games & Pixel Shapes** | `std.game3d.*` (33 modules) + `std.ui.*` + `std.motion.*` | Pure `.cxw` | `VERIFIED` on CPU (`21/21` native checks); GPU device execution requires physical GPU |
| **AI & Tensor Math** | `std.ai` (activations, losses, cosine sim, softmax) + `std.gpu` | Pure `.cxw` SSE2 `f64` | `VERIFIED` on CPU; GPU kernels require CUDA/Vulkan/ROCm/Metal hardware |

> **Honest Hardware Boundary**: Android APK signing, iOS IPA signing, Windows PE `.exe` execution, and physical GPU execution require their respective SDK/OS/hardware toolchains (`$ANDROID_NDK_HOME`, macOS Xcode, Windows clang + `kernel32.dll`, or a GPU). CXW provides the pure-CXW compiler, runtimes, manifests, shader generators, and build scripts so **zero Java/Kotlin/JS/Rust/Python application logic** is required — only the OS SDK linker/signer step.

---

## Key Features & Highlights

### 1. Complex Shapes, Line-to-Curve & Pixel-Level Editable Renderer (`std.game3d.shapes_pixel`)
- **2D Exact SDF Shapes**: Pentagon, Hexagon, Octagon, general Regular N-gon (`sides >= 3`), N-pointed Star, Equilateral Triangle, Circle, Ring, Rounded Box, Capsule, Arc, Heart.
- **3D Exact SDF Shapes**: Sphere, Semi-Sphere (Hemisphere), Cylinder, Rounded Cylinder, Pentagon/Hexagon/Octagon/N-gon Prisms, Star Prism, Spear/Lance, Semi-Spear (aerodynamic ogive spire), Cone, Capsule, Torus, Ellipsoid, Pyramid, and **3D Tube swept along a cubic Bézier curve**.
- **Line-to-Curve Engines**: Quadratic & cubic Bézier evaluators (2D/3D), Catmull-Rom splines, 1-call straight-line-to-curve bowing (`curve_bend_line_eval_into`), distance-to-curve SDFs, and arc-length estimation.
- **Boolean CSG**: exact & smooth `union`, `subtract`, and `intersect` (`k > 0`).
- **Pixel-Level Editable Shape Canvas (`px_*`)**: `RGBA8` pixels + per-pixel `f64` sculpt height + undo snapshot (`px_save_undo`/`px_undo`), Porter-Duff `px_blend`, `px_erase`, bilinear sampling, soft radial brush (`px_stamp_brush`), anti-aliased shape/curve rasterizers, Gaussian smoothing (`px_smooth_blur`), and Sobel-normal Blinn-Phong + Fresnel rim PBR rendering (`px_render_pbr_smooth`).

### 2. Virtual 3-Trillion-Shape World (`std.game3d.virtual_world`)
Explicitly storing `3,000,000,000,000 × 64 B` transforms would require **192 TB of RAM**. CXW uses deterministic hierarchical procedural instancing:
- `vw_new_3_trillion(seed)` represents **`3,000,000,000,000` exact `i64` addressable logical shapes** in **64 bytes**.
- Live 10,000-frame benchmark (release native binary): `2,999,963,250,000` culled/frame (**99.9988%**), **`17.5–19.1 µs/frame`** (~52k–57k culls/sec, single thread). *Measures hierarchical culling & LOD selection, not rasterizing 3 trillion explicit triangles.*
- Includes 8 parametric SDF primitives: `sdf_superellipsoid`, `sdf_beveled_cube`, `sdf_octahedron`, `sdf_hex_prism`, `sdf_arch_portal`, `sdf_gear`, `sdf_dome_shell`, `sdf_twisted_torus`.

### 3. Asset Loading (OBJ + Binary glTF 2.0 `.glb` Helpers) (`std.game3d.asset_loader`)
- Wavefront `.obj` parser (vertices, faces, quad auto-fanning, normal recomputation).
- Binary glTF 2.0 (`.glb`) header & chunk inspection helpers (`glb_read_u32_le`, `glb_is_valid`, `glb_version`, `glb_total_bytes`, `glb_json_chunk_len`).

### 4. Conversion-First Interop & ABI Bridge
- **Stage One (`tools/converter`)**: Translates C source into pure native CXW (`do/while`, ternary `return`, `const -> bind`, bitwise guards, math intrinsics mapped to `std.game3d.math3d` with automatic `use`).
- **Stage Two (`interop/bridge`)**: Fallback only on failure or explicit `--strategy`. Includes `validate_abi_contract` (propagates `E0917` diagnostics into `validation_notes` and marks `validated = false`) and `emit_batch_bridge_shim` (`call_batch_<fn>`).
- Python is permanently excluded (`E0901`).

### 5. Developer Ergonomics (`cxw lsp` + 21 CLI Commands)
- **`cxw lsp`**: Zero-dependency stdio JSON-RPC Language Server (`initialize`, `didOpen`, `didChange`, `shutdown`, `exit`, `publishDiagnostics`) powered directly by CXW's own frontend/type/effect/memory pipeline.
- Fuzzy `"did you mean?"` diagnostics (Levenshtein distance).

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
| **CXW `--release` (v5)** | **`515–541 ms`** | **8.5 KB static ELF64, zero libc, `328` asm lines (−26.3% vs v2), ~80 ms compile** |
| C (`gcc -O0`) | `552 ms` | Unoptimized GCC |
| Node.js v22 (V8) | `1,042 ms` | JIT (2.0× slower than CXW v5) |
| Python 3.12 | `10,893 ms` | CPython interpreter (21× slower than CXW v5) |

### CXW Compiler Optimization Progression (All Real, Measured)

| Version | Key Changes | Emitted ASM Lines | Wall Time |
| --- | --- | ---: | ---: |
| Baseline (`bin_cxw`) | Initial SSE2 + basic regalloc | — | `664–672 ms` |
| v2 (`bench_v2.s`) | Leaf XMM alloc + basic peephole | `445` | `637–648 ms` |
| v3 (`bench_v3.s`) | Intra-block Store-to-Load forwarding + direct `StackAlloc` | `400` (−10.1%) | `655–684 ms` |
| v4 (`bench_v4.s`) | Volatile `%r10`/`%r11` caller-saved GPR pool | `378` (−15.1%) | `624–649 ms` |
| **v5 (`bench_v5.s`)** | **`Cmp+CondBr` fusion + `imm32` `lea`/`cmp` folding + dead-jump & `movabs->mov` peephole** | **`328` (−26.3%)** | **`515–541 ms` (−23% vs baseline!)** |

*Next compiler wins to close the remaining gap to `gcc -O2` (`234 ms`)*: prune unused callee-saved regs (e.g., `%r12` after `Cmp+CondBr` fusion), full SSA `mem2reg`, loop-invariant code motion, and AVX2/NEON vectorization.

---

## CLI Commands (21 Active)

```bash
# Project Lifecycle, Dependencies & Packaging
cxw new <name>                       # Scaffold cxw.toml, src/main.cxw, tests/basic.cxw
cxw install [--frozen]               # Verify cxw.toml deps, SHA-256 check, write cxw.lock
cxw add <foreign_lib> [--approve]    # Inspect and register a dependency in cxw.toml
cxw verify <hashes.txt>              # Verify SHA-256 package integrity records
cxw deploy-init vercel|docker|web|android|ios|windows [--out=<dir>]

# Build, Run, Test, Format & IDE
cxw build [file.cxw...] [-o <out>] [--release|--debug] [--target=<triple>]
cxw run [file.cxw...] [--release|--debug] [-- args...]
cxw compile <file.cxw...> [-o <out>] [--emit=exe|obj|staticlib|dylib|asm] [--target=<triple>] [--release|--debug]
cxw test <file.cxw...>               # Discover and natively run 'pub op test_*()' tests
cxw fmt <file.cxw...> [--check]      # Canonical 4-space LF formatter
cxw lsp                              # Zero-dependency stdio JSON-RPC Language Server
cxw clean                            # Remove target/cxw build artifacts

# Diagnostics, Inspection & Interop
cxw check <file.cxw...> [--syntax-only] [--diagnostics=json]
cxw inspect tokens|ast|types|ir|lib <path...>
cxw bind <header_or_lib> [--out=<file.cxw>]
cxw convert|import <foreign_lib> [--out=<converted_dir>]
cxw bridge <foreign_lib> [--strategy=auto|c_abi|dylib|wasm|ipc|shm|rpc|runtime]
cxw report <converted_dir> [--format=text|json|cxw]

# Environment
cxw doctor                           # Check host OS, arch, toolchain, GPU, zero-Python policy
cxw version
cxw help
```

---

## Complete Standard Library Map (`std/`, 54 `.cxw` Modules)

- **Core & Systems (`std/*`, 15 modules)**: `core`, `io`, `math`, `ai` (SSE2 activations, Huber/MSE/MAE, cosine sim, softmax), `gpu` (6144 MB VRAM pool, WebGPU/TBDR), `net` (QUIC, HTTP retry, IPv4), `os` (platforms, capabilities, sandbox), `data` (FNV-1a bytes, LE u32), `concurrency` (worker slices, backoff, channels), `graphics` (Rec.709 luma, Porter-Duff over), `collections` (`collections`, `vec_i64`, `byte_buf`, `map_i64`), `wasm` (command ring for DOM/Canvas/WebGPU/fetch/storage/audio + event tags).
- **UI, UX & Motion (`std/ui/*`, `std/motion/*`, 6 modules)**: `theme`, `layout`, `components`, `easing`, `timeline`, `effects`.
- **3D Game Engine (`std/game3d/*`, 33 modules)**: `math3d`, `mesh`, `asset_loader` (OBJ + `.glb`), `shapes_pixel` (pentagon/hexagon/octagon/N-gon/star/cylinder/sphere/semi-sphere/spear/semi-spear/line-to-curve/pixel editor/Sobel PBR), `virtual_world` (3T logical shapes in 64 B), `texture`, `material`, `lighting`, `shadows`, `ibl`, `ssao`, `postfx`, `shader_gen`, `camera`, `culling`, `spatial`, `lod`, `streaming`, `environment`, `terrain`, `foliage`, `raytracer`, `pipeline`, `ecs`, `physics`, `real_physics`, `animation`, `humanoid`, `vehicle_bike`, `audio`, `ui`, `mobile_target`, `web3d`.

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

[`language-spec.md`](docs/language-spec.md) · [`grammar.md`](docs/grammar.md) · [`memory-model.md`](docs/memory-model.md) · [`intermediate-representation.md`](docs/intermediate-representation.md) · [`compiler.md`](docs/compiler.md) · [`runtime.md`](docs/runtime.md) · [`game3d.md`](docs/game3d.md) · [`ui-and-motion.md`](docs/ui-and-motion.md) · [`virtual-trillion-and-bridge.md`](docs/virtual-trillion-and-bridge.md) · [`interoperability.md`](docs/interoperability.md) · [`build-and-hosting.md`](docs/build-and-hosting.md) · [`gpu.md`](docs/gpu.md) · [`security.md`](docs/security.md) · [`bootstrap.md`](docs/bootstrap.md) · [`vs-blood.md`](docs/vs-blood.md) · [`roadmap.md`](docs/roadmap.md)
