//! Lowers resolved, type-checked, and memory-analyzed CXW ASTs into canonical `.cxw.ir`.

use crate::*;
use cxw_ast::*;
use cxw_diagnostics::Span;
use cxw_memory::is_copy_type;
use cxw_resolver::{ResolvedProgram, SymbolKind};
use cxw_types::{FloatTy, IntTy, Ty, TypeTable};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
enum ConstVal {
    Int(i128),
    Bool(bool),
    Text(String),
}

/// Lowers all modules in a [`ResolvedProgram`] into a single deterministic [`IrModule`].
pub fn lower_to_ir(resolved: &ResolvedProgram, types: &TypeTable) -> IrModule {
    let mut functions = Vec::new();

    // Process modules in deterministic sorted order by unit name.
    let mut mod_ids: Vec<_> = resolved.module_by_name.values().copied().collect();
    mod_ids.sort_by_key(|m| &resolved.module(*m).name);

    // Pre-collect compile-time constant values so cross-module `mod.CONST` lowers accurately.
    let mut const_vals: BTreeMap<cxw_resolver::SymbolId, ConstVal> = BTreeMap::new();
    for &mid in &mod_ids {
        for item in &resolved.module(mid).program.items {
            if let TopItemKind::Const(c) = &item.kind {
                if let Some(sym) = resolved.lookup_ref(c.name.span) {
                    let cv = match &c.value.kind {
                        ExprKind::Int { raw, .. } => raw.parse::<i128>().ok().map(ConstVal::Int),
                        ExprKind::Unary { op: UnaryOp::Neg, expr: inner } => match &inner.kind {
                            ExprKind::Int { raw, .. } => raw.parse::<i128>().ok().map(|n| ConstVal::Int(-n)),
                            _ => None,
                        },
                        ExprKind::Bool(b) => Some(ConstVal::Bool(*b)),
                        ExprKind::Text(s) => Some(ConstVal::Text(s.clone())),
                        _ => None,
                    };
                    if let Some(val) = cv {
                        const_vals.insert(sym, val);
                    }
                }
            }
        }
    }

    for mid in mod_ids {
        let module = resolved.module(mid);
        let prefix = module.name.replace('.', "::");
        for item in &module.program.items {
            match &item.kind {
                TopItemKind::Op(op) => {
                    let mut builder = FnBuilder::new(
                        format!("{}::{}", prefix, op.sig.name.name),
                        false,
                        resolved,
                        types,
                        &const_vals,
                    );
                    functions.push(builder.lower_op(op));
                }
                TopItemKind::Entity(e) => {
                    for m in &e.members {
                        if let EntityMember::Method { op, .. } = m {
                            let mut builder = FnBuilder::new(
                                format!("{}::{}::{}", prefix, e.name.name, op.sig.name.name),
                                false,
                                resolved,
                                types,
                                &const_vals,
                            );
                            functions.push(builder.lower_op(op));
                        }
                    }
                }
                TopItemKind::GpuKernel(k) => {
                    let mut builder = FnBuilder::new(
                        format!("{}::{}", prefix, k.name.name),
                        true,
                        resolved,
                        types,
                        &const_vals,
                    );
                    functions.push(builder.lower_gpu_kernel(k));
                }
                _ => {}
            }
        }
    }

    functions.sort_by(|a, b| a.name.cmp(&b.name));

    IrModule {
        format_version: "0.1",
        functions,
    }
}

fn lower_ty(ty: &Ty) -> IrType {
    match ty {
        Ty::Unit | Ty::Never => IrType::Void,
        Ty::Bool => IrType::Bool,
        Ty::Char => IrType::Char,
        Ty::Text => IrType::Text,
        Ty::Int(i) => match i {
            IntTy::I8 => IrType::I8,
            IntTy::I16 => IrType::I16,
            IntTy::I32 => IrType::I32,
            IntTy::I64 => IrType::I64,
            IntTy::I128 => IrType::I128,
            IntTy::U8 => IrType::U8,
            IntTy::U16 => IrType::U16,
            IntTy::U32 => IrType::U32,
            IntTy::U64 => IrType::U64,
            IntTy::U128 => IrType::U128,
            IntTy::Isize => IrType::Isize,
            IntTy::Usize => IrType::Usize,
        },
        Ty::Float(FloatTy::F32) => IrType::F32,
        Ty::Float(FloatTy::F64) => IrType::F64,
        Ty::Borrow { kind: BorrowKind::Lease, inner } => IrType::Lease(Box::new(lower_ty(inner))),
        Ty::Borrow { inner, .. } => IrType::Ptr(Box::new(lower_ty(inner))),
        Ty::Tensor(inner) => IrType::Tensor(Box::new(lower_ty(inner))),
        Ty::Tuple(elems) => IrType::Tuple(elems.iter().map(lower_ty).collect()),
        Ty::Named { name, .. } => IrType::Named(name.clone()),
        Ty::Result { ok, .. } => lower_ty(ok),
        Ty::Optional(inner) => lower_ty(inner),
        _ => IrType::I64,
    }
}

