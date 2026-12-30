//! CXW Phase 2 name resolver, module graph, visibility checker, and cycle detector.

use cxw_ast::*;
use cxw_diagnostics::{Diagnostic, DiagnosticBag, Span};
use std::collections::{BTreeMap, BTreeSet};

/// Unique module identifier inside a [`ModuleGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModuleId(pub u32);

/// Unique symbol identifier across a resolved compilation session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SymbolId(pub u32);

/// Kind of declared symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    BuiltinType,
    BuiltinCap,
    Const,
    Alias,
    Op,
    Shape,
    Entity,
    Choice,
    Variant,
    Cap,
    GpuKernel,
    Meta,
    ExternOp,
    LeaseShape,
    Local,
    Var,
    Param,
    GenericParam,
}

impl SymbolKind {
    pub fn is_type(self) -> bool {
        matches!(
            self,
            SymbolKind::BuiltinType
                | SymbolKind::Alias
                | SymbolKind::Shape
                | SymbolKind::Entity
                | SymbolKind::Choice
                | SymbolKind::LeaseShape
                | SymbolKind::GenericParam
        )
    }

    pub fn is_cap(self) -> bool {
        matches!(self, SymbolKind::Cap | SymbolKind::BuiltinCap)
    }

    pub fn is_value(self) -> bool {
        matches!(
            self,
            SymbolKind::Const
                | SymbolKind::Op
                | SymbolKind::Variant
                | SymbolKind::ExternOp
                | SymbolKind::Local
                | SymbolKind::Var
                | SymbolKind::Param
                | SymbolKind::GpuKernel
                | SymbolKind::Shape
                | SymbolKind::Entity
        )
    }
}

/// Complete metadata for a resolved symbol.
#[derive(Debug, Clone)]
pub struct SymbolInfo {
    pub id: SymbolId,
    pub name: String,
    pub kind: SymbolKind,
    pub module: Option<ModuleId>,
    pub is_pub: bool,
    pub is_mutable: bool,
    pub span: Option<Span>,
    /// Parent type symbol for enum variants.
    pub parent: Option<SymbolId>,
}

/// Registered module inside the compilation session.
#[derive(Debug, Clone)]
pub struct ModuleEntry {
    pub id: ModuleId,
    pub name: String,
    pub program: Program,
    /// Top-level symbols declared directly in this module.
    pub exports: BTreeMap<String, SymbolId>,
    /// Local module dependencies (`use path`).
    pub deps: Vec<(ModuleId, Span)>,
    /// External imports (`use path from "..."`).
    pub external_imports: Vec<(String, Option<String>, Span)>,
    /// Alias map from imported short name -> (target module, optional full symbol).
    pub imported_modules: BTreeMap<String, ModuleId>,
}

/// Complete result of resolving one or more modules.
#[derive(Debug)]
pub struct ResolvedProgram {
    pub modules: Vec<ModuleEntry>,
    pub module_by_name: BTreeMap<String, ModuleId>,
    pub symbols: Vec<SymbolInfo>,
    pub builtins: BTreeMap<String, SymbolId>,
    /// Resolved `(span.start, span.end, source)` -> `SymbolId` map for expressions/types/paths.
    pub refs: BTreeMap<(u32, usize, usize), SymbolId>,
    pub diagnostics: DiagnosticBag,
}

impl ResolvedProgram {
    pub fn symbol(&self, id: SymbolId) -> &SymbolInfo {
        &self.symbols[id.0 as usize]
    }

    pub fn lookup_ref(&self, span: Span) -> Option<SymbolId> {
        self.refs
            .get(&(span.source.0, span.start, span.end))
            .copied()
    }

    pub fn lookup_builtin(&self, name: &str) -> Option<SymbolId> {
        self.builtins.get(name).copied()
    }

    pub fn module(&self, id: ModuleId) -> &ModuleEntry {
        &self.modules[id.0 as usize]
    }
}

/// Input unit supplied to the resolver.
pub struct ModuleInput {
    pub fallback_name: String,
    pub program: Program,
}

