//! CXW Phase 3 IR Optimizer:
//! Constant folding, CSE, CFG simplification, dead-code elimination,
//! small pure leaf function inlining, and register-allocation liveness prep.

use cxw_ir::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Metrics recorded while optimizing an [`IrModule`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OptStats {
    pub constants_folded: usize,
    pub cse_eliminated: usize,
    pub cfg_simplified: usize,
    pub blocks_removed: usize,
    pub dead_removed: usize,
    pub calls_inlined: usize,
}

/// Linear live interval `[def_pos, last_use_pos]` for register-allocation prep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveInterval {
    pub value: ValueId,
    pub def_pos: usize,
    pub last_use_pos: usize,
}

/// Runs the full deterministic optimization pipeline on an [`IrModule`].
pub fn optimize_module(module: &mut IrModule) -> OptStats {
    let mut stats = OptStats::default();

    // Pass 1: small pure leaf function inlining (tuned for math/vector helpers).
    stats.calls_inlined += inline_small_leaf_functions(module, 24);

    // Run intra-procedural passes to a clean fixed point (max 4 rounds).
    for _ in 0..4 {
        let mut changed = 0usize;
        for func in &mut module.functions {
            let f = constant_fold(func);
            let fl = forward_local_loads(func);
            let c = cse_local(func);
            let (cfg, rm) = simplify_cfg(func);
            let d = eliminate_dead_code(func);
            stats.constants_folded += f;
            stats.cse_eliminated += c + fl;
            stats.cfg_simplified += cfg;
            stats.blocks_removed += rm;
            stats.dead_removed += d;
            changed += f + fl + c + cfg + rm + d;
        }
        if changed == 0 {
            break;
        }
    }

    stats
}

/// Forwards local `Store { ptr, value }` directly to subsequent `Load { ptr }` in the same
/// basic block for non-escaped `StackAlloc` slots (cuts redundant memory reads in hot loops).
pub fn forward_local_loads(func: &mut IrFunction) -> usize {
    let mut allocs: BTreeSet<ValueId> = BTreeSet::new();
    let mut escaped: BTreeSet<ValueId> = BTreeSet::new();
    for bb in &func.blocks {
        for inst in &bb.insts {
            if let (Some(d), IrOp::StackAlloc { .. }) = (inst.dst, &inst.op) {
                allocs.insert(d);
            }
            match &inst.op {
                IrOp::BorrowShared { src } | IrOp::BorrowMut { src } => {
                    escaped.insert(*src);
                }
                IrOp::Call { args, .. } | IrOp::ExternCall { args, .. } => {
                    for a in args {
                        escaped.insert(*a);
                    }
                }
                IrOp::Store { value, .. } => {
                    escaped.insert(*value);
                }
                _ => {}
            }
        }
    }

    let mut forwarded = 0usize;
    for bb in &mut func.blocks {
        let mut known: BTreeMap<ValueId, ValueId> = BTreeMap::new();
        for inst in &mut bb.insts {
            match &inst.op {
                IrOp::Store { ptr, value } => {
                    if allocs.contains(ptr) && !escaped.contains(ptr) {
                        known.insert(*ptr, *value);
                    } else {
                        known.clear();
                    }
                }
                IrOp::Load { ptr } => {
                    if let Some(&val) = known.get(ptr) {
                        inst.op = IrOp::Copy(val);
                        forwarded += 1;
                    } else if allocs.contains(ptr) && !escaped.contains(ptr) {
                        if let Some(d) = inst.dst {
                            known.insert(*ptr, d);
                        }
                    }
                }
                IrOp::Call { .. }
                | IrOp::ExternCall { .. }
                | IrOp::LeaseAcquire { .. }
                | IrOp::LeaseRelease { .. }
                | IrOp::ArenaReset { .. } => {
                    known.clear();
                }
                _ => {}
            }
        }
    }
    forwarded
}