fn loc_of(span: Span) -> Option<DebugLoc> {
    Some(DebugLoc {
        file_id: span.source.0,
        start: span.start,
    })
}

struct ScopeCleanups {
    drops: Vec<ValueId>,
    arenas: Vec<ValueId>,
    leases: Vec<ValueId>,
}

struct FnBuilder<'a> {
    name: String,
    is_gpu_kernel: bool,
    resolved: &'a ResolvedProgram,
    types: &'a TypeTable,
    const_vals: &'a BTreeMap<cxw_resolver::SymbolId, ConstVal>,
    blocks: Vec<BasicBlock>,
    cur_bb: BlockId,
    next_val: u32,
    next_arena: u32,
    locals: BTreeMap<String, ValueId>,
    local_tys: BTreeMap<String, IrType>,
    cleanups: Vec<ScopeCleanups>,
    loop_stack: Vec<(BlockId, BlockId)>, // (continue_bb, break_bb)
}

impl<'a> FnBuilder<'a> {
    fn new(
        name: String,
        is_gpu_kernel: bool,
        resolved: &'a ResolvedProgram,
        types: &'a TypeTable,
        const_vals: &'a BTreeMap<cxw_resolver::SymbolId, ConstVal>,
    ) -> Self {
        let entry = BasicBlock {
            id: BlockId(0),
            label: "entry".into(),
            insts: Vec::new(),
            terminator: Terminator::Unreachable,
        };
        Self {
            name,
            is_gpu_kernel,
            resolved,
            types,
            const_vals,
            blocks: vec![entry],
            cur_bb: BlockId(0),
            next_val: 0,
            next_arena: 0,
            locals: BTreeMap::new(),
            local_tys: BTreeMap::new(),
            cleanups: vec![ScopeCleanups {
                drops: Vec::new(),
                arenas: Vec::new(),
                leases: Vec::new(),
            }],
            loop_stack: Vec::new(),
        }
    }

    fn fresh_val(&mut self) -> ValueId {
        let id = ValueId(self.next_val);
        self.next_val += 1;
        id
    }

    fn new_block(&mut self, label: impl Into<String>) -> BlockId {
        let id = BlockId(self.blocks.len() as u32);
        self.blocks.push(BasicBlock {
            id,
            label: label.into(),
            insts: Vec::new(),
            terminator: Terminator::Unreachable,
        });
        id
    }

    fn emit(&mut self, ty: IrType, op: IrOp, loc: Option<DebugLoc>) -> ValueId {
        let dst = self.fresh_val();
        self.blocks[self.cur_bb.0 as usize].insts.push(IrInst {
            dst: Some(dst),
            ty,
            op,
            loc,
        });
        dst
    }

    fn emit_void(&mut self, op: IrOp, loc: Option<DebugLoc>) {
        self.blocks[self.cur_bb.0 as usize].insts.push(IrInst {
            dst: None,
            ty: IrType::Void,
            op,
            loc,
        });
    }

    fn set_term(&mut self, term: Terminator) {
        self.blocks[self.cur_bb.0 as usize].terminator = term;
    }

    fn is_terminated(&self) -> bool {
        !matches!(self.blocks[self.cur_bb.0 as usize].terminator, Terminator::Unreachable)
    }

    fn emit_scope_cleanup(&mut self, depth_idx: usize, loc: Option<DebugLoc>) {
        let (drops, arenas, leases) = {
            let s = &self.cleanups[depth_idx];
            (s.drops.clone(), s.arenas.clone(), s.leases.clone())
        };
        for l in leases.into_iter().rev() {
            self.emit_void(IrOp::LeaseRelease { lease: l }, loc);
        }
        for d in drops.into_iter().rev() {
            self.emit_void(IrOp::Drop { src: d }, loc);
        }
        for a in arenas.into_iter().rev() {
            self.emit_void(IrOp::ArenaReset { arena: a }, loc);
        }
    }

