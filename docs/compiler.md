# CXW Native Compiler Backend (`Option A`, `v0.1`)

CXW uses a zero-external-dependency x86-64 native assembly emitter (`compiler/backend`) paired with a modular linker driver (`compiler/linker`).

## Target Matrix
| Target Triple | Calling Convention | Status |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | SysV64 | **VERIFIED** — asm, `.o`, `.a`, `.so`, static ELF64 exe |
| `x86_64-pc-windows-msvc` | Win64 (`rcx, rdx, r8, r9`, 32B shadow space) | **DESIGNED / ASM TESTED** — linking requires Windows host |
| `x86_64-pc-windows-gnu` | Win64 | **DESIGNED / ASM TESTED** — linking requires `mingw-w64` |
| `aarch64-unknown-linux-gnu` | AAPCS64 | **NOT STARTED** (`E0801`) |
| `aarch64-pc-windows-msvc` | AAPCS64 | **NOT STARTED** (`E0801`) |
| `aarch64-apple-darwin` | AAPCS64 | **NOT STARTED** (`E0801`) |
| `x86_64-apple-darwin` | SysV64 | **NOT STARTED** (`E0801`) |

## Build Profiles
- **Debug (`--debug`, default)**: emits source-location comments in assembly and DWARF-5 debug info (`as --gdwarf-5`).
- **Release (`--release`)**: runs `cxw-optimizer` before code generation and strips symbol tables (`ld -s`).

## Supported Artifacts (`--emit=`)
- `exe`: standalone static ELF64 executable (`ld -static -nostdlib`)
- `obj`: relocatable object file (`.o`)
- `staticlib`: archive (`.a` via `ar rcs`)
- `dylib`: shared library (`.so` via `ld -shared`)
- `asm`: generated AT&T x86-64 assembly (`.s`)