/// Resolves a collection of parsed CXW modules, checks imports, visibility,
/// duplicate declarations, undefined symbols, and circular dependencies.
pub fn resolve_modules(inputs: Vec<ModuleInput>) -> ResolvedProgram {
    let mut resolver = Resolver::new();
    resolver.register_builtins();

    // Pass 1: register module entries.
    for input in inputs {
        let name = input
            .program
            .unit
            .as_ref()
            .map(|u| u.path.joined())
            .unwrap_or(input.fallback_name);

        if resolver.module_by_name.contains_key(&name) {
            let span = input
                .program
                .unit
                .as_ref()
                .map(|u| u.span)
                .unwrap_or(input.program.span);
            resolver.diagnostics.push(
                Diagnostic::error(
                    "E0302",
                    span,
                    format!("duplicate module unit '{}'", name),
                )
                .with_suggestion("give each source file a unique 'unit' path"),
            );
            continue;
        }

        let id = ModuleId(resolver.modules.len() as u32);
        resolver.module_by_name.insert(name.clone(), id);
        resolver.modules.push(ModuleEntry {
            id,
            name,
            program: input.program,
            exports: BTreeMap::new(),
            deps: Vec::new(),
            external_imports: Vec::new(),
            imported_modules: BTreeMap::new(),
        });
    }

    // Pass 2: collect all top-level declarations into module export tables.
    let module_count = resolver.modules.len();
    for idx in 0..module_count {
        let mid = ModuleId(idx as u32);
        resolver.collect_top_level(mid);
    }

    // Pass 3: resolve imports & build dependency graph.
    for idx in 0..module_count {
        let mid = ModuleId(idx as u32);
        resolver.resolve_imports(mid);
    }

    // Pass 4: detect circular module dependencies via 3-color DFS.
    resolver.detect_cycles();

    // Pass 5: resolve all bodies, types, patterns, and expressions.
    for idx in 0..module_count {
        let mid = ModuleId(idx as u32);
        resolver.resolve_module_bodies(mid);
    }

    ResolvedProgram {
        modules: resolver.modules,
        module_by_name: resolver.module_by_name,
        symbols: resolver.symbols,
        builtins: resolver.builtins,
        refs: resolver.refs,
        diagnostics: resolver.diagnostics,
    }
}

struct Scope {
    bindings: BTreeMap<String, SymbolId>,
}

struct Resolver {
    modules: Vec<ModuleEntry>,
    module_by_name: BTreeMap<String, ModuleId>,
    symbols: Vec<SymbolInfo>,
    builtins: BTreeMap<String, SymbolId>,
    refs: BTreeMap<(u32, usize, usize), SymbolId>,
    diagnostics: DiagnosticBag,
}

impl Resolver {
    fn new() -> Self {
        Self {
            modules: Vec::new(),
            module_by_name: BTreeMap::new(),
            symbols: Vec::new(),
            builtins: BTreeMap::new(),
            refs: BTreeMap::new(),
            diagnostics: DiagnosticBag::new(),
        }
    }

    fn alloc_symbol(
        &mut self,
        name: String,
        kind: SymbolKind,
        module: Option<ModuleId>,
        is_pub: bool,
        is_mutable: bool,
        span: Option<Span>,
        parent: Option<SymbolId>,
    ) -> SymbolId {
        let id = SymbolId(self.symbols.len() as u32);
        self.symbols.push(SymbolInfo {
            id,
            name,
            kind,
            module,
            is_pub,
            is_mutable,
            span,
            parent,
        });
        id
    }

    fn register_builtins(&mut self) {
        for ty_name in [
            "i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64", "u128", "isize",
            "usize", "f32", "f64", "bool", "char", "text", "unit", "TypeInfo",
        ] {
            let id = self.alloc_symbol(
                ty_name.to_string(),
                SymbolKind::BuiltinType,
                None,
                true,
                false,
                None,
                None,
            );
            self.builtins.insert(ty_name.to_string(), id);
        }
        for cap_name in ["Numeric", "Ord", "Eq", "Copy", "Drop", "Send", "Sync"] {
            let id = self.alloc_symbol(
                cap_name.to_string(),
                SymbolKind::BuiltinCap,
                None,
                true,
                false,
                None,
                None,
            );
            self.builtins.insert(cap_name.to_string(), id);
        }
        for rt_op in [
            "print_i64",
            "println_i64",
            "print_text",
            "println_text",
            "println_bool",
            "println_f64",
            "active_leases",
            "rt_argc",
            "rt_argv",
            "rt_open_read",
            "rt_open_write",
            "rt_read",
            "rt_write_fd",
            "rt_close",
            "rt_load_u8",
            "rt_store_u8",
            "rt_load_i64",
            "rt_store_i64",
            "rt_memcpy",
            "rt_strlen",
            "rt_streq",
            "rt_buf_append_byte",
            "rt_buf_append_cstr",
            "rt_buf_append_i64",
            "rt_heap_alloc",
            "rt_heap_free",
            "rt_load_f64",
            "rt_store_f64",
            "rt_f64_sqrt",
            "rt_f64_to_bits",
            "rt_bits_to_f64",
        ] {
            let id = self.alloc_symbol(
                rt_op.to_string(),
                SymbolKind::Op,
                None,
                true,
                false,
                None,
                None,
            );
            self.builtins.insert(rt_op.to_string(), id);
        }
    }

    fn record_ref(&mut self, span: Span, sym: SymbolId) {
        self.refs.insert((span.source.0, span.start, span.end), sym);
    }

    fn insert_module_symbol(
        &mut self,
        mid: ModuleId,
        name: &str,
        kind: SymbolKind,
        is_pub: bool,
        span: Span,
        parent: Option<SymbolId>,
    ) -> Option<SymbolId> {
        if let Some(&existing_id) = self.modules[mid.0 as usize].exports.get(name) {
            let existing_span = self.symbols[existing_id.0 as usize].span;
            let mut diag = Diagnostic::error(
                "E0302",
                span,
                format!("duplicate declaration '{}' in module '{}'", name, self.modules[mid.0 as usize].name),
            )
            .with_suggestion("rename or remove the duplicate declaration");
            if let Some(es) = existing_span {
                diag = diag.with_note(Some(es), "previously declared here");
            }
            self.diagnostics.push(diag);
            return None;
        }
        let id = self.alloc_symbol(name.to_string(), kind, Some(mid), is_pub, false, Some(span), parent);
        self.modules[mid.0 as usize].exports.insert(name.to_string(), id);
        Some(id)
    }

