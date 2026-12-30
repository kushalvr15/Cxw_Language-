# CXW `std.game3d` — 3D Game Engine Library (`v0.1`)

Pure native CXW 3D game engine standard library (**zero Python, zero libc, zero external crates**) designed around modern Unreal Engine / Unity architecture and real-time optimization theory.

- **Mobile-first**: tailored for Android (**Vulkan** primary / GLES3 fallback) and iOS (**Metal** primary) with TBDR transient attachments, ASTC/ETC2 compression budgeting, Dynamic Resolution Scaling (DRS), thermal throttling governor, and notch-aware multi-touch HUD layouts.
- **Web 3D ready**: Three.js-style WebGPU/WebGL2 scene descriptor export plus quantized `i16` binary delta-state compression so servers send only changed entities (minimal server CPU & bandwidth) while browsers interpolate smoothly.
- **Honest verification status**:
  - `VERIFIED` (CPU execution, native static ELF64 x86-64 binaries): all 29 modules under `std/game3d/`, SSE2 `f64` heap/sqrt/bitcast runtime intrinsics, and `compiler/linker/tests/game3d_library.rs`.
  - `PLANNED / BLOCKED` (requires target hardware/SDKs): final Android NDK/Vulkan APK packaging, iOS Xcode/Metal IPA packaging, and browser WebGPU/WebGL2 runtime shells.

## Runtime Intrinsics Added

Minimal pure-SSE2 / x86-64 freestanding helpers in `runtime/filesystem/io.s` (registered in `compiler/resolver`, `compiler/types`, and `compiler/backend`):

| Intrinsic | Signature | Instruction |
| --- | --- | --- |
| `rt_load_f64` | `(ptr: i64, idx: i64) -> f64` | `movsd (%rdi, %rsi, 8), %xmm0` |
| `rt_store_f64` | `(ptr: i64, idx: i64, val: f64) -> ()` | `movsd %xmm0, (%rdi, %rsi, 8)` |
| `rt_f64_sqrt` | `(x: f64) -> f64` | `sqrtsd %xmm0, %xmm0` |
| `rt_f64_to_bits` | `(x: f64) -> i64` | `movq %xmm0, %rax` |
| `rt_bits_to_f64` | `(bits: i64) -> f64` | `movq %rdi, %xmm0` |

## Modules (`std/game3d/`)

