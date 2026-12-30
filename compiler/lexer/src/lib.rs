//! CXW lexical analyzer with indentation processing, nestable block comments,
//! numeric suffixes, escape sequences, and structured string interpolation.

pub mod token;

use cxw_diagnostics::{Diagnostic, DiagnosticBag, SourceId, Span};
pub use token::{IntBase, Token, TokenKind};

/// Result of lexing a source file.
pub struct LexOutput {
    pub tokens: Vec<Token>,
    pub diagnostics: DiagnosticBag,
}

#[derive(Debug, Clone, Copy)]
struct InterpState {
    brace_depth: usize,
    triple: bool,
}

/// Tokenizes a CXW source string into a token stream including `INDENT`/`DEDENT`/`NEWLINE`/`EOF`.
pub fn lex(source_id: SourceId, input: &str) -> LexOutput {
    let mut lexer = Lexer::new(source_id, input);
    lexer.run();
    LexOutput {
        tokens: lexer.tokens,
        diagnostics: lexer.diagnostics,
    }
}

struct Lexer<'a> {
    source_id: SourceId,
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    tokens: Vec<Token>,
    diagnostics: DiagnosticBag,
    indent_stack: Vec<usize>,
    paren_depth: usize,
    at_line_start: bool,
    interp_stack: Vec<InterpState>,
}

const INT_SUFFIXES: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64", "u128", "usize", "isize",
];
const FLOAT_SUFFIXES: &[&str] = &["f32", "f64"];

impl<'a> Lexer<'a> {
    fn new(source_id: SourceId, input: &'a str) -> Self {
        Self {
            source_id,
            input,
            bytes: input.as_bytes(),
            pos: 0,
            tokens: Vec::new(),
            diagnostics: DiagnosticBag::new(),
            indent_stack: vec![0],
            paren_depth: 0,
            at_line_start: true,
            interp_stack: Vec::new(),
        }
    }

