# CXW Language Specification (`v0.1`)

## 1. Identity
- **Name**: CXW
- **File extension**: `.cxw`
- **Compiler executable**: `cxw`
- **Project manifest**: `cxw.toml`
- **Intermediate representation**: `.cxw.ir`

## 2. Source Encoding & Indentation
1. Source files are UTF-8 without BOM (a leading UTF-8 BOM triggers `E0101`).
2. Line endings `\r\n` (CRLF) and `\n` (LF) are both normalized to `NEWLINE`.
3. Indentation uses **4 spaces** per nesting level (any consistent positive space step is tracked on a stack, with 4 spaces as the canonical style enforced by `cxw fmt`).
4. Raw tabs (`\t`) in leading indentation are rejected (`E0105`), and mixed tabs/spaces are rejected (`E0104`).
5. Dedenting to a column not previously pushed onto the indentation stack is rejected (`E0106`).
6. Blank lines and comment-only lines do not emit `INDENT` or `DEDENT`.
7. Inside delimiters `(...)`, `[...]`, `{...}`, newlines and indentation changes are suppressed to allow readable multiline expressions.
8. At end-of-file, every remaining open indentation level emits a matching `DEDENT` before `EOF`.

## 3. Comments
- **Single-line comment**: `--` to end of line.
- **Block comment (nestable)**: `--{ ... }--`. An unterminated block comment triggers `E0108`.
- CXW does not have unary `--` decrement, avoiding ambiguity between decrement and line comments. Subtraction from negative values is written `a - (-b)` or `a - -b` (with whitespace).

## 4. Identifiers & Scope Rules
- Standard identifiers match `(ASCII_ALPHA | '_') (ASCII_ALNUM | '_')*`.
- Keywords are reserved and cannot be used directly as identifiers.
- Raw escaped identifiers `` `name` `` allow referencing foreign ABI names that collide with CXW keywords.
- Lexical scoping rules:
  - **Module scope (`unit`)**: top-level declarations; private by default, exported with `pub`.
  - **Import scope (`use`)**: brings symbols into module scope without re-exporting.
  - **Function/block scope**: inner bindings may not silently conflict in the same block (enforced in Phase 2 resolver); nested blocks (`when`, `match`, `loop`, `arena`, `lease`) introduce child scopes.

## 5. Literals & Escape Sequences
- **Integers**: decimal (`42`, `1_000_000`), hex (`0xFF_00`), binary (`0b1010`), octal (`0o755`), with optional suffixes `i8`, `i16`, `i32`, `i64`, `i128`, `u8`, `u16`, `u32`, `u64`, `u128`, `usize`, `isize`.
- **Floats**: `3.14`, `1_000.5e-2`, `2e10`, with optional suffixes `f32`, `f64`. Range operators `1..10` and `1..=10` never swallow the decimal point.
- **Booleans**: `true`, `false`.
- **Optional empty**: `none`.
- **Characters**: `'a'`, `'\n'`, `'\u{1F600}'`.
- **Text (strings)**:
  - Normal: `"hello {name}"` with `{expr}` interpolation (`{{` and `}}` emit literal braces).
  - Raw: `r"C:\path\to\file"` (no escapes, no interpolation).
  - Multiline: `"""..."""` (supports escapes and interpolation).
- **Escape sequences**: `\\`, `\"`, `\'`, `\n`, `\r`, `\t`, `\0`, `\xHH`, `\u{H...}`.

## 6. Declarations & Core Abstractions
- `unit a.b.c` — declares the module identity.
- `use a.b [as alias] [from "source"]` — imports a module or external package source.
- `const NAME: Type = expr` — compile-time constant.
- `bind name[: Type] = expr` — immutable local binding.
- `var name[: Type] = expr` — mutable local binding.
- `op name[T](params) -> Ret [with Effects] [where Bounds]` — function/procedure (`async op`, `gpu op` variants).
- `shape Name[T]` — value-oriented data structure (product type).
- `entity Name[T]` — structured type combining fields and methods.
- `choice Name[T]` — tagged sum type (enum with optional payload fields).
- `cap Name[T]` — capability/interface/trait specification.
- `grant Cap for Target` — implements a capability for a concrete or generic type.
- `alias Name[T] = Type` — type alias.
- `extern "abi"` — foreign function and lease declarations.
- `gpu kernel name(...)` — first-class GPU compute kernel.
- `meta name(...)` — compile-time metaprogramming declaration.

## 7. Control Flow & Error Handling
- `when cond` / `else when cond` / `else` — structured conditional branching.
- `match expr` with `case pattern [when guard]` — exhaustive pattern matching (exhaustiveness checked in Phase 2).
- `loop`, `loop while cond`, `loop item in iter` — iteration with `stop` (break) and `skip` (continue).
- `give expr` — explicit return.
- `fail expr` — explicit error return.
- `expr?` — postfix error propagation for `T!E` and `T?`.

## 8. Memory, Ownership, Effects & Concurrency
- Explicit borrow/ownership modifiers: `ref T`, `mut T`, `own T`, `lease T`.
- `arena name[(size_expr)]` — scoped bump-arena block.
- `lease name = expr` — scoped external resource acquisition/release block.
- `drop expr` — explicit early deterministic destruction.
- `with Effect1, Effect2` — explicit effect tracking clause on operations.
- `async`, `await`, `spawn`, `sync`, `channel` — first-class concurrency vocabulary.

## 9. Type Safety
- Static typing with local inference (enforced in Phase 2).
- No implicit narrowing or lossy numeric conversions; explicit `expr as TargetType` is required.
- Optional types use `T?`; result/error types use `T!E`.
