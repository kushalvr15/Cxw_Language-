//! Loop-aware linear-scan register allocator for the CXW x86-64 native backend.
//! Allocates callee-saved GPRs (`%rbx`, `%r12`, `%r13`, `%r14`, `%r15`) so values
//! safely survive function calls without extra caller-save spilling.
//! Address-taken values, float values, and spilled values fall back to 8-byte stack slots.

use cxw_ir::{BlockId, IrFunction, IrOp, IrType, ValueId};
use std::collections::{BTreeMap, BTreeSet};

/// Callee-saved general-purpose registers available for allocation on SysV64 and Win64.
pub const CALLEE_SAVED_GPRS: &[&str] = &["%rbx", "%r12", "%r13", "%r14", "%r15"];

/// Volatile caller-saved GPRs never clobbered by backend instruction lowering or arg passing.
/// Safe on both SysV64 and Win64 for any value whose live interval does not cross a call.
pub const CALLER_SAVED_GPRS: &[&str] = &["%r10", "%r11"];

/// Scratch-safe XMM registers for SysV64 leaf functions (never clobbered by emitter or prologue).
pub const LEAF_XMM_REGS: &[&str] = &[
    "%xmm8", "%xmm9", "%xmm10", "%xmm11", "%xmm12", "%xmm13", "%xmm14", "%xmm15",
];