    fn span(&self, start: usize, end: usize) -> Span {
        Span::new(self.source_id, start, end)
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    fn peek_char(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn bump_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn emit(&mut self, kind: TokenKind, start: usize, end: usize) {
        self.tokens.push(Token::new(kind, self.span(start, end)));
    }

    fn emit_newline(&mut self, start: usize, end: usize) {
        if let Some(last) = self.tokens.last() {
            if matches!(last.kind, TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent) {
                return;
            }
            self.emit(TokenKind::Newline, start, end);
        }
    }

    fn run(&mut self) {
        // Reject UTF-8 BOM explicitly.
        if self.bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            self.diagnostics.push(
                Diagnostic::error("E0101", self.span(0, 3), "UTF-8 byte order mark (BOM) is not allowed")
                    .with_root_cause("CXW source files must be encoded as UTF-8 without BOM")
                    .with_suggestion("re-save the file as UTF-8 without BOM"),
            );
            self.pos = 3;
        }

        while self.pos < self.bytes.len() {
            if self.at_line_start && self.paren_depth == 0 && self.interp_stack.is_empty() {
                if !self.process_indentation() {
                    continue;
                }
                self.at_line_start = false;
            }

            let Some(b) = self.peek() else { break };

            match b {
                b' ' | b'\r' | b'\t' => {
                    if b == b'\r' && self.peek_at(1) == Some(b'\n') {
                        let start = self.pos;
                        self.pos += 2;
                        if self.paren_depth == 0 && self.interp_stack.is_empty() {
                            self.emit_newline(start, self.pos);
                            self.at_line_start = true;
                        }
                    } else {
                        self.pos += 1;
                    }
                }
                b'\n' => {
                    let start = self.pos;
                    self.pos += 1;
                    if self.paren_depth == 0 && self.interp_stack.is_empty() {
                        self.emit_newline(start, self.pos);
                        self.at_line_start = true;
                    }
                }
                b'-' if self.peek_at(1) == Some(b'-') => {
                    if self.peek_at(2) == Some(b'{') {
                        self.lex_block_comment();
                    } else {
                        self.lex_line_comment();
                    }
                }
                b'"' => {
                    if self.peek_at(1) == Some(b'"') && self.peek_at(2) == Some(b'"') {
                        self.pos += 3;
                        self.lex_text(self.pos - 3, true, true);
                    } else {
                        let start = self.pos;
                        self.pos += 1;
                        self.lex_text(start, false, true);
                    }
                }
                b'r' if self.peek_at(1) == Some(b'"') => self.lex_raw_text(),
                b'\'' => self.lex_char(),
                b'`' => self.lex_raw_ident(),
                b'0'..=b'9' => self.lex_number(),
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => self.lex_ident_or_keyword(),
                b'(' => {
                    let start = self.pos;
                    self.pos += 1;
                    self.paren_depth += 1;
                    self.emit(TokenKind::LParen, start, self.pos);
                }
                b')' => {
                    let start = self.pos;
                    self.pos += 1;
                    self.paren_depth = self.paren_depth.saturating_sub(1);
                    self.emit(TokenKind::RParen, start, self.pos);
                }
                b'[' => {
                    let start = self.pos;
                    self.pos += 1;
                    self.paren_depth += 1;
                    self.emit(TokenKind::LBracket, start, self.pos);
                }
                b']' => {
                    let start = self.pos;
                    self.pos += 1;
                    self.paren_depth = self.paren_depth.saturating_sub(1);
                    self.emit(TokenKind::RBracket, start, self.pos);
                }
                b'{' => {
                    let start = self.pos;
                    self.pos += 1;
                    if let Some(top) = self.interp_stack.last_mut() {
                        top.brace_depth += 1;
                    }
                    self.paren_depth += 1;
                    self.emit(TokenKind::LBrace, start, self.pos);
                }
                b'}' => {
                    if let Some(top) = self.interp_stack.last_mut() {
                        if top.brace_depth == 0 {
                            let state = self.interp_stack.pop().unwrap();
                            let resume_start = self.pos;
                            self.pos += 1;
                            self.lex_text(resume_start, state.triple, false);
                            continue;
                        }
                        top.brace_depth -= 1;
                    }
                    let start = self.pos;
                    self.pos += 1;
                    self.paren_depth = self.paren_depth.saturating_sub(1);
                    self.emit(TokenKind::RBrace, start, self.pos);
                }
                _ => self.lex_operator_or_punct(),
            }
        }

        // Warn/error if interpolation was left unclosed.
        if !self.interp_stack.is_empty() {
            let eof = self.bytes.len();
            self.diagnostics.push(
                Diagnostic::error("E0107", self.span(eof, eof), "unterminated string interpolation")
                    .with_root_cause("missing '}' or closing quote before end of file")
                    .with_suggestion("close the '{...}' expression and terminating '\"'"),
            );
        }

        // Ensure trailing newline before dedenting open blocks if tokens exist.
        if let Some(last) = self.tokens.last() {
            if !matches!(last.kind, TokenKind::Newline | TokenKind::Dedent) {
                let eof = self.bytes.len();
                self.emit(TokenKind::Newline, eof, eof);
            }
        }

        let eof = self.bytes.len();
        while self.indent_stack.len() > 1 {
            self.indent_stack.pop();
            self.emit(TokenKind::Dedent, eof, eof);
        }
        self.emit(TokenKind::Eof, eof, eof);
    }

    /// Processes leading indentation for a logical line.
    /// Returns `false` if the line was blank or comment-only (already consumed).
    fn process_indentation(&mut self) -> bool {
        let line_start = self.pos;
        let mut spaces = 0usize;
        let mut saw_space = false;
        let mut saw_tab = false;

        while let Some(b) = self.peek() {
            match b {
                b' ' => {
                    spaces += 1;
                    saw_space = true;
                    self.pos += 1;
                }
                b'\t' => {
                    saw_tab = true;
                    self.pos += 1;
                }
                _ => break,
            }
        }

        // Blank line or comment-only line: ignore its indentation completely.
        match self.peek() {
            None => return false,
            Some(b'\n') => {
                self.pos += 1;
                return false;
            }
            Some(b'\r') if self.peek_at(1) == Some(b'\n') => {
                self.pos += 2;
                return false;
            }
            Some(b'-') if self.peek_at(1) == Some(b'-') => {
                if self.peek_at(2) == Some(b'{') {
                    self.lex_block_comment();
                    // Check if rest of line is blank.
                    return self.peek().is_some_and(|b| !matches!(b, b'\n' | b'\r'));
                } else {
                    self.lex_line_comment();
                    return false;
                }
            }
            _ => {}
        }

        if saw_tab && saw_space {
            self.diagnostics.push(
                Diagnostic::error(
                    "E0104",
                    self.span(line_start, self.pos),
                    "mixed tabs and spaces in indentation",
                )
                .with_root_cause("CXW requires consistent space-only indentation")
                .with_suggestion("replace leading tabs with 4 spaces per indent level"),
            );
            return true;
        } else if saw_tab {
            self.diagnostics.push(
                Diagnostic::error(
                    "E0105",
                    self.span(line_start, self.pos),
                    "tab character used for indentation",
                )
                .with_root_cause("CXW uses spaces for canonical indentation")
                .with_suggestion("replace leading tabs with 4 spaces per indent level"),
            );
            return true;
        }

        let current = *self.indent_stack.last().unwrap();
        if spaces > current {
            self.indent_stack.push(spaces);
            self.emit(TokenKind::Indent, line_start, self.pos);
        } else if spaces < current {
            while let Some(&top) = self.indent_stack.last() {
                if top == spaces {
                    break;
                }
                if top < spaces {
                    break;
                }
                self.indent_stack.pop();
                self.emit(TokenKind::Dedent, line_start, self.pos);
            }
            if *self.indent_stack.last().unwrap() != spaces {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0106",
                        self.span(line_start, self.pos),
                        format!("inconsistent dedent to column {}", spaces + 1),
                    )
                    .with_root_cause(format!(
                        "indentation level {} does not match any outer block ({:?})",
                        spaces, self.indent_stack
                    ))
                    .with_suggestion("align this line with a previous enclosing block column"),
                );
            }
        }
        true
    }

    fn lex_line_comment(&mut self) {
        self.pos += 2;
        while let Some(b) = self.peek() {
            if b == b'\n' {
                break;
            }
            self.pos += 1;
        }
    }

    fn lex_block_comment(&mut self) {
        let start = self.pos;
        self.pos += 3; // consume `--{`
        let mut depth = 1usize;
        while self.pos < self.bytes.len() {
            if self.bytes[self.pos..].starts_with(b"--{") {
                depth += 1;
                self.pos += 3;
            } else if self.bytes[self.pos..].starts_with(b"}--") {
                depth -= 1;
                self.pos += 3;
                if depth == 0 {
                    return;
                }
            } else {
                self.pos += 1;
            }
        }
        self.diagnostics.push(
            Diagnostic::error(
                "E0108",
                self.span(start, self.bytes.len()),
                "unterminated block comment",
            )
            .with_root_cause("missing matching '}--' before end of file")
            .with_suggestion("close the block comment with '}--'"),
        );
    }

    fn lex_raw_text(&mut self) {
        let start = self.pos;
        self.pos += 2; // consume `r"`
        let content_start = self.pos;
        while let Some(b) = self.peek() {
            if b == b'"' {
                let value = self.input[content_start..self.pos].to_string();
                self.pos += 1;
                self.emit(TokenKind::TextLit(value), start, self.pos);
                return;
            }
            self.pos += 1;
        }
        self.diagnostics.push(
            Diagnostic::error(
                "E0107",
                self.span(start, self.pos),
                "unterminated raw text literal",
            )
            .with_suggestion("add closing '\"'"),
        );
    }

    fn lex_text(&mut self, start: usize, triple: bool, is_start: bool) {
        let mut buf = String::new();
        while self.pos < self.bytes.len() {
            if triple {
                if self.bytes[self.pos..].starts_with(b"\"\"\"") {
                    self.pos += 3;
                    let kind = if is_start {
                        TokenKind::TextLit(buf)
                    } else {
                        TokenKind::TextEnd(buf)
                    };
                    self.emit(kind, start, self.pos);
                    return;
                }
            } else if self.peek() == Some(b'"') {
                self.pos += 1;
                let kind = if is_start {
                    TokenKind::TextLit(buf)
                } else {
                    TokenKind::TextEnd(buf)
                };
                self.emit(kind, start, self.pos);
                return;
            }

            let Some(ch) = self.bump_char() else { break };
            match ch {
                '\n' if !triple => {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0107",
                            self.span(start, self.pos),
                            "unterminated text literal",
                        )
                        .with_root_cause("single-quoted-line text literals cannot span newlines")
                        .with_suggestion("close the literal with '\"' or use triple quotes \"\"\"...\"\"\""),
                    );
                    self.at_line_start = true;
                    return;
                }
                '\\' => {
                    if let Some(esc) = self.lex_escape(start) {
                        buf.push(esc);
                    }
                }
                '{' => {
                    if self.peek() == Some(b'{') {
                        self.pos += 1;
                        buf.push('{');
                    } else {
                        let kind = if is_start {
                            TokenKind::TextStart(buf)
                        } else {
                            TokenKind::TextMid(buf)
                        };
                        self.emit(kind, start, self.pos);
                        self.interp_stack.push(InterpState {
                            brace_depth: 0,
                            triple,
                        });
                        return;
                    }
                }
                '}' => {
                    if self.peek() == Some(b'}') {
                        self.pos += 1;
                        buf.push('}');
                    } else {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0107",
                                self.span(self.pos - 1, self.pos),
                                "unescaped '}' inside text literal",
                            )
                            .with_suggestion("escape literal braces as '}}'"),
                        );
                        buf.push('}');
                    }
                }
                other => buf.push(other),
            }
        }

        self.diagnostics.push(
            Diagnostic::error(
                "E0107",
                self.span(start, self.pos),
                "unterminated text literal",
            )
            .with_suggestion(if triple {
                "close multiline text with '\"\"\"'"
            } else {
                "close text literal with '\"'"
            }),
        );
    }

    fn lex_char(&mut self) {
        let start = self.pos;
        self.pos += 1; // opening `'`
        let ch = match self.bump_char() {
            Some('\\') => match self.lex_escape(start) {
                Some(c) => c,
                None => '\0',
            },
            Some('\'') => {
                self.diagnostics.push(
                    Diagnostic::error("E0107", self.span(start, self.pos), "empty character literal")
                        .with_suggestion("place exactly one character between single quotes"),
                );
                return;
            }
            Some(c) => c,
            None => {
                self.diagnostics.push(
                    Diagnostic::error("E0107", self.span(start, self.pos), "unterminated character literal"),
                );
                return;
            }
        };

        if self.peek() == Some(b'\'') {
            self.pos += 1;
            self.emit(TokenKind::CharLit(ch), start, self.pos);
        } else {
            // Consume until closing quote or newline for recovery.
            while let Some(b) = self.peek() {
                if b == b'\'' {
                    self.pos += 1;
                    break;
                }
                if b == b'\n' {
                    break;
                }
                self.pos += 1;
            }
            self.diagnostics.push(
                Diagnostic::error(
                    "E0107",
                    self.span(start, self.pos),
                    "invalid character literal",
                )
                .with_root_cause("character literals must contain exactly one Unicode scalar value")
                .with_suggestion("use double quotes \"...\" for multi-character text"),
            );
        }
    }

    fn lex_escape(&mut self, lit_start: usize) -> Option<char> {
        let esc_start = self.pos.saturating_sub(1);
        let Some(ch) = self.bump_char() else {
            self.diagnostics.push(Diagnostic::error(
                "E0107",
                self.span(lit_start, self.pos),
                "unterminated escape sequence",
            ));
            return None;
        };
        match ch {
            '\\' => Some('\\'),
            '"' => Some('"'),
            '\'' => Some('\''),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            '0' => Some('\0'),
            'x' => {
                let h_start = self.pos;
                if self.pos + 2 <= self.bytes.len() {
                    let slice = &self.input[h_start..h_start + 2];
                    if let Ok(val) = u8::from_str_radix(slice, 16) {
                        self.pos += 2;
                        return Some(val as char);
                    }
                }
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0107",
                        self.span(esc_start, (h_start + 2).min(self.bytes.len())),
                        "invalid hex escape sequence",
                    )
                    .with_suggestion("use two hexadecimal digits after \\x, e.g. \\x41"),
                );
                None
            }
            'u' => {
                if self.peek() != Some(b'{') {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0107",
                            self.span(esc_start, self.pos),
                            "malformed Unicode escape",
                        )
                        .with_suggestion("use \\u{HEX}, e.g. \\u{1F600}"),
                    );
                    return None;
                }
                self.pos += 1;
                let hex_start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b'}' {
                        break;
                    }
                    self.pos += 1;
                }
                let hex = &self.input[hex_start..self.pos];
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                }
                match u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
                    Some(c) => Some(c),
                    None => {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0107",
                                self.span(esc_start, self.pos),
                                format!("invalid Unicode scalar value '\\u{{{}}}'", hex),
                            )
                            .with_suggestion("provide a valid Unicode code point in hex"),
                        );
                        None
                    }
                }
            }
            other => {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0107",
                        self.span(esc_start, self.pos),
                        format!("unknown escape sequence '\\{}'", other),
                    )
                    .with_suggestion("supported escapes: \\\\, \\\", \\', \\n, \\r, \\t, \\0, \\xHH, \\u{H...}"),
                );
                None
            }
        }
    }

    fn lex_raw_ident(&mut self) {
        let start = self.pos;
        self.pos += 1; // opening backtick
        let name_start = self.pos;
        while let Some(b) = self.peek() {
            if b == b'`' {
                let name = self.input[name_start..self.pos].to_string();
                self.pos += 1;
                if name.is_empty() {
                    self.diagnostics.push(Diagnostic::error(
                        "E0103",
                        self.span(start, self.pos),
                        "empty raw escaped identifier",
                    ));
                } else {
                    self.emit(TokenKind::Ident(name), start, self.pos);
                }
                return;
            }
            if b == b'\n' {
                break;
            }
            self.pos += 1;
        }
        self.diagnostics.push(
            Diagnostic::error(
                "E0103",
                self.span(start, self.pos),
                "unterminated raw escaped identifier",
            )
            .with_suggestion("close the identifier with a backtick '`'"),
        );
    }

    fn lex_ident_or_keyword(&mut self) {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let word = &self.input[start..self.pos];
        let kind = TokenKind::keyword(word).unwrap_or_else(|| TokenKind::Ident(word.to_string()));
        self.emit(kind, start, self.pos);
    }

    fn lex_number(&mut self) {
        let start = self.pos;
        let mut base = IntBase::Decimal;
        let mut is_float = false;

        if self.peek() == Some(b'0') {
            match self.peek_at(1) {
                Some(b'x') | Some(b'X') => {
                    base = IntBase::Hex;
                    self.pos += 2;
                }
                Some(b'b') | Some(b'B') => {
                    base = IntBase::Binary;
                    self.pos += 2;
                }
                Some(b'o') | Some(b'O') => {
                    base = IntBase::Octal;
                    self.pos += 2;
                }
                _ => {}
            }
        }

        let digits_start = self.pos;
        let mut digit_count = 0usize;
        while let Some(b) = self.peek() {
            let valid = match base {
                IntBase::Decimal => b.is_ascii_digit(),
                IntBase::Hex => b.is_ascii_hexdigit(),
                IntBase::Binary => matches!(b, b'0' | b'1'),
                IntBase::Octal => matches!(b, b'0'..=b'7'),
            };
            if valid {
                digit_count += 1;
                self.pos += 1;
            } else if b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }

        if base != IntBase::Decimal && digit_count == 0 {
            self.diagnostics.push(
                Diagnostic::error(
                    "E0109",
                    self.span(start, self.pos),
                    "expected digits after numeric base prefix",
                )
                .with_suggestion("add valid digits matching the prefix (0x, 0b, or 0o)"),
            );
            return;
        }

        // Check fractional part only for decimal numbers and NOT before `..` range operator.
        if base == IntBase::Decimal
            && self.peek() == Some(b'.')
            && self.peek_at(1) != Some(b'.')
            && self.peek_at(1).is_some_and(|c| c.is_ascii_digit())
        {
            is_float = true;
            self.pos += 1; // '.'
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() || b == b'_' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }

        // Optional exponent for decimal numbers.
        if base == IntBase::Decimal && matches!(self.peek(), Some(b'e') | Some(b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() || b == b'_' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.pos == exp_start {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0109",
                        self.span(start, self.pos),
                        "expected exponent digits in floating-point literal",
                    )
                    .with_suggestion("provide digits after 'e'/'E', e.g. 1.5e-2"),
                );
            }
        }

        let raw = if base == IntBase::Decimal {
            self.input[start..self.pos].replace('_', "")
        } else {
            self.input[digits_start..self.pos].replace('_', "")
        };

        // Optional type suffix.
        let mut suffix = None;
        if self.peek().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_') {
            let sfx_start = self.pos;
            while let Some(b) = self.peek() {
                if b.is_ascii_alphanumeric() || b == b'_' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            let sfx = &self.input[sfx_start..self.pos];
            let valid = if is_float {
                FLOAT_SUFFIXES.contains(&sfx)
            } else {
                INT_SUFFIXES.contains(&sfx) || (base == IntBase::Decimal && FLOAT_SUFFIXES.contains(&sfx))
            };
            if valid {
                if FLOAT_SUFFIXES.contains(&sfx) {
                    is_float = true;
                }
                suffix = Some(sfx.to_string());
            } else {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0109",
                        self.span(sfx_start, self.pos),
                        format!("invalid numeric type suffix '{}'", sfx),
                    )
                    .with_suggestion("use a valid CXW numeric suffix such as i32, i64, u64, usize, f32, or f64"),
                );
            }
        }

        if is_float {
            self.emit(TokenKind::FloatLit { raw, suffix }, start, self.pos);
        } else {
            self.emit(TokenKind::IntLit { raw, base, suffix }, start, self.pos);
        }
    }

    fn lex_operator_or_punct(&mut self) {
        let start = self.pos;
        let b1 = self.bytes[self.pos];
        let b2 = self.peek_at(1);
        let b3 = self.peek_at(2);

        // 3-char operator
        if b1 == b'.' && b2 == Some(b'.') && b3 == Some(b'=') {
            self.pos += 3;
            self.emit(TokenKind::DotDotEq, start, self.pos);
            return;
        }

        // 2-char operators
        let two = match (b1, b2) {
            (b'.', Some(b'.')) => Some(TokenKind::DotDot),
            (b'-', Some(b'>')) => Some(TokenKind::Arrow),
            (b'?', Some(b'.')) => Some(TokenKind::OptDot),
            (b'*', Some(b'*')) => Some(TokenKind::StarStar),
            (b'<', Some(b'<')) => Some(TokenKind::Shl),
            (b'>', Some(b'>')) => Some(TokenKind::Shr),
            (b'=', Some(b'=')) => Some(TokenKind::EqEq),
            (b'!', Some(b'=')) => Some(TokenKind::BangEq),
            (b'<', Some(b'=')) => Some(TokenKind::LtEq),
            (b'>', Some(b'=')) => Some(TokenKind::GtEq),
            (b'+', Some(b'=')) => Some(TokenKind::PlusEq),
            (b'-', Some(b'=')) => Some(TokenKind::MinusEq),
            (b'*', Some(b'=')) => Some(TokenKind::StarEq),
            (b'/', Some(b'=')) => Some(TokenKind::SlashEq),
            (b'%', Some(b'=')) => Some(TokenKind::PercentEq),
            (b'&', Some(b'=')) => Some(TokenKind::AmpEq),
            (b'|', Some(b'=')) => Some(TokenKind::PipeEq),
            (b'^', Some(b'=')) => Some(TokenKind::CaretEq),
            _ => None,
        };
        if let Some(kind) = two {
            self.pos += 2;
            self.emit(kind, start, self.pos);
            return;
        }

        // 1-char operators & punctuation
        let one = match b1 {
            b',' => Some(TokenKind::Comma),
            b':' => Some(TokenKind::Colon),
            b';' => Some(TokenKind::Semicolon),
            b'.' => Some(TokenKind::Dot),
            b'?' => Some(TokenKind::Question),
            b'!' => Some(TokenKind::Bang),
            b'~' => Some(TokenKind::Tilde),
            b'@' => Some(TokenKind::At),
            b'+' => Some(TokenKind::Plus),
            b'-' => Some(TokenKind::Minus),
            b'*' => Some(TokenKind::Star),
            b'/' => Some(TokenKind::Slash),
            b'%' => Some(TokenKind::Percent),
            b'&' => Some(TokenKind::Amp),
            b'|' => Some(TokenKind::Pipe),
            b'^' => Some(TokenKind::Caret),
            b'=' => Some(TokenKind::Eq),
            b'<' => Some(TokenKind::Lt),
            b'>' => Some(TokenKind::Gt),
            _ => None,
        };

        if let Some(kind) = one {
            self.pos += 1;
            self.emit(kind, start, self.pos);
        } else {
            let ch = self.bump_char().unwrap();
            self.diagnostics.push(
                Diagnostic::error(
                    "E0102",
                    self.span(start, self.pos),
                    format!("unexpected character {:?}", ch),
                )
                .with_root_cause("character is not part of the CXW v0.1 lexical grammar")
                .with_suggestion("remove or replace this character"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        let out = lex(SourceId(0), src);
        assert!(
            !out.diagnostics.has_errors(),
            "unexpected lex errors: {:?}",
            out.diagnostics.items()
        );
        out.tokens.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn indentation_and_dedentation() {
        let src = "op main()\n    bind x = 1\n    when x > 0\n        give 1\n    give 0\n";
        let toks = kinds(src);
        assert_eq!(toks.iter().filter(|k| **k == TokenKind::Indent).count(), 2);
        assert_eq!(toks.iter().filter(|k| **k == TokenKind::Dedent).count(), 2);
    }

    #[test]
    fn string_interpolation_emits_structured_tokens() {
        let src = "bind s = \"hi {name}, {add(1, 2)}!\"";
        let toks = kinds(src);
        assert!(toks.contains(&TokenKind::TextStart("hi ".into())));
        assert!(toks.contains(&TokenKind::TextMid(", ".into())));
        assert!(toks.contains(&TokenKind::TextEnd("!".into())));
    }

    #[test]
    fn numeric_ranges_and_formats() {
        let src = "bind r = 1..10\nbind s = 1..=20\nbind h = 0xFF_00u32\nbind f = 1_000.5e-2f64";
        let toks = kinds(src);
        assert!(toks.contains(&TokenKind::DotDot));
        assert!(toks.contains(&TokenKind::DotDotEq));
        assert!(toks.contains(&TokenKind::IntLit {
            raw: "FF00".into(),
            base: IntBase::Hex,
            suffix: Some("u32".into()),
        }));
        assert!(toks.contains(&TokenKind::FloatLit {
            raw: "1000.5e-2".into(),
            suffix: Some("f64".into()),
        }));
    }

    #[test]
    fn rejects_tabs_mixed_indent_and_bad_dedent() {
        let out_tab = lex(SourceId(0), "op f()\n\tgive 0\n");
        assert!(out_tab.diagnostics.items().iter().any(|d| d.code == "E0105"));

        let out_mix = lex(SourceId(0), "op f()\n \tgive 0\n");
        assert!(out_mix.diagnostics.items().iter().any(|d| d.code == "E0104"));

        let out_dedent = lex(SourceId(0), "op f()\n    bind a = 1\n  bind b = 2\n");
        assert!(out_dedent.diagnostics.items().iter().any(|d| d.code == "E0106"));
    }

    #[test]
    fn nestable_block_comments_and_unterminated() {
        let toks = kinds("--{ outer --{ inner }-- still outer }--\nbind ok = true\n");
        assert!(toks.contains(&TokenKind::Bind));

        let out = lex(SourceId(0), "--{ unclosed --{ inner }--\n");
        assert!(out.diagnostics.items().iter().any(|d| d.code == "E0108"));
    }

    #[test]
    fn multiline_expr_suppresses_indent() {
        let src = "bind xs = [\n    1,\n    2,\n    3\n]\n";
        let toks = kinds(src);
        assert!(!toks.contains(&TokenKind::Indent));
        assert!(!toks.contains(&TokenKind::Dedent));
    }

    #[test]
    fn rejects_utf8_bom() {
        let out = lex(SourceId(0), "\u{FEFF}bind x = 1\n");
        assert!(out.diagnostics.items().iter().any(|d| d.code == "E0101"));
    }
}
