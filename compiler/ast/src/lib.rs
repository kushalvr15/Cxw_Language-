//! CXW Abstract Syntax Tree (AST) for language version v0.1.

pub mod dump;

use cxw_diagnostics::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub segments: Vec<Ident>,
    pub span: Span,
}

impl Path {
    pub fn joined(&self) -> String {
        self.segments
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join(".")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub unit: Option<UnitDecl>,
    pub imports: Vec<ImportDecl>,
    pub items: Vec<TopItem>,
    pub span: Span,
}

impl Program {
    /// Produces a deterministic, human-readable textual tree dump.
    pub fn dump(&self) -> String {
        dump::dump_program(self)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnitDecl {
    pub path: Path,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportDecl {
    pub path: Path,
    pub alias: Option<Ident>,
    pub from: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attr {
    pub name: Ident,
    pub args: Vec<CallArg>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TopItem {
    pub attrs: Vec<Attr>,
    pub is_pub: bool,
    pub kind: TopItemKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TopItemKind {
    Const(ConstDecl),
    Alias(AliasDecl),
    Op(OpDecl),
    Shape(ShapeDecl),
    Entity(EntityDecl),
    Choice(ChoiceDecl),
    Cap(CapDecl),
    Grant(GrantDecl),
    Extern(ExternDecl),
    GpuKernel(GpuKernelDecl),
    Meta(MetaDecl),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConstDecl {
    pub name: Ident,
    pub ty: TypeExpr,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AliasDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub target: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpMode {
    Sync,
    Async,
    Gpu,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpSig {
    pub mode: OpMode,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub effects: Vec<Path>,
    pub where_bounds: Vec<TypeBound>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpDecl {
    pub sig: OpSig,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamMode {
    Default,
    Ref,
    Mut,
    Own,
    Lease,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub mode: ParamMode,
    pub name: Ident,
    pub ty: Option<TypeExpr>,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GenericParam {
    pub name: Ident,
    pub bounds: Vec<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeBound {
    pub param: Ident,
    pub bounds: Vec<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub is_pub: bool,
    pub name: Ident,
    pub ty: TypeExpr,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapeDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub where_bounds: Vec<TypeBound>,
    pub fields: Vec<FieldDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EntityMember {
    Field(FieldDecl),
    Method {
        attrs: Vec<Attr>,
        is_pub: bool,
        op: OpDecl,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntityDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub where_bounds: Vec<TypeBound>,
    pub members: Vec<EntityMember>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VariantField {
    pub name: Option<Ident>,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VariantDecl {
    pub name: Ident,
    pub fields: Vec<VariantField>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub where_bounds: Vec<TypeBound>,
    pub variants: Vec<VariantDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CapDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub methods: Vec<OpSig>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GrantDecl {
    pub generics: Vec<GenericParam>,
    pub capability: TypeExpr,
    pub target: TypeExpr,
    pub where_bounds: Vec<TypeBound>,
    pub methods: Vec<OpDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExternMember {
    Op(OpSig),
    LeaseShape { name: Ident, span: Span },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExternDecl {
    pub abi: String,
    pub members: Vec<ExternMember>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GpuKernelDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetaDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Bind {
        pattern: Pattern,
        ty: Option<TypeExpr>,
        value: Expr,
    },
    Var {
        name: Ident,
        ty: Option<TypeExpr>,
        value: Expr,
    },
    Assign {
        target: Expr,
        op: AssignOp,
        value: Expr,
    },
    When {
        branches: Vec<(Expr, Block)>,
        else_block: Option<Block>,
    },
    Match {
        subject: Expr,
        arms: Vec<CaseArm>,
    },
    Loop(LoopKind, Block),
    Arena {
        name: Ident,
        size: Option<Expr>,
        body: Block,
    },
    Lease {
        name: Ident,
        value: Expr,
        body: Block,
    },
    Give(Option<Expr>),
    Fail(Expr),
    Stop,
    Skip,
    Drop(Expr),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum LoopKind {
    Forever,
    While(Expr),
    ForIn { item: Ident, iter: Expr },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CaseArm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub body: CaseBody,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CaseBody {
    Block(Block),
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Eq,
    AddEq,
    SubEq,
    MulEq,
    DivEq,
    ModEq,
    AndEq,
    OrEq,
    XorEq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorrowKind {
    Ref,
    Mut,
    Own,
    Lease,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeExpr {
    pub kind: TypeExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeExprKind {
    Named {
        path: Path,
        args: Vec<TypeExpr>,
    },
    Borrow {
        kind: BorrowKind,
        inner: Box<TypeExpr>,
    },
    Tensor(Box<TypeExpr>),
    Fn {
        params: Vec<TypeExpr>,
        ret: Box<TypeExpr>,
    },
    Tuple(Vec<TypeExpr>),
    Array {
        elem: Box<TypeExpr>,
        len: Option<Box<Expr>>,
    },
    Optional(Box<TypeExpr>),
    Result {
        ok: Box<TypeExpr>,
        err: Box<TypeExpr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatternKind {
    Wildcard,
    Bool(bool),
    None,
    Int(String),
    Float(String),
    Char(char),
    Text(String),
    Path(Path),
    Call {
        path: Path,
        fields: Vec<Pattern>,
    },
    Tuple(Vec<Pattern>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CallArg {
    pub name: Option<Ident>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TextPart {
    Literal(String),
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
    BitNot,
    Ref,
    MutRef,
    Own,
    Move,
    Await,
    Spawn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Shl,
    Shr,
    BitAnd,
    BitXor,
    BitOr,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
    Range,
    RangeInclusive,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Int { raw: String, suffix: Option<String> },
    Float { raw: String, suffix: Option<String> },
    Bool(bool),
    None,
    Char(char),
    Text(String),
    Interpolated(Vec<TextPart>),
    Ident(String),
    SelfVal,
    Tuple(Vec<Expr>),
    Array(Vec<Expr>),
    Unary { op: UnaryOp, expr: Box<Expr> },
    Binary { op: BinaryOp, left: Box<Expr>, right: Box<Expr> },
    Cast { expr: Box<Expr>, ty: Box<TypeExpr> },
    Is { expr: Box<Expr>, ty: Box<TypeExpr> },
    Call { callee: Box<Expr>, generics: Vec<TypeExpr>, args: Vec<CallArg> },
    Index { target: Box<Expr>, index: Box<Expr> },
    Field { target: Box<Expr>, field: Ident },
    OptionalField { target: Box<Expr>, field: Ident },
    TryProp(Box<Expr>),
}