    fn collect_top_level(&mut self, mid: ModuleId) {
        let items = self.modules[mid.0 as usize].program.items.clone();
        for item in &items {
            let is_pub = item.is_pub;
            match &item.kind {
                TopItemKind::Const(c) => {
                    if let Some(id) = self.insert_module_symbol(mid, &c.name.name, SymbolKind::Const, is_pub, c.name.span, None) {
                        self.record_ref(c.name.span, id);
                    }
                }
                TopItemKind::Alias(a) => {
                    if let Some(id) = self.insert_module_symbol(mid, &a.name.name, SymbolKind::Alias, is_pub, a.name.span, None) {
                        self.record_ref(a.name.span, id);
                    }
                }
                TopItemKind::Op(op) => {
                    if let Some(id) = self.insert_module_symbol(mid, &op.sig.name.name, SymbolKind::Op, is_pub, op.sig.name.span, None) {
                        self.record_ref(op.sig.name.span, id);
                    }
                }
                TopItemKind::Shape(s) => {
                    if let Some(id) = self.insert_module_symbol(mid, &s.name.name, SymbolKind::Shape, is_pub, s.name.span, None) {
                        self.record_ref(s.name.span, id);
                    }
                }
                TopItemKind::Entity(e) => {
                    if let Some(id) = self.insert_module_symbol(mid, &e.name.name, SymbolKind::Entity, is_pub, e.name.span, None) {
                        self.record_ref(e.name.span, id);
                    }
                }
                TopItemKind::Choice(c) => {
                    if let Some(cid) = self.insert_module_symbol(mid, &c.name.name, SymbolKind::Choice, is_pub, c.name.span, None) {
                        self.record_ref(c.name.span, cid);
                        for v in &c.variants {
                            let qualified = format!("{}.{}", c.name.name, v.name.name);
                            let vid = self.alloc_symbol(
                                qualified,
                                SymbolKind::Variant,
                                Some(mid),
                                is_pub,
                                false,
                                Some(v.name.span),
                                Some(cid),
                            );
                            self.record_ref(v.name.span, vid);
                            self.modules[mid.0 as usize]
                                .exports
                                .entry(v.name.name.clone())
                                .or_insert(vid);
                            self.modules[mid.0 as usize]
                                .exports
                                .insert(format!("{}.{}", c.name.name, v.name.name), vid);
                        }
                    }
                }
                TopItemKind::Cap(c) => {
                    if let Some(id) = self.insert_module_symbol(mid, &c.name.name, SymbolKind::Cap, is_pub, c.name.span, None) {
                        self.record_ref(c.name.span, id);
                    }
                }
                TopItemKind::Grant(_) => {}
                TopItemKind::Extern(ext) => {
                    for member in &ext.members {
                        match member {
                            ExternMember::Op(sig) => {
                                if let Some(id) = self.insert_module_symbol(mid, &sig.name.name, SymbolKind::ExternOp, is_pub, sig.name.span, None) {
                                    self.record_ref(sig.name.span, id);
                                }
                            }
                            ExternMember::LeaseShape { name, .. } => {
                                if let Some(id) = self.insert_module_symbol(mid, &name.name, SymbolKind::LeaseShape, is_pub, name.span, None) {
                                    self.record_ref(name.span, id);
                                }
                            }
                        }
                    }
                }
                TopItemKind::GpuKernel(k) => {
                    if let Some(id) = self.insert_module_symbol(mid, &k.name.name, SymbolKind::GpuKernel, is_pub, k.name.span, None) {
                        self.record_ref(k.name.span, id);
                    }
                }
                TopItemKind::Meta(m) => {
                    if let Some(id) = self.insert_module_symbol(mid, &m.name.name, SymbolKind::Meta, is_pub, m.name.span, None) {
                        self.record_ref(m.name.span, id);
                    }
                }
            }
        }
    }

    fn resolve_imports(&mut self, mid: ModuleId) {
        let imports = self.modules[mid.0 as usize].program.imports.clone();
        let mut seen_aliases = BTreeSet::new();
        for imp in &imports {
            let target_name = imp.path.joined();
            let short_name = imp
                .alias
                .as_ref()
                .map(|a| a.name.clone())
                .unwrap_or_else(|| imp.path.segments.last().unwrap().name.clone());

            if !seen_aliases.insert(short_name.clone()) {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0307",
                        imp.span,
                        format!("duplicate import binding '{}'", short_name),
                    )
                    .with_suggestion("add an explicit alias with 'as <unique_name>'"),
                );
                continue;
            }

            if let Some(from) = &imp.from {
                self.modules[mid.0 as usize]
                    .external_imports
                    .push((target_name, Some(from.clone()), imp.span));
                continue;
            }

