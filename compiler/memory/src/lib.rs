//! CXW Phase 3 hybrid memory model: 7 memory categories, ownership/move tracking,
//! borrow checking, scoped arena & external lease escape analysis, and deterministic Drop planning.

use cxw_ast::*;
use cxw_diagnostics::{Diagnostic, DiagnosticBag, Span};
use cxw_resolver::{ResolvedProgram, SymbolId, SymbolKind};
use cxw_types::{Ty, TypeTable};
use std::collections::BTreeMap;

/// The 7 explicit CXW memory categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MemoryCategory {
    Stack,
    InlinePrimitive,
    Heap,
    Arena,
    RefManaged,
    GpuVram,
    ExternalLease,
}

impl MemoryCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            MemoryCategory::Stack => "stack",
            MemoryCategory::InlinePrimitive => "inline_primitive",
            MemoryCategory::Heap => "heap",
            MemoryCategory::Arena => "arena",
            MemoryCategory::RefManaged => "ref_managed",
            MemoryCategory::GpuVram => "gpu_vram",
            MemoryCategory::ExternalLease => "external_lease",
        }
    }
}

/// Unique arena scope identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArenaId(pub u32);

/// Unique external lease scope identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LeaseId(pub u32);

/// Ownership state of a tracked binding.
#[derive(Debug, Clone, PartialEq, Eq)]
enum OwnState {
    Live,
    Moved(Span),
    Dropped(Span),
    BorrowedShared(usize),
    BorrowedMut(Span),
}

#[derive(Debug, Clone)]
struct BindingMeta {
    name: String,
    category: MemoryCategory,
    is_copy: bool,
    scope_depth: usize,
    arena_origin: Option<ArenaId>,
    lease_origin: Option<LeaseId>,
    state: OwnState,
    needs_drop: bool,
}

/// Result of running Phase 3 memory, ownership, and escape analysis.
#[derive(Debug)]
pub struct MemoryReport {
    pub categories: BTreeMap<SymbolId, MemoryCategory>,
    pub arena_count: u32,
    pub lease_count: u32,
    pub drop_count: usize,
    pub arena_allocs: BTreeMap<(u32, usize, usize), ArenaId>,
    pub diagnostics: DiagnosticBag,
}

/// Classifies a semantic type into one of CXW's 7 memory categories.
pub fn classify_type(ty: &Ty) -> MemoryCategory {
    match ty {
        Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Never => {
            MemoryCategory::InlinePrimitive
        }
        Ty::Borrow { kind: BorrowKind::Own, .. } => MemoryCategory::Heap,
        Ty::Borrow { kind: BorrowKind::Lease, .. } => MemoryCategory::ExternalLease,
        Ty::Borrow { kind: BorrowKind::Ref | BorrowKind::Mut, .. } => MemoryCategory::Stack,
        Ty::Tensor(_) => MemoryCategory::GpuVram,
        Ty::Text => MemoryCategory::Heap,
        Ty::Named { name, .. } if name == "Shared" || name == "Rc" || name == "Arc" => {
            MemoryCategory::RefManaged
        }
        _ => MemoryCategory::Stack,
    }
}

/// Returns true if values of this type can be bitwise copied without invalidating the source.
pub fn is_copy_type(ty: &Ty, types: &TypeTable) -> bool {
    match ty {
        Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Never => true,
        Ty::Borrow { kind: BorrowKind::Ref, .. } => true,
        Ty::Borrow { kind: BorrowKind::Own | BorrowKind::Mut | BorrowKind::Lease, .. } => false,
        Ty::Text | Ty::Tensor(_) => false,
        Ty::Tuple(elems) => elems.iter().all(|e| is_copy_type(e, types)),
        Ty::Array { elem, .. } => is_copy_type(elem, types),
        Ty::Optional(inner) => is_copy_type(inner, types),
        Ty::Named { sym, .. } => {
            if let Some(sd) = types.struct_defs.get(sym) {
                sd.fields.iter().all(|(_, fty, _)| is_copy_type(fty, types))
            } else {
                false
            }
        }
        Ty::Unknown | Ty::Infer(_) | Ty::GenericParam(_) => true,
        _ => false,
    }
}

