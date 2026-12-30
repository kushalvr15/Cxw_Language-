//! CXW Phase 7 GPU Abstraction, Device Discovery, and Configurable VRAM Pool Manager.
//! Default `vram_pool` budget is 6144 MB — a configurable software allocation limit,
//! NOT a guarantee that physical GPU hardware possesses that much memory.

pub mod ai;
pub mod graphics;

use std::collections::BTreeMap;
use std::path::Path;

pub const DEFAULT_VRAM_POOL_MB: u64 = 6144;
pub const VRAM_ALIGNMENT: u64 = 256;

/// Supported modular GPU backend ecosystems.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuBackendKind {
    Cuda,
    Vulkan,
    Rocm,
    Metal,
    /// Explicit software fallback when no physical GPU driver/device is detected.
    CpuFallback,
}

impl GpuBackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            GpuBackendKind::Cuda => "CUDA",
            GpuBackendKind::Vulkan => "Vulkan Compute",
            GpuBackendKind::Rocm => "AMD ROCm/HIP",
            GpuBackendKind::Metal => "Apple Metal",
            GpuBackendKind::CpuFallback => "CPU Fallback (no physical GPU)",
        }
    }
}

/// Discovered compute device metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuDeviceInfo {
    pub id: u32,
    pub name: String,
    pub backend: GpuBackendKind,
    pub is_physical_gpu: bool,
    pub driver_present: bool,
}

/// Probes host dynamic library paths honestly for GPU driver ecosystems.
/// Never disguises CPU fallback as a physical GPU.
pub fn discover_devices() -> Vec<GpuDeviceInfo> {
    let mut devices = Vec::new();
    let mut next_id = 0u32;

    let cuda_paths = [
        "/usr/lib/x86_64-linux-gnu/libcuda.so.1",
        "/usr/local/cuda/lib64/libcudart.so",
    ];
    if cuda_paths.iter().any(|p| Path::new(p).exists()) {
        devices.push(GpuDeviceInfo {
            id: next_id,
            name: "NVIDIA CUDA Driver Loader (hardware unprobed)".into(),
            backend: GpuBackendKind::Cuda,
            is_physical_gpu: false,
            driver_present: true,
        });
        next_id += 1;
    }

    let vulkan_paths = [
        "/usr/lib/x86_64-linux-gnu/libvulkan.so.1",
        "/usr/lib/aarch64-linux-gnu/libvulkan.so.1",
    ];
    if vulkan_paths.iter().any(|p| Path::new(p).exists()) {
        devices.push(GpuDeviceInfo {
            id: next_id,
            name: "Vulkan Loader Library (no GPU device verified)".into(),
            backend: GpuBackendKind::Vulkan,
            is_physical_gpu: false,
            driver_present: true,
        });
        next_id += 1;
    }

    if Path::new("/opt/rocm/lib/libamdhip64.so").exists() {
        devices.push(GpuDeviceInfo {
            id: next_id,
            name: "AMD ROCm/HIP Loader (hardware unprobed)".into(),
            backend: GpuBackendKind::Rocm,
            is_physical_gpu: false,
            driver_present: true,
        });
        next_id += 1;
    }

    if cfg!(target_os = "macos") {
        devices.push(GpuDeviceInfo {
            id: next_id,
            name: "Apple Metal Framework (hardware unprobed)".into(),
            backend: GpuBackendKind::Metal,
            is_physical_gpu: false,
            driver_present: true,
        });
        next_id += 1;
    }

    if devices.is_empty() {
        devices.push(GpuDeviceInfo {
            id: next_id,
            name: "Host CPU Reference Executor".into(),
            backend: GpuBackendKind::CpuFallback,
            is_physical_gpu: false,
            driver_present: false,
        });
    }

    devices
}

/// GPU/VRAM runtime error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuError {
    OutOfMemory {
        requested: u64,
        available: u64,
        budget: u64,
    },
    InvalidHandle(u64),
    DoubleFree(u64),
    ZeroSizeAllocation,
    NoPhysicalGpu(String),
}

/// Opaque handle representing a live allocation inside [`VramPool`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VramHandle {
    pub id: u64,
    pub offset: u64,
    pub size: u64,
}