/// Computes linear live intervals for every `ValueId` in a function (regalloc preparation).
pub fn compute_liveness(func: &IrFunction) -> Vec<LiveInterval> {
    let mut defs: BTreeMap<ValueId, usize> = BTreeMap::new();
    let mut last_use: BTreeMap<ValueId, usize> = BTreeMap::new();
    let mut pos = 0usize;

    for (vid, _, _) in &func.params {
        defs.insert(*vid, 0);
        last_use.insert(*vid, 0);
    }

    for bb in &func.blocks {
        for inst in &bb.insts {
            pos += 1;
            for opnd in inst.op.operands() {
                last_use.entry(opnd).and_modify(|p| *p = (*p).max(pos)).or_insert(pos);
            }
            if let Some(dst) = inst.dst {
                defs.insert(dst, pos);
                last_use.entry(dst).or_insert(pos);
            }
        }
        pos += 1;
        for opnd in bb.terminator.operands() {
            last_use.entry(opnd).and_modify(|p| *p = (*p).max(pos)).or_insert(pos);
        }
    }

    defs.into_iter()
        .map(|(value, def_pos)| LiveInterval {
            value,
            def_pos,
            last_use_pos: *last_use.get(&value).unwrap_or(&def_pos),
        })
        .collect()
}

pub fn format_liveness(module: &IrModule) -> String {
    let mut out = String::new();
    for func in &module.functions {
        out.push_str(&format!("liveness @{}\n", func.name));
        for iv in compute_liveness(func) {
            out.push_str(&format!(
                "  %{}: [{}, {}]\n",
                iv.value.0, iv.def_pos, iv.last_use_pos
            ));
        }
    }
    out
}

