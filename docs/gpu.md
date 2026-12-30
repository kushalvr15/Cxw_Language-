# CXW GPU, Graphics & AI Architecture (`v0.1`)

## Configurable VRAM Pool (`vram_pool`)
- **Default budget**: **`6144 MB`** (`cxw.toml` `[gpu] vram_pool_mb = 6144`).
- This is a **configurable software allocation limit**, NOT a claim that physical GPU hardware possesses 6144 MB of VRAM.
- Implemented in `runtime/gpu` (`VramPool`) with 256-byte alignment, best-fit reuse, adjacent free-block coalescing, double-free/invalid-handle detection, live fragmentation telemetry, and deterministic `OutOfMemory` errors.

## Modular GPU Backend Architecture
- Probes dynamically for **NVIDIA CUDA** (`libcuda.so.1`), **Vulkan Compute** (`libvulkan.so.1`), **AMD ROCm/HIP** (`libamdhip64.so`), and **Apple Metal** (macOS).
- When no physical GPU driver/device is present, surfaces **`CpuFallback`** explicitly — never disguised as hardware GPU execution.

> **Current Host Status**: Physical GPU hardware execution is **`BLOCKED`** inside this CPU-only Linux VM (`nvidia-smi` / `libcuda.so.1` / `libvulkan.so.1` absent). VRAM pool budgeting, coalescing, OOM handling, H2D/D2H staging buffers, dense tensors, matmul, reverse-mode autodiff training, cosine RAG search, and ECS physics are **`VERIFIED`** via CPU execution and unit tests.

## Native AI & Graphics Foundations
- `runtime/gpu/src/ai.rs`: dense `Tensor`, `matmul`, `relu`, `cosine_similarity`, `top_k_similar` (RAG), and reverse-mode autodiff `Tape` (verified by training `y = 3x + 2` via MSE + SGD with zero Python).
- `runtime/gpu/src/graphics.rs`: `Vec3`, `Transform`, and deterministic `EcsWorld` physics stepping.
- `std/gpu`, `std/graphics`, `std/ai`: native `.cxw` modules compiled directly to standalone static ELF64 binaries.