/// Runs ownership, borrowing, drop, arena-escape, and lease-escape analysis on all modules.
pub fn analyze_memory(resolved: &ResolvedProgram, types: &TypeTable) -> MemoryReport {
    let mut analyzer = MemoryAnalyzer {
        resolved,
        types,
        categories: BTreeMap::new(),
        bindings: BTreeMap::new(),
        scope_stack: Vec::new(),
        arena_stack: Vec::new(),
        lease_stack: Vec::new(),
        arena_depths: BTreeMap::new(),
        lease_depths: BTreeMap::new(),
        arena_allocs: BTreeMap::new(),
        next_arena: 0,
        next_lease: 0,
        drop_count: 0,
        diagnostics: DiagnosticBag::new(),
    };

    for module in &resolved.modules {
        for item in &module.program.items {
            match &item.kind {
                TopItemKind::Op(op) => analyzer.analyze_op(op),
                TopItemKind::Entity(e) => {
                    for m in &e.members {
                        if let EntityMember::Method { op, .. } = m {
                            analyzer.analyze_op(op);
                        }
                    }
                }
                TopItemKind::Grant(g) => {
                    for op in &g.methods {
                        analyzer.analyze_op(op);
                    }
                }
                _ => {}
            }
        }
    }

    MemoryReport {
        categories: analyzer.categories,
        arena_count: analyzer.next_arena,
        lease_count: analyzer.next_lease,
        drop_count: analyzer.drop_count,
        arena_allocs: analyzer.arena_allocs,
        diagnostics: analyzer.diagnostics,
    }
}

struct MemoryAnalyzer<'a> {
    resolved: &'a ResolvedProgram,
    types: &'a TypeTable,
    categories: BTreeMap<SymbolId, MemoryCategory>,
    bindings: BTreeMap<SymbolId, BindingMeta>,
    scope_stack: Vec<Vec<SymbolId>>,
    arena_stack: Vec<ArenaId>,
    lease_stack: Vec<LeaseId>,
    arena_depths: BTreeMap<ArenaId, usize>,
    lease_depths: BTreeMap<LeaseId, usize>,
    arena_allocs: BTreeMap<(u32, usize, usize), ArenaId>,
    next_arena: u32,
    next_lease: u32,
    drop_count: usize,
    diagnostics: DiagnosticBag,
}

#[derive(Debug, Clone, Default)]
struct ExprOrigin {
    arena: Option<ArenaId>,
    lease: Option<LeaseId>,
    category: Option<MemoryCategory>,
}

impl<'a> MemoryAnalyzer<'a> {
    fn current_depth(&self) -> usize {
        self.scope_stack.len()
    }

    fn push_scope(&mut self) {
        self.scope_stack.push(Vec::new());
    }

    fn pop_scope(&mut self) {
        if let Some(syms) = self.scope_stack.pop() {
            // Deterministic Drop in reverse declaration order.
            for sym in syms.into_iter().rev() {
                if let Some(meta) = self.bindings.get(&sym) {
                    if meta.needs_drop && matches!(meta.state, OwnState::Live | OwnState::BorrowedShared(_)) {
                        self.drop_count += 1;
                    }
                }
            }
        }
    }

    fn register_binding(
        &mut self,
        sym: SymbolId,
        name: String,
        ty: &Ty,
        arena_origin: Option<ArenaId>,
        lease_origin: Option<LeaseId>,
        override_cat: Option<MemoryCategory>,
    ) {
        let category = if lease_origin.is_some() {
            MemoryCategory::ExternalLease
        } else if arena_origin.is_some() {
            MemoryCategory::Arena
        } else {
            override_cat.unwrap_or_else(|| classify_type(ty))
        };
        let is_copy = if arena_origin.is_some() || lease_origin.is_some() {
            false
        } else {
            is_copy_type(ty, self.types)
        };
        let needs_drop = !is_copy && arena_origin.is_none() && lease_origin.is_none();

        self.categories.insert(sym, category);
        self.bindings.insert(
            sym,
            BindingMeta {
                name,
                category,
                is_copy,
                scope_depth: self.current_depth(),
                arena_origin,
                lease_origin,
                state: OwnState::Live,
                needs_drop,
            },
        );
        if let Some(top) = self.scope_stack.last_mut() {
            top.push(sym);
        }
    }

