//! Recursive-descent and Pratt expression parser for CXW v0.1.

use cxw_ast::*;
use cxw_diagnostics::{Diagnostic, DiagnosticBag, SourceId, Span};
use cxw_lexer::{lex, Token, TokenKind};

/// Result of parsing a CXW source file (lexing + parsing).
pub struct ParseOutput {
    pub program: Program,
    pub tokens: Vec<Token>,
    pub diagnostics: DiagnosticBag,
}

/// Lexes and parses a CXW source file.
pub fn parse_source(source_id: SourceId, input: &str) -> ParseOutput {
    let lex_out = lex(source_id, input);
    let mut diagnostics = lex_out.diagnostics;
    let mut parser = Parser::new(&lex_out.tokens, &mut diagnostics);
    let program = parser.parse_program();
    ParseOutput {
        program,
        tokens: lex_out.tokens,
        diagnostics,
    }
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    diags: &'a mut DiagnosticBag,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token], diags: &'a mut DiagnosticBag) -> Self {
        Self {
            tokens,
            pos: 0,
            diags,
        }
    }

    fn current(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().expect("token stream must end with EOF"))
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.current().kind
    }

    fn peek_offset(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.pos + offset).map(|t| &t.kind)
    }

    fn prev_span(&self) -> Span {
        if self.pos == 0 {
            self.current().span
        } else {
            self.tokens[self.pos - 1].span
        }
    }

    fn is_eof(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Eof)
    }

    fn bump(&mut self) -> Token {
        let tok = self.current().clone();
        if self.pos < self.tokens.len() && !matches!(tok.kind, TokenKind::Eof) {
            self.pos += 1;
        }
        tok
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek_kind(), TokenKind::Newline) {
            self.bump();
        }
    }

    fn expect_newlines(&mut self) {
        if matches!(self.peek_kind(), TokenKind::Eof | TokenKind::Dedent) {
            return;
        }
        if !matches!(self.peek_kind(), TokenKind::Newline) {
            let tok = self.current().clone();
            self.error(
                "E0201",
                tok.span,
                format!("expected newline after statement, found {}", tok.kind.describe()),
                "each CXW statement must end on its own line",
            );
            self.sync_to_stmt_end();
        }
        self.skip_newlines();
    }

    fn expect(&mut self, expected: TokenKind, what: &str) -> Option<Token> {
        if self.peek_kind() == &expected {
            Some(self.bump())
        } else {
            let tok = self.current().clone();
            self.error(
                "E0202",
                tok.span,
                format!("expected {}, found {}", what, tok.kind.describe()),
                format!("insert or correct {} here", what),
            );
            None
        }
    }

    fn eat(&mut self, expected: &TokenKind) -> bool {
        if self.peek_kind() == expected {
            self.bump();
            true
        } else {
            false
        }
    }

    fn error(&mut self, code: &'static str, span: Span, msg: impl Into<String>, help: impl Into<String>) {
        self.diags
            .push(Diagnostic::error(code, span, msg).with_suggestion(help));
    }

    fn sync_to_stmt_end(&mut self) {
        while !self.is_eof() {
            if matches!(self.peek_kind(), TokenKind::Newline | TokenKind::Dedent) {
                break;
            }
            self.bump();
        }
    }

    fn sync_to_top_item(&mut self) {
        while !self.is_eof() {
            if matches!(
                self.peek_kind(),
                TokenKind::Pub
                    | TokenKind::Const
                    | TokenKind::Alias
                    | TokenKind::Op
                    | TokenKind::Async
                    | TokenKind::Gpu
                    | TokenKind::Shape
                    | TokenKind::Entity
                    | TokenKind::Choice
                    | TokenKind::Cap
                    | TokenKind::Grant
                    | TokenKind::Extern
                    | TokenKind::Meta
                    | TokenKind::At
            ) {
                break;
            }
            self.bump();
        }
    }

    fn parse_program(&mut self) -> Program {
        let start = self.current().span;
        self.skip_newlines();

        let unit = if matches!(self.peek_kind(), TokenKind::Unit) {
            self.parse_unit()
        } else {
            None
        };
        self.skip_newlines();

        let mut imports = Vec::new();
        while matches!(self.peek_kind(), TokenKind::Use) {
            if let Some(imp) = self.parse_import() {
                imports.push(imp);
            }
            self.skip_newlines();
        }

        let mut items = Vec::new();
        while !self.is_eof() {
            self.skip_newlines();
            if self.is_eof() {
                break;
            }
            match self.parse_top_item() {
                Some(item) => items.push(item),
                None => {
                    self.sync_to_top_item();
                    if matches!(self.peek_kind(), TokenKind::Newline) {
                        self.skip_newlines();
                    }
                }
            }
        }

        let end = self.prev_span();
        Program {
            unit,
            imports,
            items,
            span: start.join(end),
        }
    }

    fn parse_ident(&mut self, what: &str) -> Option<Ident> {
        match self.peek_kind().clone() {
            TokenKind::Ident(name) => {
                let tok = self.bump();
                Some(Ident {
                    name,
                    span: tok.span,
                })
            }
            TokenKind::SelfVal => {
                let tok = self.bump();
                Some(Ident {
                    name: "self".to_string(),
                    span: tok.span,
                })
            }
            TokenKind::SelfType => {
                let tok = self.bump();
                Some(Ident {
                    name: "Self".to_string(),
                    span: tok.span,
                })
            }
            _ => {
                let tok = self.current().clone();
                self.error(
                    "E0203",
                    tok.span,
                    format!("expected {}, found {}", what, tok.kind.describe()),
                    format!("provide a valid identifier for {}", what),
                );
                None
            }
        }
    }

    fn parse_path(&mut self) -> Option<Path> {
        let first = self.parse_path_segment("path segment")?;
        let start = first.span;
        let mut segments = vec![first];
        while self.eat(&TokenKind::Dot) {
            if let Some(seg) = self.parse_path_segment("path segment after '.'") {
                segments.push(seg);
            } else {
                break;
            }
        }
        let end = segments.last().unwrap().span;
        Some(Path {
            segments,
            span: start.join(end),
        })
    }

    fn parse_path_segment(&mut self, what: &str) -> Option<Ident> {
        match self.peek_kind() {
            TokenKind::UnsafeAbi => {
                let tok = self.bump();
                Some(Ident {
                    name: "unsafe_abi".to_string(),
                    span: tok.span,
                })
            }
            TokenKind::Gpu => {
                let tok = self.bump();
                Some(Ident {
                    name: "gpu".to_string(),
                    span: tok.span,
                })
            }
            TokenKind::Sync => {
                let tok = self.bump();
                Some(Ident {
                    name: "sync".to_string(),
                    span: tok.span,
                })
            }
            TokenKind::Channel => {
                let tok = self.bump();
                Some(Ident {
                    name: "channel".to_string(),
                    span: tok.span,
                })
            }
            _ => self.parse_ident(what),
        }
    }

    fn parse_unit(&mut self) -> Option<UnitDecl> {
        let start = self.bump().span; // `unit`
        let path = self.parse_path()?;
        let span = start.join(path.span);
        self.expect_newlines();
        Some(UnitDecl { path, span })
    }

    fn parse_import(&mut self) -> Option<ImportDecl> {
        let start = self.bump().span; // `use`
        let path = self.parse_path()?;
        let alias = if self.eat(&TokenKind::As) {
            self.parse_ident("import alias")
        } else {
            None
        };
        let from = if self.eat(&TokenKind::From) {
            match self.peek_kind().clone() {
                TokenKind::TextLit(s) => {
                    self.bump();
                    Some(s)
                }
                _ => {
                    let tok = self.current().clone();
                    self.error(
                        "E0202",
                        tok.span,
                        format!("expected text literal after 'from', found {}", tok.kind.describe()),
                        "specify the source origin as a quoted string, e.g. from \"c_abi\"",
                    );
                    None
                }
            }
        } else {
            None
        };
        let span = start.join(self.prev_span());
        self.expect_newlines();
        Some(ImportDecl {
            path,
            alias,
            from,
            span,
        })
    }

    fn parse_attrs(&mut self) -> Vec<Attr> {
        let mut attrs = Vec::new();
        while matches!(self.peek_kind(), TokenKind::At) {
            let start = self.bump().span;
            let Some(name) = self.parse_ident("attribute name") else {
                self.sync_to_stmt_end();
                self.skip_newlines();
                continue;
            };
            let args = if self.eat(&TokenKind::LParen) {
                self.parse_call_args()
            } else {
                Vec::new()
            };
            let span = start.join(self.prev_span());
            attrs.push(Attr { name, args, span });
            self.skip_newlines();
        }
        attrs
    }

    fn parse_top_item(&mut self) -> Option<TopItem> {
        let start = self.current().span;
        let attrs = self.parse_attrs();
        let is_pub = self.eat(&TokenKind::Pub);

        let kind = match self.peek_kind() {
            TokenKind::Const => TopItemKind::Const(self.parse_const()?),
            TokenKind::Alias => TopItemKind::Alias(self.parse_alias()?),
            TokenKind::Op | TokenKind::Async => TopItemKind::Op(self.parse_op()?),
            TokenKind::Gpu => {
                if matches!(self.peek_offset(1), Some(TokenKind::Kernel)) {
                    TopItemKind::GpuKernel(self.parse_gpu_kernel()?)
                } else {
                    TopItemKind::Op(self.parse_op()?)
                }
            }
            TokenKind::Shape => TopItemKind::Shape(self.parse_shape()?),
            TokenKind::Entity => TopItemKind::Entity(self.parse_entity()?),
            TokenKind::Choice => TopItemKind::Choice(self.parse_choice()?),
            TokenKind::Cap => TopItemKind::Cap(self.parse_cap()?),
            TokenKind::Grant => TopItemKind::Grant(self.parse_grant()?),
            TokenKind::Extern => TopItemKind::Extern(self.parse_extern()?),
            TokenKind::Meta => TopItemKind::Meta(self.parse_meta()?),
            _ => {
                let tok = self.current().clone();
                self.error(
                    "E0204",
                    tok.span,
                    format!("unexpected token {} at top level", tok.kind.describe()),
                    "expected a declaration (const, alias, op, shape, entity, choice, cap, grant, extern, gpu, or meta)",
                );
                self.bump();
                return None;
            }
        };

        let span = start.join(self.prev_span());
        Some(TopItem {
            attrs,
            is_pub,
            kind,
            span,
        })
    }

    fn parse_const(&mut self) -> Option<ConstDecl> {
        let start = self.bump().span; // `const`
        let name = self.parse_ident("constant name")?;
        self.expect(TokenKind::Colon, "':'")?;
        let ty = self.parse_type()?;
        self.expect(TokenKind::Eq, "'='")?;
        let value = self.parse_expr()?;
        let span = start.join(value.span);
        self.expect_newlines();
        Some(ConstDecl {
            name,
            ty,
            value,
            span,
        })
    }

    fn parse_alias(&mut self) -> Option<AliasDecl> {
        let start = self.bump().span; // `alias`
        let name = self.parse_ident("alias name")?;
        let generics = self.parse_optional_generic_params();
        self.expect(TokenKind::Eq, "'='")?;
        let target = self.parse_type()?;
        let span = start.join(target.span);
        self.expect_newlines();
        Some(AliasDecl {
            name,
            generics,
            target,
            span,
        })
    }

    fn parse_op_sig(&mut self) -> Option<OpSig> {
        let start = self.current().span;
        let mode = if self.eat(&TokenKind::Async) {
            OpMode::Async
        } else if self.eat(&TokenKind::Gpu) {
            OpMode::Gpu
        } else {
            OpMode::Sync
        };
        self.expect(TokenKind::Op, "'op'")?;
        let name = self.parse_ident("operation name")?;
        let generics = self.parse_optional_generic_params();
        self.expect(TokenKind::LParen, "'('")?;
        let params = self.parse_params();
        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let effects = if self.eat(&TokenKind::With) {
            let mut effs = Vec::new();
            loop {
                if let Some(p) = self.parse_path() {
                    effs.push(p);
                }
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            effs
        } else {
            Vec::new()
        };
        let where_bounds = self.parse_optional_where_clause();
        let span = start.join(self.prev_span());
        Some(OpSig {
            mode,
            name,
            generics,
            params,
            ret,
            effects,
            where_bounds,
            span,
        })
    }

    fn parse_op(&mut self) -> Option<OpDecl> {
        let sig = self.parse_op_sig()?;
        let body = self.parse_block()?;
        let span = sig.span.join(body.span);
        Some(OpDecl { sig, body, span })
    }

    fn parse_params(&mut self) -> Vec<Param> {
        let mut params = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            let p_start = self.current().span;
            let mode = match self.peek_kind() {
                TokenKind::Ref => {
                    self.bump();
                    ParamMode::Ref
                }
                TokenKind::Mut => {
                    self.bump();
                    ParamMode::Mut
                }
                TokenKind::Own => {
                    self.bump();
                    ParamMode::Own
                }
                TokenKind::Lease => {
                    self.bump();
                    ParamMode::Lease
                }
                _ => ParamMode::Default,
            };
            let Some(name) = self.parse_ident("parameter name") else {
                break;
            };
            let ty = if self.eat(&TokenKind::Colon) {
                self.parse_type()
            } else {
                None
            };
            let default = if self.eat(&TokenKind::Eq) {
                self.parse_expr()
            } else {
                None
            };
            let span = p_start.join(self.prev_span());
            params.push(Param {
                mode,
                name,
                ty,
                default,
                span,
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RParen, "')'");
        params
    }

    fn parse_optional_generic_params(&mut self) -> Vec<GenericParam> {
        if !self.eat(&TokenKind::LBracket) {
            return Vec::new();
        }
        let mut params = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBracket | TokenKind::Eof) {
            let g_start = self.current().span;
            let Some(name) = self.parse_ident("generic type parameter") else {
                break;
            };
            let mut bounds = Vec::new();
            if self.eat(&TokenKind::Colon) {
                loop {
                    if let Some(t) = self.parse_type() {
                        bounds.push(t);
                    }
                    if !self.eat(&TokenKind::Plus) {
                        break;
                    }
                }
            }
            let span = g_start.join(self.prev_span());
            params.push(GenericParam { name, bounds, span });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RBracket, "']'");
        params
    }

    fn parse_optional_where_clause(&mut self) -> Vec<TypeBound> {
        if !self.eat(&TokenKind::Where) {
            return Vec::new();
        }
        let mut out = Vec::new();
        loop {
            let start = self.current().span;
            let Some(param) = self.parse_ident("constrained type parameter") else {
                break;
            };
            if self.expect(TokenKind::Colon, "':'").is_none() {
                break;
            }
            let mut bounds = Vec::new();
            loop {
                if let Some(t) = self.parse_type() {
                    bounds.push(t);
                }
                if !self.eat(&TokenKind::Plus) {
                    break;
                }
            }
            out.push(TypeBound {
                param,
                bounds,
                span: start.join(self.prev_span()),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        out
    }

    fn parse_field_decl(&mut self, is_pub: bool) -> Option<FieldDecl> {
        let start = self.current().span;
        let name = self.parse_ident("field name")?;
        self.expect(TokenKind::Colon, "':'")?;
        let ty = self.parse_type()?;
        let default = if self.eat(&TokenKind::Eq) {
            self.parse_expr()
        } else {
            None
        };
        let span = start.join(self.prev_span());
        self.expect_newlines();
        Some(FieldDecl {
            is_pub,
            name,
            ty,
            default,
            span,
        })
    }

    fn parse_shape(&mut self) -> Option<ShapeDecl> {
        let start = self.bump().span; // `shape`
        let name = self.parse_ident("shape name")?;
        let generics = self.parse_optional_generic_params();
        let where_bounds = self.parse_optional_where_clause();
        self.expect_newlines();
        self.expect(TokenKind::Indent, "indented shape body")?;
        let mut fields = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            self.skip_newlines();
            if matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                break;
            }
            let is_pub = self.eat(&TokenKind::Pub);
            if let Some(f) = self.parse_field_decl(is_pub) {
                fields.push(f);
            } else {
                self.sync_to_stmt_end();
                self.skip_newlines();
            }
        }
        self.expect(TokenKind::Dedent, "dedent closing shape body");
        Some(ShapeDecl {
            name,
            generics,
            where_bounds,
            fields,
            span: start.join(self.prev_span()),
        })
    }

    fn parse_entity(&mut self) -> Option<EntityDecl> {
        let start = self.bump().span; // `entity`
        let name = self.parse_ident("entity name")?;
        let generics = self.parse_optional_generic_params();
        let where_bounds = self.parse_optional_where_clause();
        self.expect_newlines();
        self.expect(TokenKind::Indent, "indented entity body")?;
        let mut members = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            self.skip_newlines();
            if matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                break;
            }
            let attrs = self.parse_attrs();
            let is_pub = self.eat(&TokenKind::Pub);
            if matches!(self.peek_kind(), TokenKind::Op | TokenKind::Async | TokenKind::Gpu) {
                if let Some(op) = self.parse_op() {
                    members.push(EntityMember::Method { attrs, is_pub, op });
                }
            } else if let Some(field) = self.parse_field_decl(is_pub) {
                members.push(EntityMember::Field(field));
            } else {
                self.sync_to_stmt_end();
                self.skip_newlines();
            }
        }
        self.expect(TokenKind::Dedent, "dedent closing entity body");
        Some(EntityDecl {
            name,
            generics,
            where_bounds,
            members,
            span: start.join(self.prev_span()),
        })
    }

    fn parse_choice(&mut self) -> Option<ChoiceDecl> {
        let start = self.bump().span; // `choice`
        let name = self.parse_ident("choice name")?;
        let generics = self.parse_optional_generic_params();
        let where_bounds = self.parse_optional_where_clause();
        self.expect_newlines();
        self.expect(TokenKind::Indent, "indented choice body")?;
        let mut variants = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            self.skip_newlines();
            if matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                break;
            }
            let v_start = self.current().span;
            let Some(vname) = self.parse_ident("variant name") else {
                self.sync_to_stmt_end();
                self.skip_newlines();
                continue;
            };
            let mut fields = Vec::new();
            if self.eat(&TokenKind::LParen) {
                while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                    let f_start = self.current().span;
                    let fname = if matches!(self.peek_kind(), TokenKind::Ident(_))
                        && matches!(self.peek_offset(1), Some(TokenKind::Colon))
                    {
                        let id = self.parse_ident("variant field name");
                        self.bump(); // ':'
                        id
                    } else {
                        None
                    };
                    let Some(ty) = self.parse_type() else {
                        break;
                    };
                    fields.push(VariantField {
                        name: fname,
                        ty,
                        span: f_start.join(self.prev_span()),
                    });
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(TokenKind::RParen, "')'");
            }
            variants.push(VariantDecl {
                name: vname,
                fields,
                span: v_start.join(self.prev_span()),
            });
            self.expect_newlines();
        }
        self.expect(TokenKind::Dedent, "dedent closing choice body");
        Some(ChoiceDecl {
            name,
            generics,
            where_bounds,
            variants,
            span: start.join(self.prev_span()),
        })
    }

    fn parse_cap(&mut self) -> Option<CapDecl> {
        let start = self.bump().span; // `cap`
        let name = self.parse_ident("capability name")?;
        let generics = self.parse_optional_generic_params();
        self.expect_newlines();
        self.expect(TokenKind::Indent, "indented capability body")?;
        let mut methods = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            self.skip_newlines();
            if matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                break;
            }
            if let Some(sig) = self.parse_op_sig() {
                methods.push(sig);
            }
            self.expect_newlines();
        }
        self.expect(TokenKind::Dedent, "dedent closing capability body");
        Some(CapDecl {
            name,
            generics,
            methods,
            span: start.join(self.prev_span()),
        })
    }

    fn parse_grant(&mut self) -> Option<GrantDecl> {
        let start = self.bump().span; // `grant`
        let generics = self.parse_optional_generic_params();
        let capability = self.parse_type()?;
        self.expect(TokenKind::For, "'for'")?;
        let target = self.parse_type()?;
        let where_bounds = self.parse_optional_where_clause();
        self.expect_newlines();
        self.expect(TokenKind::Indent, "indented grant body")?;
        let mut methods = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            self.skip_newlines();
            if matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                break;
            }
            if let Some(op) = self.parse_op() {
                methods.push(op);
            } else {
                self.sync_to_stmt_end();
                self.skip_newlines();
            }
        }
        self.expect(TokenKind::Dedent, "dedent closing grant body");
        Some(GrantDecl {
            generics,
            capability,
            target,
            where_bounds,
            methods,
            span: start.join(self.prev_span()),
        })
    }

    fn parse_extern(&mut self) -> Option<ExternDecl> {
        let start = self.bump().span; // `extern`
        let abi = match self.peek_kind().clone() {
            TokenKind::TextLit(s) => {
                self.bump();
                s
            }
            _ => {
                let tok = self.current().clone();
                self.error(
                    "E0202",
                    tok.span,
                    format!("expected ABI string after 'extern', found {}", tok.kind.describe()),
                    "specify the foreign ABI as a string, e.g. extern \"c_abi\"",
                );
                return None;
            }
        };
        self.expect_newlines();
        self.expect(TokenKind::Indent, "indented extern block")?;
        let mut members = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            self.skip_newlines();
            if matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                break;
            }
            if self.eat(&TokenKind::Lease) {
                let l_start = self.prev_span();
                self.expect(TokenKind::Shape, "'shape'")?;
                if let Some(name) = self.parse_ident("lease shape name") {
                    let span = l_start.join(name.span);
                    members.push(ExternMember::LeaseShape { name, span });
                }
            } else if let Some(sig) = self.parse_op_sig() {
                members.push(ExternMember::Op(sig));
            }
            self.expect_newlines();
        }
        self.expect(TokenKind::Dedent, "dedent closing extern block");
        Some(ExternDecl {
            abi,
            members,
            span: start.join(self.prev_span()),
        })
    }

    fn parse_gpu_kernel(&mut self) -> Option<GpuKernelDecl> {
        let start = self.bump().span; // `gpu`
        self.expect(TokenKind::Kernel, "'kernel'")?;
        let name = self.parse_ident("kernel name")?;
        let generics = self.parse_optional_generic_params();
        self.expect(TokenKind::LParen, "'('")?;
        let params = self.parse_params();
        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let body = self.parse_block()?;
        let span = start.join(body.span);
        Some(GpuKernelDecl {
            name,
            generics,
            params,
            ret,
            body,
            span,
        })
    }

    fn parse_meta(&mut self) -> Option<MetaDecl> {
        let start = self.bump().span; // `meta`
        let name = self.parse_ident("meta declaration name")?;
        self.expect(TokenKind::LParen, "'('")?;
        let params = self.parse_params();
        let body = self.parse_block()?;
        let span = start.join(body.span);
        Some(MetaDecl {
            name,
            params,
            body,
            span,
        })
    }

    fn parse_block(&mut self) -> Option<Block> {
        self.expect_newlines();
        let indent = self.expect(TokenKind::Indent, "indented block")?;
        let mut stmts = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            self.skip_newlines();
            if matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                break;
            }
            match self.parse_stmt() {
                Some(s) => stmts.push(s),
                None => {
                    self.sync_to_stmt_end();
                    self.skip_newlines();
                }
            }
        }
        self.expect(TokenKind::Dedent, "dedent closing block");
        Some(Block {
            stmts,
            span: indent.span.join(self.prev_span()),
        })
    }

    fn parse_stmt(&mut self) -> Option<Stmt> {
        let start = self.current().span;
        let kind = match self.peek_kind() {
            TokenKind::Bind => {
                self.bump();
                let pattern = self.parse_pattern()?;
                let ty = if self.eat(&TokenKind::Colon) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                self.expect(TokenKind::Eq, "'='")?;
                let value = self.parse_expr()?;
                self.expect_newlines();
                StmtKind::Bind { pattern, ty, value }
            }
            TokenKind::Var => {
                self.bump();
                let name = self.parse_ident("variable name")?;
                let ty = if self.eat(&TokenKind::Colon) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                self.expect(TokenKind::Eq, "'='")?;
                let value = self.parse_expr()?;
                self.expect_newlines();
                StmtKind::Var { name, ty, value }
            }
            TokenKind::When => {
                self.bump();
                let cond = self.parse_expr()?;
                let blk = self.parse_block()?;
                let mut branches = vec![(cond, blk)];
                let mut else_block = None;
                while self.eat(&TokenKind::Else) {
                    if self.eat(&TokenKind::When) {
                        let econd = self.parse_expr()?;
                        let eblk = self.parse_block()?;
                        branches.push((econd, eblk));
                    } else {
                        else_block = Some(self.parse_block()?);
                        break;
                    }
                }
                StmtKind::When {
                    branches,
                    else_block,
                }
            }
            TokenKind::Match => {
                self.bump();
                let subject = self.parse_expr()?;
                self.expect_newlines();
                self.expect(TokenKind::Indent, "indented match arms")?;
                let mut arms = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                    self.skip_newlines();
                    if matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                        break;
                    }
                    let a_start = self.current().span;
                    if self.expect(TokenKind::Case, "'case'").is_none() {
                        self.sync_to_stmt_end();
                        self.skip_newlines();
                        continue;
                    }
                    let Some(pattern) = self.parse_pattern() else {
                        self.sync_to_stmt_end();
                        self.skip_newlines();
                        continue;
                    };
                    let guard = if self.eat(&TokenKind::When) {
                        self.parse_expr()
                    } else {
                        None
                    };
                    let body = if self.eat(&TokenKind::Arrow) {
                        let Some(e) = self.parse_expr() else {
                            self.sync_to_stmt_end();
                            self.skip_newlines();
                            continue;
                        };
                        self.expect_newlines();
                        CaseBody::Expr(e)
                    } else {
                        let Some(b) = self.parse_block() else {
                            continue;
                        };
                        CaseBody::Block(b)
                    };
                    arms.push(CaseArm {
                        pattern,
                        guard,
                        body,
                        span: a_start.join(self.prev_span()),
                    });
                }
                self.expect(TokenKind::Dedent, "dedent closing match");
                StmtKind::Match { subject, arms }
            }
            TokenKind::Loop => {
                self.bump();
                let kind = if self.eat(&TokenKind::While) {
                    LoopKind::While(self.parse_expr()?)
                } else if matches!(self.peek_kind(), TokenKind::Ident(_))
                    && matches!(self.peek_offset(1), Some(TokenKind::In))
                {
                    let item = self.parse_ident("loop variable")?;
                    self.bump(); // `in`
                    let iter = self.parse_expr()?;
                    LoopKind::ForIn { item, iter }
                } else {
                    LoopKind::Forever
                };
                let body = self.parse_block()?;
                StmtKind::Loop(kind, body)
            }
            TokenKind::Arena => {
                self.bump();
                let name = self.parse_ident("arena name")?;
                let size = if self.eat(&TokenKind::LParen) {
                    let s = self.parse_expr()?;
                    self.expect(TokenKind::RParen, "')'")?;
                    Some(s)
                } else {
                    None
                };
                let body = self.parse_block()?;
                StmtKind::Arena { name, size, body }
            }
            TokenKind::Lease => {
                self.bump();
                let name = self.parse_ident("lease binding name")?;
                self.expect(TokenKind::Eq, "'='")?;
                let value = self.parse_expr()?;
                let body = self.parse_block()?;
                StmtKind::Lease { name, value, body }
            }
            TokenKind::Give => {
                self.bump();
                let expr = if matches!(self.peek_kind(), TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.expect_newlines();
                StmtKind::Give(expr)
            }
            TokenKind::Fail => {
                self.bump();
                let expr = self.parse_expr()?;
                self.expect_newlines();
                StmtKind::Fail(expr)
            }
            TokenKind::Stop => {
                self.bump();
                self.expect_newlines();
                StmtKind::Stop
            }
            TokenKind::Skip => {
                self.bump();
                self.expect_newlines();
                StmtKind::Skip
            }
            TokenKind::Drop => {
                self.bump();
                let expr = self.parse_expr()?;
                self.expect_newlines();
                StmtKind::Drop(expr)
            }
            _ => {
                let expr = self.parse_expr()?;
                let assign_op = match self.peek_kind() {
                    TokenKind::Eq => Some(AssignOp::Eq),
                    TokenKind::PlusEq => Some(AssignOp::AddEq),
                    TokenKind::MinusEq => Some(AssignOp::SubEq),
                    TokenKind::StarEq => Some(AssignOp::MulEq),
                    TokenKind::SlashEq => Some(AssignOp::DivEq),
                    TokenKind::PercentEq => Some(AssignOp::ModEq),
                    TokenKind::AmpEq => Some(AssignOp::AndEq),
                    TokenKind::PipeEq => Some(AssignOp::OrEq),
                    TokenKind::CaretEq => Some(AssignOp::XorEq),
                    _ => None,
                };
                if let Some(op) = assign_op {
                    self.bump();
                    let value = self.parse_expr()?;
                    self.expect_newlines();
                    StmtKind::Assign {
                        target: expr,
                        op,
                        value,
                    }
                } else {
                    self.expect_newlines();
                    StmtKind::Expr(expr)
                }
            }
        };

        let span = start.join(self.prev_span());
        Some(Stmt { kind, span })
    }

    fn parse_type(&mut self) -> Option<TypeExpr> {
        let mut ty = self.parse_type_atom()?;
        loop {
            if self.eat(&TokenKind::Question) {
                let span = ty.span.join(self.prev_span());
                ty = TypeExpr {
                    kind: TypeExprKind::Optional(Box::new(ty)),
                    span,
                };
            } else if self.eat(&TokenKind::Bang) {
                let err = self.parse_type_atom()?;
                let span = ty.span.join(err.span);
                ty = TypeExpr {
                    kind: TypeExprKind::Result {
                        ok: Box::new(ty),
                        err: Box::new(err),
                    },
                    span,
                };
            } else {
                break;
            }
        }
        Some(ty)
    }

    fn parse_type_atom(&mut self) -> Option<TypeExpr> {
        let start = self.current().span;
        match self.peek_kind() {
            TokenKind::Ref | TokenKind::Mut | TokenKind::Own | TokenKind::Lease => {
                let kind = match self.bump().kind {
                    TokenKind::Ref => BorrowKind::Ref,
                    TokenKind::Mut => BorrowKind::Mut,
                    TokenKind::Own => BorrowKind::Own,
                    TokenKind::Lease => BorrowKind::Lease,
                    _ => unreachable!(),
                };
                let inner = self.parse_type_atom()?;
                let span = start.join(inner.span);
                Some(TypeExpr {
                    kind: TypeExprKind::Borrow {
                        kind,
                        inner: Box::new(inner),
                    },
                    span,
                })
            }
            TokenKind::Tensor => {
                self.bump();
                self.expect(TokenKind::LBracket, "'['")?;
                let inner = self.parse_type()?;
                self.expect(TokenKind::RBracket, "']'")?;
                Some(TypeExpr {
                    kind: TypeExprKind::Tensor(Box::new(inner)),
                    span: start.join(self.prev_span()),
                })
            }
            TokenKind::Op => {
                self.bump();
                self.expect(TokenKind::LParen, "'('")?;
                let mut params = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                    params.push(self.parse_type()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(TokenKind::RParen, "')'")?;
                self.expect(TokenKind::Arrow, "'->'")?;
                let ret = self.parse_type()?;
                let span = start.join(ret.span);
                Some(TypeExpr {
                    kind: TypeExprKind::Fn {
                        params,
                        ret: Box::new(ret),
                    },
                    span,
                })
            }
            TokenKind::LParen => {
                self.bump();
                let mut elems = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                    elems.push(self.parse_type()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(TokenKind::RParen, "')'")?;
                Some(TypeExpr {
                    kind: TypeExprKind::Tuple(elems),
                    span: start.join(self.prev_span()),
                })
            }
            TokenKind::LBracket => {
                self.bump();
                let elem = self.parse_type()?;
                let len = if self.eat(&TokenKind::Semicolon) {
                    Some(Box::new(self.parse_expr()?))
                } else {
                    None
                };
                self.expect(TokenKind::RBracket, "']'")?;
                Some(TypeExpr {
                    kind: TypeExprKind::Array {
                        elem: Box::new(elem),
                        len,
                    },
                    span: start.join(self.prev_span()),
                })
            }
            TokenKind::Ident(_) | TokenKind::SelfType => {
                let path = self.parse_path()?;
                let mut args = Vec::new();
                if self.eat(&TokenKind::LBracket) {
                    while !matches!(self.peek_kind(), TokenKind::RBracket | TokenKind::Eof) {
                        args.push(self.parse_type()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(TokenKind::RBracket, "']'")?;
                }
                Some(TypeExpr {
                    kind: TypeExprKind::Named { path, args },
                    span: start.join(self.prev_span()),
                })
            }
            _ => {
                let tok = self.current().clone();
                self.error(
                    "E0202",
                    tok.span,
                    format!("expected type expression, found {}", tok.kind.describe()),
                    "provide a valid CXW type name, reference, tuple, array, or function type",
                );
                None
            }
        }
    }

    fn parse_pattern(&mut self) -> Option<Pattern> {
        let start = self.current().span;
        match self.peek_kind().clone() {
            TokenKind::Ident(ref s) if s == "_" => {
                self.bump();
                Some(Pattern {
                    kind: PatternKind::Wildcard,
                    span: start,
                })
            }
            TokenKind::True => {
                self.bump();
                Some(Pattern {
                    kind: PatternKind::Bool(true),
                    span: start,
                })
            }
            TokenKind::False => {
                self.bump();
                Some(Pattern {
                    kind: PatternKind::Bool(false),
                    span: start,
                })
            }
            TokenKind::None => {
                self.bump();
                Some(Pattern {
                    kind: PatternKind::None,
                    span: start,
                })
            }
            TokenKind::IntLit { raw, .. } => {
                self.bump();
                Some(Pattern {
                    kind: PatternKind::Int(raw),
                    span: start,
                })
            }
            TokenKind::Minus => {
                self.bump();
                if let TokenKind::IntLit { raw, .. } = self.peek_kind().clone() {
                    let t = self.bump();
                    Some(Pattern {
                        kind: PatternKind::Int(format!("-{}", raw)),
                        span: start.join(t.span),
                    })
                } else {
                    self.error("E0202", start, "expected integer after '-' in pattern", "only integer literals may be negated in patterns");
                    None
                }
            }
            TokenKind::FloatLit { raw, .. } => {
                self.bump();
                Some(Pattern {
                    kind: PatternKind::Float(raw),
                    span: start,
                })
            }
            TokenKind::CharLit(c) => {
                self.bump();
                Some(Pattern {
                    kind: PatternKind::Char(c),
                    span: start,
                })
            }
            TokenKind::TextLit(s) => {
                self.bump();
                Some(Pattern {
                    kind: PatternKind::Text(s),
                    span: start,
                })
            }
            TokenKind::LParen => {
                self.bump();
                let mut pats = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                    pats.push(self.parse_pattern()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(TokenKind::RParen, "')'")?;
                Some(Pattern {
                    kind: PatternKind::Tuple(pats),
                    span: start.join(self.prev_span()),
                })
            }
            TokenKind::Ident(_) => {
                let path = self.parse_path()?;
                if self.eat(&TokenKind::LParen) {
                    let mut fields = Vec::new();
                    while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                        fields.push(self.parse_pattern()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(TokenKind::RParen, "')'")?;
                    Some(Pattern {
                        kind: PatternKind::Call { path, fields },
                        span: start.join(self.prev_span()),
                    })
                } else {
                    Some(Pattern {
                        kind: PatternKind::Path(path),
                        span: start.join(self.prev_span()),
                    })
                }
            }
            _ => {
                let tok = self.current().clone();
                self.error(
                    "E0202",
                    tok.span,
                    format!("expected pattern, found {}", tok.kind.describe()),
                    "use '_', an identifier, literal, tuple, or variant pattern",
                );
                None
            }
        }
    }

    fn parse_call_args(&mut self) -> Vec<CallArg> {
        let mut args = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            let a_start = self.current().span;
            let name = if matches!(self.peek_kind(), TokenKind::Ident(_))
                && matches!(self.peek_offset(1), Some(TokenKind::Colon))
            {
                let id = self.parse_ident("argument name");
                self.bump(); // ':'
                id
            } else {
                None
            };
            let Some(value) = self.parse_expr() else {
                break;
            };
            args.push(CallArg {
                name,
                value,
                span: a_start.join(self.prev_span()),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RParen, "')'");
        args
    }

    /// Attempts to speculatively parse `[Type1, Type2, ...]` immediately followed by `(`.
    /// Returns `None` and rewinds cleanly if this is an index expression instead.
    fn try_parse_generic_call_args(&mut self) -> Option<Vec<TypeExpr>> {
        if !matches!(self.peek_kind(), TokenKind::LBracket) {
            return None;
        }
        let saved_pos = self.pos;
        let saved_diags = self.diags.len();

        self.bump(); // '['
        let mut generics = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBracket | TokenKind::Eof) {
            let Some(t) = self.parse_type() else {
                self.pos = saved_pos;
                self.diags_truncate(saved_diags);
                return None;
            };
            generics.push(t);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }

        if !generics.is_empty()
            && self.eat(&TokenKind::RBracket)
            && matches!(self.peek_kind(), TokenKind::LParen)
        {
            Some(generics)
        } else {
            self.pos = saved_pos;
            self.diags_truncate(saved_diags);
            None
        }
    }

    fn diags_truncate(&mut self, len: usize) {
        if self.diags.len() > len {
            let mut kept = DiagnosticBag::new();
            for d in self.diags.items().iter().take(len) {
                kept.push(d.clone());
            }
            *self.diags = kept;
        }
    }

    fn parse_expr(&mut self) -> Option<Expr> {
        self.parse_expr_bp(0)
    }

    fn parse_expr_bp(&mut self, min_bp: u8) -> Option<Expr> {
        let mut lhs = self.parse_prefix()?;

        loop {
            // Postfix operators (bp = 24)
            if min_bp <= 24 {
                match self.peek_kind() {
                    TokenKind::LParen => {
                        self.bump();
                        let args = self.parse_call_args();
                        let span = lhs.span.join(self.prev_span());
                        lhs = Expr {
                            kind: ExprKind::Call {
                                callee: Box::new(lhs),
                                generics: Vec::new(),
                                args,
                            },
                            span,
                        };
                        continue;
                    }
                    TokenKind::LBracket => {
                        if let Some(generics) = self.try_parse_generic_call_args() {
                            self.bump(); // '('
                            let args = self.parse_call_args();
                            let span = lhs.span.join(self.prev_span());
                            lhs = Expr {
                                kind: ExprKind::Call {
                                    callee: Box::new(lhs),
                                    generics,
                                    args,
                                },
                                span,
                            };
                        } else {
                            self.bump(); // '['
                            let index = self.parse_expr()?;
                            self.expect(TokenKind::RBracket, "']'")?;
                            let span = lhs.span.join(self.prev_span());
                            lhs = Expr {
                                kind: ExprKind::Index {
                                    target: Box::new(lhs),
                                    index: Box::new(index),
                                },
                                span,
                            };
                        }
                        continue;
                    }
                    TokenKind::Dot => {
                        self.bump();
                        let field = self.parse_ident("field or method name")?;
                        let span = lhs.span.join(field.span);
                        lhs = Expr {
                            kind: ExprKind::Field {
                                target: Box::new(lhs),
                                field,
                            },
                            span,
                        };
                        continue;
                    }
                    TokenKind::OptDot => {
                        self.bump();
                        let field = self.parse_ident("field or method name after '?.'")?;
                        let span = lhs.span.join(field.span);
                        lhs = Expr {
                            kind: ExprKind::OptionalField {
                                target: Box::new(lhs),
                                field,
                            },
                            span,
                        };
                        continue;
                    }
                    TokenKind::Question => {
                        let q = self.bump();
                        let span = lhs.span.join(q.span);
                        lhs = Expr {
                            kind: ExprKind::TryProp(Box::new(lhs)),
                            span,
                        };
                        continue;
                    }
                    _ => {}
                }
            }

            // Type cast / type test (`as`, `is` at bp 20)
            if matches!(self.peek_kind(), TokenKind::As | TokenKind::Is) && 20 >= min_bp {
                let is_cast = matches!(self.bump().kind, TokenKind::As);
                let ty = self.parse_type()?;
                let span = lhs.span.join(ty.span);
                lhs = if is_cast {
                    Expr {
                        kind: ExprKind::Cast {
                            expr: Box::new(lhs),
                            ty: Box::new(ty),
                        },
                        span,
                    }
                } else {
                    Expr {
                        kind: ExprKind::Is {
                            expr: Box::new(lhs),
                            ty: Box::new(ty),
                        },
                        span,
                    }
                };
                continue;
            }

            // Infix binary operators
            let Some((op, l_bp, r_bp, non_assoc)) = infix_op_bp(self.peek_kind()) else {
                break;
            };
            if l_bp < min_bp {
                break;
            }
            let op_tok = self.bump();
            let rhs = self.parse_expr_bp(r_bp)?;

            if non_assoc {
                if let Some((_, next_l, _, next_non)) = infix_op_bp(self.peek_kind()) {
                    if next_non && next_l == l_bp {
                        self.error(
                            "E0205",
                            self.current().span,
                            format!("chained non-associative operator after {}", op_tok.kind.describe()),
                            "add explicit parentheses or split comparisons with 'and'",
                        );
                    }
                }
            }

            let span = lhs.span.join(rhs.span);
            lhs = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(lhs),
                    right: Box::new(rhs),
                },
                span,
            };
        }

        Some(lhs)
    }

    fn parse_prefix(&mut self) -> Option<Expr> {
        let start = self.current().span;
        match self.peek_kind().clone() {
            TokenKind::Bang => {
                self.bump();
                let expr = self.parse_expr_bp(22)?;
                let span = start.join(expr.span);
                Some(Expr { kind: ExprKind::Unary { op: UnaryOp::Not, expr: Box::new(expr) }, span })
            }
            TokenKind::Minus => {
                self.bump();
                let expr = self.parse_expr_bp(22)?;
                let span = start.join(expr.span);
                Some(Expr { kind: ExprKind::Unary { op: UnaryOp::Neg, expr: Box::new(expr) }, span })
            }
            TokenKind::Tilde => {
                self.bump();
                let expr = self.parse_expr_bp(22)?;
                let span = start.join(expr.span);
                Some(Expr { kind: ExprKind::Unary { op: UnaryOp::BitNot, expr: Box::new(expr) }, span })
            }
            TokenKind::Amp => {
                self.bump();
                let op = if self.eat(&TokenKind::Mut) { UnaryOp::MutRef } else { UnaryOp::Ref };
                let expr = self.parse_expr_bp(22)?;
                let span = start.join(expr.span);
                Some(Expr { kind: ExprKind::Unary { op, expr: Box::new(expr) }, span })
            }
            TokenKind::Own => {
                self.bump();
                let expr = self.parse_expr_bp(22)?;
                let span = start.join(expr.span);
                Some(Expr { kind: ExprKind::Unary { op: UnaryOp::Own, expr: Box::new(expr) }, span })
            }
            TokenKind::Move => {
                self.bump();
                let expr = self.parse_expr_bp(22)?;
                let span = start.join(expr.span);
                Some(Expr { kind: ExprKind::Unary { op: UnaryOp::Move, expr: Box::new(expr) }, span })
            }
            TokenKind::Await => {
                self.bump();
                let expr = self.parse_expr_bp(22)?;
                let span = start.join(expr.span);
                Some(Expr { kind: ExprKind::Unary { op: UnaryOp::Await, expr: Box::new(expr) }, span })
            }
            TokenKind::Spawn => {
                self.bump();
                let expr = self.parse_expr_bp(22)?;
                let span = start.join(expr.span);
                Some(Expr { kind: ExprKind::Unary { op: UnaryOp::Spawn, expr: Box::new(expr) }, span })
            }
            TokenKind::IntLit { raw, suffix, .. } => {
                self.bump();
                Some(Expr { kind: ExprKind::Int { raw, suffix }, span: start })
            }
            TokenKind::FloatLit { raw, suffix } => {
                self.bump();
                Some(Expr { kind: ExprKind::Float { raw, suffix }, span: start })
            }
            TokenKind::True => {
                self.bump();
                Some(Expr { kind: ExprKind::Bool(true), span: start })
            }
            TokenKind::False => {
                self.bump();
                Some(Expr { kind: ExprKind::Bool(false), span: start })
            }
            TokenKind::None => {
                self.bump();
                Some(Expr { kind: ExprKind::None, span: start })
            }
            TokenKind::CharLit(c) => {
                self.bump();
                Some(Expr { kind: ExprKind::Char(c), span: start })
            }
            TokenKind::TextLit(s) => {
                self.bump();
                Some(Expr { kind: ExprKind::Text(s), span: start })
            }
            TokenKind::TextStart(prefix) => {
                self.bump();
                let mut parts = Vec::new();
                if !prefix.is_empty() {
                    parts.push(TextPart::Literal(prefix));
                }
                loop {
                    let expr = self.parse_expr()?;
                    parts.push(TextPart::Expr(expr));
                    match self.peek_kind().clone() {
                        TokenKind::TextMid(mid) => {
                            self.bump();
                            if !mid.is_empty() {
                                parts.push(TextPart::Literal(mid));
                            }
                        }
                        TokenKind::TextEnd(suffix) => {
                            let end = self.bump().span;
                            if !suffix.is_empty() {
                                parts.push(TextPart::Literal(suffix));
                            }
                            return Some(Expr {
                                kind: ExprKind::Interpolated(parts),
                                span: start.join(end),
                            });
                        }
                        _ => {
                            let tok = self.current().clone();
                            self.error(
                                "E0202",
                                tok.span,
                                format!("expected end of interpolated text, found {}", tok.kind.describe()),
                                "close the '{...}' expression inside the string literal",
                            );
                            return Some(Expr {
                                kind: ExprKind::Interpolated(parts),
                                span: start.join(tok.span),
                            });
                        }
                    }
                }
            }
            TokenKind::Ident(name) => {
                self.bump();
                Some(Expr { kind: ExprKind::Ident(name), span: start })
            }
            TokenKind::Gpu | TokenKind::Sync | TokenKind::Channel
                if matches!(self.peek_offset(1), Some(TokenKind::Dot)) =>
            {
                let name = match self.bump().kind {
                    TokenKind::Gpu => "gpu",
                    TokenKind::Sync => "sync",
                    TokenKind::Channel => "channel",
                    _ => unreachable!(),
                };
                Some(Expr {
                    kind: ExprKind::Ident(name.to_string()),
                    span: start,
                })
            }
            TokenKind::SelfVal => {
                self.bump();
                Some(Expr { kind: ExprKind::SelfVal, span: start })
            }
            TokenKind::LParen => {
                self.bump();
                if self.eat(&TokenKind::RParen) {
                    return Some(Expr {
                        kind: ExprKind::Tuple(Vec::new()),
                        span: start.join(self.prev_span()),
                    });
                }
                let first = self.parse_expr()?;
                if self.eat(&TokenKind::Comma) {
                    let mut elems = vec![first];
                    while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                        elems.push(self.parse_expr()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(TokenKind::RParen, "')'")?;
                    Some(Expr {
                        kind: ExprKind::Tuple(elems),
                        span: start.join(self.prev_span()),
                    })
                } else {
                    self.expect(TokenKind::RParen, "')'")?;
                    Some(Expr {
                        kind: first.kind,
                        span: start.join(self.prev_span()),
                    })
                }
            }
            TokenKind::LBracket => {
                self.bump();
                let mut elems = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RBracket | TokenKind::Eof) {
                    elems.push(self.parse_expr()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(TokenKind::RBracket, "']'")?;
                Some(Expr {
                    kind: ExprKind::Array(elems),
                    span: start.join(self.prev_span()),
                })
            }
            _ => {
                let tok = self.current().clone();
                self.error(
                    "E0202",
                    tok.span,
                    format!("expected expression, found {}", tok.kind.describe()),
                    "provide a literal, identifier, call, or parenthesized expression",
                );
                None
            }
        }
    }
}

/// Returns `(BinaryOp, left_bp, right_bp, non_associative)`.
fn infix_op_bp(kind: &TokenKind) -> Option<(BinaryOp, u8, u8, bool)> {
    Some(match kind {
        TokenKind::Or => (BinaryOp::Or, 1, 2, false),
        TokenKind::And => (BinaryOp::And, 3, 4, false),
        TokenKind::EqEq => (BinaryOp::Eq, 5, 6, true),
        TokenKind::BangEq => (BinaryOp::NotEq, 5, 6, true),
        TokenKind::Lt => (BinaryOp::Lt, 5, 6, true),
        TokenKind::LtEq => (BinaryOp::LtEq, 5, 6, true),
        TokenKind::Gt => (BinaryOp::Gt, 5, 6, true),
        TokenKind::GtEq => (BinaryOp::GtEq, 5, 6, true),
        TokenKind::DotDot => (BinaryOp::Range, 5, 6, true),
        TokenKind::DotDotEq => (BinaryOp::RangeInclusive, 5, 6, true),
        TokenKind::Pipe => (BinaryOp::BitOr, 7, 8, false),
        TokenKind::Caret => (BinaryOp::BitXor, 9, 10, false),
        TokenKind::Amp => (BinaryOp::BitAnd, 11, 12, false),
        TokenKind::Shl => (BinaryOp::Shl, 13, 14, false),
        TokenKind::Shr => (BinaryOp::Shr, 13, 14, false),
        TokenKind::Plus => (BinaryOp::Add, 15, 16, false),
        TokenKind::Minus => (BinaryOp::Sub, 15, 16, false),
        TokenKind::Star => (BinaryOp::Mul, 17, 18, false),
        TokenKind::Slash => (BinaryOp::Div, 17, 18, false),
        TokenKind::Percent => (BinaryOp::Rem, 17, 18, false),
        TokenKind::StarStar => (BinaryOp::Pow, 19, 18, false), // right-assoc
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_complete_cxw_program() {
        let src = r#"
unit demo.math

use std.io
use ext.graphics from "c_abi"

const PI: f64 = 3.14159

shape Vec2[T: Numeric]
    x: T
    y: T

cap Drawable
    op draw(ref self) -> ()

grant Drawable for Vec2[f64]
    op draw(ref self) -> ()
        io.print("({self.x}, {self.y})")

op add(a: i64, b: i64) -> i64
    give a + b * 2 ** 3

op main() -> i32
    bind p = Vec2(x: 1.0, y: 2.0)
    var total: i64 = 0
    arena scratch(4096)
        bind r = add(1, 2)
        total += r
    when total > 0
        io.print("sum={total}")
    else
        fail 1
    give 0
"#;
        let out = parse_source(SourceId(0), src);
        assert!(
            !out.diagnostics.has_errors(),
            "unexpected parse errors: {:?}",
            out.diagnostics.items()
        );
        let dump = out.program.dump();
        assert!(dump.contains("Unit demo.math"));
        assert!(dump.contains("Shape Vec2[T: Numeric]"));
        assert!(dump.contains("Grant Drawable for Vec2[f64]"));
        assert!(dump.contains("Arena scratch(4096)"));
    }

    #[test]
    fn rejects_chained_comparison_and_missing_indent() {
        let out_cmp = parse_source(SourceId(0), "op f()\n    bind b = 1 < 2 < 3\n");
        assert!(out_cmp.diagnostics.items().iter().any(|d| d.code == "E0205"));

        let out_ind = parse_source(SourceId(0), "op f()\ngive 0\n");
        assert!(out_ind.diagnostics.items().iter().any(|d| d.code == "E0202"));
    }
}
