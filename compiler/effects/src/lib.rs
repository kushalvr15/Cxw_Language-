//! CXW Phase 2 effect tracking, async/await validation, and capability/grant verification.

use cxw_ast::*;
use cxw_diagnostics::{Diagnostic, DiagnosticBag};
use cxw_resolver::{ResolvedProgram, SymbolId, SymbolKind};
use cxw_types::TypeTable;
use std::collections::{BTreeMap, BTreeSet};

/// Capability requirement summary.
#[derive(Debug, Clone)]
pub struct CapDef {
    pub sym: SymbolId,
    pub name: String,
    pub required_methods: BTreeMap<String, usize>, // method name -> param count
}

/// Output of Phase 2 effect & capability verification.
#[derive(Debug)]
pub struct EffectReport {
    pub caps: BTreeMap<SymbolId, CapDef>,
    pub granted_pairs: BTreeSet<(String, String)>, // (cap_name, target_name)
    pub diagnostics: DiagnosticBag,
}

/// Verifies declared effect propagation, `async`/`await` legality,
/// and `cap`/`grant` conformance across all resolved modules.
pub fn check_effects(resolved: &ResolvedProgram, types: &TypeTable) -> EffectReport {
    let mut checker = EffectChecker {
        resolved,
        types,
        caps: BTreeMap::new(),
        granted_pairs: BTreeSet::new(),
        diagnostics: DiagnosticBag::new(),
    };

    checker.collect_caps();
    checker.validate_grants();
    checker.check_all_bodies();

    EffectReport {
        caps: checker.caps,
        granted_pairs: checker.granted_pairs,
        diagnostics: checker.diagnostics,
    }
}

struct EffectChecker<'a> {
    resolved: &'a ResolvedProgram,
    types: &'a TypeTable,
    caps: BTreeMap<SymbolId, CapDef>,
    granted_pairs: BTreeSet<(String, String)>,
    diagnostics: DiagnosticBag,
}

impl<'a> EffectChecker<'a> {
    fn collect_caps(&mut self) {
        for module in &self.resolved.modules {
            for item in &module.program.items {
                if let TopItemKind::Cap(cap) = &item.kind {
                    if let Some(sym) = self.resolved.lookup_ref(cap.name.span) {
                        let mut required_methods = BTreeMap::new();
                        for sig in &cap.methods {
                            required_methods.insert(sig.name.name.clone(), sig.params.len());
                        }
                        self.caps.insert(
                            sym,
                            CapDef {
                                sym,
                                name: cap.name.name.clone(),
                                required_methods,
                            },
                        );
                    }
                }
            }
        }
    }

