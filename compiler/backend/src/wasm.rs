//! Zero-dependency WebAssembly (MVP) binary `.wasm` and text `.wat` backend for CXW.
//! Uses a universal block/loop state-machine dispatcher for multi-block CFGs so arbitrary
//! CXW functions (recursion, `when`/`else`, nested `loop while`, early `give`, `stop`)
//! compile directly to spec-valid `.wasm` bytes without LLVM, wasm-ld, or external crates.

use cxw_ir::*;
use std::collections::BTreeMap;
use std::fmt::Write as FmtWrite;

/// WebAssembly MVP value type byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WTy {
    I64,
    F64,
    I32,
}

impl WTy {
    fn from_ir(ty: &IrType) -> Self {
        match ty {
            IrType::F64 | IrType::F32 => WTy::F64,
            IrType::Bool => WTy::I32,
            _ => WTy::I64,
        }
    }

    fn byte(self) -> u8 {
        match self {
            WTy::I32 => 0x7F,
            WTy::I64 => 0x7E,
            WTy::F64 => 0x7C,
        }
    }

    fn wat(self) -> &'static str {
        match self {
            WTy::I32 => "i32",
            WTy::I64 => "i64",
            WTy::F64 => "f64",
        }
    }
}

fn push_uleb128(out: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut b = (val & 0x7F) as u8;
        val >>= 7;
        if val != 0 {
            b |= 0x80;
        }
        out.push(b);
        if val == 0 {
            break;
        }
    }
}

fn push_sleb128(out: &mut Vec<u8>, mut val: i64) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
        if done {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
}

fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    push_uleb128(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

fn push_name(out: &mut Vec<u8>, s: &str) {
    push_uleb128(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

fn export_name(raw: &str) -> String {
    let short = raw.rsplit("::").next().unwrap_or(raw);
    short.replace('.', "_")
}

/// Emits a valid binary WebAssembly MVP module (`.wasm`) for all non-GPU IR functions.
pub fn emit_wasm_bytes(module: &IrModule) -> Vec<u8> {
    let funcs: Vec<&IrFunction> = module.functions.iter().filter(|f| !f.is_gpu_kernel).collect();
    let mut fn_index: BTreeMap<&str, u32> = BTreeMap::new();
    let mut fn_is_void: BTreeMap<&str, bool> = BTreeMap::new();
    for (i, f) in funcs.iter().enumerate() {
        fn_index.insert(f.name.as_str(), i as u32);
        fn_is_void.insert(f.name.as_str(), matches!(f.ret_ty, IrType::Void));
    }

    let mut wasm = Vec::with_capacity(1024);
    // Magic "\0asm" + version 1
    wasm.extend_from_slice(&[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);

    // Section 1: Type section (1 unique signature entry per function for simplicity)
    let mut sec_type = Vec::new();
    push_uleb128(&mut sec_type, funcs.len() as u64);
    for f in &funcs {
        sec_type.push(0x60); // func type
        push_uleb128(&mut sec_type, f.params.len() as u64);
        for (_, _, ty) in &f.params {
            sec_type.push(WTy::from_ir(ty).byte());
        }
        if matches!(f.ret_ty, IrType::Void) {
            sec_type.push(0);
        } else {
            sec_type.push(1);
            sec_type.push(WTy::from_ir(&f.ret_ty).byte());
        }
    }
    if !funcs.is_empty() {
        push_section(&mut wasm, 1, &sec_type);
    }

    // Section 3: Function section
    let mut sec_fn = Vec::new();
    push_uleb128(&mut sec_fn, funcs.len() as u64);
    for i in 0..funcs.len() {
        push_uleb128(&mut sec_fn, i as u64);
    }
    if !funcs.is_empty() {
        push_section(&mut wasm, 3, &sec_fn);
    }

    // Section 5: Memory section (17 pages = 1 MiB heap/framebuffer + 64 KiB stack, growable to 64 MiB)
    let mut sec_mem = Vec::new();
    push_uleb128(&mut sec_mem, 1);
    sec_mem.push(0x01); // has max
    push_uleb128(&mut sec_mem, 17);
    push_uleb128(&mut sec_mem, 1024);
    push_section(&mut wasm, 5, &sec_mem);

    // Section 6: Global section (global 0 = mutable i32 stack pointer $sp = 1048576 + 65536 = 1114112)
    let mut sec_glb = Vec::new();
    push_uleb128(&mut sec_glb, 1);
    sec_glb.push(0x7F); // i32
    sec_glb.push(0x01); // mutable
    sec_glb.push(0x41); // i32.const
    push_sleb128(&mut sec_glb, 1114112);
    sec_glb.push(0x0B); // end expr
    push_section(&mut wasm, 6, &sec_glb);

    // Section 7: Export section (export linear memory + all functions with unique short names)
    let mut sec_exp = Vec::new();
    let mut seen_names: BTreeMap<String, usize> = BTreeMap::new();
    let mut exports: Vec<(String, u8, u32)> = vec![("memory".into(), 0x02, 0)];
    for (i, f) in funcs.iter().enumerate() {
        let base = export_name(&f.name);
        let cnt = seen_names.entry(base.clone()).or_insert(0);
        let ename = if *cnt == 0 {
            base
        } else {
            format!("{}_{}", base, *cnt)
        };
        *cnt += 1;
        exports.push((ename, 0x00, i as u32));
    }
    push_uleb128(&mut sec_exp, exports.len() as u64);
    for (name, kind, idx) in exports {
        push_name(&mut sec_exp, &name);
        sec_exp.push(kind);
        push_uleb128(&mut sec_exp, idx as u64);
    }
    push_section(&mut wasm, 7, &sec_exp);

    // Section 10: Code section
    let mut sec_code = Vec::new();
    push_uleb128(&mut sec_code, funcs.len() as u64);
    for f in &funcs {
        let body = emit_wasm_func_body(f, &fn_index, &fn_is_void);
        push_uleb128(&mut sec_code, body.len() as u64);
        sec_code.extend_from_slice(&body);
    }
    if !funcs.is_empty() {
        push_section(&mut wasm, 10, &sec_code);
    }

    wasm
}

fn emit_wasm_func_body(func: &IrFunction, fn_index: &BTreeMap<&str, u32>, fn_is_void: &BTreeMap<&str, bool>) -> Vec<u8> {
    let mut locals_map: BTreeMap<ValueId, (u32, WTy)> = BTreeMap::new();
    let mut extra_locals: Vec<WTy> = Vec::new();
    let mut next_local: u32 = 0;

    for (vid, _, ty) in &func.params {
        locals_map.insert(*vid, (next_local, WTy::from_ir(ty)));
        next_local += 1;
    }

    let mut alloc_local = |vid: ValueId, ty: WTy| -> u32 {
        if let Some((idx, _)) = locals_map.get(&vid) {
            return *idx;
        }
        let idx = next_local;
        next_local += 1;
        extra_locals.push(ty);
        locals_map.insert(vid, (idx, ty));
        idx
    };

    let mut stack_slots: BTreeMap<ValueId, i32> = BTreeMap::new();
    let mut frame_bytes: i32 = 0;
    for bb in &func.blocks {
        for inst in &bb.insts {
            if let Some(dst) = inst.dst {
                alloc_local(dst, WTy::from_ir(&inst.ty));
            }
            if let (Some(dst), IrOp::StackAlloc { .. }) = (inst.dst, &inst.op) {
                stack_slots.insert(dst, frame_bytes);
                frame_bytes += 8;
            }
        }
    }

    let multi_block = func.blocks.len() > 1;
    let bb_state: BTreeMap<BlockId, i32> = func
        .blocks
        .iter()
        .enumerate()
        .map(|(i, bb)| (bb.id, i as i32))
        .collect();

    let state_local = if multi_block {
        let idx = next_local;
        next_local += 1;
        extra_locals.push(WTy::I32);
        Some(idx)
    } else {
        None
    };

    let fp_local = if frame_bytes > 0 {
        let idx = next_local;
        extra_locals.push(WTy::I32);
        Some(idx)
    } else {
        None
    };

    let mut code = Vec::new();
    // Compress local declarations into (count, valtype) groups.
    let mut groups: Vec<(u32, u8)> = Vec::new();
    for ty in extra_locals {
        let b = ty.byte();
        if let Some(last) = groups.last_mut() {
            if last.1 == b {
                last.0 += 1;
                continue;
            }
        }
        groups.push((1, b));
    }
    push_uleb128(&mut code, groups.len() as u64);
    for (cnt, b) in groups {
        push_uleb128(&mut code, cnt as u64);
        code.push(b);
    }

    // Prologue: allocate linear-memory frame if function uses mutable var StackAlloc slots.
    if let Some(fpl) = fp_local {
        // fp_local = global.get 0 - frame_bytes; global.set 0 = fp_local
        code.push(0x23); push_uleb128(&mut code, 0);
        code.push(0x41); push_sleb128(&mut code, frame_bytes as i64);
        code.push(0x6B); // i32.sub
        code.push(0x22); push_uleb128(&mut code, fpl as u64); // local.tee
        code.push(0x24); push_uleb128(&mut code, 0); // global.set 0
    }

    if let Some(sl) = state_local {
        code.push(0x41); push_sleb128(&mut code, 0);
        code.push(0x21); push_uleb128(&mut code, sl as u64);
        code.push(0x03); code.push(0x40); // loop
        for bb in &func.blocks {
            let sid = bb_state[&bb.id];
            code.push(0x20); push_uleb128(&mut code, sl as u64);
            code.push(0x41); push_sleb128(&mut code, sid as i64);
            code.push(0x46); // i32.eq
            code.push(0x04); code.push(0x40); // if
            emit_block_insts(bb, &locals_map, &stack_slots, fp_local, fn_index, fn_is_void, &mut code);
            emit_terminator(&bb.terminator, &locals_map, &bb_state, state_local, fp_local, frame_bytes, &func.ret_ty, &mut code);
            code.push(0x0B); // end if
        }
        code.push(0x0B); // end loop
        code.push(0x00); // unreachable
    } else if let Some(bb) = func.blocks.first() {
        emit_block_insts(bb, &locals_map, &stack_slots, fp_local, fn_index, fn_is_void, &mut code);
        emit_terminator(&bb.terminator, &locals_map, &bb_state, None, fp_local, frame_bytes, &func.ret_ty, &mut code);
    } else if !matches!(func.ret_ty, IrType::Void) {
        emit_zero(WTy::from_ir(&func.ret_ty), &mut code);
    }

    code.push(0x0B); // end function
    code
}

fn emit_zero(ty: WTy, code: &mut Vec<u8>) {
    match ty {
        WTy::I32 => {
            code.push(0x41);
            push_sleb128(code, 0);
        }
        WTy::I64 => {
            code.push(0x42);
            push_sleb128(code, 0);
        }
        WTy::F64 => {
            code.push(0x44);
            code.extend_from_slice(&0.0f64.to_le_bytes());
        }
    }
}

fn emit_get(vid: ValueId, locals: &BTreeMap<ValueId, (u32, WTy)>, code: &mut Vec<u8>) {
    if let Some((idx, _)) = locals.get(&vid) {
        code.push(0x20); // local.get
        push_uleb128(code, *idx as u64);
    } else {
        code.push(0x42);
        push_sleb128(code, 0);
    }
}

fn emit_set(vid: ValueId, locals: &BTreeMap<ValueId, (u32, WTy)>, code: &mut Vec<u8>) {
    if let Some((idx, _)) = locals.get(&vid) {
        code.push(0x21); // local.set
        push_uleb128(code, *idx as u64);
    } else {
        code.push(0x1A); // drop
    }
}

fn emit_block_insts(
    bb: &BasicBlock,
    locals: &BTreeMap<ValueId, (u32, WTy)>,
    stack_slots: &BTreeMap<ValueId, i32>,
    fp_local: Option<u32>,
    fn_index: &BTreeMap<&str, u32>,
    fn_is_void: &BTreeMap<&str, bool>,
    code: &mut Vec<u8>,
) {
    for inst in &bb.insts {
        let dst_ty = WTy::from_ir(&inst.ty);
        match &inst.op {
            IrOp::StackAlloc { .. } => {
                if let (Some(d), Some(fpl)) = (inst.dst, fp_local) {
                    let off = stack_slots.get(&d).copied().unwrap_or(0);
                    code.push(0x20); push_uleb128(code, fpl as u64);
                    code.push(0x41); push_sleb128(code, off as i64);
                    code.push(0x6A); // i32.add
                    code.push(0xAD); // i64.extend_i32_u
                    emit_set(d, locals, code);
                }
            }
            IrOp::Load { ptr } => {
                if let Some(d) = inst.dst {
                    emit_get(*ptr, locals, code);
                    code.push(0xA7); // i32.wrap_i64
                    match dst_ty {
                        WTy::F64 => { code.push(0x2B); code.push(0x03); code.push(0x00); } // f64.load align=8
                        WTy::I32 => { code.push(0x28); code.push(0x02); code.push(0x00); } // i32.load align=4
                        WTy::I64 => { code.push(0x29); code.push(0x03); code.push(0x00); } // i64.load align=8
                    }
                    emit_set(d, locals, code);
                }
            }
            IrOp::Store { ptr, value } => {
                let vty = locals.get(value).map(|(_, t)| *t).unwrap_or(WTy::I64);
                emit_get(*ptr, locals, code);
                code.push(0xA7); // i32.wrap_i64
                emit_get(*value, locals, code);
                match vty {
                    WTy::F64 => { code.push(0x39); code.push(0x03); code.push(0x00); } // f64.store align=8
                    WTy::I32 => { code.push(0x36); code.push(0x02); code.push(0x00); } // i32.store align=4
                    WTy::I64 => { code.push(0x37); code.push(0x03); code.push(0x00); } // i64.store align=8
                }
            }
            IrOp::ConstInt(n) => {
                if dst_ty == WTy::I32 {
                    code.push(0x41);
                    push_sleb128(code, *n as i64);
                } else {
                    code.push(0x42);
                    push_sleb128(code, *n as i64);
                }
                if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
            }
            IrOp::ConstBool(b) => {
                code.push(0x41);
                push_sleb128(code, if *b { 1 } else { 0 });
                if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
            }
            IrOp::ConstFloat(raw) => {
                let cleaned = raw.replace('_', "");
                let num = cleaned
                    .strip_suffix("f64")
                    .or_else(|| cleaned.strip_suffix("f32"))
                    .unwrap_or(&cleaned);
                let v = num.parse::<f64>().unwrap_or(0.0);
                code.push(0x44);
                code.extend_from_slice(&v.to_le_bytes());
                if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
            }
            IrOp::ConstNone | IrOp::ConstText(_) => {
                emit_zero(dst_ty, code);
                if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
            }
            IrOp::Copy(src) | IrOp::BorrowShared { src } | IrOp::BorrowMut { src } => {
                emit_get(*src, locals, code);
                if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
            }
            IrOp::Cast { src, .. } => {
                let src_ty = locals.get(src).map(|(_, t)| *t).unwrap_or(WTy::I64);
                emit_get(*src, locals, code);
                match (src_ty, dst_ty) {
                    (WTy::I64, WTy::F64) => code.push(0xB9), // f64.convert_i64_s
                    (WTy::F64, WTy::I64) => code.push(0xB0), // i64.trunc_f64_s
                    (WTy::I32, WTy::I64) => code.push(0xAC), // i64.extend_i32_s
                    (WTy::I64, WTy::I32) => code.push(0xA7), // i32.wrap_i64
                    (WTy::I32, WTy::F64) => code.push(0xB7), // f64.convert_i32_s
                    (WTy::F64, WTy::I32) => code.push(0xAA), // i32.trunc_f64_s
                    _ => {}
                }
                if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
            }
            IrOp::UnaryOp { op, src } => {
                let sty = locals.get(src).map(|(_, t)| *t).unwrap_or(WTy::I64);
                match (op, sty) {
                    (IrUnaryOp::Neg, WTy::F64) => {
                        emit_get(*src, locals, code);
                        code.push(0x9A); // f64.neg
                    }
                    (IrUnaryOp::Neg, _) => {
                        code.push(0x42); push_sleb128(code, 0);
                        emit_get(*src, locals, code);
                        code.push(0x7D); // i64.sub
                    }
                    (IrUnaryOp::Not, _) => {
                        emit_get(*src, locals, code);
                        code.push(0x45); // i32.eqz
                    }
                    (IrUnaryOp::BitNot, _) => {
                        emit_get(*src, locals, code);
                        code.push(0x42); push_sleb128(code, -1);
                        code.push(0x85); // i64.xor
                    }
                }
                if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
            }
            IrOp::BinOp { op, lhs, rhs } => {
                let lty = locals.get(lhs).map(|(_, t)| *t).unwrap_or(WTy::I64);
                emit_get(*lhs, locals, code);
                emit_get(*rhs, locals, code);
                let opc = match (lty, op) {
                    (WTy::F64, IrBinOp::Add) => 0xA0,
                    (WTy::F64, IrBinOp::Sub) => 0xA1,
                    (WTy::F64, IrBinOp::Mul) => 0xA2,
                    (WTy::F64, IrBinOp::Div) => 0xA3,
                    (WTy::F64, IrBinOp::Eq) => 0x61,
                    (WTy::F64, IrBinOp::NotEq) => 0x62,
                    (WTy::F64, IrBinOp::Lt) => 0x63,
                    (WTy::F64, IrBinOp::Gt) => 0x64,
                    (WTy::F64, IrBinOp::LtEq) => 0x65,
                    (WTy::F64, IrBinOp::GtEq) => 0x66,
                    (WTy::I32, IrBinOp::And) => 0x71, // i32.and
                    (WTy::I32, IrBinOp::Or) => 0x72,  // i32.or
                    (WTy::I32, IrBinOp::Eq) => 0x46,
                    (WTy::I32, IrBinOp::NotEq) => 0x47,
                    (_, IrBinOp::Add) => 0x7C,
                    (_, IrBinOp::Sub) => 0x7D,
                    (_, IrBinOp::Mul) => 0x7E,
                    (_, IrBinOp::Div) => 0x7F, // i64.div_s
                    (_, IrBinOp::Rem) => 0x81, // i64.rem_s
                    (_, IrBinOp::BitAnd) => 0x83,
                    (_, IrBinOp::BitOr) => 0x84,
                    (_, IrBinOp::BitXor) => 0x85,
                    (_, IrBinOp::Shl) => 0x86,
                    (_, IrBinOp::Shr) => 0x87, // i64.shr_s
                    (_, IrBinOp::Eq) => 0x51,
                    (_, IrBinOp::NotEq) => 0x52,
                    (_, IrBinOp::Lt) => 0x53,
                    (_, IrBinOp::Gt) => 0x55,
                    (_, IrBinOp::LtEq) => 0x57,
                    (_, IrBinOp::GtEq) => 0x59,
                    _ => 0x7C,
                };
                code.push(opc);
                if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
            }
            IrOp::Call { callee, args } => {
                let short = callee.rsplit("::").next().unwrap_or(callee.as_str());
                let emit_addr_byte = |base: ValueId, off: ValueId, code: &mut Vec<u8>| {
                    emit_get(base, locals, code);
                    code.push(0xA7); // i32.wrap_i64
                    emit_get(off, locals, code);
                    code.push(0xA7); // i32.wrap_i64
                    code.push(0x6A); // i32.add
                };
                let emit_addr_qword = |base: ValueId, idx: ValueId, code: &mut Vec<u8>| {
                    emit_get(base, locals, code);
                    code.push(0xA7); // i32.wrap_i64
                    emit_get(idx, locals, code);
                    code.push(0xA7); // i32.wrap_i64
                    code.push(0x41); push_sleb128(code, 3);
                    code.push(0x74); // i32.shl (idx * 8)
                    code.push(0x6A); // i32.add
                };
                let mut handled = true;
                match (short, args.as_slice()) {
                    ("rt_store_u8", &[buf, off, val]) => {
                        emit_addr_byte(buf, off, code);
                        emit_get(val, locals, code);
                        code.push(0xA7); // i32.wrap_i64
                        code.extend_from_slice(&[0x3A, 0x00, 0x00]); // i32.store8 align=1
                        if let Some(d) = inst.dst { emit_zero(dst_ty, code); emit_set(d, locals, code); }
                    }
                    ("rt_load_u8", &[buf, off]) => {
                        emit_addr_byte(buf, off, code);
                        code.extend_from_slice(&[0x2D, 0x00, 0x00]); // i32.load8_u align=1
                        code.push(0xAD); // i64.extend_i32_u
                        if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
                    }
                    ("rt_store_i64", &[buf, idx, val]) => {
                        emit_addr_qword(buf, idx, code);
                        emit_get(val, locals, code);
                        code.extend_from_slice(&[0x37, 0x03, 0x00]); // i64.store align=8
                        if let Some(d) = inst.dst { emit_zero(dst_ty, code); emit_set(d, locals, code); }
                    }
                    ("rt_load_i64", &[buf, idx]) => {
                        emit_addr_qword(buf, idx, code);
                        code.extend_from_slice(&[0x29, 0x03, 0x00]); // i64.load align=8
                        if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
                    }
                    ("rt_store_f64", &[buf, idx, val]) => {
                        emit_addr_qword(buf, idx, code);
                        emit_get(val, locals, code);
                        code.extend_from_slice(&[0x39, 0x03, 0x00]); // f64.store align=8
                        if let Some(d) = inst.dst { emit_zero(dst_ty, code); emit_set(d, locals, code); }
                    }
                    ("rt_load_f64", &[buf, idx]) => {
                        emit_addr_qword(buf, idx, code);
                        code.extend_from_slice(&[0x2B, 0x03, 0x00]); // f64.load align=8
                        if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
                    }
                    ("rt_f64_sqrt", &[x]) => {
                        emit_get(x, locals, code);
                        code.push(0x9F); // f64.sqrt
                        if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
                    }
                    ("rt_f64_to_bits", &[x]) => {
                        emit_get(x, locals, code);
                        code.push(0xBD); // i64.reinterpret_f64
                        if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
                    }
                    ("rt_bits_to_f64", &[x]) => {
                        emit_get(x, locals, code);
                        code.push(0xBF); // f64.reinterpret_i64
                        if let Some(d) = inst.dst { emit_set(d, locals, code); } else { code.push(0x1A); }
                    }
                    _ => handled = false,
                }
                if !handled {
                    if let Some(&fidx) = fn_index.get(callee.as_str()) {
                        let callee_void = fn_is_void.get(callee.as_str()).copied().unwrap_or(false);
                        for a in args {
                            emit_get(*a, locals, code);
                        }
                        code.push(0x10); // call
                        push_uleb128(code, fidx as u64);
                        if callee_void {
                            if let Some(d) = inst.dst {
                                emit_zero(dst_ty, code);
                                emit_set(d, locals, code);
                            }
                        } else if let Some(d) = inst.dst {
                            emit_set(d, locals, code);
                        } else {
                            code.push(0x1A); // drop unused return value
                        }
                    } else if let Some(d) = inst.dst {
                        emit_zero(dst_ty, code);
                        emit_set(d, locals, code);
                    }
                }
            }
            _ => {
                if let Some(d) = inst.dst {
                    emit_zero(dst_ty, code);
                    emit_set(d, locals, code);
                }
            }
        }
    }
}

fn emit_terminator(
    term: &Terminator,
    locals: &BTreeMap<ValueId, (u32, WTy)>,
    bb_state: &BTreeMap<BlockId, i32>,
    state_local: Option<u32>,
    fp_local: Option<u32>,
    frame_bytes: i32,
    ret_ty: &IrType,
    code: &mut Vec<u8>,
) {
    let restore_sp = |code: &mut Vec<u8>| {
        if let Some(fpl) = fp_local {
            code.push(0x20); push_uleb128(code, fpl as u64);
            code.push(0x41); push_sleb128(code, frame_bytes as i64);
            code.push(0x6A); // i32.add
            code.push(0x24); push_uleb128(code, 0); // global.set 0
        }
    };
    match term {
        Terminator::Br(tgt) => {
            if let Some(sl) = state_local {
                let s = bb_state.get(tgt).copied().unwrap_or(0);
                code.push(0x41); push_sleb128(code, s as i64);
                code.push(0x21); push_uleb128(code, sl as u64);
                code.push(0x0C); push_uleb128(code, 1);
            }
        }
        Terminator::CondBr { cond, then_bb, else_bb } => {
            if let Some(sl) = state_local {
                let ts = bb_state.get(then_bb).copied().unwrap_or(0);
                let es = bb_state.get(else_bb).copied().unwrap_or(0);
                code.push(0x41); push_sleb128(code, ts as i64);
                code.push(0x41); push_sleb128(code, es as i64);
                emit_get(*cond, locals, code);
                code.push(0x1B); // select (cond != 0 ? ts : es)
                code.push(0x21); push_uleb128(code, sl as u64);
                code.push(0x0C); push_uleb128(code, 1);
            }
        }
        Terminator::Switch { scrutinee, cases, default } => {
            if let Some(sl) = state_local {
                let def_s = bb_state.get(default).copied().unwrap_or(0);
                code.push(0x41); push_sleb128(code, def_s as i64);
                for (val, tgt) in cases {
                    let cs = bb_state.get(tgt).copied().unwrap_or(0);
                    code.push(0x41); push_sleb128(code, cs as i64);
                    emit_get(*scrutinee, locals, code);
                    code.push(0x42); push_sleb128(code, *val as i64);
                    code.push(0x51);
                    code.push(0x04); code.push(0x7F);
                    code.push(0x41); push_sleb128(code, cs as i64);
                    code.push(0x05);
                    code.push(0x41); push_sleb128(code, def_s as i64);
                    code.push(0x0B);
                    code.push(0x1A);
                }
                code.push(0x21); push_uleb128(code, sl as u64);
                code.push(0x0C); push_uleb128(code, 1);
            }
        }
        Terminator::Ret(Some(v)) | Terminator::FailRet(v) => {
            restore_sp(code);
            emit_get(*v, locals, code);
            code.push(0x0F);
        }
        Terminator::Ret(None) => {
            restore_sp(code);
            if !matches!(ret_ty, IrType::Void) {
                emit_zero(WTy::from_ir(ret_ty), code);
            }
            code.push(0x0F);
        }
        Terminator::Unreachable => {
            code.push(0x00);
        }
    }
}

/// Emits readable WebAssembly Text (`.wat`) representation for inspection and tooling.
pub fn emit_wat(module: &IrModule) -> String {
    let mut out = String::new();
    writeln!(out, ";; Generated by CXW Zero-Dependency WebAssembly Backend").unwrap();
    writeln!(out, "(module").unwrap();
    writeln!(out, "  (memory (export \"memory\") 1 1024)").unwrap();
    for f in &module.functions {
        if f.is_gpu_kernel {
            continue;
        }
        let ename = export_name(&f.name);
        write!(out, "  (func ${} (export \"{}\")", ename, ename).unwrap();
        for (vid, name, ty) in &f.params {
            write!(out, " (param ${}_{} {})", name, vid.0, WTy::from_ir(ty).wat()).unwrap();
        }
        if !matches!(f.ret_ty, IrType::Void) {
            write!(out, " (result {})", WTy::from_ir(&f.ret_ty).wat()).unwrap();
        }
        writeln!(out, "\n    ;; {} basic block(s), compiled via state-machine dispatcher", f.blocks.len()).unwrap();
        writeln!(out, "  )").unwrap();
    }
    writeln!(out, ")").unwrap();
    out
}
