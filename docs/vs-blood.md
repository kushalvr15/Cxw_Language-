# CXW vs Blood (`anomalyco/blood`) — Honest Technical Comparison

Based on public documentation and releases for **`anomalyco/blood`** (early pre-alpha, v0.0.28, December 2026) and direct inspection of **`Cxw_Language-`** (`v0.8.0-phase8`).

## 1. What Blood (`anomalyco/blood`) Actually Is
- MIT-licensed, AI-agent-friendly systems programming language from AnomalyCo (OpenCode team), opened Dec 2026.
- **Compiler & backend:** Self-hosting compiler using **LLVM** for release builds (plus fast incremental definition-addressed checking: ~0.2s reported on one-line edits).
- **Safety & effects:** Lexical ownership without lifetime parameters (early pre-alpha; README notes known ownership-checker gaps), typed effects/capabilities (`needs` / `fails`), `requires`/`ensures` runtime contracts, zero-unsafe stdlib.
- **Targets:** Native (Linux x86-64/ARM64, macOS ARM64, experimental Windows) and **WebAssembly** (`wasm-ld`).
- **Testing & tooling:** Built-in property-based testing with shrinking, finite-state model checking (`verify`), structured concurrency, `@derive`, LSP, VS Code/Zed/Neovim/Sublime plugins, and 128 first-party packages (SQL, HTTP, gRPC, UI, TLS via AWS-LC).
- **Honest caveats noted in Blood's own docs & independent tests:**
  - Early pre-alpha, no backward compatibility before 1.0; crypto/TLS unaudited.
  - Independent test by Charlie Marsh (Ruff/uv) found a clean rewrite in **Rust** matched or beat Blood's speed (1.5× vs 2× on a parser rewrite) because both emit LLVM IR.

## 2. Side-by-Side Comparison Matrix

| Dimension | Blood (v0.0.28) | CXW (`v0.8.0-phase8`) | Who Leads Today (Honest) |
| --- | --- | --- | --- |
| **Release optimizer / peak loop speed** | LLVM optimizing backend | Zero-dep custom x86-64 emitter + IR optimizer (`const-fold` int/bool/f64, identities, CSE, DCE, leaf inlining ≤24) | **Blood** (LLVM beats hand-rolled non-SSA backend on tight numeric loops) |
| **Static binary footprint & zero-libc** | Links C/LLVM runtime / AWS-LC where used; small WASM reported | **~8–30 KB zero-libc static ELF64** (`not a dynamic executable`, zero runtime deps) | **CXW** |
| **Bootstrap independence** | C + shell + LLVM + self-hosted compiler | **Zero external Rust crates, zero Python, zero LLVM** (pure Rust std bootstrap → `cxwc.cxw` v2) | **CXW** (for zero-dependency simplicity) |
| **Target architectures** | Linux x86-64/ARM64, macOS ARM64, Win64 (exp), WASM | Linux x86-64 (`VERIFIED`), Win64 (asm-only), ARM64/macOS/Android/WASM (`E0801 Planned`) | **Blood** |
| **Effects & capability model** | Typed `needs` / `fails` + mockable services | Effect & capability checking (`compiler/effects`), hybrid ownership/arena/lease checker (`compiler/memory`) | **Blood** (more ergonomic service swapping; CXW has explicit arenas/leases) |
| **Incremental check & LSP** | Definition-addressed store (~0.2s incremental), LSP | Whole-module check (fast for small/medium repos; no LSP daemon yet) | **Blood** |
| **Multi-language library conversion & bridge** | C FFI (`std.Unsafe` restricted) | **Conversion-first pipeline** (`cxw convert`, auto-bridge, 7 mechanisms, 11 non-Python adapters, 16-field report, SHA-256 allowlist) | **CXW** |
| **Built-in 3D game engine & VRAM pool** | General `pkg/ui`, audio, media | **30 modules** in `std.game3d` (PBR/IBL/SSAO/TAA/AgX/SDF raytracer/shader gen/RK4/Pacejka/2-bone IK) + 6144 MB `VramPool` | **CXW** (domain-specific) |
| **Ecosystem packages & docs** | 128 first-party packages (HTTP, SQL, gRPC, TLS) | Core `std/*` + `std.game3d` (30 modules); no central registry yet | **Blood** |
| **Self-hosting maturity** | Self-hosted compiler | `bootstrap/cxwc.cxw` v2 (compiles subset; full `Stage-2 == Stage-3` NOT done) | **Blood** |

## 3. Concrete Engineering Plan to Surpass Blood (Without Hype)
1. **SSA + XMM/SSE2 register allocation & loop strength reduction** (closes the gap to LLVM/C/Rust without adding external crates, OR add an optional LLVM/Cranelift backend flag while keeping zero-dep x86-64 as fast debug mode).
2. **ARM64 (`aarch64-linux-gnu` / `aarch64-linux-android`) & WebAssembly (`wasm32`) emitters** (unlocks Android, iOS, macOS Apple Silicon, and Vercel/browser execution!).
3. **Incremental per-function compilation cache + built-in LSP server** (`cxw lsp`) for sub-100ms edit-to-error feedback.
4. **Built-in property-based testing (`cxw test --fuzz`) and mockable effect providers** inside CXW's existing `compiler/effects` system.
5. **Full `Stage-2 == Stage-3` self-hosted compiler** (`bootstrap/cxwc.cxw`).
6. **Verified `cxw` central registry** with mandatory SHA-256 + capability manifest enforcement (`cxw install`).