    fn emit_all_cleanups_for_return(&mut self, loc: Option<DebugLoc>) {
        for idx in (0..self.cleanups.len()).rev() {
            self.emit_scope_cleanup(idx, loc);
        }
    }

    fn lower_op(&mut self, op: &OpDecl) -> IrFunction {
        let mut params = Vec::new();
        for p in &op.sig.params {
            let vid = self.fresh_val();
            let pty = self
                .resolved
                .lookup_ref(p.name.span)
                .and_then(|s| self.types.symbol_types.get(&s))
                .map(lower_ty)
                .unwrap_or(IrType::I64);
            self.locals.insert(p.name.name.clone(), vid);
            self.local_tys.insert(p.name.name.clone(), pty.clone());
            params.push((vid, p.name.name.clone(), pty));
        }

        let ret_ty = self
            .resolved
            .lookup_ref(op.sig.name.span)
            .and_then(|s| self.types.fn_sigs.get(&s))
            .map(|sig| lower_ty(&sig.ret))
            .unwrap_or(IrType::Void);
        let effects = op.sig.effects.iter().map(|p| p.joined()).collect();

        for stmt in &op.body.stmts {
            if self.is_terminated() {
                break;
            }
            self.lower_stmt(stmt);
        }

        if !self.is_terminated() {
            self.emit_scope_cleanup(0, loc_of(op.span));
            self.set_term(Terminator::Ret(None));
        }

        IrFunction {
            name: self.name.clone(),
            is_gpu_kernel: self.is_gpu_kernel,
            params,
            ret_ty,
            effects,
            blocks: self.blocks.clone(),
            next_val: self.next_val,
        }
    }

    fn lower_gpu_kernel(&mut self, k: &GpuKernelDecl) -> IrFunction {
        let mut params = Vec::new();
        for p in &k.params {
            let vid = self.fresh_val();
            self.locals.insert(p.name.name.clone(), vid);
            self.local_tys.insert(p.name.name.clone(), IrType::Tensor(Box::new(IrType::F32)));
            params.push((vid, p.name.name.clone(), IrType::Tensor(Box::new(IrType::F32))));
        }
        for stmt in &k.body.stmts {
            if self.is_terminated() {
                break;
            }
            self.lower_stmt(stmt);
        }
        if !self.is_terminated() {
            self.emit_scope_cleanup(0, loc_of(k.span));
            self.set_term(Terminator::Ret(None));
        }
        IrFunction {
            name: self.name.clone(),
            is_gpu_kernel: true,
            params,
            ret_ty: IrType::Void,
            effects: Vec::new(),
            blocks: self.blocks.clone(),
            next_val: self.next_val,
        }
    }

    fn expr_ir_ty(&self, span: Span) -> IrType {
        self.types
            .expr_types
            .get(&(span.source.0, span.start, span.end))
            .map(lower_ty)
            .unwrap_or(IrType::I64)
    }

