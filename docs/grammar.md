# CXW Formal Grammar (`v0.1`)

## 1. Token Definitions
- **Structural**: `NEWLINE`, `INDENT`, `DEDENT`, `EOF`
- **Identifiers & Literals**: `IDENT`, `INT_LIT`, `FLOAT_LIT`, `CHAR_LIT`, `TEXT_LIT`, `TEXT_START`, `TEXT_MID`, `TEXT_END`
- **Keywords**: `unit`, `use`, `from`, `as`, `is`, `pub`, `const`, `bind`, `var`, `op`, `shape`, `entity`, `choice`, `cap`, `grant`, `for`, `alias`, `extern`, `meta`, `when`, `else`, `match`, `case`, `loop`, `in`, `while`, `stop`, `skip`, `give`, `fail`, `try`, `arena`, `lease`, `own`, `ref`, `mut`, `move`, `drop`, `unsafe_abi`, `effect`, `with`, `where`, `async`, `await`, `spawn`, `sync`, `channel`, `gpu`, `kernel`, `tensor`, `grad`, `and`, `or`, `true`, `false`, `none`, `self`, `Self`
  - *Contextual path/module keywords*: `unsafe_abi`, `gpu`, `sync`, `channel` are accepted in `Path` segments (e.g., `with unsafe_abi`), and `gpu`, `sync`, `channel` are accepted as expression identifiers when immediately followed by `.` (e.g., `gpu.global_id_x()`).
- **Punctuation & Operators**: `(`, `)`, `[`, `]`, `{`, `}`, `,`, `:`, `;`, `.`, `..`, `..=`, `->`, `?.`, `?`, `!`, `~`, `@`, `+`, `-`, `*`, `**`, `/`, `%`, `<<`, `>>`, `&`, `|`, `^`, `=`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `|=`, `^=`

## 2. Operator Precedence & Associativity (Expressions)
| Precedence | Operators | Fixity / Associativity |
| ---: | --- | --- |
| 12 | `()`, `[]`, `.`, `?.`, `?` | Postfix / Left |
| 11 | `!`, `-`, `~`, `&`, `&mut`, `own`, `move`, `await`, `spawn` | Prefix / Right |
| 10 | `as Type`, `is Type` | Postfix-type / Left |
| 9 | `**` | Infix / Right |
| 8 | `*`, `/`, `%` | Infix / Left |
| 7 | `+`, `-` | Infix / Left |
| 6 | `<<`, `>>` | Infix / Left |
| 5 | `&` | Infix / Left |
| 4 | `^` | Infix / Left |
| 3 | `|` | Infix / Left |
| 2 | `==`, `!=`, `<`, `<=`, `>`, `>=`, `..`, `..=` | Infix / Non-associative |
| 1 | `and` | Infix / Left |
| 0 | `or` | Infix / Left |

