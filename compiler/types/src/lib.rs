//! CXW Phase 2 static type checker, local inference, generic specialization tracker,
//! strict conversion checks, and match exhaustiveness validation.

use cxw_ast::*;
use cxw_diagnostics::{Diagnostic, DiagnosticBag, Span};
use cxw_resolver::{ModuleId, ResolvedProgram, SymbolId, SymbolKind};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IntTy {
    I8,
    I16,
    I32,
    I64,
    I128,
    U8,
    U16,
    U32,
    U64,
    U128,
    Isize,
    Usize,
}

impl IntTy {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "i8" => IntTy::I8,
            "i16" => IntTy::I16,
            "i32" => IntTy::I32,
            "i64" => IntTy::I64,
            "i128" => IntTy::I128,
            "u8" => IntTy::U8,
            "u16" => IntTy::U16,
            "u32" => IntTy::U32,
            "u64" => IntTy::U64,
            "u128" => IntTy::U128,
            "isize" => IntTy::Isize,
            "usize" => IntTy::Usize,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            IntTy::I8 => "i8",
            IntTy::I16 => "i16",
            IntTy::I32 => "i32",
            IntTy::I64 => "i64",
            IntTy::I128 => "i128",
            IntTy::U8 => "u8",
            IntTy::U16 => "u16",
            IntTy::U32 => "u32",
            IntTy::U64 => "u64",
            IntTy::U128 => "u128",
            IntTy::Isize => "isize",
            IntTy::Usize => "usize",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FloatTy {
    F32,
    F64,
}

impl FloatTy {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "f32" => FloatTy::F32,
            "f64" => FloatTy::F64,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            FloatTy::F32 => "f32",
            FloatTy::F64 => "f64",
        }
    }
}

/// Canonical semantic type representation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    Unit,
    Bool,
    Char,
    Text,
    Int(IntTy),
    Float(FloatTy),
    Named {
        sym: SymbolId,
        name: String,
        args: Vec<Ty>,
    },
    GenericParam(String),
    Optional(Box<Ty>),
    Result {
        ok: Box<Ty>,
        err: Box<Ty>,
    },
    Borrow {
        kind: BorrowKind,
        inner: Box<Ty>,
    },
    Tensor(Box<Ty>),
    Array {
        elem: Box<Ty>,
        len: Option<usize>,
    },
    Tuple(Vec<Ty>),
    Fn {
        params: Vec<Ty>,
        ret: Box<Ty>,
    },
    Infer(u32),
    Never,
    Unknown,
}

impl Ty {
    pub fn is_numeric(&self) -> bool {
        matches!(self, Ty::Int(_) | Ty::Float(_))
    }

    pub fn is_int(&self) -> bool {
        matches!(self, Ty::Int(_))
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Ty::Float(_))
    }

    pub fn display(&self) -> String {
        match self {
            Ty::Unit => "unit".into(),
            Ty::Bool => "bool".into(),
            Ty::Char => "char".into(),
            Ty::Text => "text".into(),
            Ty::Int(i) => i.as_str().into(),
            Ty::Float(f) => f.as_str().into(),
            Ty::Named { name, args, .. } => {
                if args.is_empty() {
                    name.clone()
                } else {
                    format!(
                        "{}[{}]",
                        name,
                        args.iter().map(Ty::display).collect::<Vec<_>>().join(", ")
                    )
                }
            }
            Ty::GenericParam(n) => n.clone(),
            Ty::Optional(inner) => format!("{}?", inner.display()),
            Ty::Result { ok, err } => format!("{}!{}", ok.display(), err.display()),
            Ty::Borrow { kind, inner } => {
                let prefix = match kind {
                    BorrowKind::Ref => "ref",
                    BorrowKind::Mut => "mut",
                    BorrowKind::Own => "own",
                    BorrowKind::Lease => "lease",
                };
                format!("{} {}", prefix, inner.display())
            }
            Ty::Tensor(inner) => format!("tensor[{}]", inner.display()),
            Ty::Array { elem, len } => match len {
                Some(n) => format!("[{}; {}]", elem.display(), n),
                None => format!("[{}]", elem.display()),
            },
            Ty::Tuple(elems) => format!(
                "({})",
                elems.iter().map(Ty::display).collect::<Vec<_>>().join(", ")
            ),
            Ty::Fn { params, ret } => format!(
                "op({}) -> {}",
                params.iter().map(Ty::display).collect::<Vec<_>>().join(", "),
                ret.display()
            ),
            Ty::Infer(id) => format!("?T{}", id),
            Ty::Never => "!".into(),
            Ty::Unknown => "<unknown>".into(),
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display())
    }
}

/// Typed operation signature.
#[derive(Debug, Clone)]
pub struct FnSig {
    pub sym: SymbolId,
    pub name: String,
    pub generics: Vec<String>,
    pub params: Vec<(String, Ty, bool)>, // (name, type, has_default)
    pub ret: Ty,
    pub effects: Vec<String>,
    pub mode: OpMode,
    pub is_extern: bool,
}

/// Typed shape/entity definition.
#[derive(Debug, Clone)]
pub struct StructDef {
    pub sym: SymbolId,
    pub name: String,
    pub generics: Vec<String>,
    pub fields: Vec<(String, Ty, bool)>, // (name, type, has_default)
    pub methods: BTreeMap<String, FnSig>,
}

/// Typed choice/enum variant definition.
#[derive(Debug, Clone)]
pub struct ChoiceDef {
    pub sym: SymbolId,
    pub name: String,
    pub generics: Vec<String>,
    pub variants: Vec<(String, Vec<(Option<String>, Ty)>)>,
}

/// Recorded concrete generic instantiation for Phase 3 IR generation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Specialization {
    pub target_name: String,
    pub type_args: Vec<String>,
}

/// Output of Phase 2 type checking.
#[derive(Debug)]
pub struct TypeTable {
    pub fn_sigs: BTreeMap<SymbolId, FnSig>,
    pub struct_defs: BTreeMap<SymbolId, StructDef>,
    pub choice_defs: BTreeMap<SymbolId, ChoiceDef>,
    pub aliases: BTreeMap<SymbolId, (Vec<String>, Ty)>,
    pub expr_types: BTreeMap<(u32, usize, usize), Ty>,
    pub symbol_types: BTreeMap<SymbolId, Ty>,
    pub specializations: BTreeSet<Specialization>,
    pub diagnostics: DiagnosticBag,
}

impl TypeTable {
    pub fn dump_summary(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("Functions ({}):\n", self.fn_sigs.len()));
        for sig in self.fn_sigs.values() {
            let ps: Vec<String> = sig
                .params
                .iter()
                .map(|(n, t, _)| format!("{}: {}", n, t.display()))
                .collect();
            let eff = if sig.effects.is_empty() {
                String::new()
            } else {
                format!(" with {}", sig.effects.join(", "))
            };
            out.push_str(&format!(
                "  op {}({}) -> {}{}\n",
                sig.name,
                ps.join(", "),
                sig.ret.display(),
                eff
            ));
        }
        out.push_str(&format!("Shapes/Entities ({}):\n", self.struct_defs.len()));
        for sd in self.struct_defs.values() {
            let fs: Vec<String> = sd
                .fields
                .iter()
                .map(|(n, t, _)| format!("{}: {}", n, t.display()))
                .collect();
            out.push_str(&format!("  shape {} {{ {} }}\n", sd.name, fs.join(", ")));
        }
        out.push_str(&format!("Choices ({}):\n", self.choice_defs.len()));
        for cd in self.choice_defs.values() {
            let vs: Vec<String> = cd.variants.iter().map(|(n, _)| n.clone()).collect();
            out.push_str(&format!("  choice {} {{ {} }}\n", cd.name, vs.join(" | ")));
        }
        out.push_str(&format!("Specializations ({}):\n", self.specializations.len()));
        for sp in &self.specializations {
            out.push_str(&format!(
                "  {}[{}]\n",
                sp.target_name,
                sp.type_args.join(", ")
            ));
        }
        out
    }
}

