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

> **Update:** CXW now has a **zero-dependency WebAssembly MVP binary backend** (`--target=wasm32 --emit=wasm`) verified live in Node.js v22, plus an **ARM64 (AAPCS64) assembly emitter** (`--target=android-arm64 --emit=asm`). Linking native Android APKs or Windows `.exe` still requires target OS linker/NDK tooling on matching hosts.

### Do You Need to Host Anything for `cxw install` or Vercel?
- **For `cxw install`:** **No server required.** `cxw install` checks local/vendored dependencies and SHA-256 lockfiles (`cxw.lock`) completely offline. (A public registry host is only needed if you later want npm-style remote downloading.)
- **For Vercel (Web):** **No backend server needed for `.wasm` + static HTML/JS apps.** Run `cxw build --release --target=wasm32 --emit=wasm` to emit a tiny `.wasm` file, put it in `public/`, run `cxw deploy-init vercel`, and deploy. Only **native Linux x86-64 server binaries** need Docker hosting (Fly.io / Railway / Render / VPS).

---

## 3. Complete Install / Build / Run Commands by Target

| Target | Install / Check | Build Command | Run Command | Honest Status |
| --- | --- | --- | --- | --- |
| **Linux Native / CLI / Server** | `cxw install` | `cxw build --release src/main.cxw -o target/cxw/app` | `./target/cxw/app` | `VERIFIED` (zero-libc static ELF64) |
| **Web (WebAssembly `.wasm`)** | `cxw install` | `cxw build --release --target=wasm32 --emit=wasm src/main.cxw -o public/app.wasm` | Load in browser (`WebAssembly.instantiate`) or `node` | `VERIFIED` (live Node.js v22 exec, 494B demo!) |
| **3D Game (Linux CPU / Asset-Ready)** | `cxw install` | `cxw build --release std/collections/byte_buf.cxw std/game3d/*.cxw game.cxw -o target/cxw/game` | `./target/cxw/game` | `VERIFIED` (31 modules incl. OBJ loader, IK, PBR) |
| **AI / Compute (`std/ai`, `VramPool`)** | `cxw install` | `cxw build --release std/ai/*.cxw app.cxw -o target/cxw/ai_app` | `./target/cxw/ai_app` | `VERIFIED` (CPU/Pool); HW GPU kernels `BLOCKED` |
| **Windows App (`x86_64`)** | `cxw install` | `cxw build --release --target=windows-x86_64 --emit=asm src/main.cxw -o target/cxw/app.s` | Link `app.s` on Windows/MinGW host → `app.exe` | `ASM-ONLY` (linking requires Windows/MinGW) |
| **Android APK (`arm64-v8a`)** | `cxw install` | `cxw build --release --target=android-arm64 --emit=asm src/main.cxw -o target/cxw/app_arm64.s` | Assemble/link via NDK `clang`/`ld` + `ANativeActivity` APK wrapper | `ASM-ONLY` (full zero-NDK APK packaging planned) |

---

## 4. Why Android Currently Needs OS ABI Shims (Honest Reality)
- Every language on Earth (including **C, C++, Rust, and Zig**) must talk to Android's OS loader (`libandroid.so` / `ANativeActivity` for zero-Java APKs, or a JVM `Activity` + `classes.dex`) because Android enforces that ABI for windowing, touch events, and Vulkan/GLES surfaces.
- CXW now emits **real AAPCS64 ARM64 assembly** (`--target=android-arm64 --emit=asm`) with zero external crates. Remaining work for 1-command `.apk` output is an Android NDK-free ELF `.so` linker + `ANativeActivity` ABI wrapper + zip/align/sign APK packager.

---

## 5. Compiler Fixes & Upgrades Verified
1. **SysV64 & Win64 `>8 f64` parameter stack-offset bug** fixed in `compiler/backend/src/lib.rs` (verified by unit test + live 9-`f64` ELF64 call `solve_rider_sport_pose`).
2. **Zero-dependency WebAssembly MVP binary (`.wasm`) & text (`.wat`) backend** (`compiler/backend/src/wasm.rs`) supporting recursion, loops, mutable `var` linear-memory stack frames, `i64`/`f64`/`bool`, and `memory` export.
3. **ARM64 (AAPCS64) assembly emitter** (`compiler/backend/src/aarch64.rs`).
4. **Leaf-function XMM/SSE2 register allocation (`%xmm8`–`%xmm15`) & x86-64 peephole optimizer** (`compiler/backend/src/regalloc.rs`, `compiler/backend/src/lib.rs`).
5. **Levenshtein fuzzy `"did you mean?"` error suggestions** (`compiler/diagnostics/src/lib.rs`, `compiler/resolver/src/lib.rs`).
6. **Stronger converter & bridge**: automatic C `for`-loop and `++`/`--` conversion (`tools/converter/src/lib.rs`) + exact remediation hints for all 15 failure codes `E0910`–`E0924` (`interop/bridge/src/lib.rs`).
