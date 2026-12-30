# CXW Intermediate Representation (`.cxw.ir`, `v0.1`)

CXW lowers validated programs into a typed, three-address, SSA-compatible intermediate representation with explicit memory, ownership, foreign-lease, and GPU operations.

## Determinism Contract
Given identical source files, compiler version, and flags, `cxw inspect ir` produces **byte-identical `.cxw.ir`**:
- Modules and functions are emitted in canonical sorted order.
- Value IDs (`%0`, `%1`, ...) and Basic Block IDs (`bb0`, `bb1`, ...) are assigned sequentially per function.
- Every instruction carries an explicit `IrType` and optional debug source location `!loc(file_id, byte_offset)`.

## Instruction Categories
- **Constants & Copies**: `const.int`, `const.float`, `const.bool`, `const.text`, `const.none`, `copy`
- **Arithmetic / Logic / Cast**: `add`, `sub`, `mul`, `div`, `rem`, `pow`, `shl`, `shr`, `bit_and`, `bit_xor`, `bit_or`, `eq`, `ne`, `lt`, `le`, `gt`, `ge`, `and`, `or`, `neg`, `not`, `bit_not`, `cast`
- **Memory & Ownership**: `stack_alloc`, `heap_alloc`, `load`, `store`, `field_addr`, `index_addr`, `move`, `drop`, `borrow_shared`, `borrow_mut`
- **Arenas**: `ArenaEnter`, `ArenaAlloc`, `ArenaReset`
- **Foreign Leases**: `LeaseAcquire`, `LeaseRelease`
- **GPU**: `gpu_alloc`, `gpu_free`, `gpu_copy_h2d`, `gpu_copy_d2h`, `gpu_launch`, `gpu_sync`
- **Calls & SSA**: `call`, `extern_call`, `phi`
- **Terminators**: `br`, `cond_br`, `switch`, `ret`, `fail_ret`, `unreachable`

## Validation (`E07xx`)
- `E0701`: Undefined value reference.
- `E0702`: Nonexistent branch target block.
- `E0703`: Unbalanced `ArenaEnter`/`ArenaReset` or `LeaseAcquire`/`LeaseRelease`.
- `E0704`: Non-`bool` condition in `cond_br`.

## Optimization Pipeline (`--opt`)
1. Small pure leaf function inlining
2. Constant folding (integer & boolean)
3. Block-local Common Subexpression Elimination (CSE)
4. Control-flow simplification & unreachable block removal
5. Dead-code elimination (iterated to fixed point)
6. Register-allocation prep via linear live intervals (`--liveness`)
