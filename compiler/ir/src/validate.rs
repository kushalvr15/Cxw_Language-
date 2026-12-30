//! Validates structural, SSA-definition, control-flow, and memory-balance invariants of an [`IrModule`].

use crate::*;
use cxw_diagnostics::{Diagnostic, DiagnosticBag, SourceId, Span};
use std::collections::{BTreeMap, BTreeSet};

/// Validates all functions in an [`IrModule`], returning `E07xx` diagnostics on violation.
pub fn validate_ir(module: &IrModule) -> DiagnosticBag {
    let mut diags = DiagnosticBag::new();

    for func in &module.functions {
        let mut defined: BTreeMap<ValueId, IrType> = BTreeMap::new();
        let valid_blocks: BTreeSet<BlockId> = func.blocks.iter().map(|b| b.id).collect();
        let mut arena_enters = 0usize;
        let mut arena_resets = 0usize;
        let mut lease_acquires = 0usize;
        let mut lease_releases = 0usize;

        for (vid, _, pty) in &func.params {
            defined.insert(*vid, pty.clone());
        }

        // First collect all defined value IDs (allows loop phis / forward CFG refs).
        for bb in &func.blocks {
            for inst in &bb.insts {
                if let Some(dst) = inst.dst {
                    defined.insert(dst, inst.ty.clone());
                }
            }
        }

        for bb in &func.blocks {
            for inst in &bb.insts {
                for opnd in inst.op.operands() {
                    if !defined.contains_key(&opnd) {
                        diags.push(Diagnostic::error(
                            "E0701",
                            Span::point(SourceId(0), 0),
                            format!(
                                "IR function '{}' bb{} uses undefined value %{}",
                                func.name, bb.id.0, opnd.0
                            ),
                        ));
                    }
                }
                match &inst.op {
                    IrOp::ArenaEnter { .. } => arena_enters += 1,
                    IrOp::ArenaReset { .. } => arena_resets += 1,
                    IrOp::LeaseAcquire { .. } => lease_acquires += 1,
                    IrOp::LeaseRelease { .. } => lease_releases += 1,
                    _ => {}
                }
            }

            for opnd in bb.terminator.operands() {
                if !defined.contains_key(&opnd) {
                    diags.push(Diagnostic::error(
                        "E0701",
                        Span::point(SourceId(0), 0),
                        format!(
                            "IR function '{}' bb{} terminator uses undefined value %{}",
                            func.name, bb.id.0, opnd.0
                        ),
                    ));
                }
            }

            if let Terminator::CondBr { cond, .. } = bb.terminator {
                if let Some(cty) = defined.get(&cond) {
                    if *cty != IrType::Bool {
                        diags.push(Diagnostic::error(
                            "E0704",
                            Span::point(SourceId(0), 0),
                            format!(
                                "IR function '{}' bb{} cond_br condition %{} must be bool, found {}",
                                func.name,
                                bb.id.0,
                                cond.0,
                                cty.display()
                            ),
                        ));
                    }
                }
            }

            for target in bb.terminator.targets() {
                if !valid_blocks.contains(&target) {
                    diags.push(Diagnostic::error(
                        "E0702",
                        Span::point(SourceId(0), 0),
                        format!(
                            "IR function '{}' bb{} jumps to nonexistent block bb{}",
                            func.name, bb.id.0, target.0
                        ),
                    ));
                }
            }
        }

        if arena_resets < arena_enters {
            diags.push(Diagnostic::error(
                "E0703",
                Span::point(SourceId(0), 0),
                format!(
                    "IR function '{}' has unbalanced ArenaEnter ({}) vs ArenaReset ({})",
                    func.name, arena_enters, arena_resets
                ),
            ));
        }
        if lease_releases < lease_acquires {
            diags.push(Diagnostic::error(
                "E0703",
                Span::point(SourceId(0), 0),
                format!(
                    "IR function '{}' has unbalanced LeaseAcquire ({}) vs LeaseRelease ({})",
                    func.name, lease_acquires, lease_releases
                ),
            ));
        }
    }

    diags
}