/// Type-checks all modules inside a [`ResolvedProgram`].
pub fn check_types(resolved: &ResolvedProgram) -> TypeTable {
    let mut checker = TypeChecker {
        resolved,
        fn_sigs: BTreeMap::new(),
        struct_defs: BTreeMap::new(),
        choice_defs: BTreeMap::new(),
        aliases: BTreeMap::new(),
        expr_types: BTreeMap::new(),
        symbol_types: BTreeMap::new(),
        specializations: BTreeSet::new(),
        diagnostics: DiagnosticBag::new(),
        subst: BTreeMap::new(),
        next_infer: 0,
        current_ret: Ty::Unit,
        current_mode: OpMode::Sync,
        current_self: None,
    };

    // Register built-in safe CXW runtime intrinsic signatures.
    for (name, params, ret) in [
        ("print_i64", vec![("val".into(), Ty::Int(IntTy::I64), false)], Ty::Unit),
        ("println_i64", vec![("val".into(), Ty::Int(IntTy::I64), false)], Ty::Unit),
        ("print_text", vec![("msg".into(), Ty::Text, false)], Ty::Unit),
        ("println_text", vec![("msg".into(), Ty::Text, false)], Ty::Unit),
        ("println_bool", vec![("val".into(), Ty::Bool, false)], Ty::Unit),
        ("active_leases", vec![], Ty::Int(IntTy::I64)),
        ("rt_argc", vec![], Ty::Int(IntTy::I64)),
        ("rt_argv", vec![("index".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_open_read", vec![("path".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_open_write", vec![("path".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_read", vec![("fd".into(), Ty::Int(IntTy::I64), false), ("buf".into(), Ty::Int(IntTy::I64), false), ("len".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_write_fd", vec![("fd".into(), Ty::Int(IntTy::I64), false), ("buf".into(), Ty::Int(IntTy::I64), false), ("len".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_close", vec![("fd".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("println_f64", vec![("val".into(), Ty::Float(FloatTy::F64), false)], Ty::Unit),
        ("rt_load_u8", vec![("ptr".into(), Ty::Int(IntTy::I64), false), ("idx".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_store_u8", vec![("ptr".into(), Ty::Int(IntTy::I64), false), ("idx".into(), Ty::Int(IntTy::I64), false), ("val".into(), Ty::Int(IntTy::I64), false)], Ty::Unit),
        ("rt_load_i64", vec![("ptr".into(), Ty::Int(IntTy::I64), false), ("idx".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_store_i64", vec![("ptr".into(), Ty::Int(IntTy::I64), false), ("idx".into(), Ty::Int(IntTy::I64), false), ("val".into(), Ty::Int(IntTy::I64), false)], Ty::Unit),
        ("rt_memcpy", vec![("dst".into(), Ty::Int(IntTy::I64), false), ("src".into(), Ty::Int(IntTy::I64), false), ("len".into(), Ty::Int(IntTy::I64), false)], Ty::Unit),
        ("rt_strlen", vec![("s".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_streq", vec![("a".into(), Ty::Int(IntTy::I64), false), ("b".into(), Ty::Int(IntTy::I64), false)], Ty::Bool),
        ("rt_buf_append_byte", vec![("buf".into(), Ty::Int(IntTy::I64), false), ("len".into(), Ty::Int(IntTy::I64), false), ("byte_val".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_buf_append_cstr", vec![("buf".into(), Ty::Int(IntTy::I64), false), ("len".into(), Ty::Int(IntTy::I64), false), ("s".into(), Ty::Text, false)], Ty::Int(IntTy::I64)),
        ("rt_buf_append_i64", vec![("buf".into(), Ty::Int(IntTy::I64), false), ("len".into(), Ty::Int(IntTy::I64), false), ("val".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_heap_alloc", vec![("bytes".into(), Ty::Int(IntTy::I64), false)], Ty::Int(IntTy::I64)),
        ("rt_heap_free", vec![("ptr".into(), Ty::Int(IntTy::I64), false)], Ty::Unit),
        ("rt_load_f64", vec![("ptr".into(), Ty::Int(IntTy::I64), false), ("idx".into(), Ty::Int(IntTy::I64), false)], Ty::Float(FloatTy::F64)),
        ("rt_store_f64", vec![("ptr".into(), Ty::Int(IntTy::I64), false), ("idx".into(), Ty::Int(IntTy::I64), false), ("val".into(), Ty::Float(FloatTy::F64), false)], Ty::Unit),
        ("rt_f64_sqrt", vec![("x".into(), Ty::Float(FloatTy::F64), false)], Ty::Float(FloatTy::F64)),
        ("rt_f64_to_bits", vec![("x".into(), Ty::Float(FloatTy::F64), false)], Ty::Int(IntTy::I64)),
        ("rt_bits_to_f64", vec![("bits".into(), Ty::Int(IntTy::I64), false)], Ty::Float(FloatTy::F64)),
    ] {
        if let Some(sym) = resolved.lookup_builtin(name) {
            checker.fn_sigs.insert(
                sym,
                FnSig {
                    sym,
                    name: name.to_string(),
                    generics: Vec::new(),
                    params,
                    ret,
                    effects: Vec::new(),
                    mode: OpMode::Sync,
                    is_extern: false,
                },
            );
        }
    }

    // Pass 1: collect type definitions, aliases, and signatures.
    for module in &resolved.modules {
        checker.collect_module_defs(module.id);
    }

    // Pass 2: check constant initializers and operation/method/kernel bodies.
    for module in &resolved.modules {
        checker.check_module_bodies(module.id);
    }

    TypeTable {
        fn_sigs: checker.fn_sigs,
        struct_defs: checker.struct_defs,
        choice_defs: checker.choice_defs,
        aliases: checker.aliases,
        expr_types: checker.expr_types,
        symbol_types: checker.symbol_types,
        specializations: checker.specializations,
        diagnostics: checker.diagnostics,
    }
}

struct TypeChecker<'a> {
    resolved: &'a ResolvedProgram,
    fn_sigs: BTreeMap<SymbolId, FnSig>,
    struct_defs: BTreeMap<SymbolId, StructDef>,
    choice_defs: BTreeMap<SymbolId, ChoiceDef>,
    aliases: BTreeMap<SymbolId, (Vec<String>, Ty)>,
    expr_types: BTreeMap<(u32, usize, usize), Ty>,
    symbol_types: BTreeMap<SymbolId, Ty>,
    specializations: BTreeSet<Specialization>,
    diagnostics: DiagnosticBag,
    subst: BTreeMap<u32, Ty>,
    next_infer: u32,
    current_ret: Ty,
    current_mode: OpMode,
    current_self: Option<Ty>,
}

impl<'a> TypeChecker<'a> {
    fn fresh_infer(&mut self) -> Ty {
        let id = self.next_infer;
        self.next_infer += 1;
        Ty::Infer(id)
    }

    fn resolve_ty(&self, ty: &Ty) -> Ty {
        match ty {
            Ty::Infer(id) => match self.subst.get(id) {
                Some(t) => self.resolve_ty(t),
                None => ty.clone(),
            },
            Ty::Optional(inner) => Ty::Optional(Box::new(self.resolve_ty(inner))),
            Ty::Result { ok, err } => Ty::Result {
                ok: Box::new(self.resolve_ty(ok)),
                err: Box::new(self.resolve_ty(err)),
            },
            Ty::Borrow { kind, inner } => Ty::Borrow {
                kind: *kind,
                inner: Box::new(self.resolve_ty(inner)),
            },
            Ty::Tensor(inner) => Ty::Tensor(Box::new(self.resolve_ty(inner))),
            Ty::Array { elem, len } => Ty::Array {
                elem: Box::new(self.resolve_ty(elem)),
                len: *len,
            },
            Ty::Tuple(elems) => Ty::Tuple(elems.iter().map(|e| self.resolve_ty(e)).collect()),
            Ty::Named { sym, name, args } => Ty::Named {
                sym: *sym,
                name: name.clone(),
                args: args.iter().map(|a| self.resolve_ty(a)).collect(),
            },
            Ty::Fn { params, ret } => Ty::Fn {
                params: params.iter().map(|p| self.resolve_ty(p)).collect(),
                ret: Box::new(self.resolve_ty(ret)),
            },
            other => other.clone(),
        }
    }

    fn default_int_if_infer(&self, ty: Ty) -> Ty {
        match self.resolve_ty(&ty) {
            Ty::Infer(_) => Ty::Int(IntTy::I64),
            other => other,
        }
    }

    fn record_expr_ty(&mut self, span: Span, ty: Ty) {
        self.expr_types
            .insert((span.source.0, span.start, span.end), ty);
    }

    fn collect_module_defs(&mut self, mid: ModuleId) {
        let items = self.resolved.module(mid).program.items.clone();
        for item in &items {
            match &item.kind {
                TopItemKind::Alias(a) => {
                    if let Some(sym) = self.resolved.lookup_ref(a.name.span) {
                        let gs: Vec<String> = a.generics.iter().map(|g| g.name.name.clone()).collect();
                        let target = self.lower_type_expr(&a.target, &gs);
                        self.aliases.insert(sym, (gs, target));
                    }
                }
                TopItemKind::Const(c) => {
                    if let Some(sym) = self.resolved.lookup_ref(c.name.span) {
                        let ty = self.lower_type_expr(&c.ty, &[]);
                        self.symbol_types.insert(sym, ty);
                    }
                }
                TopItemKind::Op(op) => {
                    if let Some(sym) = self.resolved.lookup_ref(op.sig.name.span) {
                        let sig = self.lower_op_sig(sym, &op.sig, false);
                        self.fn_sigs.insert(sym, sig);
                    }
                }
                TopItemKind::Extern(ext) => {
                    for member in &ext.members {
                        if let ExternMember::Op(sig) = member {
                            if let Some(sym) = self.resolved.lookup_ref(sig.name.span) {
                                let fsig = self.lower_op_sig(sym, sig, true);
                                self.fn_sigs.insert(sym, fsig);
                            }
                        }
                    }
                }
                TopItemKind::Shape(s) => {
                    if let Some(sym) = self.resolved.lookup_ref(s.name.span) {
                        let gs: Vec<String> = s.generics.iter().map(|g| g.name.name.clone()).collect();
                        let fields = s
                            .fields
                            .iter()
                            .map(|f| (f.name.name.clone(), self.lower_type_expr(&f.ty, &gs), f.default.is_some()))
                            .collect();
                        self.struct_defs.insert(
                            sym,
                            StructDef {
                                sym,
                                name: s.name.name.clone(),
                                generics: gs,
                                fields,
                                methods: BTreeMap::new(),
                            },
                        );
                    }
                }
                TopItemKind::Entity(e) => {
                    if let Some(sym) = self.resolved.lookup_ref(e.name.span) {
                        let gs: Vec<String> = e.generics.iter().map(|g| g.name.name.clone()).collect();
                        let mut fields = Vec::new();
                        let mut methods = BTreeMap::new();
                        let saved_self = self.current_self.replace(Ty::Named {
                            sym,
                            name: e.name.name.clone(),
                            args: gs.iter().map(|g| Ty::GenericParam(g.clone())).collect(),
                        });
                        for m in &e.members {
                            match m {
                                EntityMember::Field(f) => {
                                    fields.push((
                                        f.name.name.clone(),
                                        self.lower_type_expr(&f.ty, &gs),
                                        f.default.is_some(),
                                    ));
                                }
                                EntityMember::Method { op, .. } => {
                                    let sig = self.lower_op_sig(sym, &op.sig, false);
                                    methods.insert(op.sig.name.name.clone(), sig);
                                }
                            }
                        }
                        self.current_self = saved_self;
                        self.struct_defs.insert(
                            sym,
                            StructDef {
                                sym,
                                name: e.name.name.clone(),
                                generics: gs,
                                fields,
                                methods,
                            },
                        );
                    }
                }
                TopItemKind::Choice(c) => {
                    if let Some(sym) = self.resolved.lookup_ref(c.name.span) {
                        let gs: Vec<String> = c.generics.iter().map(|g| g.name.name.clone()).collect();
                        let variants = c
                            .variants
                            .iter()
                            .map(|v| {
                                let fs = v
                                    .fields
                                    .iter()
                                    .map(|f| (f.name.as_ref().map(|n| n.name.clone()), self.lower_type_expr(&f.ty, &gs)))
                                    .collect();
                                (v.name.name.clone(), fs)
                            })
                            .collect();
                        self.choice_defs.insert(
                            sym,
                            ChoiceDef {
                                sym,
                                name: c.name.name.clone(),
                                generics: gs,
                                variants,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }

    fn lower_op_sig(&mut self, sym: SymbolId, sig: &OpSig, is_extern: bool) -> FnSig {
        let gs: Vec<String> = sig.generics.iter().map(|g| g.name.name.clone()).collect();
        let params = sig
            .params
            .iter()
            .map(|p| {
                let ty = if p.name.name == "self" && p.ty.is_none() {
                    let base = self.current_self.clone().unwrap_or(Ty::Unknown);
                    match p.mode {
                        ParamMode::Ref => Ty::Borrow { kind: BorrowKind::Ref, inner: Box::new(base) },
                        ParamMode::Mut => Ty::Borrow { kind: BorrowKind::Mut, inner: Box::new(base) },
                        ParamMode::Own => Ty::Borrow { kind: BorrowKind::Own, inner: Box::new(base) },
                        ParamMode::Lease => Ty::Borrow { kind: BorrowKind::Lease, inner: Box::new(base) },
                        ParamMode::Default => base,
                    }
                } else if let Some(t) = &p.ty {
                    let base = self.lower_type_expr(t, &gs);
                    match p.mode {
                        ParamMode::Ref => Ty::Borrow { kind: BorrowKind::Ref, inner: Box::new(base) },
                        ParamMode::Mut => Ty::Borrow { kind: BorrowKind::Mut, inner: Box::new(base) },
                        ParamMode::Own => Ty::Borrow { kind: BorrowKind::Own, inner: Box::new(base) },
                        ParamMode::Lease => Ty::Borrow { kind: BorrowKind::Lease, inner: Box::new(base) },
                        ParamMode::Default => base,
                    }
                } else {
                    Ty::Unknown
                };
                (p.name.name.clone(), ty, p.default.is_some())
            })
            .collect();
        let ret = sig
            .ret
            .as_ref()
            .map(|t| self.lower_type_expr(t, &gs))
            .unwrap_or(Ty::Unit);
        let effects = sig.effects.iter().map(|p| p.joined()).collect();
        FnSig {
            sym,
            name: sig.name.name.clone(),
            generics: gs,
            params,
            ret,
            effects,
            mode: sig.mode,
            is_extern,
        }
    }

    fn lower_type_expr(&mut self, te: &TypeExpr, active_generics: &[String]) -> Ty {
        match &te.kind {
            TypeExprKind::Named { path, args } => {
                if path.segments.len() == 1 {
                    let name = &path.segments[0].name;
                    if name == "Self" {
                        return self.current_self.clone().unwrap_or(Ty::Unknown);
                    }
                    if active_generics.contains(name) {
                        return Ty::GenericParam(name.clone());
                    }
                    if let Some(i) = IntTy::from_name(name) {
                        return Ty::Int(i);
                    }
                    if let Some(f) = FloatTy::from_name(name) {
                        return Ty::Float(f);
                    }
                    match name.as_str() {
                        "bool" => return Ty::Bool,
                        "char" => return Ty::Char,
                        "text" => return Ty::Text,
                        "unit" => return Ty::Unit,
                        _ => {}
                    }
                }
                if let Some(sym) = self.resolved.lookup_ref(path.span) {
                    let info = self.resolved.symbol(sym);
                    if info.kind == SymbolKind::GenericParam {
                        return Ty::GenericParam(info.name.clone());
                    }
                    if let Some((params, target)) = self.aliases.get(&sym).cloned() {
                        let lowered_args: Vec<Ty> =
                            args.iter().map(|a| self.lower_type_expr(a, active_generics)).collect();
                        if !params.is_empty() && lowered_args.len() != params.len() {
                            self.diagnostics.push(Diagnostic::error(
                                "E0405",
                                te.span,
                                format!(
                                    "alias '{}' expects {} generic argument(s), found {}",
                                    info.name,
                                    params.len(),
                                    lowered_args.len()
                                ),
                            ));
                        }
                        let map: BTreeMap<String, Ty> = params.into_iter().zip(lowered_args).collect();
                        return substitute_generics(&target, &map);
                    }
                    let lowered_args: Vec<Ty> =
                        args.iter().map(|a| self.lower_type_expr(a, active_generics)).collect();
                    let expected_arity = self
                        .struct_defs
                        .get(&sym)
                        .map(|s| s.generics.len())
                        .or_else(|| self.choice_defs.get(&sym).map(|c| c.generics.len()))
                        .unwrap_or(lowered_args.len());
                    if lowered_args.len() != expected_arity {
                        self.diagnostics.push(Diagnostic::error(
                            "E0405",
                            te.span,
                            format!(
                                "type '{}' expects {} generic argument(s), found {}",
                                info.name,
                                expected_arity,
                                lowered_args.len()
                            ),
                        ));
                    } else if !lowered_args.is_empty()
                        && lowered_args.iter().all(|a| !matches!(a, Ty::GenericParam(_)))
                    {
                        self.specializations.insert(Specialization {
                            target_name: info.name.clone(),
                            type_args: lowered_args.iter().map(Ty::display).collect(),
                        });
                    }
                    Ty::Named {
                        sym,
                        name: info.name.clone(),
                        args: lowered_args,
                    }
                } else {
                    Ty::Unknown
                }
            }
            TypeExprKind::Borrow { kind, inner } => Ty::Borrow {
                kind: *kind,
                inner: Box::new(self.lower_type_expr(inner, active_generics)),
            },
            TypeExprKind::Tensor(inner) => {
                Ty::Tensor(Box::new(self.lower_type_expr(inner, active_generics)))
            }
            TypeExprKind::Optional(inner) => {
                Ty::Optional(Box::new(self.lower_type_expr(inner, active_generics)))
            }
            TypeExprKind::Result { ok, err } => Ty::Result {
                ok: Box::new(self.lower_type_expr(ok, active_generics)),
                err: Box::new(self.lower_type_expr(err, active_generics)),
            },
            TypeExprKind::Tuple(elems) => {
                if elems.is_empty() {
                    Ty::Unit
                } else {
                    Ty::Tuple(
                        elems
                            .iter()
                            .map(|e| self.lower_type_expr(e, active_generics))
                            .collect(),
                    )
                }
            }
            TypeExprKind::Array { elem, len } => {
                let parsed_len = len.as_ref().and_then(|e| match &e.kind {
                    ExprKind::Int { raw, .. } => raw.parse::<usize>().ok(),
                    _ => None,
                });
                Ty::Array {
                    elem: Box::new(self.lower_type_expr(elem, active_generics)),
                    len: parsed_len,
                }
            }
            TypeExprKind::Fn { params, ret } => Ty::Fn {
                params: params
                    .iter()
                    .map(|p| self.lower_type_expr(p, active_generics))
                    .collect(),
                ret: Box::new(self.lower_type_expr(ret, active_generics)),
            },
        }
    }

    fn check_module_bodies(&mut self, mid: ModuleId) {
        let items = self.resolved.module(mid).program.items.clone();
        for item in &items {
            match &item.kind {
                TopItemKind::Const(c) => {
                    let expected = self.lower_type_expr(&c.ty, &[]);
                    let actual = self.check_expr(&c.value, Some(&expected), &[]);
                    self.expect_assignable(&expected, &actual, c.value.span, "constant initializer");
                }
                TopItemKind::Op(op) => {
                    if let Some(sym) = self.resolved.lookup_ref(op.sig.name.span) {
                        if let Some(sig) = self.fn_sigs.get(&sym).cloned() {
                            self.check_op_body(op, &sig, None);
                        }
                    }
                }
                TopItemKind::Entity(e) => {
                    if let Some(sym) = self.resolved.lookup_ref(e.name.span) {
                        let gs: Vec<String> = e.generics.iter().map(|g| g.name.name.clone()).collect();
                        let self_ty = Ty::Named {
                            sym,
                            name: e.name.name.clone(),
                            args: gs.iter().map(|g| Ty::GenericParam(g.clone())).collect(),
                        };
                        for m in &e.members {
                            match m {
                                EntityMember::Field(f) => {
                                    if let Some(def) = &f.default {
                                        let expected = self.lower_type_expr(&f.ty, &gs);
                                        let actual = self.check_expr(def, Some(&expected), &gs);
                                        self.expect_assignable(&expected, &actual, def.span, "field default");
                                    }
                                }
                                EntityMember::Method { op, .. } => {
                                    if let Some(sd) = self.struct_defs.get(&sym).cloned() {
                                        if let Some(sig) = sd.methods.get(&op.sig.name.name).cloned() {
                                            self.check_op_body(op, &sig, Some(self_ty.clone()));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                TopItemKind::Grant(g) => {
                    let gs: Vec<String> = g.generics.iter().map(|gp| gp.name.name.clone()).collect();
                    let target_ty = self.lower_type_expr(&g.target, &gs);
                    for m in &g.methods {
                        let saved_self = self.current_self.replace(target_ty.clone());
                        let sig = self.lower_op_sig(SymbolId(0), &m.sig, false);
                        self.check_op_body(m, &sig, Some(target_ty.clone()));
                        self.current_self = saved_self;
                    }
                }
                _ => {}
            }
        }
    }

    fn check_op_body(&mut self, op: &OpDecl, sig: &FnSig, self_ty: Option<Ty>) {
        let saved_ret = std::mem::replace(&mut self.current_ret, sig.ret.clone());
        let saved_mode = std::mem::replace(&mut self.current_mode, sig.mode);
        let saved_self = std::mem::replace(&mut self.current_self, self_ty);

        for (param, (_, pty, _)) in op.sig.params.iter().zip(sig.params.iter()) {
            if let Some(pid) = self.resolved.lookup_ref(param.name.span) {
                self.symbol_types.insert(pid, pty.clone());
            }
            if let Some(def) = &param.default {
                let actual = self.check_expr(def, Some(pty), &sig.generics);
                self.expect_assignable(pty, &actual, def.span, "default parameter value");
            }
        }

        self.check_block(&op.body, &sig.generics);

        self.current_ret = saved_ret;
        self.current_mode = saved_mode;
        self.current_self = saved_self;
    }

    fn check_block(&mut self, block: &Block, active_generics: &[String]) {
        for stmt in &block.stmts {
            self.check_stmt(stmt, active_generics);
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt, gs: &[String]) {
        match &stmt.kind {
            StmtKind::Bind { pattern, ty, value } => {
                let ann = ty.as_ref().map(|t| self.lower_type_expr(t, gs));
                let val_ty = self.check_expr(value, ann.as_ref(), gs);
                let final_ty = if let Some(ref expected) = ann {
                    self.expect_assignable(expected, &val_ty, value.span, "binding initializer");
                    expected.clone()
                } else {
                    self.default_int_if_infer(val_ty)
                };
                self.bind_pattern_type(pattern, &final_ty);
            }
            StmtKind::Var { name, ty, value } => {
                let ann = ty.as_ref().map(|t| self.lower_type_expr(t, gs));
                let val_ty = self.check_expr(value, ann.as_ref(), gs);
                let final_ty = if let Some(ref expected) = ann {
                    self.expect_assignable(expected, &val_ty, value.span, "mutable variable initializer");
                    expected.clone()
                } else {
                    self.default_int_if_infer(val_ty)
                };
                if let Some(sym) = self.resolved.lookup_ref(name.span) {
                    self.symbol_types.insert(sym, final_ty);
                }
            }
            StmtKind::Assign { target, op, value } => {
                self.check_mutability(target);
                let lhs_ty = self.check_expr(target, None, gs);
                let rhs_ty = self.check_expr(value, Some(&lhs_ty), gs);
                if *op == AssignOp::Eq {
                    self.expect_assignable(&lhs_ty, &rhs_ty, value.span, "assignment");
                } else if !matches!(lhs_ty, Ty::Unknown) && !matches!(rhs_ty, Ty::Unknown) {
                    if !lhs_ty.is_numeric() || !self.types_equal(&lhs_ty, &rhs_ty) {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0402",
                                value.span,
                                format!(
                                    "compound assignment {:?} requires matching numeric types, found '{}' and '{}'",
                                    op,
                                    lhs_ty.display(),
                                    rhs_ty.display()
                                ),
                            )
                            .with_suggestion("convert the right-hand side explicitly using 'as'"),
                        );
                    }
                }
            }
            StmtKind::When { branches, else_block } => {
                for (cond, blk) in branches {
                    let cty = self.check_expr(cond, Some(&Ty::Bool), gs);
                    if !matches!(cty, Ty::Bool | Ty::Unknown) {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0403",
                                cond.span,
                                format!("'when' condition must be 'bool', found '{}'", cty.display()),
                            )
                            .with_suggestion("use an explicit comparison or boolean expression"),
                        );
                    }
                    self.check_block(blk, gs);
                }
                if let Some(eb) = else_block {
                    self.check_block(eb, gs);
                }
            }
            StmtKind::Match { subject, arms } => {
                let subj_ty = self.check_expr(subject, None, gs);
                for arm in arms {
                    self.bind_pattern_type(&arm.pattern, &subj_ty);
                    if let Some(g) = &arm.guard {
                        let gty = self.check_expr(g, Some(&Ty::Bool), gs);
                        if !matches!(gty, Ty::Bool | Ty::Unknown) {
                            self.diagnostics.push(Diagnostic::error(
                                "E0403",
                                g.span,
                                format!("match guard must be 'bool', found '{}'", gty.display()),
                            ));
                        }
                    }
                    match &arm.body {
                        CaseBody::Block(b) => self.check_block(b, gs),
                        CaseBody::Expr(e) => {
                            self.check_expr(e, None, gs);
                        }
                    }
                }
                self.check_match_exhaustiveness(&subj_ty, arms, stmt.span);
            }
            StmtKind::Loop(kind, body) => {
                match kind {
                    LoopKind::Forever => {}
                    LoopKind::While(cond) => {
                        let cty = self.check_expr(cond, Some(&Ty::Bool), gs);
                        if !matches!(cty, Ty::Bool | Ty::Unknown) {
                            self.diagnostics.push(Diagnostic::error(
                                "E0403",
                                cond.span,
                                format!("'loop while' condition must be 'bool', found '{}'", cty.display()),
                            ));
                        }
                    }
                    LoopKind::ForIn { item, iter } => {
                        let iter_ty = self.check_expr(iter, None, gs);
                        let elem_ty = match iter_ty {
                            Ty::Array { elem, .. } => *elem,
                            Ty::Tuple(ref ts) if ts.len() == 2 => ts[0].clone(),
                            other => other,
                        };
                        if let Some(sym) = self.resolved.lookup_ref(item.span) {
                            self.symbol_types.insert(sym, elem_ty);
                        }
                    }
                }
                self.check_block(body, gs);
            }
            StmtKind::Arena { size, body, .. } => {
                if let Some(sz) = size {
                    let sty = self.check_expr(sz, Some(&Ty::Int(IntTy::Usize)), gs);
                    if !matches!(sty, Ty::Unknown) && !sty.is_int() {
                        self.diagnostics.push(Diagnostic::error(
                            "E0402",
                            sz.span,
                            format!("arena size must be an integer, found '{}'", sty.display()),
                        ));
                    }
                }
                self.check_block(body, gs);
            }
            StmtKind::Lease { name, value, body } => {
                let vty = self.check_expr(value, None, gs);
                if let Some(sym) = self.resolved.lookup_ref(name.span) {
                    self.symbol_types.insert(sym, vty);
                }
                self.check_block(body, gs);
            }
            StmtKind::Give(expr) => {
                let ret = self.current_ret.clone();
                match expr {
                    Some(e) => {
                        let expected = match &ret {
                            Ty::Result { ok, .. } => ok.as_ref().clone(),
                            other => other.clone(),
                        };
                        let aty = self.check_expr(e, Some(&expected), gs);
                        self.expect_assignable(&expected, &aty, e.span, "return value ('give')");
                    }
                    None => {
                        if !matches!(ret, Ty::Unit | Ty::Unknown) {
                            self.diagnostics.push(Diagnostic::error(
                                "E0402",
                                stmt.span,
                                format!("missing return value; expected '{}'", ret.display()),
                            ));
                        }
                    }
                }
            }
            StmtKind::Fail(expr) => {
                let ret = self.current_ret.clone();
                let aty = self.check_expr(expr, None, gs);
                match ret {
                    Ty::Result { err, .. } => {
                        self.expect_assignable(&err, &aty, expr.span, "'fail' error value");
                    }
                    Ty::Unknown => {}
                    other => {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0409",
                                stmt.span,
                                format!(
                                    "cannot use 'fail' inside an operation returning '{}'",
                                    other.display()
                                ),
                            )
                            .with_suggestion("change the return type to a result type 'Ok!Err'"),
                        );
                    }
                }
            }
            StmtKind::Drop(e) | StmtKind::Expr(e) => {
                self.check_expr(e, None, gs);
            }
            StmtKind::Stop | StmtKind::Skip => {}
        }
    }

    fn check_mutability(&mut self, target: &Expr) {
        match &target.kind {
            ExprKind::Ident(name) => {
                if let Some(sym) = self.resolved.lookup_ref(target.span) {
                    let info = self.resolved.symbol(sym);
                    if !info.is_mutable && matches!(info.kind, SymbolKind::Local | SymbolKind::Param | SymbolKind::Const) {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0407",
                                target.span,
                                format!("cannot assign to immutable binding '{}'", name),
                            )
                            .with_root_cause("bindings created with 'bind' or default parameters are immutable")
                            .with_suggestion(format!("declare '{}' with 'var' or mark the parameter 'mut'", name)),
                        );
                    }
                }
            }
            ExprKind::Field { target: base, .. } | ExprKind::Index { target: base, .. } => {
                self.check_mutability(base);
            }
            _ => {}
        }
    }

    fn bind_pattern_type(&mut self, pat: &Pattern, ty: &Ty) {
        match &pat.kind {
            PatternKind::Path(path) if path.segments.len() == 1 => {
                if let Some(sym) = self.resolved.lookup_ref(path.segments[0].span) {
                    self.symbol_types.insert(sym, ty.clone());
                }
            }
            PatternKind::Tuple(ps) => {
                if let Ty::Tuple(ts) = ty {
                    for (p, t) in ps.iter().zip(ts.iter()) {
                        self.bind_pattern_type(p, t);
                    }
                }
            }
            PatternKind::Call { path, fields } => {
                if let Some(vsym) = self.resolved.lookup_ref(path.span) {
                    let info = self.resolved.symbol(vsym);
                    if let Some(parent) = info.parent {
                        if let Some(cd) = self.choice_defs.get(&parent).cloned() {
                            let short = info.name.split('.').last().unwrap_or(&info.name);
                            if let Some((_, vfields)) = cd.variants.iter().find(|(n, _)| n == short) {
                                for (p, (_, fty)) in fields.iter().zip(vfields.iter()) {
                                    self.bind_pattern_type(p, fty);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn check_match_exhaustiveness(&mut self, subj_ty: &Ty, arms: &[CaseArm], span: Span) {
        let has_wildcard = arms.iter().any(|arm| {
            arm.guard.is_none()
                && matches!(
                    arm.pattern.kind,
                    PatternKind::Wildcard | PatternKind::Path(_)
                )
                && match &arm.pattern.kind {
                    PatternKind::Wildcard => true,
                    PatternKind::Path(p) => {
                        if let Some(sym) = self.resolved.lookup_ref(p.span) {
                            self.resolved.symbol(sym).kind == SymbolKind::Local
                        } else {
                            false
                        }
                    }
                    _ => false,
                }
        });
        if has_wildcard {
            return;
        }

        match subj_ty {
            Ty::Bool => {
                let mut seen_true = false;
                let mut seen_false = false;
                for arm in arms {
                    if arm.guard.is_some() {
                        continue;
                    }
                    match arm.pattern.kind {
                        PatternKind::Bool(true) => seen_true = true,
                        PatternKind::Bool(false) => seen_false = true,
                        _ => {}
                    }
                }
                if !seen_true || !seen_false {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0408",
                            span,
                            "non-exhaustive match on 'bool'",
                        )
                        .with_suggestion("cover both 'true' and 'false' or add a 'case _' arm"),
                    );
                }
            }
            Ty::Named { sym, .. } => {
                if let Some(cd) = self.choice_defs.get(sym).cloned() {
                    let mut covered = BTreeSet::new();
                    for arm in arms {
                        if arm.guard.is_some() {
                            continue;
                        }
                        let path_opt = match &arm.pattern.kind {
                            PatternKind::Path(p) | PatternKind::Call { path: p, .. } => Some(p),
                            _ => None,
                        };
                        if let Some(p) = path_opt {
                            if let Some(vsym) = self.resolved.lookup_ref(p.span) {
                                let name = self.resolved.symbol(vsym).name.clone();
                                let short = name.split('.').last().unwrap_or(&name);
                                covered.insert(short.to_string());
                            }
                        }
                    }
                    let missing: Vec<String> = cd
                        .variants
                        .iter()
                        .map(|(n, _)| n.clone())
                        .filter(|n| !covered.contains(n))
                        .collect();
                    if !missing.is_empty() {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0408",
                                span,
                                format!(
                                    "non-exhaustive match on choice '{}': missing variant(s) {}",
                                    cd.name,
                                    missing.join(", ")
                                ),
                            )
                            .with_suggestion("add arms for the missing variants or a 'case _' fallback"),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    fn check_expr(&mut self, expr: &Expr, expected: Option<&Ty>, gs: &[String]) -> Ty {
        let ty = match &expr.kind {
            ExprKind::Int { suffix, .. } => {
                if let Some(s) = suffix {
                    IntTy::from_name(s).map(Ty::Int).unwrap_or(Ty::Unknown)
                } else if let Some(exp) = expected {
                    match self.resolve_ty(exp) {
                        Ty::Int(i) => Ty::Int(i),
                        _ => self.fresh_infer(),
                    }
                } else {
                    Ty::Int(IntTy::I64)
                }
            }
            ExprKind::Float { suffix, .. } => {
                if let Some(s) = suffix {
                    FloatTy::from_name(s).map(Ty::Float).unwrap_or(Ty::Unknown)
                } else if let Some(exp) = expected {
                    match self.resolve_ty(exp) {
                        Ty::Float(f) => Ty::Float(f),
                        _ => Ty::Float(FloatTy::F64),
                    }
                } else {
                    Ty::Float(FloatTy::F64)
                }
            }
            ExprKind::Bool(_) => Ty::Bool,
            ExprKind::Char(_) => Ty::Char,
            ExprKind::Text(_) | ExprKind::Interpolated(_) => {
                if let ExprKind::Interpolated(parts) = &expr.kind {
                    for p in parts {
                        if let TextPart::Expr(e) = p {
                            self.check_expr(e, None, gs);
                        }
                    }
                }
                Ty::Text
            }
            ExprKind::None => match expected {
                Some(Ty::Optional(inner)) => Ty::Optional(inner.clone()),
                _ => Ty::Optional(Box::new(self.fresh_infer())),
            },
            ExprKind::SelfVal => self.current_self.clone().unwrap_or(Ty::Unknown),
            ExprKind::Ident(_) => {
                if let Some(sym) = self.resolved.lookup_ref(expr.span) {
                    if let Some(t) = self.symbol_types.get(&sym).cloned() {
                        t
                    } else if let Some(sig) = self.fn_sigs.get(&sym) {
                        Ty::Fn {
                            params: sig.params.iter().map(|(_, t, _)| t.clone()).collect(),
                            ret: Box::new(sig.ret.clone()),
                        }
                    } else if let Some(sd) = self.struct_defs.get(&sym) {
                        Ty::Named { sym, name: sd.name.clone(), args: Vec::new() }
                    } else if let Some(cd) = self.choice_defs.get(&sym) {
                        Ty::Named { sym, name: cd.name.clone(), args: Vec::new() }
                    } else if let Some(parent) = self.resolved.symbol(sym).parent {
                        if let Some(cd) = self.choice_defs.get(&parent) {
                            Ty::Named { sym: parent, name: cd.name.clone(), args: Vec::new() }
                        } else {
                            Ty::Unknown
                        }
                    } else {
                        Ty::Unknown
                    }
                } else {
                    Ty::Unknown
                }
            }
            ExprKind::Tuple(es) => {
                if es.is_empty() {
                    Ty::Unit
                } else {
                    Ty::Tuple(es.iter().map(|e| self.check_expr(e, None, gs)).collect())
                }
            }
            ExprKind::Array(es) => {
                if es.is_empty() {
                    Ty::Array { elem: Box::new(self.fresh_infer()), len: Some(0) }
                } else {
                    let elem_exp = match expected {
                        Some(Ty::Array { elem, .. }) => Some(elem.as_ref()),
                        _ => None,
                    };
                    let first = self.check_expr(&es[0], elem_exp, gs);
                    for e in es.iter().skip(1) {
                        let t = self.check_expr(e, Some(&first), gs);
                        self.expect_assignable(&first, &t, e.span, "array element");
                    }
                    Ty::Array {
                        elem: Box::new(self.default_int_if_infer(first)),
                        len: Some(es.len()),
                    }
                }
            }
            ExprKind::Unary { op, expr: inner } => {
                let it = self.check_expr(inner, None, gs);
                match op {
                    UnaryOp::Not => {
                        if !matches!(it, Ty::Bool | Ty::Unknown) {
                            self.diagnostics.push(Diagnostic::error(
                                "E0402",
                                inner.span,
                                format!("logical '!' requires 'bool', found '{}'", it.display()),
                            ));
                        }
                        Ty::Bool
                    }
                    UnaryOp::Neg => {
                        if !matches!(it, Ty::Unknown | Ty::Infer(_)) && !it.is_numeric() {
                            self.diagnostics.push(Diagnostic::error(
                                "E0402",
                                inner.span,
                                format!("unary '-' requires numeric type, found '{}'", it.display()),
                            ));
                        }
                        it
                    }
                    UnaryOp::BitNot => {
                        if !matches!(it, Ty::Unknown | Ty::Infer(_)) && !it.is_int() {
                            self.diagnostics.push(Diagnostic::error(
                                "E0402",
                                inner.span,
                                format!("bitwise '~' requires integer type, found '{}'", it.display()),
                            ));
                        }
                        it
                    }
                    UnaryOp::Ref => Ty::Borrow { kind: BorrowKind::Ref, inner: Box::new(it) },
                    UnaryOp::MutRef => Ty::Borrow { kind: BorrowKind::Mut, inner: Box::new(it) },
                    UnaryOp::Own => Ty::Borrow { kind: BorrowKind::Own, inner: Box::new(it) },
                    UnaryOp::Move => it,
                    UnaryOp::Await => it,
                    UnaryOp::Spawn => it,
                }
            }
            ExprKind::Binary { op, left, right } => {
                let lt = self.check_expr(left, None, gs);
                let rt = self.check_expr(right, Some(&lt), gs);
                match op {
                    BinaryOp::And | BinaryOp::Or => {
                        for (t, s) in [(&lt, left.span), (&rt, right.span)] {
                            if !matches!(t, Ty::Bool | Ty::Unknown) {
                                self.diagnostics.push(Diagnostic::error(
                                    "E0402",
                                    s,
                                    format!("logical {:?} requires 'bool', found '{}'", op, t.display()),
                                ));
                            }
                        }
                        Ty::Bool
                    }
                    BinaryOp::Eq | BinaryOp::NotEq | BinaryOp::Lt | BinaryOp::LtEq | BinaryOp::Gt | BinaryOp::GtEq => {
                        if !self.types_compatible(&lt, &rt) {
                            self.diagnostics.push(Diagnostic::error(
                                "E0402",
                                expr.span,
                                format!(
                                    "cannot compare incompatible types '{}' and '{}'",
                                    lt.display(),
                                    rt.display()
                                ),
                            ));
                        }
                        Ty::Bool
                    }
                    BinaryOp::Range | BinaryOp::RangeInclusive => {
                        Ty::Tuple(vec![self.default_int_if_infer(lt), self.default_int_if_infer(rt)])
                    }
                    BinaryOp::Add if matches!(lt, Ty::Text) && matches!(rt, Ty::Text) => Ty::Text,
                    _ => {
                        if !self.types_compatible(&lt, &rt) {
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0402",
                                    expr.span,
                                    format!(
                                        "mismatched operand types '{}' and '{}' for {:?}",
                                        lt.display(),
                                        rt.display(),
                                        op
                                    ),
                                )
                                .with_root_cause("CXW forbids implicit numeric or type conversions")
                                .with_suggestion("explicitly convert one operand with 'as'"),
                            );
                            Ty::Unknown
                        } else {
                            self.default_int_if_infer(lt)
                        }
                    }
                }
            }
            ExprKind::Cast { expr: inner, ty } => {
                let src = self.check_expr(inner, None, gs);
                let dst = self.lower_type_expr(ty, gs);
                if !is_valid_cast(&src, &dst) {
                    self.diagnostics.push(Diagnostic::error(
                        "E0406",
                        expr.span,
                        format!("invalid cast from '{}' to '{}'", src.display(), dst.display()),
                    ));
                }
                dst
            }
            ExprKind::Is { expr: inner, ty } => {
                self.check_expr(inner, None, gs);
                self.lower_type_expr(ty, gs);
                Ty::Bool
            }
            ExprKind::Call { callee, generics, args } => self.check_call(callee, generics, args, expr.span, gs),
            ExprKind::Field { target, field } => {
                if let Some(sym) = self.resolved.lookup_ref(expr.span) {
                    if let Some(sig) = self.fn_sigs.get(&sym) {
                        return Ty::Fn {
                            params: sig.params.iter().map(|(_, t, _)| t.clone()).collect(),
                            ret: Box::new(sig.ret.clone()),
                        };
                    }
                    if let Some(t) = self.symbol_types.get(&sym) {
                        return t.clone();
                    }
                    if let Some(parent) = self.resolved.symbol(sym).parent {
                        if let Some(cd) = self.choice_defs.get(&parent) {
                            return Ty::Named { sym: parent, name: cd.name.clone(), args: Vec::new() };
                        }
                    }
                }
                let base_ty = self.check_expr(target, None, gs);
                let unwrapped = unwrap_borrow(&base_ty);
                match unwrapped {
                    Ty::Named { sym, name, args } => {
                        if let Some(sd) = self.struct_defs.get(sym) {
                            let subst_map: BTreeMap<String, Ty> = sd
                                .generics
                                .iter()
                                .cloned()
                                .zip(args.iter().cloned())
                                .collect();
                            if let Some((_, fty, _)) = sd.fields.iter().find(|(n, _, _)| n == &field.name) {
                                substitute_generics(fty, &subst_map)
                            } else if let Some(msig) = sd.methods.get(&field.name) {
                                Ty::Fn {
                                    params: msig
                                        .params
                                        .iter()
                                        .map(|(_, t, _)| substitute_generics(t, &subst_map))
                                        .collect(),
                                    ret: Box::new(substitute_generics(&msig.ret, &subst_map)),
                                }
                            } else {
                                self.diagnostics.push(Diagnostic::error(
                                    "E0404",
                                    field.span,
                                    format!("no field or method '{}' on '{}'", field.name, name),
                                ));
                                Ty::Unknown
                            }
                        } else {
                            Ty::Unknown
                        }
                    }
                    _ => Ty::Unknown,
                }
            }
            ExprKind::OptionalField { target, .. } => {
                let inner = self.check_expr(target, None, gs);
                Ty::Optional(Box::new(inner))
            }
            ExprKind::Index { target, index } => {
                let t = self.check_expr(target, None, gs);
                let idx_ty = self.check_expr(index, Some(&Ty::Int(IntTy::Usize)), gs);
                if !matches!(idx_ty, Ty::Unknown | Ty::Infer(_)) && !idx_ty.is_int() {
                    self.diagnostics.push(Diagnostic::error(
                        "E0402",
                        index.span,
                        format!("array index must be an integer, found '{}'", idx_ty.display()),
                    ));
                }
                match t {
                    Ty::Array { elem, .. } | Ty::Tensor(elem) => *elem,
                    _ => Ty::Unknown,
                }
            }
            ExprKind::TryProp(inner) => {
                let it = self.check_expr(inner, None, gs);
                match it {
                    Ty::Result { ok, .. } => {
                        if !matches!(self.current_ret, Ty::Result { .. } | Ty::Unknown) {
                            self.diagnostics.push(Diagnostic::error(
                                "E0409",
                                expr.span,
                                format!("'?' propagation requires a result return type, found '{}'", self.current_ret.display()),
                            ));
                        }
                        *ok
                    }
                    Ty::Optional(ok) => {
                        if !matches!(self.current_ret, Ty::Optional(_) | Ty::Unknown) {
                            self.diagnostics.push(Diagnostic::error(
                                "E0409",
                                expr.span,
                                format!("'?' on optional requires an optional return type, found '{}'", self.current_ret.display()),
                            ));
                        }
                        *ok
                    }
                    Ty::Unknown => Ty::Unknown,
                    other => {
                        self.diagnostics.push(Diagnostic::error(
                            "E0409",
                            expr.span,
                            format!("'?' can only be applied to optional or result types, found '{}'", other.display()),
                        ));
                        Ty::Unknown
                    }
                }
            }
        };

        let resolved = self.resolve_ty(&ty);
        self.record_expr_ty(expr.span, resolved.clone());
        resolved
    }

    fn check_call(
        &mut self,
        callee: &Expr,
        generics: &[TypeExpr],
        args: &[CallArg],
        call_span: Span,
        gs: &[String],
    ) -> Ty {
        let gargs: Vec<Ty> = generics.iter().map(|t| self.lower_type_expr(t, gs)).collect();

        // Check direct resolved callee (`op`, `shape`, `entity`, `variant`, or module-qualified).
        if let Some(sym) = self.resolved.lookup_ref(callee.span) {
            let kind = self.resolved.symbol(sym).kind;
            if let Some(sig) = self.fn_sigs.get(&sym).cloned() {
                let mut subst_map = BTreeMap::new();
                if !gargs.is_empty() {
                    if gargs.len() != sig.generics.len() {
                        self.diagnostics.push(Diagnostic::error(
                            "E0405",
                            call_span,
                            format!(
                                "operation '{}' expects {} generic argument(s), found {}",
                                sig.name,
                                sig.generics.len(),
                                gargs.len()
                            ),
                        ));
                    } else {
                        for (gp, ga) in sig.generics.iter().zip(gargs.iter()) {
                            subst_map.insert(gp.clone(), ga.clone());
                        }
                        self.specializations.insert(Specialization {
                            target_name: sig.name.clone(),
                            type_args: gargs.iter().map(Ty::display).collect(),
                        });
                    }
                }
                self.check_args_against_params(&sig.name, &sig.params, args, &mut subst_map, call_span, gs, false);
                if gargs.is_empty() && !sig.generics.is_empty() && !subst_map.is_empty() {
                    let inferred_args: Vec<String> = sig
                        .generics
                        .iter()
                        .map(|g| subst_map.get(g).map(Ty::display).unwrap_or_else(|| "?".into()))
                        .collect();
                    self.specializations.insert(Specialization {
                        target_name: sig.name.clone(),
                        type_args: inferred_args,
                    });
                }
                return substitute_generics(&sig.ret, &subst_map);
            }
            if matches!(kind, SymbolKind::Shape | SymbolKind::Entity) {
                if let Some(sd) = self.struct_defs.get(&sym).cloned() {
                    let mut subst_map = BTreeMap::new();
                    if !gargs.is_empty() && gargs.len() == sd.generics.len() {
                        for (gp, ga) in sd.generics.iter().zip(gargs.iter()) {
                            subst_map.insert(gp.clone(), ga.clone());
                        }
                    }
                    self.check_args_against_params(&sd.name, &sd.fields, args, &mut subst_map, call_span, gs, false);
                    let final_args: Vec<Ty> = sd
                        .generics
                        .iter()
                        .map(|g| subst_map.get(g).cloned().unwrap_or(Ty::Unknown))
                        .collect();
                    if !sd.generics.is_empty() && final_args.iter().all(|a| !matches!(a, Ty::Unknown | Ty::GenericParam(_))) {
                        self.specializations.insert(Specialization {
                            target_name: sd.name.clone(),
                            type_args: final_args.iter().map(Ty::display).collect(),
                        });
                    }
                    return Ty::Named { sym, name: sd.name, args: final_args };
                }
            }
            if kind == SymbolKind::Variant {
                let info = self.resolved.symbol(sym).clone();
                if let Some(parent) = info.parent {
                    if let Some(cd) = self.choice_defs.get(&parent).cloned() {
                        let short = info.name.split('.').last().unwrap_or(&info.name);
                        if let Some((_, vfields)) = cd.variants.iter().find(|(n, _)| n == short) {
                            let params: Vec<(String, Ty, bool)> = vfields
                                .iter()
                                .enumerate()
                                .map(|(i, (n, t))| (n.clone().unwrap_or_else(|| format!("_{}", i)), t.clone(), false))
                                .collect();
                            let mut subst_map = BTreeMap::new();
                            self.check_args_against_params(&info.name, &params, args, &mut subst_map, call_span, gs, false);
                            return Ty::Named { sym: parent, name: cd.name, args: Vec::new() };
                        }
                    }
                }
            }
        }

        // Method call on shape/entity: `receiver.method(...)`
        if let ExprKind::Field { target, field } = &callee.kind {
            let recv_ty = self.check_expr(target, None, gs);
            if let Ty::Named { sym, .. } = unwrap_borrow(&recv_ty) {
                if let Some(sd) = self.struct_defs.get(sym).cloned() {
                    if let Some(msig) = sd.methods.get(&field.name).cloned() {
                        let mut subst_map = BTreeMap::new();
                        let skip_self = msig.params.first().is_some_and(|(n, _, _)| n == "self");
                        self.check_args_against_params(&msig.name, &msig.params, args, &mut subst_map, call_span, gs, skip_self);
                        return substitute_generics(&msig.ret, &subst_map);
                    }
                }
            }
        }

        // Fallback: evaluate args for nested errors.
        for a in args {
            self.check_expr(&a.value, None, gs);
        }
        Ty::Unknown
    }

    #[allow(clippy::too_many_arguments)]
    fn check_args_against_params(
        &mut self,
        callee_name: &str,
        params: &[(String, Ty, bool)],
        args: &[CallArg],
        subst_map: &mut BTreeMap<String, Ty>,
        call_span: Span,
        gs: &[String],
        skip_self: bool,
    ) {
        let effective = if skip_self && !params.is_empty() {
            &params[1..]
        } else {
            params
        };
        let min_required = effective.iter().filter(|(_, _, has_def)| !*has_def).count();
        if args.len() > effective.len() {
            self.diagnostics.push(Diagnostic::error(
                "E0401",
                call_span,
                format!(
                    "'{}' expects at most {} argument(s), found {}",
                    callee_name,
                    effective.len(),
                    args.len()
                ),
            ));
        }

        let mut filled = vec![false; effective.len()];
        for (idx, arg) in args.iter().enumerate() {
            let p_idx = if let Some(ref aname) = arg.name {
                match effective.iter().position(|(n, _, _)| n == &aname.name) {
                    Some(pos) => pos,
                    None => {
                        self.diagnostics.push(Diagnostic::error(
                            "E0404",
                            aname.span,
                            format!("unknown argument '{}' for '{}'", aname.name, callee_name),
                        ));
                        self.check_expr(&arg.value, None, gs);
                        continue;
                    }
                }
            } else {
                idx
            };
            if p_idx >= effective.len() {
                self.check_expr(&arg.value, None, gs);
                continue;
            }
            filled[p_idx] = true;
            let expected_raw = &effective[p_idx].1;
            let expected = substitute_generics(expected_raw, subst_map);
            let actual = self.check_expr(&arg.value, Some(&expected), gs);

            if let Ty::GenericParam(gp) = expected_raw {
                let concrete = self.default_int_if_infer(actual.clone());
                if let Some(prev) = subst_map.get(gp).cloned() {
                    self.expect_assignable(&prev, &concrete, arg.value.span, &format!("argument to '{}'", callee_name));
                } else {
                    subst_map.insert(gp.clone(), concrete);
                }
            } else {
                self.expect_assignable(&expected, &actual, arg.value.span, &format!("argument to '{}'", callee_name));
            }
        }

        if args.len() < min_required {
            let missing: Vec<&str> = effective
                .iter()
                .enumerate()
                .filter(|(i, (_, _, has_def))| !*has_def && !filled[*i])
                .map(|(_, (n, _, _))| n.as_str())
                .collect();
            if !missing.is_empty() {
                self.diagnostics.push(Diagnostic::error(
                    "E0401",
                    call_span,
                    format!(
                        "'{}' missing required argument(s): {}",
                        callee_name,
                        missing.join(", ")
                    ),
                ));
            }
        }
    }

    fn types_equal(&self, a: &Ty, b: &Ty) -> bool {
        let ra = self.resolve_ty(a);
        let rb = self.resolve_ty(b);
        if ra == rb {
            return true;
        }
        match (&ra, &rb) {
            (Ty::Unknown, _) | (_, Ty::Unknown) | (Ty::Never, _) | (_, Ty::Never) => true,
            (Ty::Borrow { inner: i1, .. }, _) => self.types_equal(i1, &rb),
            (_, Ty::Borrow { inner: i2, .. }) => self.types_equal(&ra, i2),
            (Ty::Infer(_), _) | (_, Ty::Infer(_)) => true,
            _ => false,
        }
    }

    fn types_compatible(&mut self, a: &Ty, b: &Ty) -> bool {
        let ra = self.resolve_ty(a);
        let rb = self.resolve_ty(b);
        match (&ra, &rb) {
            (Ty::Unknown, _) | (_, Ty::Unknown) | (Ty::Never, _) | (_, Ty::Never) => true,
            (Ty::Infer(id), other) if !matches!(other, Ty::Infer(_)) => {
                self.subst.insert(*id, other.clone());
                true
            }
            (other, Ty::Infer(id)) if !matches!(other, Ty::Infer(_)) => {
                self.subst.insert(*id, other.clone());
                true
            }
            (Ty::Infer(_), Ty::Infer(_)) => true,
            (Ty::Optional(i1), Ty::Optional(i2)) => self.types_compatible(i1, i2),
            (Ty::Result { ok: o1, err: e1 }, Ty::Result { ok: o2, err: e2 }) => {
                self.types_compatible(o1, o2) && self.types_compatible(e1, e2)
            }
            (Ty::Named { sym: s1, args: a1, .. }, Ty::Named { sym: s2, args: a2, .. }) => {
                s1 == s2
                    && a1.len() == a2.len()
                    && a1.iter().zip(a2.iter()).all(|(x, y)| self.types_compatible(x, y))
            }
            _ => ra == rb,
        }
    }

    fn expect_assignable(&mut self, expected: &Ty, actual: &Ty, span: Span, context: &str) {
        if !self.types_compatible(expected, actual) {
            self.diagnostics.push(
                Diagnostic::error(
                    "E0402",
                    span,
                    format!(
                        "type mismatch in {}: expected '{}', found '{}'",
                        context,
                        self.resolve_ty(expected).display(),
                        self.resolve_ty(actual).display()
                    ),
                )
                .with_root_cause("CXW requires exact type agreement with no unsafe implicit conversions")
                .with_suggestion(format!(
                    "convert the expression explicitly with 'as {}' if supported",
                    self.resolve_ty(expected).display()
                )),
            );
        }
    }
}

fn unwrap_borrow(ty: &Ty) -> &Ty {
    match ty {
        Ty::Borrow { inner, .. } => unwrap_borrow(inner),
        other => other,
    }
}

fn is_valid_cast(src: &Ty, dst: &Ty) -> bool {
    if matches!(src, Ty::Unknown | Ty::Infer(_)) || matches!(dst, Ty::Unknown | Ty::Infer(_)) {
        return true;
    }
    if src == dst {
        return true;
    }
    (src.is_numeric() && dst.is_numeric())
        || (matches!(src, Ty::Bool) && dst.is_int())
        || (matches!(src, Ty::Char) && dst.is_int())
        || (src.is_int() && matches!(dst, Ty::Char))
}

fn substitute_generics(ty: &Ty, map: &BTreeMap<String, Ty>) -> Ty {
    match ty {
        Ty::GenericParam(name) => map.get(name).cloned().unwrap_or_else(|| ty.clone()),
        Ty::Optional(inner) => Ty::Optional(Box::new(substitute_generics(inner, map))),
        Ty::Result { ok, err } => Ty::Result {
            ok: Box::new(substitute_generics(ok, map)),
            err: Box::new(substitute_generics(err, map)),
        },
        Ty::Borrow { kind, inner } => Ty::Borrow {
            kind: *kind,
            inner: Box::new(substitute_generics(inner, map)),
        },
        Ty::Tensor(inner) => Ty::Tensor(Box::new(substitute_generics(inner, map))),
        Ty::Array { elem, len } => Ty::Array {
            elem: Box::new(substitute_generics(elem, map)),
            len: *len,
        },
        Ty::Tuple(elems) => Ty::Tuple(elems.iter().map(|e| substitute_generics(e, map)).collect()),
        Ty::Named { sym, name, args } => Ty::Named {
            sym: *sym,
            name: name.clone(),
            args: args.iter().map(|a| substitute_generics(a, map)).collect(),
        },
        Ty::Fn { params, ret } => Ty::Fn {
            params: params.iter().map(|p| substitute_generics(p, map)).collect(),
            ret: Box::new(substitute_generics(ret, map)),
        },
        other => other.clone(),
    }
}
