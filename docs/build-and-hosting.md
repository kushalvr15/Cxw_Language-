# Building, Installing, Hosting & Android/NDK Guide for CXW

This guide answers three practical questions honestly based on what CXW **`v0.8.0-phase8`** actually supports today.

---

## 1. Installing Dependencies & Building CXW Apps (like `npm install` / `npm build`)

| Workflow | npm / Node.js | CXW |
| --- | --- | --- |
| Create project | `npm init` | `cxw new my_app` |
| Install & verify deps | `npm install` | `cxw install` (writes deterministic `cxw.lock`) |
| Strict CI lock check | `npm ci` | `cxw install --frozen` |
| Add a library | `npm install <pkg>` | `cxw add <local_lib> [--approve]` |
| Compile binary | `npm run build` | `cxw build --release` |
| Run project | `npm start` | `cxw run --release` |
| Run unit tests | `npm test` | `cxw test` |
| Format code | `npx prettier` | `cxw fmt src/*.cxw` |
| Inspect host/toolchain | — | `cxw doctor` |

> **Honest note:** CXW does not have a centralized remote package registry (`registry.npmjs.org` equivalent) yet. `cxw install` verifies the native assembler/linker (`as`, `ld`), checks SHA-256 checksums for local/vendored dependencies listed in `cxw.toml`, and writes/verifies `cxw.lock`.

Example end-to-end build:
```sh
cxw new hello_app
cd hello_app
cxw install
cxw test
cxw build --release -o target/cxw/hello_app
./target/cxw/hello_app
```

---

## 2. Why Vercel Failed (Default `npm install`) & How to Host CXW Apps

### Why Vercel ran `npm install`
Vercel detects unknown repositories as Node.js apps by default and invokes `npm install` unless overridden in `vercel.json`.

### Fix for static / Web frontend deployments on Vercel
Generate a ready-to-use override config:
```sh
cxw deploy-init vercel
```
This writes:
- `vercel.json` setting `"installCommand": "echo 'CXW project: skipping npm install'"`, `"buildCommand": "sh build_web.sh"`, and `"outputDirectory": "public"`.
- `build_web.sh` producing static web output inside `./public`.

> **Important limitation:** Vercel's serverless runtime does **not** execute arbitrary custom Linux x86-64 ELF64 binaries, and CXW does **not** yet emit WebAssembly (`.wasm`). Use Vercel for static web assets (`HTML/CSS/JS` + `std.game3d.web3d` frontend scenes) and host native CXW backend binaries via Docker.

### Hosting native CXW server / CLI apps (Fly.io, Railway, Render, VPS)
Generate a minimal **`FROM scratch`** zero-libc container:
```sh
cxw build --release -o target/cxw/app
cxw deploy-init docker
docker build -t my-cxw-app .
```
Because CXW emits static Linux x86-64 ELF64 binaries with **zero glibc/Python/Node/Rust runtime**, the resulting container contains literally just `/app`.

---

## 3. Why Android Builds Currently Need NDK / Java / Rust (Honest Status)

Referring to Android APK builds:
- **Android OS requires** either a JVM `Activity` (`classes.dex` from Java/Kotlin) **or** an NDK `android.app.NativeActivity` (`android:hasCode="false"`, zero Java) linked against Android's `libandroid.so` / `libc.so` for windowing, surface locking, touch events, and OpenGL ES / Vulkan.
- **CXW today (`v0.8.0-phase8`)** compiles natively to **`x86_64-unknown-linux-gnu`** static ELF64 (`aarch64-*` targets honestly emit diagnostic **`E0801`**). Its runtime exposes Linux x86-64 syscalls (`openat`/`read`/`write`/`mmap`) only — no Android windowing, touch, audio, or Vulkan/GLES bindings yet.
- **Why you saw `.java` or Rust shims in an Android app:** those layers bridged the OS boundary (Android lifecycle/window/input) while game/engine logic lived in CXW.

### Exact path to 100% native CXW Android APKs (Planned — NOT implemented yet)
1. Add an **`aarch64-linux-android` (ARM64 AAPCS64)** machine-code emitter in `compiler/backend/`.
2. Add a thin zero-Java `ANativeActivity` ABI shim linking against Android NDK `libandroid.so`, `liblog.so`, and `libvulkan.so` / `libEGL.so`.
3. Add `cxw build --target=aarch64-linux-android --emit=so` + APK zip/align/sign packaging in `tools/cli/`.

---

## 4. Compiler Note Fixed in This Release
As discovered during `verdant-relic` testing, `compiler/backend/src/lib.rs` previously had a **SysV64 `>8 f64` parameter stack-offset bug** (subtracting `arg_regs.len() == 6` instead of tracking actual stack slots, and omitting spilled float pushes in `emit_call_raw`).

**Fixed & verified (`VERIFIED`):**
- `emit_function` now tracks independent `gp_idx` (6), `fp_idx` (8), and contiguous `stack_idx` on SysV64 (plus shared 4-slot + 32B shadow-space math on Win64).
- `emit_call_raw` now pushes both spilled GPR and spilled FP arguments right-to-left in exact ABI order.
- Verified with unit test `sysv64_many_float_and_mixed_params_use_exact_stack_slots` AND native ELF64 execution of `real_physics.solve_rider_sport_pose(...)` (9 `f64` + 1 `i64` parameters) in `game3d_library`.
