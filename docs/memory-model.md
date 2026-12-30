# CXW Hybrid Memory Model (`v0.1`)

CXW owns its memory-management semantics and enforces safety statically prior to IR generation.

## 7 Memory Categories
| Category | Representative Types | Cleanup / Ownership |
| --- | --- | --- |
| `inline_primitive` | `i8..i128`, `u8..u128`, `isize`, `usize`, `f32`, `f64`, `bool`, `char`, `unit` | Copyable, unboxed |
| `stack` | Value `shape`s, tuples, fixed arrays, references | Stack frame lifetime |
| `heap` | `own T`, `text` | Single owner, deterministic `Drop` |
| `arena` | `arena` scope handles and `arena.alloc(...)` values | Bump allocator reset via `ArenaReset` |
| `ref_managed` | `Shared` / `Rc` / `Arc` resource handles | Explicit ref-counted ownership |
| `gpu_vram` | `tensor[T]` | Managed via `vram_pool` (6144 MB default budget) |
| `external_lease` | `lease T`, C ABI / Wasm resource handles | Explicit `LeaseAcquire` / `LeaseRelease` |

## Static Safety Diagnostics (`E06xx`)
- `E0601`: Use or drop of a moved non-`Copy` value.
- `E0602`: Use after explicit `drop` or double `drop`.
- `E0603`: Conflicting borrows (aliasing `&mut`, mutably borrowing while shared-borrowed, moving/dropping while borrowed).
- `E0604`: Arena escape — returning or storing an arena-allocated value outside its `arena` block.
- `E0605`: Lease escape — returning or storing a leased foreign handle outside its `lease` block.

## Deterministic Cleanup
- Non-`Copy` owned bindings emit deterministic `Drop` instructions in reverse declaration order at scope exit and before `Ret` / `FailRet`.
- Nested `arena` blocks emit balanced `ArenaEnter` / `ArenaAlloc` / `ArenaReset`.
- Foreign `lease` blocks emit balanced `LeaseAcquire` / `LeaseRelease`.