    fn analyze_op(&mut self, op: &OpDecl) {
        self.bindings.clear();
        self.scope_stack.clear();
        self.arena_stack.clear();
        self.lease_stack.clear();
        self.push_scope();

        for p in &op.sig.params {
            if let Some(sym) = self.resolved.lookup_ref(p.name.span) {
                let pty = self.types.symbol_types.get(&sym).cloned().unwrap_or(Ty::Unknown);
                self.register_binding(sym, p.name.name.clone(), &pty, None, None, None);
            }
        }

        self.analyze_block(&op.body);
        self.pop_scope();
    }

    fn analyze_block(&mut self, block: &Block) {
        self.push_scope();
        for stmt in &block.stmts {
            self.analyze_stmt(stmt);
        }
        self.pop_scope();
    }

    fn analyze_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Bind { pattern, value, .. } => {
                let origin = self.analyze_expr(value, false);
                if let PatternKind::Path(path) = &pattern.kind {
                    if path.segments.len() == 1 {
                        if let Some(sym) = self.resolved.lookup_ref(path.segments[0].span) {
                            let ty = self.types.symbol_types.get(&sym).cloned().unwrap_or(Ty::Unknown);
                            self.register_binding(
                                sym,
                                path.segments[0].name.clone(),
                                &ty,
                                origin.arena,
                                origin.lease,
                                origin.category,
                            );
                            // Track persistent borrow if initialized directly from `&x` or `&mut x`.
                            if let ExprKind::Unary { op: UnaryOp::Ref | UnaryOp::MutRef, expr: inner } = &value.kind {
                                self.apply_borrow(inner, matches!(value.kind, ExprKind::Unary { op: UnaryOp::MutRef, .. }), value.span);
                            }
                        }
                    }
                }
            }
            StmtKind::Var { name, value, .. } => {
                let origin = self.analyze_expr(value, false);
                if let Some(sym) = self.resolved.lookup_ref(name.span) {
                    let ty = self.types.symbol_types.get(&sym).cloned().unwrap_or(Ty::Unknown);
                    self.register_binding(
                        sym,
                        name.name.clone(),
                        &ty,
                        origin.arena,
                        origin.lease,
                        origin.category,
                    );
                }
            }
            StmtKind::Assign { target, value, .. } => {
                let origin = self.analyze_expr(value, false);
                // Re-initializing a moved variable restores it to Live.
                if let ExprKind::Ident(_) = &target.kind {
                    if let Some(sym) = self.resolved.lookup_ref(target.span) {
                        if let Some(meta) = self.bindings.get(&sym).cloned() {
                            // Escape check: arena value cannot outlive its arena scope!
                            if let Some(aid) = origin.arena {
                                let arena_depth = *self.arena_depths.get(&aid).unwrap_or(&0);
                                if meta.scope_depth < arena_depth {
                                    self.diagnostics.push(
                                        Diagnostic::error(
                                            "E0604",
                                            value.span,
                                            format!(
                                                "arena-allocated value escapes its arena scope into outer binding '{}'",
                                                meta.name
                                            ),
                                        )
                                        .with_root_cause("bump-arena memory is reset when leaving its 'arena' block")
                                        .with_suggestion("keep the value inside the arena block or copy it to owned heap memory"),
                                    );
                                }
                            }
                            // Escape check: external lease cannot outlive its lease block!
                            if let Some(lid) = origin.lease {
                                let lease_depth = *self.lease_depths.get(&lid).unwrap_or(&0);
                                if meta.scope_depth < lease_depth {
                                    self.diagnostics.push(
                                        Diagnostic::error(
                                            "E0605",
                                            value.span,
                                            format!(
                                                "leased external resource escapes its 'lease' block into outer binding '{}'",
                                                meta.name
                                            ),
                                        )
                                        .with_root_cause("external leases are deterministically released at block exit")
                                        .with_suggestion("use the leased handle inside its 'lease' block or widen the lease scope"),
                                    );
                                }
                            }
                        }
                        if let Some(meta) = self.bindings.get_mut(&sym) {
                            meta.state = OwnState::Live;
                            meta.arena_origin = origin.arena;
                            meta.lease_origin = origin.lease;
                        }
                    }
                } else {
                    self.analyze_expr(target, false);
                }
            }
            StmtKind::When { branches, else_block } => {
                let before = self.bindings.clone();
                let mut branch_states = Vec::new();
                for (cond, blk) in branches {
                    self.analyze_expr(cond, false);
                    let snap = self.bindings.clone();
                    self.analyze_block(blk);
                    branch_states.push(self.bindings.clone());
                    self.bindings = snap;
                }
                if let Some(eb) = else_block {
                    let snap = self.bindings.clone();
                    self.analyze_block(eb);
                    branch_states.push(self.bindings.clone());
                    self.bindings = snap;
                }
                // Conservative merge: if moved/dropped in any branch, mark moved/dropped after.
                for (sym, prev_meta) in before {
                    let mut merged = prev_meta.state.clone();
                    for bs in &branch_states {
                        if let Some(bm) = bs.get(&sym) {
                            match &bm.state {
                                OwnState::Moved(sp) => merged = OwnState::Moved(*sp),
                                OwnState::Dropped(sp) => merged = OwnState::Dropped(*sp),
                                _ => {}
                            }
                        }
                    }
                    if let Some(cur) = self.bindings.get_mut(&sym) {
                        cur.state = merged;
                    }
                }
            }
            StmtKind::Match { subject, arms } => {
                self.analyze_expr(subject, false);
                for arm in arms {
                    let snap = self.bindings.clone();
                    if let Some(g) = &arm.guard {
                        self.analyze_expr(g, false);
                    }
                    match &arm.body {
                        CaseBody::Block(b) => self.analyze_block(b),
                        CaseBody::Expr(e) => {
                            self.analyze_expr(e, false);
                        }
                    }
                    self.bindings = snap;
                }
            }
            StmtKind::Loop(kind, body) => {
                match kind {
                    LoopKind::Forever => {}
                    LoopKind::While(c) => {
                        self.analyze_expr(c, false);
                    }
                    LoopKind::ForIn { iter, .. } => {
                        self.analyze_expr(iter, false);
                    }
                }
                self.analyze_block(body);
            }
            StmtKind::Arena { name, size, body } => {
                if let Some(sz) = size {
                    self.analyze_expr(sz, false);
                }
                let aid = ArenaId(self.next_arena);
                self.next_arena += 1;
                self.push_scope();
                let depth = self.current_depth();
                self.arena_stack.push(aid);
                self.arena_depths.insert(aid, depth);
                if let Some(sym) = self.resolved.lookup_ref(name.span) {
                    self.register_binding(
                        sym,
                        name.name.clone(),
                        &Ty::Unit,
                        Some(aid),
                        None,
                        Some(MemoryCategory::Arena),
                    );
                }
                for s in &body.stmts {
                    self.analyze_stmt(s);
                }
                self.arena_stack.pop();
                self.pop_scope();
            }
            StmtKind::Lease { name, value, body } => {
                self.analyze_expr(value, false);
                let lid = LeaseId(self.next_lease);
                self.next_lease += 1;
                self.push_scope();
                let depth = self.current_depth();
                self.lease_stack.push(lid);
                self.lease_depths.insert(lid, depth);
                if let Some(sym) = self.resolved.lookup_ref(name.span) {
                    let ty = self.types.symbol_types.get(&sym).cloned().unwrap_or(Ty::Unknown);
                    self.register_binding(
                        sym,
                        name.name.clone(),
                        &ty,
                        None,
                        Some(lid),
                        Some(MemoryCategory::ExternalLease),
                    );
                }
                for s in &body.stmts {
                    self.analyze_stmt(s);
                }
                self.lease_stack.pop();
                self.pop_scope();
            }
            StmtKind::Give(Some(expr)) => {
                let origin = self.analyze_expr(expr, false);
                if let Some(aid) = origin.arena {
                    if self.arena_stack.contains(&aid) {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0604",
                                expr.span,
                                "cannot return arena-allocated value from inside its 'arena' block",
                            )
                            .with_root_cause("the arena is reset automatically when returning")
                            .with_suggestion("allocate the returned value on the stack or owned heap instead"),
                        );
                    }
                }
                if let Some(lid) = origin.lease {
                    if self.lease_stack.contains(&lid) {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0605",
                                expr.span,
                                "cannot return leased external resource outside its 'lease' block",
                            )
                            .with_root_cause("external leases must be deterministically released with LeaseRelease")
                            .with_suggestion("return an extracted CXW-owned value instead of the raw lease handle"),
                        );
                    }
                }
            }
            StmtKind::Fail(expr) => {
                self.analyze_expr(expr, false);
            }
            StmtKind::Drop(expr) => {
                if let ExprKind::Ident(ref name) = expr.kind {
                    if let Some(sym) = self.resolved.lookup_ref(expr.span) {
                        if let Some(meta) = self.bindings.get(&sym).cloned() {
                            match meta.state {
                                OwnState::Moved(mspan) => {
                                    self.diagnostics.push(
                                        Diagnostic::error(
                                            "E0601",
                                            expr.span,
                                            format!("cannot drop moved value '{}'", name),
                                        )
                                        .with_note(Some(mspan), "value was moved here"),
                                    );
                                }
                                OwnState::Dropped(dspan) => {
                                    self.diagnostics.push(
                                        Diagnostic::error(
                                            "E0602",
                                            expr.span,
                                            format!("double drop of value '{}'", name),
                                        )
                                        .with_note(Some(dspan), "value was already dropped here"),
                                    );
                                }
                                OwnState::BorrowedShared(_) | OwnState::BorrowedMut(_) => {
                                    self.diagnostics.push(
                                        Diagnostic::error(
                                            "E0603",
                                            expr.span,
                                            format!("cannot drop '{}' while it is borrowed", name),
                                        )
                                        .with_suggestion("ensure all borrows end before calling 'drop'"),
                                    );
                                }
                                OwnState::Live => {
                                    if let Some(m) = self.bindings.get_mut(&sym) {
                                        m.state = OwnState::Dropped(expr.span);
                                        self.drop_count += 1;
                                    }
                                }
                            }
                        }
                    }
                } else {
                    self.analyze_expr(expr, false);
                }
            }
            StmtKind::Expr(e) => {
                self.analyze_expr(e, false);
            }
            StmtKind::Give(None) | StmtKind::Stop | StmtKind::Skip => {}
        }
    }

    fn apply_borrow(&mut self, inner: &Expr, is_mut: bool, borrow_span: Span) {
        if let ExprKind::Ident(ref name) = inner.kind {
            if let Some(sym) = self.resolved.lookup_ref(inner.span) {
                if let Some(meta) = self.bindings.get_mut(&sym) {
                    match &meta.state {
                        OwnState::Moved(mspan) => {
                            let ms = *mspan;
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0601",
                                    borrow_span,
                                    format!("cannot borrow moved value '{}'", name),
                                )
                                .with_note(Some(ms), "value was moved here"),
                            );
                        }
                        OwnState::Dropped(dspan) => {
                            let ds = *dspan;
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0602",
                                    borrow_span,
                                    format!("cannot borrow dropped value '{}'", name),
                                )
                                .with_note(Some(ds), "value was dropped here"),
                            );
                        }
                        OwnState::BorrowedMut(bspan) => {
                            let bs = *bspan;
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0603",
                                    borrow_span,
                                    format!("cannot borrow '{}' while mutably borrowed", name),
                                )
                                .with_root_cause("CXW forbids aliasing mutable references to prevent data races")
                                .with_note(Some(bs), "previous mutable borrow occurred here"),
                            );
                        }
                        OwnState::BorrowedShared(_) if is_mut => {
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0603",
                                    borrow_span,
                                    format!("cannot mutably borrow '{}' while immutably borrowed", name),
                                )
                                .with_root_cause("mutable borrows require exclusive access"),
                            );
                        }
                        OwnState::BorrowedShared(n) => {
                            meta.state = OwnState::BorrowedShared(n + 1);
                        }
                        OwnState::Live => {
                            meta.state = if is_mut {
                                OwnState::BorrowedMut(borrow_span)
                            } else {
                                OwnState::BorrowedShared(1)
                            };
                        }
                    }
                }
            }
        }
    }

    fn analyze_expr(&mut self, expr: &Expr, force_move: bool) -> ExprOrigin {
        match &expr.kind {
            ExprKind::Ident(name) => {
                if let Some(sym) = self.resolved.lookup_ref(expr.span) {
                    if let Some(meta) = self.bindings.get(&sym).cloned() {
                        match meta.state {
                            OwnState::Moved(mspan) => {
                                self.diagnostics.push(
                                    Diagnostic::error(
                                        "E0601",
                                        expr.span,
                                        format!("use of moved value '{}'", name),
                                    )
                                    .with_root_cause("non-Copy values can only be consumed once")
                                    .with_note(Some(mspan), "value was moved here"),
                                );
                            }
                            OwnState::Dropped(dspan) => {
                                self.diagnostics.push(
                                    Diagnostic::error(
                                        "E0602",
                                        expr.span,
                                        format!("use of dropped value '{}'", name),
                                    )
                                    .with_root_cause("value was deterministically destroyed via 'drop'")
                                    .with_note(Some(dspan), "value was dropped here"),
                                );
                            }
                            OwnState::BorrowedMut(bspan) if force_move => {
                                self.diagnostics.push(
                                    Diagnostic::error(
                                        "E0603",
                                        expr.span,
                                        format!("cannot move '{}' while mutably borrowed", name),
                                    )
                                    .with_note(Some(bspan), "mutable borrow occurred here"),
                                );
                            }
                            OwnState::BorrowedShared(_) if force_move => {
                                self.diagnostics.push(
                                    Diagnostic::error(
                                        "E0603",
                                        expr.span,
                                        format!("cannot move '{}' while borrowed", name),
                                    ),
                                );
                            }
                            _ => {
                                if force_move && !meta.is_copy {
                                    if let Some(m) = self.bindings.get_mut(&sym) {
                                        m.state = OwnState::Moved(expr.span);
                                    }
                                }
                            }
                        }
                        return ExprOrigin {
                            arena: meta.arena_origin,
                            lease: meta.lease_origin,
                            category: Some(meta.category),
                        };
                    }
                }
                ExprOrigin::default()
            }
            ExprKind::Unary { op: UnaryOp::Move, expr: inner } => {
                self.analyze_expr(inner, true)
            }
            ExprKind::Unary { op: UnaryOp::Ref, expr: inner } => {
                self.analyze_expr(inner, false)
            }
            ExprKind::Unary { op: UnaryOp::MutRef, expr: inner } => {
                self.analyze_expr(inner, false)
            }
            ExprKind::Unary { expr: inner, .. } => self.analyze_expr(inner, false),
            ExprKind::Call { callee, args, .. } => {
                // Detect `arena_handle.alloc(...)` / `arena_handle.alloc_slice(...)`
                if let ExprKind::Field { target, field } = &callee.kind {
                    if matches!(field.name.as_str(), "alloc" | "alloc_slice") {
                        let base_origin = self.analyze_expr(target, false);
                        if let Some(aid) = base_origin.arena {
                            self.arena_allocs
                                .insert((expr.span.source.0, expr.span.start, expr.span.end), aid);
                            for a in args {
                                self.analyze_expr(&a.value, false);
                            }
                            return ExprOrigin {
                                arena: Some(aid),
                                lease: None,
                                category: Some(MemoryCategory::Arena),
                            };
                        }
                    }
                }
                self.analyze_expr(callee, false);
                for a in args {
                    self.analyze_expr(&a.value, false);
                }
                ExprOrigin::default()
            }
            ExprKind::Field { target, .. } | ExprKind::OptionalField { target, .. } => {
                self.analyze_expr(target, false)
            }
            ExprKind::Binary { left, right, .. } => {
                self.analyze_expr(left, false);
                self.analyze_expr(right, false);
                ExprOrigin::default()
            }
            ExprKind::Cast { expr: inner, .. }
            | ExprKind::Is { expr: inner, .. }
            | ExprKind::TryProp(inner) => self.analyze_expr(inner, false),
            ExprKind::Index { target, index } => {
                let base = self.analyze_expr(target, false);
                self.analyze_expr(index, false);
                base
            }
            ExprKind::Tuple(es) | ExprKind::Array(es) => {
                let mut origin = ExprOrigin::default();
                for e in es {
                    let eo = self.analyze_expr(e, false);
                    if eo.arena.is_some() {
                        origin.arena = eo.arena;
                    }
                    if eo.lease.is_some() {
                        origin.lease = eo.lease;
                    }
                }
                origin
            }
            ExprKind::Interpolated(parts) => {
                for p in parts {
                    if let TextPart::Expr(e) = p {
                        self.analyze_expr(e, false);
                    }
                }
                ExprOrigin::default()
            }
            _ => ExprOrigin::default(),
        }
    }
}

/// Ensures `SymbolKind` is referenced so future checks stay seamless.
#[allow(dead_code)]
fn _is_trackable(kind: SymbolKind) -> bool {
    matches!(kind, SymbolKind::Local | SymbolKind::Var | SymbolKind::Param)
}