    fn lower_stmt(&mut self, stmt: &Stmt) {
        let loc = loc_of(stmt.span);
        match &stmt.kind {
            StmtKind::Bind { pattern, value, .. } => {
                let v = self.lower_expr(value);
                if let PatternKind::Path(path) = &pattern.kind {
                    if path.segments.len() == 1 {
                        let name = path.segments[0].name.clone();
                        let sym_ty = self
                            .resolved
                            .lookup_ref(path.segments[0].span)
                            .and_then(|s| self.types.symbol_types.get(&s))
                            .cloned();
                        let ir_ty = sym_ty.as_ref().map(lower_ty).unwrap_or_else(|| self.expr_ir_ty(value.span));
                        self.locals.insert(name.clone(), v);
                        self.local_tys.insert(name, ir_ty);
                        if let Some(t) = sym_ty {
                            if !is_copy_type(&t, self.types) && !matches!(t, Ty::Borrow { kind: BorrowKind::Lease, .. }) {
                                self.cleanups.last_mut().unwrap().drops.push(v);
                            }
                        }
                    }
                }
            }
            StmtKind::Var { name, value, .. } => {
                let v = self.lower_expr(value);
                let ir_ty = self.expr_ir_ty(value.span);
                let slot = self.emit(
                    IrType::Ptr(Box::new(ir_ty.clone())),
                    IrOp::StackAlloc {
                        name: name.name.clone(),
                        alloc_ty: ir_ty.clone(),
                    },
                    loc,
                );
                self.emit_void(IrOp::Store { ptr: slot, value: v }, loc);
                self.locals.insert(name.name.clone(), slot);
                self.local_tys.insert(name.name.clone(), IrType::Ptr(Box::new(ir_ty)));
            }
            StmtKind::Assign { target, op, value } => {
                let rhs = self.lower_expr(value);
                if let ExprKind::Ident(ref name) = target.kind {
                    if let Some(&slot) = self.locals.get(name) {
                        let final_val = if *op == AssignOp::Eq {
                            rhs
                        } else {
                            let elem_ty = self.expr_ir_ty(target.span);
                            let cur = self.emit(elem_ty.clone(), IrOp::Load { ptr: slot }, loc);
                            let bop = match op {
                                AssignOp::AddEq => IrBinOp::Add,
                                AssignOp::SubEq => IrBinOp::Sub,
                                AssignOp::MulEq => IrBinOp::Mul,
                                AssignOp::DivEq => IrBinOp::Div,
                                AssignOp::ModEq => IrBinOp::Rem,
                                AssignOp::AndEq => IrBinOp::BitAnd,
                                AssignOp::OrEq => IrBinOp::BitOr,
                                AssignOp::XorEq => IrBinOp::BitXor,
                                AssignOp::Eq => unreachable!(),
                            };
                            self.emit(elem_ty, IrOp::BinOp { op: bop, lhs: cur, rhs }, loc)
                        };
                        self.emit_void(IrOp::Store { ptr: slot, value: final_val }, loc);
                    }
                } else {
                    let ptr = self.lower_expr(target);
                    self.emit_void(IrOp::Store { ptr, value: rhs }, loc);
                }
            }
            StmtKind::When { branches, else_block } => {
                let merge_bb = self.new_block("when_merge");
                for (cond, blk) in branches {
                    let c = self.lower_expr(cond);
                    let then_bb = self.new_block("when_then");
                    let next_bb = self.new_block("when_next");
                    self.set_term(Terminator::CondBr {
                        cond: c,
                        then_bb,
                        else_bb: next_bb,
                    });

                    self.cur_bb = then_bb;
                    self.cleanups.push(ScopeCleanups {
                        drops: Vec::new(),
                        arenas: Vec::new(),
                        leases: Vec::new(),
                    });
                    for s in &blk.stmts {
                        if self.is_terminated() {
                            break;
                        }
                        self.lower_stmt(s);
                    }
                    let depth = self.cleanups.len() - 1;
                    if !self.is_terminated() {
                        self.emit_scope_cleanup(depth, loc);
                        self.set_term(Terminator::Br(merge_bb));
                    }
                    self.cleanups.pop();
                    self.cur_bb = next_bb;
                }
                if let Some(eb) = else_block {
                    self.cleanups.push(ScopeCleanups {
                        drops: Vec::new(),
                        arenas: Vec::new(),
                        leases: Vec::new(),
                    });
                    for s in &eb.stmts {
                        if self.is_terminated() {
                            break;
                        }
                        self.lower_stmt(s);
                    }
                    let depth = self.cleanups.len() - 1;
                    if !self.is_terminated() {
                        self.emit_scope_cleanup(depth, loc);
                        self.set_term(Terminator::Br(merge_bb));
                    }
                    self.cleanups.pop();
                } else {
                    self.set_term(Terminator::Br(merge_bb));
                }
                self.cur_bb = merge_bb;
            }
            StmtKind::Loop(kind, body) => {
                let head_bb = self.new_block("loop_head");
                let body_bb = self.new_block("loop_body");
                let exit_bb = self.new_block("loop_exit");
                self.set_term(Terminator::Br(head_bb));
                self.cur_bb = head_bb;
                match kind {
                    LoopKind::While(cond) => {
                        let c = self.lower_expr(cond);
                        self.set_term(Terminator::CondBr {
                            cond: c,
                            then_bb: body_bb,
                            else_bb: exit_bb,
                        });
                    }
                    LoopKind::Forever | LoopKind::ForIn { .. } => {
                        self.set_term(Terminator::Br(body_bb));
                    }
                }
                self.cur_bb = body_bb;
                self.loop_stack.push((head_bb, exit_bb));
                self.cleanups.push(ScopeCleanups {
                    drops: Vec::new(),
                    arenas: Vec::new(),
                    leases: Vec::new(),
                });
                for s in &body.stmts {
                    if self.is_terminated() {
                        break;
                    }
                    self.lower_stmt(s);
                }
                let depth = self.cleanups.len() - 1;
                if !self.is_terminated() {
                    self.emit_scope_cleanup(depth, loc);
                    self.set_term(Terminator::Br(head_bb));
                }
                self.cleanups.pop();
                self.loop_stack.pop();
                self.cur_bb = exit_bb;
            }
            StmtKind::Arena { name, size, body } => {
                let sz_val = size.as_ref().map(|e| self.lower_expr(e));
                let aid = self.next_arena;
                self.next_arena += 1;
                let arena_val = self.emit(
                    IrType::Arena,
                    IrOp::ArenaEnter { arena_id: aid, size: sz_val },
                    loc,
                );
                self.locals.insert(name.name.clone(), arena_val);
                self.local_tys.insert(name.name.clone(), IrType::Arena);
                self.cleanups.push(ScopeCleanups {
                    drops: Vec::new(),
                    arenas: vec![arena_val],
                    leases: Vec::new(),
                });
                for s in &body.stmts {
                    if self.is_terminated() {
                        break;
                    }
                    self.lower_stmt(s);
                }
                let depth = self.cleanups.len() - 1;
                if !self.is_terminated() {
                    self.emit_scope_cleanup(depth, loc);
                }
                self.cleanups.pop();
            }
            StmtKind::Lease { name, value, body } => {
                let res = self.lower_expr(value);
                let l_ty = IrType::Lease(Box::new(self.expr_ir_ty(value.span)));
                let lease_val = self.emit(l_ty.clone(), IrOp::LeaseAcquire { resource: res }, loc);
                self.locals.insert(name.name.clone(), lease_val);
                self.local_tys.insert(name.name.clone(), l_ty);
                self.cleanups.push(ScopeCleanups {
                    drops: Vec::new(),
                    arenas: Vec::new(),
                    leases: vec![lease_val],
                });
                for s in &body.stmts {
                    if self.is_terminated() {
                        break;
                    }
                    self.lower_stmt(s);
                }
                let depth = self.cleanups.len() - 1;
                if !self.is_terminated() {
                    self.emit_scope_cleanup(depth, loc);
                }
                self.cleanups.pop();
            }
            StmtKind::Give(opt_expr) => {
                let ret_val = opt_expr.as_ref().map(|e| self.lower_expr(e));
                self.emit_all_cleanups_for_return(loc);
                self.set_term(Terminator::Ret(ret_val));
            }
            StmtKind::Fail(expr) => {
                let err_val = self.lower_expr(expr);
                self.emit_all_cleanups_for_return(loc);
                self.set_term(Terminator::FailRet(err_val));
            }
            StmtKind::Stop => {
                if let Some(&(_, exit_bb)) = self.loop_stack.last() {
                    self.set_term(Terminator::Br(exit_bb));
                }
            }
            StmtKind::Skip => {
                if let Some(&(head_bb, _)) = self.loop_stack.last() {
                    self.set_term(Terminator::Br(head_bb));
                }
            }
            StmtKind::Drop(expr) => {
                let v = self.lower_expr(expr);
                self.emit_void(IrOp::Drop { src: v }, loc);
            }
            StmtKind::Match { subject, arms } => {
                let subj = self.lower_expr(subject);
                let merge_bb = self.new_block("match_merge");
                for arm in arms {
                    let arm_bb = self.new_block("match_arm");
                    let next_bb = self.new_block("match_next");
                    self.set_term(Terminator::Br(arm_bb));
                    self.cur_bb = arm_bb;
                    let _ = subj;
                    match &arm.body {
                        CaseBody::Block(b) => {
                            for s in &b.stmts {
                                if self.is_terminated() {
                                    break;
                                }
                                self.lower_stmt(s);
                            }
                        }
                        CaseBody::Expr(e) => {
                            self.lower_expr(e);
                        }
                    }
                    if !self.is_terminated() {
                        self.set_term(Terminator::Br(merge_bb));
                    }
                    self.cur_bb = next_bb;
                }
                self.set_term(Terminator::Br(merge_bb));
                self.cur_bb = merge_bb;
            }
            StmtKind::Expr(e) => {
                self.lower_expr(e);
            }
        }
    }