| Module | Purpose |
| --- | --- |
| `std.game3d.math3d` | Pure-CXW `sin/cos/tan/atan/atan2/asin/acos/exp/ln/pow` (zero libm), SSE2 `fbuf`, zero-alloc `Vec3`, `Quat` (SLERP), `Mat4` (perspective/look-at/transform) |
| `std.game3d.camera` | Speed-reactive chase cam, cockpit cam, screen projection, Gribb/Hartmann 6-plane frustum extraction |
| `std.game3d.mesh` | Procedural 3D model making in code: box, plane, stunt ramp, UV sphere, cylinder, wheel torus, oriented tube, sculpted rock cliff, beveled stone slab, smooth normals, AABB, merge, Wavefront `.OBJ` exporter |
| `std.game3d.texture` | RGBA8 buffers, bilinear sampling, noise/FBM, asphalt, buildings, skin, fabric, brushed metal, cobblestone, lush grass, cliff rock, dirt path, tree bark, alpha-cutout leaf clusters, Sobel normal maps, mipmaps, ASTC/ETC2/BC7 sizing |
| `std.game3d.material` | PBR metallic-roughness + clearcoat (bike paint/helmet) + SSS (human skin) + sheen (fabric) + emissive (lights) + state-sort keys + 12 curated presets |
| `std.game3d.lighting` | Cook-Torrance GGX BRDF, Smith-Schlick, Fresnel-Schlick, SSS wrap skin lighting, backlit foliage translucency, normal bump perturbation, split-tone grading, day/golden-hour/night sun, ACES filmic tone map, sRGB, CSM splits, mobile light culling |
| `std.game3d.shadows` | Orthographic directional shadow map, occluder sphere splatting, slope-scale bias, and 3×3 PCF soft shadow filtering |
| `std.game3d.environment` | Rayleigh/Mie day & sunset skybox, volumetric FBM cumulus clouds, sun god-ray scatter, height-based exponential fog, bloom boost, vignette |
| `std.game3d.terrain` | Procedural heightmap terrain (rolling valleys, winding paths, cliff ridges), finite-difference normals, grass/path/rock slope splatting |
| `std.game3d.foliage` | Branching broadleaf trees (flared roots, limbs, layered crowns), tropical palm trees, swaying grass tufts, wildflowers, backlit leaf translucency |
| `std.game3d.ibl` | Unreal-style Split-Sum EnvBRDF approximation, multi-scattering energy compensation, sky/ground irradiance & prefiltered specular reflection |
| `std.game3d.ssao` | Halton low-discrepancy sampling, 8-tap range-checked depth SSAO, bilateral blur weights, ground contact AO |
| `std.game3d.postfx` | Physical EV100 auto-exposure, soft-knee bloom, TAA Halton jitter & variance clamp, AgX tone mapping, DoF CoC, film grain |
| `std.game3d.raytracer` | Analytic ray-sphere/plane intersection, dielectric Schlick Fresnel, reflection vectors, and smooth-union SDF sculpting primitives |
| `std.game3d.shader_gen` | Hardware GPU PBR shader code generator emitting GLSL 450 (Vulkan), WGSL (WebGPU), and MSL (iOS/macOS Metal TBDR) |
| `std.game3d.culling` | Back-face, 6-plane frustum (sphere & AABB p-vertex), screen-pixel coverage culling, software Hi-Z coarse occlusion depth grid, PVS sector bitmask, cull telemetry |
| `std.game3d.spatial` | AABB overlap/merge/surface-area, Slab ray-AABB intersection, O(1) 2D spatial hash grid |
| `std.game3d.lod` | Screen-coverage LOD0..LOD3/Impostor/Culled with hysteresis band, thermal LOD bias, material state-key draw-call batch sorter |
| `std.game3d.streaming` | Predictive velocity-lookahead open-world chunk streaming, frame-sliced RAM/VRAM budgeter, zero-alloc LIFO object pool |
| `std.game3d.ecs` | SoA Entity-Component-System, generational IDs, component bitmasks, dirty-flag parent-child transform propagation |
| `std.game3d.physics` | Fixed-timestep accumulator, gravity, spring-damper suspension, sphere/ground restitution & friction, sleeping body optimization |
| `std.game3d.animation` | 16-bone humanoid rig, analytic two-bone IK (Law of Cosines), gait cycles, cross-fade blending, rider lean from bike |
| `std.game3d.humanoid` | Procedural Indian rider/NPC builder: multi-tone SSS human skin + pore texture, woven shirt/jacket, denim jeans, shoes, hair, clearcoat helmet |
| `std.game3d.vehicle_bike` | Arcade-sim motorcycle physics (5 gears, RPM, lean, wheelie/stoppie, nitro, jump) + procedural 3D bike builder (tank, forks, chrome exhaust, torus tires, lights) |
| `std.game3d.ui` | Indian Bikes Driving 3D style mobile touch HUD with notch safe-area insets, multi-touch hit-testing, minimap radar projection, cheat-code phone dialer |
| `std.game3d.audio` | Inverse-distance attenuation, equal-power stereo panning, Doppler pitch shift, 4-stroke engine RPM fundamental frequency, mobile voice culling |
| `std.game3d.mobile_target` | Android Vulkan/GLES3 & iOS Metal profiles, TBDR transient attachment bandwidth savings, DRS & thermal throttling governor, ASTC/ETC2 selector, config export |
| `std.game3d.web3d` | Lightweight Three.js-style WebGPU/WebGL2 scene JSON export + quantized `i16` binary delta-state encoder/decoder + client-side interpolation |
| `std.game3d.pipeline` | Unified render pass orchestrator: ECS dirty transforms → culling → thermal LOD → sorted draw-call batches |

## Optimization Theory Applied

1. **Render & Load Only What Is Visible**: Distance cull → small-feature screen-pixel cull → 6-plane frustum cull → conservative Hi-Z software occlusion cull → PVS bitmask.
2. **LOD Without Popping**: Screen-space coverage selection with hysteresis bands + thermal LOD bias to prevent frame-time spikes on mobile.
3. **Draw-Call Minimization**: Combined `(material_sort_key << 16) | mesh_id` batch sorting maximizes instancing and cuts Vulkan/Metal/WebGL2 driver overhead.
4. **Open-World Streaming**: Velocity-biased lookahead chunk prefetch prevents pop-in at high bike speeds; frame-sliced byte budgets prevent loading hitches.
5. **Mobile TBDR Efficiency**: `StoreOp::DontCare` for transient depth/MSAA buffers keeps data in on-chip tile SRAM, saving megabytes per frame of DRAM bandwidth on Android and iOS GPUs.
6. **Low-Server-CPU Web 3D**: Unchanged entities transmit `0` bytes; moving entities quantize to `i16` cm coordinates (`8` bytes/entity including ID), while clients smoothly interpolate at 60–120 FPS.

## Library Usage

Import only the modules you need from `std/game3d/` alongside `std/collections/byte_buf.cxw` (when using OBJ/config/Web3D export):

```cxw
use std.game3d.math3d
use std.game3d.camera
use std.game3d.mesh
use std.game3d.material
use std.game3d.lighting
use std.game3d.culling
use std.game3d.lod
use std.game3d.mobile_target
use std.game3d.web3d
use std.game3d.pipeline
```

Run the native library test suite with:

```bash
cargo test -p cxw-linker --test game3d_library
```