Assignment statements (`=`, `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `|=`, `^=`) are parsed at statement level (right-hand side is an expression) to prevent accidental assignment inside conditions.

## 3. EBNF Grammar
```ebnf
Program        := NEWLINE* (UnitDecl NEWLINE+)? ImportDecl* TopItem* EOF

UnitDecl       := "unit" Path
ImportDecl     := "use" Path ("as" IDENT)? ("from" TEXT_LIT)? NEWLINE+
Path           := IDENT ("." IDENT)*

TopItem        := Attr* "pub"? (ConstDecl | AliasDecl | OpDecl | ShapeDecl
                              | EntityDecl | ChoiceDecl | CapDecl | GrantDecl
                              | ExternDecl | GpuKernelDecl | MetaDecl)
Attr           := "@" IDENT ("(" CallArgList? ")")? NEWLINE*

ConstDecl      := "const" IDENT ":" Type "=" Expr NEWLINE+
AliasDecl      := "alias" IDENT GenericParams? "=" Type NEWLINE+

OpDecl         := ("async" | "gpu")? "op" IDENT GenericParams? "(" ParamList? ")"
                  ("->" Type)? EffectClause? WhereClause? Block
OpSig          := ("async" | "gpu")? "op" IDENT GenericParams? "(" ParamList? ")"
                  ("->" Type)? EffectClause? WhereClause?
EffectClause   := "with" Path ("," Path)*
WhereClause    := "where" TypeBound ("," TypeBound)*
TypeBound      := IDENT ":" Type ("+" Type)*
ParamList      := Param ("," Param)* ","?
Param          := ("ref" | "mut" | "own" | "lease")? IDENT (":" Type)? ("=" Expr)?

ShapeDecl      := "shape" IDENT GenericParams? WhereClause? NEWLINE INDENT FieldDecl+ DEDENT
FieldDecl      := "pub"? IDENT ":" Type ("=" Expr)? NEWLINE+

EntityDecl     := "entity" IDENT GenericParams? WhereClause? NEWLINE INDENT (Attr* "pub"? (FieldDecl | OpDecl))+ DEDENT

ChoiceDecl     := "choice" IDENT GenericParams? WhereClause? NEWLINE INDENT VariantDecl+ DEDENT
VariantDecl    := IDENT ("(" VariantFieldList? ")")? NEWLINE+
VariantField   := (IDENT ":")? Type

CapDecl        := "cap" IDENT GenericParams? NEWLINE INDENT (OpSig NEWLINE+)+ DEDENT
GrantDecl      := "grant" GenericParams? Type "for" Type WhereClause? NEWLINE INDENT (OpDecl)+ DEDENT

ExternDecl     := "extern" TEXT_LIT NEWLINE INDENT (OpSig NEWLINE+ | LeaseDecl)+ DEDENT
LeaseDecl      := "lease" "shape" IDENT NEWLINE+

GpuKernelDecl  := "gpu" "kernel" IDENT GenericParams? "(" ParamList? ")" ("->" Type)? Block
MetaDecl       := "meta" IDENT "(" ParamList? ")" Block

Block          := NEWLINE INDENT Stmt+ DEDENT
Stmt           := BindStmt | VarStmt | WhenStmt | MatchStmt | LoopStmt
                | ArenaStmt | LeaseStmt | GiveStmt | FailStmt | StopStmt
                | SkipStmt | DropStmt | AssignOrExprStmt

BindStmt       := "bind" Pattern (":" Type)? "=" Expr NEWLINE+
VarStmt        := "var" IDENT (":" Type)? "=" Expr NEWLINE+
AssignOrExpr   := Expr (AssignOp Expr)? NEWLINE+
WhenStmt       := "when" Expr Block ("else" "when" Expr Block)* ("else" Block)?
MatchStmt      := "match" Expr NEWLINE INDENT CaseArm+ DEDENT
CaseArm        := "case" Pattern ("when" Expr)? (Block | "->" Expr NEWLINE+)
LoopStmt       := "loop" (IDENT "in" Expr | "while" Expr)? Block
ArenaStmt      := "arena" IDENT ("(" Expr ")")? Block
LeaseStmt      := "lease" IDENT "=" Expr Block
GiveStmt       := "give" Expr? NEWLINE+
FailStmt       := "fail" Expr NEWLINE+
StopStmt       := "stop" NEWLINE+
SkipStmt       := "skip" NEWLINE+
DropStmt       := "drop" Expr NEWLINE+

CallArgList    := CallArg ("," CallArg)* ","?
CallArg        := (IDENT ":")? Expr

Type           := TypeAtom ("?" | "!" TypeAtom)*
TypeAtom       := ("ref" | "mut" | "own" | "lease") TypeAtom
                | "op" "(" (Type ("," Type)*)? ")" "->" Type
                | "tensor" "[" Type "]"
                | Path GenericArgs?
                | "(" (Type ("," Type)*)? ")"
                | "[" Type (";" Expr)? "]"
GenericParams  := "[" GenericParam ("," GenericParam)* ","? "]"
GenericParam   := IDENT (":" Type ("+" Type)*)?
GenericArgs    := "[" Type ("," Type)* ","? "]"

Pattern        := "_"
                | ("true" | "false" | "none" | "-"? INT_LIT | FLOAT_LIT | CHAR_LIT | TEXT_LIT)
                | Path ("(" (Pattern ("," Pattern)* ","?)? ")")?
                | "(" (Pattern ("," Pattern)* ","?)? ")"
```

## 4. Diagnostic Error Code Ranges
- `E0100–E0199`: Lexical & indentation errors
- `E0200–E0299`: Syntax & parser errors
- `E0300–E0399`: Resolution & module graph errors (Phase 2)
- `E0400–E0499`: Type & generic errors (Phase 2)
- `E0500–E0599`: Effect & capability errors (Phase 2)
- `E0600–E0699`: Memory, ownership, arena & escape errors (Phase 3)
- `E0700–E0799`: IR validation errors (Phase 3)
- `E0800–E0899`: Backend & linker errors (Phase 4)
- `E0900–E0999`: Interop, binding & security errors (Phase 6)