/// Constant folding & safe algebraic identities for integer, boolean, and f64 expressions.
pub fn constant_fold(func: &mut IrFunction) -> usize {
    let mut folded = 0usize;
    let mut int_consts: BTreeMap<ValueId, i128> = BTreeMap::new();
    let mut bool_consts: BTreeMap<ValueId, bool> = BTreeMap::new();
    let mut float_consts: BTreeMap<ValueId, f64> = BTreeMap::new();

    for bb in &mut func.blocks {
        for inst in &mut bb.insts {
            match &inst.op {
                IrOp::ConstInt(n) => {
                    if let Some(d) = inst.dst {
                        int_consts.insert(d, *n);
                    }
                }
                IrOp::ConstBool(b) => {
                    if let Some(d) = inst.dst {
                        bool_consts.insert(d, *b);
                    }
                }
                IrOp::ConstFloat(raw) => {
                    if matches!(inst.ty, IrType::F64) {
                        let cleaned = raw.replace('_', "");
                        let num = cleaned.strip_suffix("f64").unwrap_or(&cleaned);
                        if !num.ends_with("f32") {
                            if let Ok(v) = num.parse::<f64>() {
                                if v.is_finite() {
                                    if let Some(d) = inst.dst {
                                        float_consts.insert(d, v);
                                    }
                                }
                            }
                        }
                    }
                }
                IrOp::UnaryOp { op, src } => {
                    if let Some(n) = int_consts.get(src).copied() {
                        let res = match op {
                            IrUnaryOp::Neg => n.checked_neg(),
                            IrUnaryOp::BitNot => Some(!n),
                            IrUnaryOp::Not => None,
                        };
                        if let Some(v) = res {
                            inst.op = IrOp::ConstInt(v);
                            if let Some(d) = inst.dst {
                                int_consts.insert(d, v);
                            }
                            folded += 1;
                        }
                    } else if let Some(b) = bool_consts.get(src).copied() {
                        if *op == IrUnaryOp::Not {
                            inst.op = IrOp::ConstBool(!b);
                            if let Some(d) = inst.dst {
                                bool_consts.insert(d, !b);
                            }
                            folded += 1;
                        }
                    } else if let Some(fv) = float_consts.get(src).copied() {
                        if *op == IrUnaryOp::Neg && matches!(inst.ty, IrType::F64) {
                            let res = -fv;
                            inst.op = IrOp::ConstFloat(format!("{:?}", res));
                            if let Some(d) = inst.dst {
                                float_consts.insert(d, res);
                            }
                            folded += 1;
                        }
                    }
                }
                IrOp::BinOp { op, lhs, rhs } => {
                    let lc = int_consts.get(lhs).copied();
                    let rc = int_consts.get(rhs).copied();
                    if let (Some(a), Some(b)) = (lc, rc) {
                        let folded_int = match op {
                            IrBinOp::Add => a.checked_add(b),
                            IrBinOp::Sub => a.checked_sub(b),
                            IrBinOp::Mul => a.checked_mul(b),
                            IrBinOp::Div if b != 0 => a.checked_div(b),
                            IrBinOp::Rem if b != 0 => a.checked_rem(b),
                            IrBinOp::Pow if (0..=62).contains(&b) => a.checked_pow(b as u32),
                            IrBinOp::BitAnd => Some(a & b),
                            IrBinOp::BitOr => Some(a | b),
                            IrBinOp::BitXor => Some(a ^ b),
                            IrBinOp::Shl if (0..128).contains(&b) => Some(a.wrapping_shl(b as u32)),
                            IrBinOp::Shr if (0..128).contains(&b) => Some(a.wrapping_shr(b as u32)),
                            _ => None,
                        };
                        if let Some(v) = folded_int {
                            inst.op = IrOp::ConstInt(v);
                            if let Some(d) = inst.dst {
                                int_consts.insert(d, v);
                            }
                            folded += 1;
                            continue;
                        }
                        let folded_cmp = match op {
                            IrBinOp::Eq => Some(a == b),
                            IrBinOp::NotEq => Some(a != b),
                            IrBinOp::Lt => Some(a < b),
                            IrBinOp::LtEq => Some(a <= b),
                            IrBinOp::Gt => Some(a > b),
                            IrBinOp::GtEq => Some(a >= b),
                            _ => None,
                        };
                        if let Some(v) = folded_cmp {
                            inst.op = IrOp::ConstBool(v);
                            if let Some(d) = inst.dst {
                                bool_consts.insert(d, v);
                            }
                            folded += 1;
                        }
                    } else if let (Some(a), Some(b)) = (bool_consts.get(lhs).copied(), bool_consts.get(rhs).copied()) {
                        let folded_bool = match op {
                            IrBinOp::And => Some(a && b),
                            IrBinOp::Or => Some(a || b),
                            IrBinOp::Eq => Some(a == b),
                            IrBinOp::NotEq => Some(a != b),
                            _ => None,
                        };
                        if let Some(v) = folded_bool {
                            inst.op = IrOp::ConstBool(v);
                            if let Some(d) = inst.dst {
                                bool_consts.insert(d, v);
                            }
                            folded += 1;
                        }
                    } else if let (Some(fa), Some(fb)) = (float_consts.get(lhs).copied(), float_consts.get(rhs).copied()) {
                        if matches!(inst.ty, IrType::F64) {
                            let res = match op {
                                IrBinOp::Add => Some(fa + fb),
                                IrBinOp::Sub => Some(fa - fb),
                                IrBinOp::Mul => Some(fa * fb),
                                IrBinOp::Div if fb != 0.0 => Some(fa / fb),
                                _ => None,
                            };
                            if let Some(v) = res {
                                if v.is_finite() {
                                    inst.op = IrOp::ConstFloat(format!("{:?}", v));
                                    if let Some(d) = inst.dst {
                                        float_consts.insert(d, v);
                                    }
                                    folded += 1;
                                }
                            }
                        }
                    } else {
                        // Safe integer algebraic identities.
                        let simplified = match (op, lc, rc) {
                            (IrBinOp::Add, _, Some(0)) => Some(IrOp::Copy(*lhs)),
                            (IrBinOp::Add, Some(0), _) => Some(IrOp::Copy(*rhs)),
                            (IrBinOp::Sub, _, Some(0)) => Some(IrOp::Copy(*lhs)),
                            (IrBinOp::Mul, _, Some(1)) => Some(IrOp::Copy(*lhs)),
                            (IrBinOp::Mul, Some(1), _) => Some(IrOp::Copy(*rhs)),
                            (IrBinOp::Mul, _, Some(0)) | (IrBinOp::Mul, Some(0), _) => {
                                Some(IrOp::ConstInt(0))
                            }
                            (IrBinOp::Div, _, Some(1)) => Some(IrOp::Copy(*lhs)),
                            (IrBinOp::BitOr, _, Some(0)) => Some(IrOp::Copy(*lhs)),
                            (IrBinOp::BitOr, Some(0), _) => Some(IrOp::Copy(*rhs)),
                            (IrBinOp::BitAnd, _, Some(0)) | (IrBinOp::BitAnd, Some(0), _) => {
                                Some(IrOp::ConstInt(0))
                            }
                            _ => None,
                        };
                        if let Some(new_op) = simplified {
                            if let IrOp::ConstInt(z) = new_op {
                                if let Some(d) = inst.dst {
                                    int_consts.insert(d, z);
                                }
                            }
                            inst.op = new_op;
                            folded += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    folded
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum CseKey {
    ConstInt(i128, String),
    ConstBool(bool),
    Bin(u8, ValueId, ValueId, String),
    Unary(u8, ValueId, String),
}

fn bin_tag(op: IrBinOp) -> u8 {
    op as u8
}

fn unary_tag(op: IrUnaryOp) -> u8 {
    op as u8
}

/// Block-local Common Subexpression Elimination (CSE) with global copy propagation.
pub fn cse_local(func: &mut IrFunction) -> usize {
    let mut eliminated = 0usize;
    let mut replace: BTreeMap<ValueId, ValueId> = BTreeMap::new();

    for bb in &mut func.blocks {
        let mut seen: BTreeMap<CseKey, ValueId> = BTreeMap::new();
        for inst in &mut bb.insts {
            inst.op.remap_operands(|v| resolve_alias(v, &replace));
            let key = match &inst.op {
                IrOp::ConstInt(n) => Some(CseKey::ConstInt(*n, inst.ty.display())),
                IrOp::ConstBool(b) => Some(CseKey::ConstBool(*b)),
                IrOp::BinOp { op, lhs, rhs } => {
                    Some(CseKey::Bin(bin_tag(*op), *lhs, *rhs, inst.ty.display()))
                }
                IrOp::UnaryOp { op, src } => {
                    Some(CseKey::Unary(unary_tag(*op), *src, inst.ty.display()))
                }
                _ => None,
            };
            if let (Some(k), Some(dst)) = (key, inst.dst) {
                if let Some(&prev) = seen.get(&k) {
                    replace.insert(dst, prev);
                    inst.op = IrOp::Copy(prev);
                    eliminated += 1;
                } else {
                    seen.insert(k, dst);
                }
            }
        }
        bb.terminator.remap_operands(|v| resolve_alias(v, &replace));
    }

    // Rewrite any later blocks that referenced replaced ValueIds.
    if !replace.is_empty() {
        for bb in &mut func.blocks {
            for inst in &mut bb.insts {
                inst.op.remap_operands(|v| resolve_alias(v, &replace));
            }
            bb.terminator.remap_operands(|v| resolve_alias(v, &replace));
        }
    }

    eliminated
}

fn resolve_alias(mut v: ValueId, map: &BTreeMap<ValueId, ValueId>) -> ValueId {
    let mut hops = 0;
    while let Some(&next) = map.get(&v) {
        if next == v || hops > 64 {
            break;
        }
        v = next;
        hops += 1;
    }
    v
}

/// Simplifies constant conditional branches and removes unreachable basic blocks.
pub fn simplify_cfg(func: &mut IrFunction) -> (usize, usize) {
    let mut simplified = 0usize;
    let mut bool_consts: BTreeMap<ValueId, bool> = BTreeMap::new();
    for bb in &func.blocks {
        for inst in &bb.insts {
            if let (Some(dst), IrOp::ConstBool(b)) = (inst.dst, &inst.op) {
                bool_consts.insert(dst, *b);
            }
        }
    }

    for bb in &mut func.blocks {
        if let Terminator::CondBr { cond, then_bb, else_bb } = bb.terminator {
            if let Some(&val) = bool_consts.get(&cond) {
                bb.terminator = Terminator::Br(if val { then_bb } else { else_bb });
                simplified += 1;
            } else if then_bb == else_bb {
                bb.terminator = Terminator::Br(then_bb);
                simplified += 1;
            }
        }
    }

    // Remove unreachable basic blocks via BFS from entry (bb0).
    let mut reachable: BTreeSet<BlockId> = BTreeSet::new();
    let mut queue = VecDeque::new();
    if let Some(entry) = func.blocks.first() {
        reachable.insert(entry.id);
        queue.push_back(entry.id);
    }
    let block_map: BTreeMap<BlockId, usize> = func
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id, i))
        .collect();
    while let Some(bid) = queue.pop_front() {
        if let Some(&idx) = block_map.get(&bid) {
            for target in func.blocks[idx].terminator.targets() {
                if reachable.insert(target) {
                    queue.push_back(target);
                }
            }
        }
    }

    let before_len = func.blocks.len();
    func.blocks.retain(|b| reachable.contains(&b.id));
    let removed = before_len - func.blocks.len();

    (simplified, removed)
}

/// Removes pure instructions whose result value is never used.
pub fn eliminate_dead_code(func: &mut IrFunction) -> usize {
    let mut removed_total = 0usize;
    loop {
        let mut used: BTreeSet<ValueId> = BTreeSet::new();
        for bb in &func.blocks {
            for inst in &bb.insts {
                for opnd in inst.op.operands() {
                    used.insert(opnd);
                }
            }
            for opnd in bb.terminator.operands() {
                used.insert(opnd);
            }
        }

        let mut removed = 0usize;
        for bb in &mut func.blocks {
            let before = bb.insts.len();
            bb.insts.retain(|inst| {
                if inst.op.has_side_effects() {
                    return true;
                }
                match inst.dst {
                    Some(dst) => used.contains(&dst),
                    None => false,
                }
            });
            removed += before - bb.insts.len();
        }
        removed_total += removed;
        if removed == 0 {
            break;
        }
    }
    removed_total
}

/// Inlines small single-block pure leaf functions (no calls, no side effects, <= `max_insts`).
pub fn inline_small_leaf_functions(module: &mut IrModule, max_insts: usize) -> usize {
    let mut candidates: BTreeMap<String, IrFunction> = BTreeMap::new();
    for f in &module.functions {
        if f.is_gpu_kernel || f.blocks.len() != 1 {
            continue;
        }
        let bb = &f.blocks[0];
        if bb.insts.len() > max_insts {
            continue;
        }
        if bb.insts.iter().any(|i| i.op.has_side_effects()) {
            continue;
        }
        if matches!(bb.terminator, Terminator::Ret(Some(_))) {
            candidates.insert(f.name.clone(), f.clone());
        }
    }

    if candidates.is_empty() {
        return 0;
    }

    let mut inlined_count = 0usize;
    for func in &mut module.functions {
        let self_name = func.name.clone();
        for bb in &mut func.blocks {
            let mut new_insts = Vec::with_capacity(bb.insts.len());
            for inst in bb.insts.drain(..) {
                if let IrOp::Call { ref callee, ref args } = inst.op {
                    if callee != &self_name {
                        if let Some(target) = candidates.get(callee) {
                            if target.params.len() == args.len() {
                                let mut vmap: BTreeMap<ValueId, ValueId> = BTreeMap::new();
                                for ((pid, _, _), &arg_val) in target.params.iter().zip(args.iter()) {
                                    vmap.insert(*pid, arg_val);
                                }
                                for ti in &target.blocks[0].insts {
                                    let mut cloned = ti.clone();
                                    cloned.op.remap_operands(|v| *vmap.get(&v).unwrap_or(&v));
                                    if let Some(old_dst) = cloned.dst {
                                        let fresh = ValueId(func.next_val);
                                        func.next_val += 1;
                                        vmap.insert(old_dst, fresh);
                                        cloned.dst = Some(fresh);
                                    }
                                    new_insts.push(cloned);
                                }
                                if let (Some(dst), Terminator::Ret(Some(rv))) = (inst.dst, &target.blocks[0].terminator) {
                                    let mapped = *vmap.get(rv).unwrap_or(rv);
                                    new_insts.push(IrInst {
                                        dst: Some(dst),
                                        ty: inst.ty.clone(),
                                        op: IrOp::Copy(mapped),
                                        loc: inst.loc,
                                    });
                                }
                                inlined_count += 1;
                                continue;
                            }
                        }
                    }
                }
                new_insts.push(inst);
            }
            bb.insts = new_insts;
        }
    }

    inlined_count
}
