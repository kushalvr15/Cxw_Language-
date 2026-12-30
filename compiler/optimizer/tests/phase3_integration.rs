//! Phase 3 integration tests covering memory categories, ownership/move/drop/borrow,
//! arena & lease escape analysis, deterministic `.cxw.ir`, validator, optimizer, and liveness.

use cxw_diagnostics::{DiagnosticBag, SourceMap};
use cxw_effects::check_effects;
use cxw_ir::*;
use cxw_memory::{analyze_memory, classify_type, MemoryCategory};
use cxw_optimizer::{compute_liveness, optimize_module};
use cxw_parser::parse_source;
use cxw_resolver::{resolve_modules, ModuleInput};
use cxw_types::{check_types, IntTy, Ty};
use std::fs;
use std::path::Path;

fn run_p3(name: &str, src: &str) -> (SourceMap, DiagnosticBag, Option<IrModule>) {
    let mut sm = SourceMap::new();
    let mut diags = DiagnosticBag::new();
    let id = sm.add(name, src);
    let text = sm.get(id).content.clone();
    let parsed = parse_source(id, &text);
    diags.extend(parsed.diagnostics);
    if diags.has_errors() {
        return (sm, diags, None);
    }
    let resolved = resolve_modules(vec![ModuleInput {
        fallback_name: name.to_string(),
        program: parsed.program,
    }]);
    diags.extend(resolved.diagnostics.clone());
    let types = check_types(&resolved);
    diags.extend(types.diagnostics.clone());
    let effects = check_effects(&resolved, &types);
    diags.extend(effects.diagnostics);
    let mem = analyze_memory(&resolved, &types);
    diags.extend(mem.diagnostics);
    if diags.has_errors() {
        return (sm, diags, None);
    }
    let ir = lower_to_ir(&resolved, &types);
    diags.extend(validate_ir(&ir));
    (sm, diags, Some(ir))
}

fn codes(bag: &DiagnosticBag) -> Vec<&'static str> {
    bag.items().iter().map(|d| d.code).collect()
}

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

#[test]
fn classifies_all_seven_memory_categories() {
    assert_eq!(classify_type(&Ty::Int(IntTy::I64)), MemoryCategory::InlinePrimitive);
    assert_eq!(classify_type(&Ty::Tuple(vec![Ty::Int(IntTy::I32)])), MemoryCategory::Stack);
    assert_eq!(
        classify_type(&Ty::Borrow { kind: cxw_ast::BorrowKind::Own, inner: Box::new(Ty::Int(IntTy::I64)) }),
        MemoryCategory::Heap
    );
    assert_eq!(
        classify_type(&Ty::Borrow { kind: cxw_ast::BorrowKind::Lease, inner: Box::new(Ty::Int(IntTy::I64)) }),
        MemoryCategory::ExternalLease
    );
    assert_eq!(
        classify_type(&Ty::Tensor(Box::new(Ty::Float(cxw_types::FloatTy::F32)))),
        MemoryCategory::GpuVram
    );
    assert_eq!(
        classify_type(&Ty::Named { sym: cxw_resolver::SymbolId(0), name: "Arc".into(), args: vec![] }),
        MemoryCategory::RefManaged
    );
}

#[test]
fn rejects_use_after_move_drop_and_borrow_conflicts() {
    let src = r#"
unit bad.ownership
op f() -> i64
    bind a: text = "hello"
    bind b: text = move a
    bind c: text = a
    bind x: text = "temp"
    drop x
    drop x
    bind y: text = x
    bind z: i64 = 10
    bind r1 = &mut z
    bind r2 = &mut z
    give 0
"#;
    let (_sm, diags, _) = run_p3("bad_own.cxw", src);
    let cs = codes(&diags);
    assert!(cs.contains(&"E0601"), "expected E0601 use-after-move, got {:?}", cs);
    assert!(cs.contains(&"E0602"), "expected E0602 drop/use-after-drop, got {:?}", cs);
    assert!(cs.contains(&"E0603"), "expected E0603 borrow conflict, got {:?}", cs);
}

#[test]
fn rejects_arena_and_lease_escapes() {
    let arena_src = r#"
unit bad.escape
op leak() -> i64
    arena scratch(1024)
        bind buf = scratch.alloc(64)
        give buf
    give 0
"#;
    let (_sm, diags, _) = run_p3("bad_arena.cxw", arena_src);
    assert!(codes(&diags).contains(&"E0604"), "expected E0604, got {:?}", codes(&diags));

    let lease_src = r#"
unit bad.ext_lease
extern "c_abi"
    lease shape Handle
    op open_handle(id: i64) -> lease Handle

op leak() -> lease Handle with unsafe_abi
    lease h = open_handle(1)
        give h
"#;
    let (_sm, ldiags, _) = run_p3("bad_lease.cxw", lease_src);
    assert!(codes(&ldiags).contains(&"E0605"), "expected E0605, got {:?}", codes(&ldiags));
}

