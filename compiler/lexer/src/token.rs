//! Token types and keyword lookup table for CXW v0.1.

use cxw_diagnostics::Span;
use std::fmt;

/// Numeric literal base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntBase {
    Decimal,
    Hex,
    Binary,
    Octal,
}

/// Complete token kind set for CXW v0.1.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Structural
    Newline,
    Indent,
    Dedent,
    Eof,

    // Identifiers & literals
    Ident(String),
    IntLit {
        raw: String,
        base: IntBase,
        suffix: Option<String>,
    },
    FloatLit {
        raw: String,
        suffix: Option<String>,
    },
    CharLit(char),
    TextLit(String),
    TextStart(String),
    TextMid(String),
    TextEnd(String),

    // Keywords
    Unit,
    Use,
    From,
    As,
    Is,
    Pub,
    Const,
    Bind,
    Var,
    Op,
    Shape,
    Entity,
    Choice,
    Cap,
    Grant,
    For,
    Alias,
    Extern,
    Meta,
    When,
    Else,
    Match,
    Case,
    Loop,
    In,
    While,
    Stop,
    Skip,
    Give,
    Fail,
    Try,
    Arena,
    Lease,
    Own,
    Ref,
    Mut,
    Move,
    Drop,
    UnsafeAbi,
    Effect,
    With,
    Where,
    Async,
    Await,
    Spawn,
    Sync,
    Channel,
    Gpu,
    Kernel,
    Tensor,
    Grad,
    And,
    Or,
    True,
    False,
    None,
    SelfVal,
    SelfType,

    // Delimiters
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Semicolon,
    Dot,
    DotDot,
    DotDotEq,
    Arrow,
    OptDot,
    Question,
    Bang,
    Tilde,
    At,

    // Operators
    Plus,
    Minus,
    Star,
    StarStar,
    Slash,
    Percent,
    Shl,
    Shr,
    Amp,
    Pipe,
    Caret,
    Eq,
    EqEq,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    AmpEq,
    PipeEq,
    CaretEq,
}

impl TokenKind {
    pub fn keyword(word: &str) -> Option<TokenKind> {
        Some(match word {
            "unit" => TokenKind::Unit,
            "use" => TokenKind::Use,
            "from" => TokenKind::From,
            "as" => TokenKind::As,
            "is" => TokenKind::Is,
            "pub" => TokenKind::Pub,
            "const" => TokenKind::Const,
            "bind" => TokenKind::Bind,
            "var" => TokenKind::Var,
            "op" => TokenKind::Op,
            "shape" => TokenKind::Shape,
            "entity" => TokenKind::Entity,
            "choice" => TokenKind::Choice,
            "cap" => TokenKind::Cap,
            "grant" => TokenKind::Grant,
            "for" => TokenKind::For,
            "alias" => TokenKind::Alias,
            "extern" => TokenKind::Extern,
            "meta" => TokenKind::Meta,
            "when" => TokenKind::When,
            "else" => TokenKind::Else,
            "match" => TokenKind::Match,
            "case" => TokenKind::Case,
            "loop" => TokenKind::Loop,
            "in" => TokenKind::In,
            "while" => TokenKind::While,
            "stop" => TokenKind::Stop,
            "skip" => TokenKind::Skip,
            "give" => TokenKind::Give,
            "fail" => TokenKind::Fail,
            "try" => TokenKind::Try,
            "arena" => TokenKind::Arena,
            "lease" => TokenKind::Lease,
            "own" => TokenKind::Own,
            "ref" => TokenKind::Ref,
            "mut" => TokenKind::Mut,
            "move" => TokenKind::Move,
            "drop" => TokenKind::Drop,
            "unsafe_abi" => TokenKind::UnsafeAbi,
            "effect" => TokenKind::Effect,
            "with" => TokenKind::With,
            "where" => TokenKind::Where,
            "async" => TokenKind::Async,
            "await" => TokenKind::Await,
            "spawn" => TokenKind::Spawn,
            "sync" => TokenKind::Sync,
            "channel" => TokenKind::Channel,
            "gpu" => TokenKind::Gpu,
            "kernel" => TokenKind::Kernel,
            "tensor" => TokenKind::Tensor,
            "grad" => TokenKind::Grad,
            "and" => TokenKind::And,
            "or" => TokenKind::Or,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "none" => TokenKind::None,
            "self" => TokenKind::SelfVal,
            "Self" => TokenKind::SelfType,
            _ => return None,
        })
    }

    pub fn describe(&self) -> String {
        match self {
            TokenKind::Newline => "NEWLINE".to_string(),
            TokenKind::Indent => "INDENT".to_string(),
            TokenKind::Dedent => "DEDENT".to_string(),
            TokenKind::Eof => "EOF".to_string(),
            TokenKind::Ident(s) => format!("IDENT({})", s),
            TokenKind::IntLit { raw, suffix, .. } => match suffix {
                Some(sfx) => format!("INT({}{})", raw, sfx),
                None => format!("INT({})", raw),
            },
            TokenKind::FloatLit { raw, suffix } => match suffix {
                Some(sfx) => format!("FLOAT({}{})", raw, sfx),
                None => format!("FLOAT({})", raw),
            },
            TokenKind::CharLit(c) => format!("CHAR({:?})", c),
            TokenKind::TextLit(s) => format!("TEXT({:?})", s),
            TokenKind::TextStart(s) => format!("TEXT_START({:?})", s),
            TokenKind::TextMid(s) => format!("TEXT_MID({:?})", s),
            TokenKind::TextEnd(s) => format!("TEXT_END({:?})", s),
            other => format!("{:?}", other),
        }
    }
}

/// A single token with its exact byte span.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, span: Span) -> Self {
        Self { kind, span }
    }
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.kind.describe())
    }
}