#[derive(Debug, Clone)]
struct FreeBlock {
    offset: u64,
    size: u64,
}

#[derive(Debug, Clone)]
struct LiveBlock {
    offset: u64,
    size: u64,
    #[allow(dead_code)]
    tag: String,
}

/// Live telemetry snapshot for [`VramPool`].
#[derive(Debug, Clone, PartialEq)]
pub struct VramStats {
    pub budget_bytes: u64,
    pub used_bytes: u64,
    pub peak_used_bytes: u64,
    pub free_bytes: u64,
    pub live_allocations: usize,
    pub free_blocks: usize,
    pub largest_free_block: u64,
    /// `0.0` = no fragmentation (single contiguous free block); approaches `1.0` as free space fragments.
    pub fragmentation_ratio: f64,
}

/// Configurable software VRAM allocation budget pool with best-fit reuse,
/// block coalescing, fragmentation monitoring, and deterministic OOM checks.
#[derive(Debug)]
pub struct VramPool {
    budget_bytes: u64,
    used_bytes: u64,
    peak_used_bytes: u64,
    next_id: u64,
    live: BTreeMap<u64, LiveBlock>,
    free_list: Vec<FreeBlock>,
}

impl VramPool {
    pub fn with_default_budget() -> Self {
        Self::new_mb(DEFAULT_VRAM_POOL_MB)
    }

    pub fn new_mb(budget_mb: u64) -> Self {
        Self::new_bytes(budget_mb.saturating_mul(1024 * 1024))
    }

    pub fn new_bytes(budget_bytes: u64) -> Self {
        let free_list = if budget_bytes > 0 {
            vec![FreeBlock {
                offset: 0,
                size: budget_bytes,
            }]
        } else {
            Vec::new()
        };
        Self {
            budget_bytes,
            used_bytes: 0,
            peak_used_bytes: 0,
            next_id: 1,
            live: BTreeMap::new(),
            free_list,
        }
    }

    pub fn alloc(&mut self, requested: u64, tag: impl Into<String>) -> Result<VramHandle, GpuError> {
        if requested == 0 {
            return Err(GpuError::ZeroSizeAllocation);
        }
        let aligned = (requested + (VRAM_ALIGNMENT - 1)) & !(VRAM_ALIGNMENT - 1);

        // Best-fit search across free blocks.
        let mut best_idx: Option<usize> = None;
        let mut best_size = u64::MAX;
        for (i, blk) in self.free_list.iter().enumerate() {
            if blk.size >= aligned && blk.size < best_size {
                best_size = blk.size;
                best_idx = Some(i);
            }
        }

        let Some(idx) = best_idx else {
            return Err(GpuError::OutOfMemory {
                requested: aligned,
                available: self.budget_bytes.saturating_sub(self.used_bytes),
                budget: self.budget_bytes,
            });
        };

        let blk = self.free_list.remove(idx);
        let offset = blk.offset;
        if blk.size > aligned {
            self.free_list.push(FreeBlock {
                offset: offset + aligned,
                size: blk.size - aligned,
            });
        }

        let id = self.next_id;
        self.next_id += 1;
        self.used_bytes += aligned;
        self.peak_used_bytes = self.peak_used_bytes.max(self.used_bytes);
        self.live.insert(
            id,
            LiveBlock {
                offset,
                size: aligned,
                tag: tag.into(),
            },
        );

        Ok(VramHandle {
            id,
            offset,
            size: aligned,
        })
    }

    pub fn free(&mut self, handle: VramHandle) -> Result<(), GpuError> {
        if handle.id == 0 || handle.id >= self.next_id {
            return Err(GpuError::InvalidHandle(handle.id));
        }
        let Some(blk) = self.live.remove(&handle.id) else {
            return Err(GpuError::DoubleFree(handle.id));
        };
        self.used_bytes = self.used_bytes.saturating_sub(blk.size);
        self.free_list.push(FreeBlock {
            offset: blk.offset,
            size: blk.size,
        });
        self.coalesce();
        Ok(())
    }