    fn lower_expr(&mut self, expr: &Expr) -> ValueId {
        let loc = loc_of(expr.span);
        let ir_ty = self.expr_ir_ty(expr.span);
        match &expr.kind {
            ExprKind::Int { raw, .. } => {
                let n = raw.parse::<i128>().unwrap_or(0);
                self.emit(ir_ty, IrOp::ConstInt(n), loc)
            }
            ExprKind::Float { raw, .. } => {
                self.emit(ir_ty, IrOp::ConstFloat(raw.clone()), loc)
            }
            ExprKind::Bool(b) => self.emit(IrType::Bool, IrOp::ConstBool(*b), loc),
            ExprKind::Text(s) => self.emit(IrType::Text, IrOp::ConstText(s.clone()), loc),
            ExprKind::Char(c) => self.emit(IrType::Char, IrOp::ConstInt(*c as i128), loc),
            ExprKind::None => self.emit(ir_ty, IrOp::ConstNone, loc),
            ExprKind::Ident(name) => {
                if let Some(&val) = self.locals.get(name) {
                    if let Some(IrType::Ptr(inner)) = self.local_tys.get(name).cloned() {
                        self.emit(*inner, IrOp::Load { ptr: val }, loc)
                    } else {
                        val
                    }
                } else if let Some(sym) = self.resolved.lookup_ref(expr.span) {
                    match self.const_vals.get(&sym) {
                        Some(ConstVal::Int(n)) => self.emit(ir_ty, IrOp::ConstInt(*n), loc),
                        Some(ConstVal::Bool(b)) => self.emit(IrType::Bool, IrOp::ConstBool(*b), loc),
                        Some(ConstVal::Text(s)) => self.emit(IrType::Text, IrOp::ConstText(s.clone()), loc),
                        None => self.emit(ir_ty, IrOp::ConstInt(0), loc),
                    }
                } else {
                    self.emit(ir_ty, IrOp::ConstInt(0), loc)
                }
            }
            ExprKind::Unary { op, expr: inner } => {
                let src = self.lower_expr(inner);
                match op {
                    UnaryOp::Neg => self.emit(ir_ty, IrOp::UnaryOp { op: IrUnaryOp::Neg, src }, loc),
                    UnaryOp::Not => self.emit(IrType::Bool, IrOp::UnaryOp { op: IrUnaryOp::Not, src }, loc),
                    UnaryOp::BitNot => self.emit(ir_ty, IrOp::UnaryOp { op: IrUnaryOp::BitNot, src }, loc),
                    UnaryOp::Move => self.emit(ir_ty, IrOp::Move { src }, loc),
                    UnaryOp::Ref => self.emit(IrType::Ptr(Box::new(ir_ty)), IrOp::BorrowShared { src }, loc),
                    UnaryOp::MutRef => self.emit(IrType::Ptr(Box::new(ir_ty)), IrOp::BorrowMut { src }, loc),
                    UnaryOp::Own => self.emit(IrType::Ptr(Box::new(ir_ty.clone())), IrOp::HeapAlloc { alloc_ty: ir_ty }, loc),
                    UnaryOp::Await | UnaryOp::Spawn => src,
                }
            }
            ExprKind::Binary { op, left, right } => {
                let lhs = self.lower_expr(left);
                let rhs = self.lower_expr(right);
                let bop = match op {
                    BinaryOp::Add => IrBinOp::Add,
                    BinaryOp::Sub => IrBinOp::Sub,
                    BinaryOp::Mul => IrBinOp::Mul,
                    BinaryOp::Div => IrBinOp::Div,
                    BinaryOp::Rem => IrBinOp::Rem,
                    BinaryOp::Pow => IrBinOp::Pow,
                    BinaryOp::Shl => IrBinOp::Shl,
                    BinaryOp::Shr => IrBinOp::Shr,
                    BinaryOp::BitAnd => IrBinOp::BitAnd,
                    BinaryOp::BitXor => IrBinOp::BitXor,
                    BinaryOp::BitOr => IrBinOp::BitOr,
                    BinaryOp::Eq => IrBinOp::Eq,
                    BinaryOp::NotEq => IrBinOp::NotEq,
                    BinaryOp::Lt => IrBinOp::Lt,
                    BinaryOp::LtEq => IrBinOp::LtEq,
                    BinaryOp::Gt => IrBinOp::Gt,
                    BinaryOp::GtEq => IrBinOp::GtEq,
                    BinaryOp::And => IrBinOp::And,
                    BinaryOp::Or => IrBinOp::Or,
                    BinaryOp::Range | BinaryOp::RangeInclusive => IrBinOp::Add,
                };
                let res_ty = if bop.is_cmp() || matches!(bop, IrBinOp::And | IrBinOp::Or) {
                    IrType::Bool
                } else {
                    ir_ty
                };
                self.emit(res_ty, IrOp::BinOp { op: bop, lhs, rhs }, loc)
            }
            ExprKind::Cast { expr: inner, .. } => {
                let src = self.lower_expr(inner);
                self.emit(ir_ty.clone(), IrOp::Cast { src, target: ir_ty }, loc)
            }
            ExprKind::Call { callee, args, .. } => {
                // Lower `arena.alloc(sz)` / `arena.alloc_slice(n)` directly to ArenaAlloc!
                if let ExprKind::Field { target, field } = &callee.kind {
                    if matches!(field.name.as_str(), "alloc" | "alloc_slice") {
                        let arena_val = self.lower_expr(target);
                        let sz = args
                            .first()
                            .map(|a| self.lower_expr(&a.value))
                            .unwrap_or_else(|| self.emit(IrType::Usize, IrOp::ConstInt(8), loc));
                        return self.emit(
                            IrType::Ptr(Box::new(ir_ty)),
                            IrOp::ArenaAlloc { arena: arena_val, size: sz },
                            loc,
                        );
                    }
                }
                let lowered_args: Vec<ValueId> = args.iter().map(|a| self.lower_expr(&a.value)).collect();
                let mut is_extern = false;
                let callee_name = if let Some(sym) = self.resolved.lookup_ref(callee.span) {
                    let info = self.resolved.symbol(sym);
                    is_extern = info.kind == SymbolKind::ExternOp;
                    if let Some(mid) = info.module {
                        format!("{}::{}", self.resolved.module(mid).name.replace('.', "::"), info.name)
                    } else {
                        info.name.clone()
                    }
                } else {
                    match &callee.kind {
                        ExprKind::Ident(n) => n.clone(),
                        ExprKind::Field { field, .. } => field.name.clone(),
                        _ => "anon".into(),
                    }
                };
                if is_extern {
                    self.emit(
                        ir_ty,
                        IrOp::ExternCall {
                            abi: "c_abi".into(),
                            callee: callee_name,
                            args: lowered_args,
                        },
                        loc,
                    )
                } else {
                    self.emit(
                        ir_ty,
                        IrOp::Call {
                            callee: callee_name,
                            args: lowered_args,
                        },
                        loc,
                    )
                }
            }
            ExprKind::Field { target, field } => {
                if let Some(sym) = self.resolved.lookup_ref(expr.span) {
                    return match self.const_vals.get(&sym) {
                        Some(ConstVal::Int(n)) => self.emit(ir_ty, IrOp::ConstInt(*n), loc),
                        Some(ConstVal::Bool(b)) => self.emit(IrType::Bool, IrOp::ConstBool(*b), loc),
                        Some(ConstVal::Text(s)) => self.emit(IrType::Text, IrOp::ConstText(s.clone()), loc),
                        None => self.emit(ir_ty, IrOp::ConstInt(0), loc),
                    };
                }
                let base = self.lower_expr(target);
                self.emit(IrType::Ptr(Box::new(ir_ty)), IrOp::FieldAddr { base, field: field.name.clone() }, loc)
            }
            ExprKind::Index { target, index } => {
                let base = self.lower_expr(target);
                let idx = self.lower_expr(index);
                self.emit(IrType::Ptr(Box::new(ir_ty)), IrOp::IndexAddr { base, index: idx }, loc)
            }
            ExprKind::Interpolated(parts) => {
                for p in parts {
                    if let TextPart::Expr(e) = p {
                        self.lower_expr(e);
                    }
                }
                self.emit(IrType::Text, IrOp::ConstText("<interp>".into()), loc)
            }
            _ => self.emit(ir_ty, IrOp::ConstNone, loc),
        }
    }
}