            match self.module_by_name.get(&target_name).copied() {
                Some(dep_id) => {
                    self.modules[mid.0 as usize].deps.push((dep_id, imp.span));
                    self.modules[mid.0 as usize]
                        .imported_modules
                        .insert(short_name, dep_id);
                }
                None => {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0306",
                            imp.path.span,
                            format!("unresolved module '{}'", target_name),
                        )
                        .with_root_cause("no loaded source file declares this 'unit'")
                        .with_suggestion("pass the module file to 'cxw check' or declare its external origin with 'from \"...\"'"),
                    );
                }
            }
        }
    }

    fn detect_cycles(&mut self) {
        let n = self.modules.len();
        // 0 = white, 1 = gray, 2 = black
        let mut color = vec![0u8; n];
        let mut stack = Vec::new();
        let mut reported = BTreeSet::new();

        for start in 0..n {
            if color[start] == 0 {
                self.dfs_cycle(ModuleId(start as u32), &mut color, &mut stack, &mut reported);
            }
        }
    }

    fn dfs_cycle(
        &mut self,
        mid: ModuleId,
        color: &mut [u8],
        stack: &mut Vec<ModuleId>,
        reported: &mut BTreeSet<String>,
    ) {
        color[mid.0 as usize] = 1;
        stack.push(mid);
        let deps = self.modules[mid.0 as usize].deps.clone();
        for (dep, span) in deps {
            let dc = color[dep.0 as usize];
            if dc == 1 {
                let start_pos = stack.iter().position(|&m| m == dep).unwrap_or(0);
                let mut cycle_names: Vec<String> = stack[start_pos..]
                    .iter()
                    .map(|m| self.modules[m.0 as usize].name.clone())
                    .collect();
                cycle_names.push(self.modules[dep.0 as usize].name.clone());
                let chain = cycle_names.join(" -> ");
                if reported.insert(chain.clone()) {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0305",
                            span,
                            format!("circular module dependency detected: {}", chain),
                        )
                        .with_root_cause("modules may not form import cycles")
                        .with_suggestion("extract shared declarations into a separate base module"),
                    );
                }
            } else if dc == 0 {
                self.dfs_cycle(dep, color, stack, reported);
            }
        }
        stack.pop();
        color[mid.0 as usize] = 2;
    }

    fn resolve_module_bodies(&mut self, mid: ModuleId) {
        let items = self.modules[mid.0 as usize].program.items.clone();
        for item in &items {
            match &item.kind {
                TopItemKind::Const(c) => {
                    let scopes = vec![Scope { bindings: BTreeMap::new() }];
                    self.resolve_type(mid, &scopes, &c.ty);
                    self.resolve_expr(mid, &scopes, &c.value);
                }
                TopItemKind::Alias(a) => {
                    let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
                    self.push_generic_params(mid, &mut scopes, &a.generics);
                    self.resolve_type(mid, &scopes, &a.target);
                }
                TopItemKind::Op(op) => {
                    self.resolve_op(mid, op, None);
                }
                TopItemKind::Shape(s) => {
                    let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
                    self.push_generic_params(mid, &mut scopes, &s.generics);
                    self.resolve_where_bounds(mid, &scopes, &s.where_bounds);
                    for f in &s.fields {
                        self.resolve_type(mid, &scopes, &f.ty);
                        if let Some(def) = &f.default {
                            self.resolve_expr(mid, &scopes, def);
                        }
                    }
                }
                TopItemKind::Entity(e) => {
                    let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
                    self.push_generic_params(mid, &mut scopes, &e.generics);
                    self.resolve_where_bounds(mid, &scopes, &e.where_bounds);
                    let self_sym = self.modules[mid.0 as usize].exports.get(&e.name.name).copied();
                    for m in &e.members {
                        match m {
                            EntityMember::Field(f) => {
                                self.resolve_type(mid, &scopes, &f.ty);
                                if let Some(def) = &f.default {
                                    self.resolve_expr(mid, &scopes, def);
                                }
                            }
                            EntityMember::Method { op, .. } => {
                                self.resolve_op(mid, op, self_sym);
                            }
                        }
                    }
                }
                TopItemKind::Choice(c) => {
                    let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
                    self.push_generic_params(mid, &mut scopes, &c.generics);
                    self.resolve_where_bounds(mid, &scopes, &c.where_bounds);
                    for v in &c.variants {
                        for f in &v.fields {
                            self.resolve_type(mid, &scopes, &f.ty);
                        }
                    }
                }
                TopItemKind::Cap(c) => {
                    let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
                    self.push_generic_params(mid, &mut scopes, &c.generics);
                    let self_sym = self.modules[mid.0 as usize].exports.get(&c.name.name).copied();
                    for sig in &c.methods {
                        let mut mscopes = scopes.clone();
                        self.resolve_op_sig(mid, &mut mscopes, sig, self_sym);
                    }
                }
                TopItemKind::Grant(g) => {
                    let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
                    self.push_generic_params(mid, &mut scopes, &g.generics);
                    self.resolve_type(mid, &scopes, &g.capability);
                    self.resolve_type(mid, &scopes, &g.target);
                    self.resolve_where_bounds(mid, &scopes, &g.where_bounds);
                    let target_sym = match &g.target.kind {
                        TypeExprKind::Named { path, .. } => self.lookup_type_path(mid, &scopes, path),
                        _ => None,
                    };
                    for m in &g.methods {
                        self.resolve_op(mid, m, target_sym);
                    }
                }
                TopItemKind::Extern(ext) => {
                    for member in &ext.members {
                        if let ExternMember::Op(sig) = member {
                            let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
                            self.resolve_op_sig(mid, &mut scopes, sig, None);
                        }
                    }
                }
                TopItemKind::GpuKernel(k) => {
                    let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
                    self.push_generic_params(mid, &mut scopes, &k.generics);
                    for p in &k.params {
                        if let Some(ty) = &p.ty {
                            self.resolve_type(mid, &scopes, ty);
                        }
                        let pid = self.alloc_symbol(p.name.name.clone(), SymbolKind::Param, Some(mid), false, matches!(p.mode, ParamMode::Mut), Some(p.name.span), None);
                        self.record_ref(p.name.span, pid);
                        self.bind_local(&mut scopes, &p.name, pid);
                    }
                    if let Some(ret) = &k.ret {
                        self.resolve_type(mid, &scopes, ret);
                    }
                    self.resolve_block(mid, &mut scopes, &k.body);
                }
                TopItemKind::Meta(m) => {
                    let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
                    for p in &m.params {
                        if let Some(ty) = &p.ty {
                            self.resolve_type(mid, &scopes, ty);
                        }
                        let pid = self.alloc_symbol(p.name.name.clone(), SymbolKind::Param, Some(mid), false, false, Some(p.name.span), None);
                        self.record_ref(p.name.span, pid);
                        self.bind_local(&mut scopes, &p.name, pid);
                    }
                    self.resolve_block(mid, &mut scopes, &m.body);
                }
            }
        }
    }

    fn resolve_op(&mut self, mid: ModuleId, op: &OpDecl, self_sym: Option<SymbolId>) {
        let mut scopes = vec![Scope { bindings: BTreeMap::new() }];
        self.resolve_op_sig(mid, &mut scopes, &op.sig, self_sym);
        self.resolve_block(mid, &mut scopes, &op.body);
    }

    fn resolve_op_sig(
        &mut self,
        mid: ModuleId,
        scopes: &mut Vec<Scope>,
        sig: &OpSig,
        self_sym: Option<SymbolId>,
    ) {
        self.push_generic_params(mid, scopes, &sig.generics);
        if let Some(ss) = self_sym {
            scopes.last_mut().unwrap().bindings.insert("Self".to_string(), ss);
        }
        for p in &sig.params {
            if let Some(ty) = &p.ty {
                self.resolve_type(mid, scopes, ty);
            }
            if let Some(def) = &p.default {
                self.resolve_expr(mid, scopes, def);
            }
            let pid = self.alloc_symbol(
                p.name.name.clone(),
                SymbolKind::Param,
                Some(mid),
                false,
                matches!(p.mode, ParamMode::Mut),
                Some(p.name.span),
                None,
            );
            self.record_ref(p.name.span, pid);
            self.bind_local(scopes, &p.name, pid);
        }
        if let Some(ret) = &sig.ret {
            self.resolve_type(mid, scopes, ret);
        }
        self.resolve_where_bounds(mid, scopes, &sig.where_bounds);
    }

    fn push_generic_params(&mut self, mid: ModuleId, scopes: &mut [Scope], generics: &[GenericParam]) {
        for g in generics {
            let gid = self.alloc_symbol(
                g.name.name.clone(),
                SymbolKind::GenericParam,
                Some(mid),
                false,
                false,
                Some(g.name.span),
                None,
            );
            self.record_ref(g.name.span, gid);
            scopes.last_mut().unwrap().bindings.insert(g.name.name.clone(), gid);
        }
        for g in generics {
            for b in &g.bounds {
                self.resolve_type(mid, scopes, b);
            }
        }
    }

    fn resolve_where_bounds(&mut self, mid: ModuleId, scopes: &[Scope], bounds: &[TypeBound]) {
        for tb in bounds {
            if self.lookup_local(scopes, &tb.param.name).is_none() {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0301",
                        tb.param.span,
                        format!("undefined generic parameter '{}' in where clause", tb.param.name),
                    )
                    .with_suggestion("declare the type parameter in '[...]' on this item"),
                );
            }
            for b in &tb.bounds {
                self.resolve_type(mid, scopes, b);
            }
        }
    }

    fn bind_local(&mut self, scopes: &mut [Scope], ident: &Ident, sym: SymbolId) {
        let top = scopes.last_mut().unwrap();
        if let Some(&existing) = top.bindings.get(&ident.name) {
            let prev = self.symbols[existing.0 as usize].span;
            let mut diag = Diagnostic::error(
                "E0303",
                ident.span,
                format!("duplicate local binding '{}' in the same scope", ident.name),
            )
            .with_suggestion("rename the variable or shadow it inside a nested block");
            if let Some(ps) = prev {
                diag = diag.with_note(Some(ps), "previously bound here");
            }
            self.diagnostics.push(diag);
            return;
        }
        top.bindings.insert(ident.name.clone(), sym);
    }

    fn lookup_local(&self, scopes: &[Scope], name: &str) -> Option<SymbolId> {
        for scope in scopes.iter().rev() {
            if let Some(&sym) = scope.bindings.get(name) {
                return Some(sym);
            }
        }
        None
    }

    fn lookup_in_module(&mut self, from_mid: ModuleId, target_mid: ModuleId, sym_name: &str, span: Span) -> Option<SymbolId> {
        let sym_id = self.modules[target_mid.0 as usize].exports.get(sym_name).copied()?;
        let info = &self.symbols[sym_id.0 as usize];
        if from_mid != target_mid && !info.is_pub {
            self.diagnostics.push(
                Diagnostic::error(
                    "E0304",
                    span,
                    format!(
                        "symbol '{}' in module '{}' is private",
                        sym_name, self.modules[target_mid.0 as usize].name
                    ),
                )
                .with_root_cause("declarations are private to their defining module unless marked 'pub'")
                .with_suggestion(format!("mark '{}' as 'pub' in '{}'", sym_name, self.modules[target_mid.0 as usize].name)),
            );
        }
        Some(sym_id)
    }

    fn lookup_type_path(&mut self, mid: ModuleId, scopes: &[Scope], path: &Path) -> Option<SymbolId> {
        if path.segments.len() == 1 {
            let name = &path.segments[0].name;
            if let Some(id) = self.lookup_local(scopes, name) {
                return Some(id);
            }
            if let Some(&id) = self.modules[mid.0 as usize].exports.get(name) {
                return Some(id);
            }
            if let Some(&id) = self.builtins.get(name) {
                return Some(id);
            }
            return None;
        }
        let head = &path.segments[0].name;
        if let Some(&target_mid) = self.modules[mid.0 as usize].imported_modules.get(head) {
            let rest = path.segments[1..].iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(".");
            return self.lookup_in_module(mid, target_mid, &rest, path.span);
        }
        let full = path.joined();
        self.modules[mid.0 as usize].exports.get(&full).copied()
    }

    fn resolve_type(&mut self, mid: ModuleId, scopes: &[Scope], ty: &TypeExpr) {
        match &ty.kind {
            TypeExprKind::Named { path, args } => {
                if let Some(sym) = self.lookup_type_path(mid, scopes, path) {
                    self.record_ref(path.span, sym);
                } else {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0301",
                            path.span,
                            format!("undefined type or capability '{}'", path.joined()),
                        )
                        .with_suggestion("check spelling, declare the type, or import its module with 'use'"),
                    );
                }
                for a in args {
                    self.resolve_type(mid, scopes, a);
                }
            }
            TypeExprKind::Borrow { inner, .. } | TypeExprKind::Tensor(inner) | TypeExprKind::Optional(inner) => {
                self.resolve_type(mid, scopes, inner);
            }
            TypeExprKind::Fn { params, ret } => {
                for p in params {
                    self.resolve_type(mid, scopes, p);
                }
                self.resolve_type(mid, scopes, ret);
            }
            TypeExprKind::Tuple(elems) => {
                for e in elems {
                    self.resolve_type(mid, scopes, e);
                }
            }
            TypeExprKind::Array { elem, len } => {
                self.resolve_type(mid, scopes, elem);
                if let Some(l) = len {
                    self.resolve_expr(mid, scopes, l);
                }
            }
            TypeExprKind::Result { ok, err } => {
                self.resolve_type(mid, scopes, ok);
                self.resolve_type(mid, scopes, err);
            }
        }
    }

    fn resolve_block(&mut self, mid: ModuleId, scopes: &mut Vec<Scope>, block: &Block) {
        scopes.push(Scope { bindings: BTreeMap::new() });
        for stmt in &block.stmts {
            self.resolve_stmt(mid, scopes, stmt);
        }
        scopes.pop();
    }

    fn resolve_stmt(&mut self, mid: ModuleId, scopes: &mut Vec<Scope>, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Bind { pattern, ty, value } => {
                self.resolve_expr(mid, scopes, value);
                if let Some(t) = ty {
                    self.resolve_type(mid, scopes, t);
                }
                self.bind_pattern(mid, scopes, pattern, false);
            }
            StmtKind::Var { name, ty, value } => {
                self.resolve_expr(mid, scopes, value);
                if let Some(t) = ty {
                    self.resolve_type(mid, scopes, t);
                }
                let sid = self.alloc_symbol(name.name.clone(), SymbolKind::Var, Some(mid), false, true, Some(name.span), None);
                self.record_ref(name.span, sid);
                self.bind_local(scopes, name, sid);
            }
            StmtKind::Assign { target, value, .. } => {
                self.resolve_expr(mid, scopes, target);
                self.resolve_expr(mid, scopes, value);
            }
            StmtKind::When { branches, else_block } => {
                for (cond, blk) in branches {
                    self.resolve_expr(mid, scopes, cond);
                    self.resolve_block(mid, scopes, blk);
                }
                if let Some(eb) = else_block {
                    self.resolve_block(mid, scopes, eb);
                }
            }
            StmtKind::Match { subject, arms } => {
                self.resolve_expr(mid, scopes, subject);
                for arm in arms {
                    scopes.push(Scope { bindings: BTreeMap::new() });
                    self.resolve_match_pattern(mid, scopes, &arm.pattern);
                    if let Some(g) = &arm.guard {
                        self.resolve_expr(mid, scopes, g);
                    }
                    match &arm.body {
                        CaseBody::Block(b) => self.resolve_block(mid, scopes, b),
                        CaseBody::Expr(e) => self.resolve_expr(mid, scopes, e),
                    }
                    scopes.pop();
                }
            }
            StmtKind::Loop(kind, body) => {
                scopes.push(Scope { bindings: BTreeMap::new() });
                match kind {
                    LoopKind::Forever => {}
                    LoopKind::While(c) => self.resolve_expr(mid, scopes, c),
                    LoopKind::ForIn { item, iter } => {
                        self.resolve_expr(mid, scopes, iter);
                        let sid = self.alloc_symbol(item.name.clone(), SymbolKind::Local, Some(mid), false, false, Some(item.span), None);
                        self.record_ref(item.span, sid);
                        self.bind_local(scopes, item, sid);
                    }
                }
                for s in &body.stmts {
                    self.resolve_stmt(mid, scopes, s);
                }
                scopes.pop();
            }
            StmtKind::Arena { name, size, body } => {
                if let Some(sz) = size {
                    self.resolve_expr(mid, scopes, sz);
                }
                scopes.push(Scope { bindings: BTreeMap::new() });
                let sid = self.alloc_symbol(name.name.clone(), SymbolKind::Local, Some(mid), false, false, Some(name.span), None);
                self.record_ref(name.span, sid);
                self.bind_local(scopes, name, sid);
                for s in &body.stmts {
                    self.resolve_stmt(mid, scopes, s);
                }
                scopes.pop();
            }
            StmtKind::Lease { name, value, body } => {
                self.resolve_expr(mid, scopes, value);
                scopes.push(Scope { bindings: BTreeMap::new() });
                let sid = self.alloc_symbol(name.name.clone(), SymbolKind::Local, Some(mid), false, false, Some(name.span), None);
                self.record_ref(name.span, sid);
                self.bind_local(scopes, name, sid);
                for s in &body.stmts {
                    self.resolve_stmt(mid, scopes, s);
                }
                scopes.pop();
            }
            StmtKind::Give(Some(e)) | StmtKind::Fail(e) | StmtKind::Drop(e) | StmtKind::Expr(e) => {
                self.resolve_expr(mid, scopes, e);
            }
            StmtKind::Give(None) | StmtKind::Stop | StmtKind::Skip => {}
        }
    }

    fn bind_pattern(&mut self, mid: ModuleId, scopes: &mut Vec<Scope>, pat: &Pattern, is_mut: bool) {
        match &pat.kind {
            PatternKind::Path(path) if path.segments.len() == 1 => {
                let ident = &path.segments[0];
                let sid = self.alloc_symbol(ident.name.clone(), SymbolKind::Local, Some(mid), false, is_mut, Some(ident.span), None);
                self.record_ref(ident.span, sid);
                self.bind_local(scopes, ident, sid);
            }
            PatternKind::Tuple(ps) => {
                for p in ps {
                    self.bind_pattern(mid, scopes, p, is_mut);
                }
            }
            PatternKind::Call { fields, .. } => {
                for p in fields {
                    self.bind_pattern(mid, scopes, p, is_mut);
                }
            }
            _ => {}
        }
    }

    fn resolve_match_pattern(&mut self, mid: ModuleId, scopes: &mut Vec<Scope>, pat: &Pattern) {
        match &pat.kind {
            PatternKind::Call { path, fields } => {
                let joined = path.joined();
                if let Some(&sym) = self.modules[mid.0 as usize].exports.get(&joined) {
                    self.record_ref(path.span, sym);
                } else if path.segments.len() >= 2 {
                    let head = &path.segments[0].name;
                    if let Some(&tmid) = self.modules[mid.0 as usize].imported_modules.get(head) {
                        let rest = path.segments[1..].iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(".");
                        if let Some(sym) = self.lookup_in_module(mid, tmid, &rest, path.span) {
                            self.record_ref(path.span, sym);
                        }
                    }
                }
                for f in fields {
                    self.resolve_match_pattern(mid, scopes, f);
                }
            }
            PatternKind::Path(path) => {
                let joined = path.joined();
                if let Some(&sym) = self.modules[mid.0 as usize].exports.get(&joined) {
                    if self.symbols[sym.0 as usize].kind == SymbolKind::Variant {
                        self.record_ref(path.span, sym);
                        return;
                    }
                }
                if path.segments.len() == 1 {
                    let ident = &path.segments[0];
                    let sid = self.alloc_symbol(ident.name.clone(), SymbolKind::Local, Some(mid), false, false, Some(ident.span), None);
                    self.record_ref(ident.span, sid);
                    scopes.last_mut().unwrap().bindings.insert(ident.name.clone(), sid);
                }
            }
            PatternKind::Tuple(ps) => {
                for p in ps {
                    self.resolve_match_pattern(mid, scopes, p);
                }
            }
            _ => {}
        }
    }

    fn resolve_expr(&mut self, mid: ModuleId, scopes: &[Scope], expr: &Expr) {
        match &expr.kind {
            ExprKind::Ident(name) => {
                if let Some(sym) = self.lookup_local(scopes, name) {
                    self.record_ref(expr.span, sym);
                } else if let Some(&sym) = self.modules[mid.0 as usize].exports.get(name) {
                    self.record_ref(expr.span, sym);
                } else if let Some(&sym) = self.builtins.get(name) {
                    self.record_ref(expr.span, sym);
                } else if self.modules[mid.0 as usize].imported_modules.contains_key(name) {
                    // Module qualifier; validated at Field access site.
                } else if matches!(name.as_str(), "gpu" | "sync" | "channel") {
                    // Contextual intrinsic module root.
                } else {
                    let exports = self.modules[mid.0 as usize].exports.keys().map(String::as_str);
                    let builtins = self.builtins.keys().map(String::as_str);
                    let imports = self.modules[mid.0 as usize].imported_modules.keys().map(String::as_str);
                    let hint = match cxw_diagnostics::suggest_similar(name, exports.chain(builtins).chain(imports)) {
                        Some(s) => format!("did you mean '{}'? (or declare/import '{}')", s, name),
                        None => "declare this binding/operation or import the module defining it".into(),
                    };
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0301",
                            expr.span,
                            format!("undefined symbol '{}'", name),
                        )
                        .with_suggestion(hint),
                    );
                }
            }
            ExprKind::Field { target, field } => {
                // Handle `mod.symbol` or `Choice.Variant` directly before recursing.
                if let ExprKind::Ident(ref head) = target.kind {
                    if let Some(&target_mid) = self.modules[mid.0 as usize].imported_modules.get(head) {
                        if let Some(sym) = self.lookup_in_module(mid, target_mid, &field.name, expr.span) {
                            self.record_ref(expr.span, sym);
                        } else {
                            let hint = match cxw_diagnostics::suggest_similar(
                                &field.name,
                                self.modules[target_mid.0 as usize].exports.keys().map(String::as_str),
                            ) {
                                Some(s) => format!("did you mean '{}.{}'?", head, s),
                                None => "check the exported symbol name".into(),
                            };
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0301",
                                    field.span,
                                    format!(
                                        "symbol '{}' not found in module '{}'",
                                        field.name, self.modules[target_mid.0 as usize].name
                                    ),
                                )
                                .with_suggestion(hint),
                            );
                        }
                        return;
                    }
                    let qualified = format!("{}.{}", head, field.name);
                    if let Some(&sym) = self.modules[mid.0 as usize].exports.get(&qualified) {
                        self.record_ref(expr.span, sym);
                        return;
                    }
                }
                self.resolve_expr(mid, scopes, target);
            }
            ExprKind::OptionalField { target, .. } | ExprKind::TryProp(target) => {
                self.resolve_expr(mid, scopes, target);
            }
            ExprKind::Unary { expr: inner, .. } => self.resolve_expr(mid, scopes, inner),
            ExprKind::Binary { left, right, .. } => {
                self.resolve_expr(mid, scopes, left);
                self.resolve_expr(mid, scopes, right);
            }
            ExprKind::Cast { expr: inner, ty } | ExprKind::Is { expr: inner, ty } => {
                self.resolve_expr(mid, scopes, inner);
                self.resolve_type(mid, scopes, ty);
            }
            ExprKind::Call { callee, generics, args } => {
                self.resolve_expr(mid, scopes, callee);
                for g in generics {
                    self.resolve_type(mid, scopes, g);
                }
                for a in args {
                    self.resolve_expr(mid, scopes, &a.value);
                }
            }
            ExprKind::Index { target, index } => {
                self.resolve_expr(mid, scopes, target);
                self.resolve_expr(mid, scopes, index);
            }
            ExprKind::Tuple(es) | ExprKind::Array(es) => {
                for e in es {
                    self.resolve_expr(mid, scopes, e);
                }
            }
            ExprKind::Interpolated(parts) => {
                for p in parts {
                    if let TextPart::Expr(e) = p {
                        self.resolve_expr(mid, scopes, e);
                    }
                }
            }
            ExprKind::Int { .. }
            | ExprKind::Float { .. }
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Char(_)
            | ExprKind::Text(_)
            | ExprKind::SelfVal => {}
        }
    }
}

impl Clone for Scope {
    fn clone(&self) -> Self {
        Self {
            bindings: self.bindings.clone(),
        }
    }
}