    fn coalesce(&mut self) {
        self.free_list.sort_by_key(|b| b.offset);
        let mut merged: Vec<FreeBlock> = Vec::with_capacity(self.free_list.len());
        for blk in self.free_list.drain(..) {
            if let Some(last) = merged.last_mut() {
                if last.offset + last.size == blk.offset {
                    last.size += blk.size;
                    continue;
                }
            }
            merged.push(blk);
        }
        self.free_list = merged;
    }

    pub fn stats(&self) -> VramStats {
        let free_bytes = self.budget_bytes.saturating_sub(self.used_bytes);
        let largest_free_block = self.free_list.iter().map(|b| b.size).max().unwrap_or(0);
        let fragmentation_ratio = if free_bytes == 0 || largest_free_block == free_bytes {
            0.0
        } else {
            1.0 - (largest_free_block as f64 / free_bytes as f64)
        };
        VramStats {
            budget_bytes: self.budget_bytes,
            used_bytes: self.used_bytes,
            peak_used_bytes: self.peak_used_bytes,
            free_bytes,
            live_allocations: self.live.len(),
            free_blocks: self.free_list.len(),
            largest_free_block,
            fragmentation_ratio,
        }
    }
}

/// Host↔device tracked buffer (CPU-backed staging buffer when no physical GPU is attached).
#[derive(Debug)]
pub struct GpuBuffer {
    pub handle: VramHandle,
    device_bytes: Vec<u8>,
}

impl GpuBuffer {
    pub fn alloc(pool: &mut VramPool, bytes: usize, tag: &str) -> Result<Self, GpuError> {
        let handle = pool.alloc(bytes as u64, tag)?;
        Ok(Self {
            handle,
            device_bytes: vec![0u8; bytes],
        })
    }

    pub fn copy_h2d(&mut self, host_src: &[u8]) -> Result<(), GpuError> {
        let n = host_src.len().min(self.device_bytes.len());
        self.device_bytes[..n].copy_from_slice(&host_src[..n]);
        Ok(())
    }

    pub fn copy_d2h(&self, host_dst: &mut [u8]) -> Result<(), GpuError> {
        let n = host_dst.len().min(self.device_bytes.len());
        host_dst[..n].copy_from_slice(&self.device_bytes[..n]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_vram_pool_is_6144_mb_and_enforces_oom_and_coalescing() {
        let default_pool = VramPool::with_default_budget();
        assert_eq!(default_pool.stats().budget_bytes, 6144 * 1024 * 1024);

        let mut pool = VramPool::new_bytes(1024);
        let a = pool.alloc(256, "a").unwrap();
        let b = pool.alloc(256, "b").unwrap();
        let c = pool.alloc(256, "c").unwrap();
        assert_eq!(pool.stats().used_bytes, 768);

        // Exceeds budget -> deterministic OOM.
        assert!(matches!(pool.alloc(512, "oom"), Err(GpuError::OutOfMemory { .. })));

        // Free middle block creates fragmentation, freeing neighbors coalesces cleanly.
        pool.free(b).unwrap();
        assert_eq!(pool.free(b), Err(GpuError::DoubleFree(b.id)));
        assert!(pool.stats().fragmentation_ratio > 0.0);

        pool.free(a).unwrap();
        pool.free(c).unwrap();
        let st = pool.stats();
        assert_eq!(st.used_bytes, 0);
        assert_eq!(st.free_blocks, 1);
        assert_eq!(st.fragmentation_ratio, 0.0);
        assert_eq!(st.peak_used_bytes, 768);
    }

    #[test]
    fn host_to_device_and_back_roundtrip_and_honest_discovery() {
        let devs = discover_devices();
        assert!(!devs.is_empty());

        let mut pool = VramPool::new_mb(16);
        let mut buf = GpuBuffer::alloc(&mut pool, 8, "weights").unwrap();
        buf.copy_h2d(b"CXW-GPU!").unwrap();
        let mut out = [0u8; 8];
        buf.copy_d2h(&mut out).unwrap();
        assert_eq!(&out, b"CXW-GPU!");
        pool.free(buf.handle).unwrap();
    }
}