/// Storage location assigned to an IR value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueLoc {
    Reg(&'static str),
    Xmm(&'static str),
    Stack(i64),
}

/// Register allocation plan for a single [`IrFunction`].
#[derive(Debug, Clone)]
pub struct RegAlloc {
    pub value_loc: BTreeMap<ValueId, ValueLoc>,
    pub stack_alloc_slots: BTreeMap<ValueId, i64>,
    pub used_callee_saved: Vec<&'static str>,
    pub slot_count: usize,
}

#[derive(Debug, Clone)]
struct Interval {
    val: ValueId,
    start: usize,
    end: usize,
}

/// Computes a safe, loop-aware linear-scan allocation for `func` (GPR only).
pub fn allocate_registers(func: &IrFunction) -> RegAlloc {
    allocate_registers_with_xmm(func, false)
}

/// Computes a safe, loop-aware linear-scan allocation with optional SysV64 leaf XMM allocation.
pub fn allocate_registers_with_xmm(func: &IrFunction, allow_leaf_xmm: bool) -> RegAlloc {
    // 1. Track types and values whose stack address is taken (must remain in memory).
    let mut val_types: BTreeMap<ValueId, IrType> = BTreeMap::new();
    let mut pinned_stack: BTreeSet<ValueId> = BTreeSet::new();
    let mut has_call = false;

    for (vid, _, ty) in &func.params {
        val_types.insert(*vid, ty.clone());
    }
    for bb in &func.blocks {
        for inst in &bb.insts {
            if let Some(dst) = inst.dst {
                val_types.insert(dst, inst.ty.clone());
            }
            match &inst.op {
                IrOp::StackAlloc { .. } => {
                    if let Some(dst) = inst.dst {
                        pinned_stack.insert(dst);
                    }
                }
                IrOp::BorrowShared { src } | IrOp::BorrowMut { src } => {
                    pinned_stack.insert(*src);
                }
                IrOp::Call { .. }
                | IrOp::ExternCall { .. }
                | IrOp::LeaseAcquire { .. }
                | IrOp::LeaseRelease { .. } => {
                    has_call = true;
                }
                _ => {}
            }
        }
    }
    let use_leaf_xmm = allow_leaf_xmm && !has_call;

    // 2. Linearize instruction indices and record block start/end positions.
    let mut bb_start: BTreeMap<BlockId, usize> = BTreeMap::new();
    let mut bb_end: BTreeMap<BlockId, usize> = BTreeMap::new();
    let mut def_pos: BTreeMap<ValueId, usize> = BTreeMap::new();
    let mut last_use: BTreeMap<ValueId, usize> = BTreeMap::new();
    let mut def_count: BTreeMap<ValueId, usize> = BTreeMap::new();

    let mut call_positions: Vec<usize> = Vec::new();
    let mut pos = 0usize;
    for (vid, _, _) in &func.params {
        def_pos.insert(*vid, 0);
        last_use.insert(*vid, 0);
        *def_count.entry(*vid).or_insert(0) += 1;
    }

    for bb in &func.blocks {
        bb_start.insert(bb.id, pos);
        for inst in &bb.insts {
            pos += 1;
            let emits_call = matches!(
                &inst.op,
                IrOp::Call { .. }
                    | IrOp::ExternCall { .. }
                    | IrOp::HeapAlloc { .. }
                    | IrOp::ArenaEnter { .. }
                    | IrOp::ArenaAlloc { .. }
                    | IrOp::ArenaReset { .. }
                    | IrOp::LeaseAcquire { .. }
                    | IrOp::LeaseRelease { .. }
                    | IrOp::BinOp { op: cxw_ir::IrBinOp::Pow, .. }
            );
            if emits_call {
                call_positions.push(pos);
            }
            for opnd in inst.op.operands() {
                last_use.entry(opnd).and_modify(|p| *p = (*p).max(pos)).or_insert(pos);
            }
            if let Some(dst) = inst.dst {
                def_pos.entry(dst).or_insert(pos);
                last_use.entry(dst).and_modify(|p| *p = (*p).max(pos)).or_insert(pos);
                *def_count.entry(dst).or_insert(0) += 1;
            }
        }
        pos += 1;
        for opnd in bb.terminator.operands() {
            last_use.entry(opnd).and_modify(|p| *p = (*p).max(pos)).or_insert(pos);
        }
        bb_end.insert(bb.id, pos);
    }

    // 3. Conservative loop extension: for any backward edge (target_start <= cur_end),
    //    extend any interval live across `target_start` to at least `cur_end`.
    let mut back_edges: Vec<(usize, usize)> = Vec::new();
    for bb in &func.blocks {
        let cur_end = bb_end[&bb.id];
        for tgt in bb.terminator.targets() {
            if let Some(&tstart) = bb_start.get(&tgt) {
                if tstart <= cur_end {
                    back_edges.push((tstart, cur_end));
                }
            }
        }
    }

    let mut intervals: Vec<Interval> = Vec::new();
    let mut fp_intervals: Vec<Interval> = Vec::new();
    let mut must_spill: Vec<ValueId> = Vec::new();

    for (vid, &start) in &def_pos {
        let mut end = *last_use.get(vid).unwrap_or(&start);
        for &(lstart, lend) in &back_edges {
            if start < lstart && end >= lstart && end < lend {
                end = lend;
            }
        }
        let is_float = val_types.get(vid).is_some_and(IrType::is_float);
        let multi_def = def_count.get(vid).copied().unwrap_or(0) > 1;
        if pinned_stack.contains(vid) || multi_def {
            must_spill.push(*vid);
        } else if is_float {
            if use_leaf_xmm {
                fp_intervals.push(Interval { val: *vid, start, end });
            } else {
                must_spill.push(*vid);
            }
        } else {
            intervals.push(Interval { val: *vid, start, end });
        }
    }

    intervals.sort_by_key(|iv| (iv.start, iv.val.0));
    fp_intervals.sort_by_key(|iv| (iv.start, iv.val.0));

    // 4. Linear-scan assignment: prefer volatile caller-saved GPRs (%r10, %r11) when
    //    the interval does not cross any call, eliminating unnecessary prologue push/pop.
    let mut value_loc: BTreeMap<ValueId, ValueLoc> = BTreeMap::new();
    let mut active: Vec<(usize, &'static str, ValueId)> = Vec::new(); // (end, reg, val)
    let mut caller_active: Vec<(usize, &'static str, ValueId)> = Vec::new();
    let mut free_regs: Vec<&'static str> = CALLEE_SAVED_GPRS.iter().copied().rev().collect();
    let mut free_caller_regs: Vec<&'static str> = CALLER_SAVED_GPRS.iter().copied().rev().collect();
    let mut used_set: BTreeSet<&'static str> = BTreeSet::new();

    let mut slot_idx = 0i64;
    let mut alloc_slot = || {
        slot_idx += 1;
        -slot_idx * 8
    };

    for vid in must_spill {
        value_loc.insert(vid, ValueLoc::Stack(alloc_slot()));
    }

    for iv in intervals {
        let mut i = 0;
        while i < active.len() {
            if active[i].0 < iv.start {
                let (_, reg, _) = active.remove(i);
                free_regs.push(reg);
            } else {
                i += 1;
            }
        }
        let mut ci = 0;
        while ci < caller_active.len() {
            if caller_active[ci].0 < iv.start {
                let (_, reg, _) = caller_active.remove(ci);
                free_caller_regs.push(reg);
            } else {
                ci += 1;
            }
        }

        let crosses_call = call_positions.iter().any(|&c| iv.start < c && c < iv.end);
        if !crosses_call {
            if let Some(reg) = free_caller_regs.pop() {
                value_loc.insert(iv.val, ValueLoc::Reg(reg));
                caller_active.push((iv.end, reg, iv.val));
                caller_active.sort_by_key(|x| x.0);
                continue;
            }
        }

        if let Some(reg) = free_regs.pop() {
            used_set.insert(reg);
            value_loc.insert(iv.val, ValueLoc::Reg(reg));
            active.push((iv.end, reg, iv.val));
            active.sort_by_key(|x| x.0);
        } else {
            if let Some(last) = active.last().cloned() {
                if last.0 > iv.end {
                    active.pop();
                    value_loc.insert(last.2, ValueLoc::Stack(alloc_slot()));
                    value_loc.insert(iv.val, ValueLoc::Reg(last.1));
                    active.push((iv.end, last.1, iv.val));
                    active.sort_by_key(|x| x.0);
                    continue;
                }
            }
            value_loc.insert(iv.val, ValueLoc::Stack(alloc_slot()));
        }
    }

    // 4b. Linear-scan XMM register assignment for SysV64 leaf functions (%xmm8-%xmm15).
    let mut fp_active: Vec<(usize, &'static str, ValueId)> = Vec::new();
    let mut free_xmms: Vec<&'static str> = LEAF_XMM_REGS.iter().copied().rev().collect();
    for iv in fp_intervals {
        let mut i = 0;
        while i < fp_active.len() {
            if fp_active[i].0 < iv.start {
                let (_, reg, _) = fp_active.remove(i);
                free_xmms.push(reg);
            } else {
                i += 1;
            }
        }
        if let Some(xreg) = free_xmms.pop() {
            value_loc.insert(iv.val, ValueLoc::Xmm(xreg));
            fp_active.push((iv.end, xreg, iv.val));
            fp_active.sort_by_key(|x| x.0);
        } else {
            if let Some(last) = fp_active.last().cloned() {
                if last.0 > iv.end {
                    fp_active.pop();
                    value_loc.insert(last.2, ValueLoc::Stack(alloc_slot()));
                    value_loc.insert(iv.val, ValueLoc::Xmm(last.1));
                    fp_active.push((iv.end, last.1, iv.val));
                    fp_active.sort_by_key(|x| x.0);
                    continue;
                }
            }
            value_loc.insert(iv.val, ValueLoc::Stack(alloc_slot()));
        }
    }

    // 5. Assign backing cells for StackAlloc instructions.
    let mut stack_alloc_slots: BTreeMap<ValueId, i64> = BTreeMap::new();
    for bb in &func.blocks {
        for inst in &bb.insts {
            if let (Some(dst), IrOp::StackAlloc { .. }) = (inst.dst, &inst.op) {
                stack_alloc_slots.insert(dst, alloc_slot());
            }
        }
    }

    let used_callee_saved: Vec<&'static str> = CALLEE_SAVED_GPRS
        .iter()
        .copied()
        .filter(|r| used_set.contains(r))
        .collect();

    let callee_bytes = (used_callee_saved.len() as i64) * 8;
    if callee_bytes > 0 {
        for loc in value_loc.values_mut() {
            if let ValueLoc::Stack(off) = loc {
                *off -= callee_bytes;
            }
        }
        for off in stack_alloc_slots.values_mut() {
            *off -= callee_bytes;
        }
    }

    RegAlloc {
        value_loc,
        stack_alloc_slots,
        used_callee_saved,
        slot_count: slot_idx as usize,
    }
}
