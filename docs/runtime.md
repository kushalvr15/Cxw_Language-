# CXW Modular Native Runtime (`v0.1`)

The Linux x86-64 bootstrap runtime is freestanding x86-64 assembly communicating directly with the Linux kernel via `syscall`:
- **No `libc`**
- **No Rust runtime (`libstd`)**
- **No Python, Node.js, or JVM**

## Modules
| Path | Responsibility | Symbols |
| --- | --- | --- |
| `runtime/core_entry.s` | Program entry, exit syscall, integer power helper | `_start`, `cxw_rt_exit`, `cxw_rt_pow_i64` |
| `runtime/memory/arena.s` | Scoped bump arenas backed by `mmap`/`munmap` | `cxw_rt_arena_enter`, `cxw_rt_arena_alloc`, `cxw_rt_arena_reset` |
| `runtime/allocator/heap.s` | Owned heap allocations backed by `mmap`/`munmap` | `cxw_rt_heap_alloc`, `cxw_rt_heap_free` |
| `runtime/filesystem/io.s` | Direct stdout writes via `SYS_write` | `cxw_rt_write_stdout`, `cxw_rt_print_text`, `cxw_rt_println_text`, `cxw_rt_print_i64`, `cxw_rt_println_i64`, `cxw_rt_println_bool` |
| `runtime/foreign/lease.s` | Atomic foreign-resource lease tracking | `cxw_rt_lease_acquire`, `cxw_rt_lease_release`, `cxw_rt_active_leases` |

Each module assembles independently into its own object file and is archived into `libcxw_rt.a`.