#[test]
fn emits_deterministic_ir_and_runs_all_optimizer_passes() {
    let path = repo_root().join("examples/p3_memory_ir.cxw");
    let src = fs::read_to_string(&path).unwrap();

    let (sm, d1, ir1) = run_p3("p3_memory_ir.cxw", &src);
    assert!(!d1.has_errors(), "unexpected errors:\n{}", d1.render_all_human(&sm));
    let (_, d2, ir2) = run_p3("p3_memory_ir.cxw", &src);
    assert!(!d2.has_errors());

    let ir1 = ir1.unwrap();
    let ir2 = ir2.unwrap();
    let text1 = ir1.emit_text();
    let text2 = ir2.emit_text();
    // Determinism guarantee: byte-identical `.cxw.ir`.
    assert_eq!(text1, text2);

    // Explicit arena, lease, extern, and drop instructions present.
    assert!(text1.contains("ArenaEnter"), "IR missing ArenaEnter:\n{}", text1);
    assert!(text1.contains("ArenaAlloc"), "IR missing ArenaAlloc:\n{}", text1);
    assert!(text1.contains("ArenaReset"), "IR missing ArenaReset:\n{}", text1);
    assert!(text1.contains("LeaseAcquire"), "IR missing LeaseAcquire:\n{}", text1);
    assert!(text1.contains("LeaseRelease"), "IR missing LeaseRelease:\n{}", text1);
    assert!(text1.contains("extern_call"), "IR missing extern_call:\n{}", text1);
    assert!(text1.contains("drop %"), "IR missing deterministic drop:\n{}", text1);

    // Run optimizer & verify stats + post-optimization IR validity.
    let mut opt_ir = ir1.clone();
    let stats = optimize_module(&mut opt_ir);
    assert!(stats.constants_folded >= 2, "expected constant folding, got {:?}", stats);
    assert!(stats.calls_inlined >= 1, "expected leaf inlining, got {:?}", stats);
    assert!(stats.cfg_simplified >= 1, "expected CFG simplification, got {:?}", stats);
    assert!(stats.blocks_removed >= 1, "expected dead block removal, got {:?}", stats);
    assert!(stats.dead_removed >= 1, "expected DCE, got {:?}", stats);
    assert!(!validate_ir(&opt_ir).has_errors());

    // Liveness intervals computed cleanly.
    let compute_fn = opt_ir.functions.iter().find(|f| f.name.ends_with("compute")).unwrap();
    let intervals = compute_liveness(compute_fn);
    assert!(!intervals.is_empty());
    assert!(intervals.iter().all(|iv| iv.last_use_pos >= iv.def_pos));
}

#[test]
fn validator_catches_corrupted_ir() {
    let bad = IrModule {
        format_version: "0.1",
        functions: vec![IrFunction {
            name: "corrupt".into(),
            is_gpu_kernel: false,
            params: Vec::new(),
            ret_ty: IrType::Void,
            effects: Vec::new(),
            next_val: 5,
            blocks: vec![BasicBlock {
                id: BlockId(0),
                label: "entry".into(),
                insts: vec![
                    IrInst {
                        dst: Some(ValueId(0)),
                        ty: IrType::I64,
                        op: IrOp::ConstInt(1),
                        loc: None,
                    },
                    IrInst {
                        dst: Some(ValueId(1)),
                        ty: IrType::Arena,
                        op: IrOp::ArenaEnter { arena_id: 0, size: None },
                        loc: None,
                    },
                    IrInst {
                        dst: Some(ValueId(2)),
                        ty: IrType::I64,
                        op: IrOp::Copy(ValueId(99)), // undefined value E0701
                        loc: None,
                    },
                ],
                terminator: Terminator::CondBr {
                    cond: ValueId(0), // non-bool E0704
                    then_bb: BlockId(42), // bad target E0702
                    else_bb: BlockId(0),
                },
            }],
        }],
    };
    let diags = validate_ir(&bad);
    let cs = codes(&diags);
    assert!(cs.contains(&"E0701"), "expected E0701, got {:?}", cs);
    assert!(cs.contains(&"E0702"), "expected E0702, got {:?}", cs);
    assert!(cs.contains(&"E0703"), "expected E0703 unbalanced arena, got {:?}", cs);
    assert!(cs.contains(&"E0704"), "expected E0704 non-bool cond_br, got {:?}", cs);
}