    fn validate_grants(&mut self) {
        for module in &self.resolved.modules {
            for item in &module.program.items {
                if let TopItemKind::Grant(grant) = &item.kind {
                    let cap_sym_opt = match &grant.capability.kind {
                        TypeExprKind::Named { path, .. } => self.resolved.lookup_ref(path.span),
                        _ => None,
                    };

                    let Some(cap_sym) = cap_sym_opt else {
                        continue;
                    };
                    let cap_info = self.resolved.symbol(cap_sym);
                    if !cap_info.kind.is_cap() {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0503",
                                grant.capability.span,
                                format!("'{}' is not a capability ('cap')", cap_info.name),
                            )
                            .with_suggestion("declare it with 'cap' before using it in 'grant'"),
                        );
                        continue;
                    }

                    let target_name = fmt_target_name(&grant.target);
                    self.granted_pairs
                        .insert((cap_info.name.clone(), target_name.clone()));

                    if let Some(def) = self.caps.get(&cap_sym) {
                        let mut impl_methods = BTreeMap::new();
                        for m in &grant.methods {
                            impl_methods.insert(m.sig.name.name.clone(), m.sig.params.len());
                        }
                        for (req_name, req_arity) in &def.required_methods {
                            match impl_methods.get(req_name) {
                                None => {
                                    self.diagnostics.push(
                                        Diagnostic::error(
                                            "E0504",
                                            grant.span,
                                            format!(
                                                "grant of '{}' for '{}' is missing required method '{}'",
                                                def.name, target_name, req_name
                                            ),
                                        )
                                        .with_suggestion(format!("implement 'op {}(...)' inside this grant block", req_name)),
                                    );
                                }
                                Some(actual_arity) if actual_arity != req_arity => {
                                    self.diagnostics.push(
                                        Diagnostic::error(
                                            "E0504",
                                            grant.span,
                                            format!(
                                                "method '{}' in grant of '{}' for '{}' has {} parameter(s), expected {}",
                                                req_name, def.name, target_name, actual_arity, req_arity
                                            ),
                                        )
                                        .with_suggestion("match the capability signature parameter list"),
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }

    fn check_all_bodies(&mut self) {
        for module in &self.resolved.modules {
            for item in &module.program.items {
                match &item.kind {
                    TopItemKind::Op(op) => {
                        let effs: BTreeSet<String> =
                            op.sig.effects.iter().map(|p| p.joined()).collect();
                        self.check_block(&op.body, &op.sig.name.name, op.sig.mode, &effs);
                    }
                    TopItemKind::Entity(e) => {
                        for m in &e.members {
                            if let EntityMember::Method { op, .. } = m {
                                let effs: BTreeSet<String> =
                                    op.sig.effects.iter().map(|p| p.joined()).collect();
                                self.check_block(&op.body, &op.sig.name.name, op.sig.mode, &effs);
                            }
                        }
                    }
                    TopItemKind::Grant(g) => {
                        for op in &g.methods {
                            let effs: BTreeSet<String> =
                                op.sig.effects.iter().map(|p| p.joined()).collect();
                            self.check_block(&op.body, &op.sig.name.name, op.sig.mode, &effs);
                        }
                    }
                    TopItemKind::GpuKernel(k) => {
                        let effs = BTreeSet::new();
                        self.check_block(&k.body, &k.name.name, OpMode::Gpu, &effs);
                    }
                    _ => {}
                }
            }
        }
    }

    fn check_block(
        &mut self,
        block: &Block,
        fn_name: &str,
        mode: OpMode,
        allowed_effects: &BTreeSet<String>,
    ) {
        for stmt in &block.stmts {
            self.check_stmt(stmt, fn_name, mode, allowed_effects);
        }
    }

    fn check_stmt(
        &mut self,
        stmt: &Stmt,
        fn_name: &str,
        mode: OpMode,
        allowed_effects: &BTreeSet<String>,
    ) {
        match &stmt.kind {
            StmtKind::Bind { value, .. }
            | StmtKind::Var { value, .. }
            | StmtKind::Fail(value)
            | StmtKind::Drop(value)
            | StmtKind::Expr(value) => self.check_expr(value, fn_name, mode, allowed_effects),
            StmtKind::Assign { target, value, .. } => {
                self.check_expr(target, fn_name, mode, allowed_effects);
                self.check_expr(value, fn_name, mode, allowed_effects);
            }
            StmtKind::When { branches, else_block } => {
                for (c, b) in branches {
                    self.check_expr(c, fn_name, mode, allowed_effects);
                    self.check_block(b, fn_name, mode, allowed_effects);
                }
                if let Some(eb) = else_block {
                    self.check_block(eb, fn_name, mode, allowed_effects);
                }
            }
            StmtKind::Match { subject, arms } => {
                self.check_expr(subject, fn_name, mode, allowed_effects);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        self.check_expr(g, fn_name, mode, allowed_effects);
                    }
                    match &arm.body {
                        CaseBody::Block(b) => self.check_block(b, fn_name, mode, allowed_effects),
                        CaseBody::Expr(e) => self.check_expr(e, fn_name, mode, allowed_effects),
                    }
                }
            }
            StmtKind::Loop(kind, body) => {
                match kind {
                    LoopKind::Forever => {}
                    LoopKind::While(e) | LoopKind::ForIn { iter: e, .. } => {
                        self.check_expr(e, fn_name, mode, allowed_effects);
                    }
                }
                self.check_block(body, fn_name, mode, allowed_effects);
            }
            StmtKind::Arena { size, body, .. } => {
                if let Some(s) = size {
                    self.check_expr(s, fn_name, mode, allowed_effects);
                }
                self.check_block(body, fn_name, mode, allowed_effects);
            }
            StmtKind::Lease { value, body, .. } => {
                self.check_expr(value, fn_name, mode, allowed_effects);
                self.check_block(body, fn_name, mode, allowed_effects);
            }
            StmtKind::Give(Some(e)) => self.check_expr(e, fn_name, mode, allowed_effects),
            StmtKind::Give(None) | StmtKind::Stop | StmtKind::Skip => {}
        }
    }

    fn check_expr(
        &mut self,
        expr: &Expr,
        fn_name: &str,
        mode: OpMode,
        allowed_effects: &BTreeSet<String>,
    ) {
        match &expr.kind {
            ExprKind::Unary { op, expr: inner } => {
                if *op == UnaryOp::Await && mode != OpMode::Async {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0502",
                            expr.span,
                            format!("'await' cannot be used inside non-async operation '{}'", fn_name),
                        )
                        .with_suggestion(format!("mark '{}' as 'async op'", fn_name)),
                    );
                }
                self.check_expr(inner, fn_name, mode, allowed_effects);
            }
            ExprKind::Call { callee, args, .. } => {
                if let Some(sym) = self.resolved.lookup_ref(callee.span) {
                    if let Some(sig) = self.types.fn_sigs.get(&sym) {
                        for req_eff in &sig.effects {
                            if !allowed_effects.contains(req_eff) {
                                self.diagnostics.push(
                                    Diagnostic::error(
                                        "E0501",
                                        expr.span,
                                        format!(
                                            "calling '{}' requires effect '{}', not declared by '{}'",
                                            sig.name, req_eff, fn_name
                                        ),
                                    )
                                    .with_root_cause("CXW tracks side effects explicitly via 'with' clauses")
                                    .with_suggestion(format!(
                                        "add 'with {}' to operation '{}'",
                                        req_eff, fn_name
                                    )),
                                );
                            }
                        }
                        if sig.is_extern && !allowed_effects.contains("unsafe_abi") {
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0501",
                                    expr.span,
                                    format!(
                                        "calling extern ABI function '{}' requires effect 'unsafe_abi'",
                                        sig.name
                                    ),
                                )
                                .with_root_cause("foreign ABI calls must be explicitly marked at the boundary")
                                .with_suggestion(format!("add 'with unsafe_abi' to '{}'", fn_name)),
                            );
                        }
                        if sig.mode == OpMode::Async && mode != OpMode::Async {
                            self.diagnostics.push(
                                Diagnostic::warning(
                                    "W0502",
                                    expr.span,
                                    format!(
                                        "calling async operation '{}' from sync operation '{}' returns a future without awaiting",
                                        sig.name, fn_name
                                    ),
                                ),
                            );
                        }
                    }
                    if self.resolved.symbol(sym).kind == SymbolKind::ExternOp
                        && !allowed_effects.contains("unsafe_abi")
                    {
                        // Avoid duplicate diagnostic if already checked via fn_sigs above.
                        if !self.types.fn_sigs.contains_key(&sym) {
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0501",
                                    expr.span,
                                    format!("calling extern operation requires effect 'unsafe_abi' in '{}'", fn_name),
                                ),
                            );
                        }
                    }
                }
                self.check_expr(callee, fn_name, mode, allowed_effects);
                for a in args {
                    self.check_expr(&a.value, fn_name, mode, allowed_effects);
                }
            }
            ExprKind::Binary { left, right, .. } => {
                self.check_expr(left, fn_name, mode, allowed_effects);
                self.check_expr(right, fn_name, mode, allowed_effects);
            }
            ExprKind::Cast { expr: inner, .. }
            | ExprKind::Is { expr: inner, .. }
            | ExprKind::Field { target: inner, .. }
            | ExprKind::OptionalField { target: inner, .. }
            | ExprKind::TryProp(inner) => self.check_expr(inner, fn_name, mode, allowed_effects),
            ExprKind::Index { target, index } => {
                self.check_expr(target, fn_name, mode, allowed_effects);
                self.check_expr(index, fn_name, mode, allowed_effects);
            }
            ExprKind::Tuple(es) | ExprKind::Array(es) => {
                for e in es {
                    self.check_expr(e, fn_name, mode, allowed_effects);
                }
            }
            ExprKind::Interpolated(parts) => {
                for p in parts {
                    if let TextPart::Expr(e) = p {
                        self.check_expr(e, fn_name, mode, allowed_effects);
                    }
                }
            }
            ExprKind::Int { .. }
            | ExprKind::Float { .. }
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Char(_)
            | ExprKind::Text(_)
            | ExprKind::Ident(_)
            | ExprKind::SelfVal => {}
        }
    }
}

fn fmt_target_name(te: &TypeExpr) -> String {
    match &te.kind {
        TypeExprKind::Named { path, args } => {
            if args.is_empty() {
                path.joined()
            } else {
                format!(
                    "{}[{}]",
                    path.joined(),
                    args.iter().map(fmt_target_name).collect::<Vec<_>>().join(", ")
                )
            }
        }
        _ => "<type>".to_string(),
    }
}
