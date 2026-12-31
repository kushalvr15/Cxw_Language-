//! CXW Phase 4 Native Backend (Option A: zero-dependency x86-64 assembly emitter).
//! Supports live SysV64 Linux x86-64 code generation and Win64 ABI emission,
//! with honest target descriptors for all 6 planned platforms.

mod aarch64;
mod regalloc;
mod wasm;

use cxw_diagnostics::{Diagnostic, DiagnosticBag, SourceId, Span};
use cxw_ir::*;
use std::collections::BTreeMap;
use std::fmt::Write;

pub use aarch64::emit_aarch64_assembly;
pub use regalloc::{allocate_registers, allocate_registers_with_xmm, RegAlloc, ValueLoc};
pub use wasm::{emit_wasm_bytes, emit_wat};

/// Supported target architecture & OS descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetTriple {
    LinuxX86_64,
    WindowsX86_64Msvc,
    WindowsX86_64Gnu,
    LinuxAarch64,
    AndroidAarch64,
    WindowsAarch64,
    MacosAarch64,
    MacosX86_64,
    Wasm32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallingConv {
    SysV64,
    Win64,
    Aapcs64,
    Wasm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetSupport {
    /// Codegen + linking/binary emission verified on this platform.
    NativeEmitter,
    /// Calling convention & assembly emitter implemented; linking requires matching host/NDK/MinGW.
    AsmOnlyCross,
    /// Planned target descriptor; codegen not yet implemented.
    Planned,
}

impl TargetTriple {
    pub fn host() -> Self {
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            TargetTriple::LinuxX86_64
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            TargetTriple::WindowsX86_64Msvc
        } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
            TargetTriple::LinuxAarch64
        } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
            TargetTriple::WindowsAarch64
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            TargetTriple::MacosAarch64
        } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            TargetTriple::MacosX86_64
        } else {
            TargetTriple::LinuxX86_64
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "x86_64-unknown-linux-gnu" | "linux-x86_64" => TargetTriple::LinuxX86_64,
            "x86_64-pc-windows-msvc" | "windows-x86_64" => TargetTriple::WindowsX86_64Msvc,
            "x86_64-pc-windows-gnu" => TargetTriple::WindowsX86_64Gnu,
            "aarch64-unknown-linux-gnu" | "linux-arm64" => TargetTriple::LinuxAarch64,
            "aarch64-linux-android" | "android-arm64" => TargetTriple::AndroidAarch64,
            "aarch64-pc-windows-msvc" | "windows-arm64" => TargetTriple::WindowsAarch64,
            "aarch64-apple-darwin" | "macos-arm64" => TargetTriple::MacosAarch64,
            "x86_64-apple-darwin" | "macos-x86_64" => TargetTriple::MacosX86_64,
            "wasm32-unknown-unknown" | "wasm32" | "wasm" => TargetTriple::Wasm32,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TargetTriple::LinuxX86_64 => "x86_64-unknown-linux-gnu",
            TargetTriple::WindowsX86_64Msvc => "x86_64-pc-windows-msvc",
            TargetTriple::WindowsX86_64Gnu => "x86_64-pc-windows-gnu",
            TargetTriple::LinuxAarch64 => "aarch64-unknown-linux-gnu",
            TargetTriple::AndroidAarch64 => "aarch64-linux-android",
            TargetTriple::WindowsAarch64 => "aarch64-pc-windows-msvc",
            TargetTriple::MacosAarch64 => "aarch64-apple-darwin",
            TargetTriple::MacosX86_64 => "x86_64-apple-darwin",
            TargetTriple::Wasm32 => "wasm32-unknown-unknown",
        }
    }

    pub fn abi(self) -> CallingConv {
        match self {
            TargetTriple::LinuxX86_64 | TargetTriple::MacosX86_64 => CallingConv::SysV64,
            TargetTriple::WindowsX86_64Msvc | TargetTriple::WindowsX86_64Gnu => CallingConv::Win64,
            TargetTriple::LinuxAarch64
            | TargetTriple::AndroidAarch64
            | TargetTriple::WindowsAarch64
            | TargetTriple::MacosAarch64 => CallingConv::Aapcs64,
            TargetTriple::Wasm32 => CallingConv::Wasm,
        }
    }

    pub fn support(self) -> TargetSupport {
        match self {
            TargetTriple::LinuxX86_64 | TargetTriple::Wasm32 => TargetSupport::NativeEmitter,
            TargetTriple::WindowsX86_64Msvc
            | TargetTriple::WindowsX86_64Gnu
            | TargetTriple::LinuxAarch64
            | TargetTriple::AndroidAarch64
            | TargetTriple::WindowsAarch64
            | TargetTriple::MacosAarch64 => TargetSupport::AsmOnlyCross,
            TargetTriple::MacosX86_64 => TargetSupport::AsmOnlyCross,
        }
    }
}

/// Output of backend assembly generation.
pub struct CodegenOutput {
    pub target: TargetTriple,
    pub assembly: String,
    pub has_main: bool,
    pub diagnostics: DiagnosticBag,
}

/// Maps an IR function name to its linker-safe assembly symbol.
pub fn mangle_symbol(name: &str) -> String {
    match name {
        "print_i64" => "cxw_rt_print_i64".into(),
        "println_i64" => "cxw_rt_println_i64".into(),
        "print_text" => "cxw_rt_print_text".into(),
        "println_text" => "cxw_rt_println_text".into(),
        "println_bool" => "cxw_rt_println_bool".into(),
        "println_f64" => "cxw_rt_println_f64".into(),
        "active_leases" => "cxw_rt_active_leases".into(),
        "rt_argc" => "cxw_rt_argc".into(),
        "rt_argv" => "cxw_rt_argv".into(),
        "rt_open_read" => "cxw_rt_open_read".into(),
        "rt_open_write" => "cxw_rt_open_write".into(),
        "rt_read" => "cxw_rt_read".into(),
        "rt_write_fd" => "cxw_rt_write_fd".into(),
        "rt_close" => "cxw_rt_close".into(),
        "rt_load_u8" => "cxw_rt_load_u8".into(),
        "rt_store_u8" => "cxw_rt_store_u8".into(),
        "rt_load_i64" => "cxw_rt_load_i64".into(),
        "rt_store_i64" => "cxw_rt_store_i64".into(),
        "rt_memcpy" => "cxw_rt_memcpy".into(),
        "rt_strlen" => "cxw_rt_strlen".into(),
        "rt_streq" => "cxw_rt_streq".into(),
        "rt_buf_append_byte" => "cxw_rt_buf_append_byte".into(),
        "rt_buf_append_cstr" => "cxw_rt_buf_append_cstr".into(),
        "rt_buf_append_i64" => "cxw_rt_buf_append_i64".into(),
        "rt_heap_alloc" => "cxw_rt_heap_alloc".into(),
        "rt_heap_free" => "cxw_rt_heap_free".into(),
        "rt_load_f64" => "cxw_rt_load_f64".into(),
        "rt_store_f64" => "cxw_rt_store_f64".into(),
        "rt_f64_sqrt" => "cxw_rt_f64_sqrt".into(),
        "rt_f64_to_bits" => "cxw_rt_f64_to_bits".into(),
        "rt_bits_to_f64" => "cxw_rt_bits_to_f64".into(),
        other => format!("cxw_fn_{}", other.replace("::", "__").replace('.', "_")),
    }
}

/// Emits target assembly (x86-64 GAS AT&T, AArch64 AAPCS64, or WebAssembly WAT) for an [`IrModule`].
pub fn emit_assembly(module: &IrModule, target: TargetTriple, debug_info: bool) -> CodegenOutput {
    let mut diagnostics = DiagnosticBag::new();

    if target.support() == TargetSupport::Planned {
        diagnostics.push(
            Diagnostic::error(
                "E0801",
                Span::point(SourceId(0), 0),
                format!(
                    "native codegen for target '{}' is not yet implemented",
                    target.as_str()
                ),
            )
            .with_suggestion("use 'x86_64-unknown-linux-gnu', 'wasm32-unknown-unknown', or '--emit=asm'"),
        );
        return CodegenOutput {
            target,
            assembly: String::new(),
            has_main: false,
            diagnostics,
        };
    }

    if target == TargetTriple::Wasm32 {
        let assembly = emit_wat(module);
        let has_main = module.functions.iter().any(|f| f.name.ends_with("::main") || f.name == "main");
        return CodegenOutput { target, assembly, has_main, diagnostics };
    }

    if target.abi() == CallingConv::Aapcs64 {
        let (assembly, has_main) = emit_aarch64_assembly(module, target.as_str());
        return CodegenOutput { target, assembly, has_main, diagnostics };
    }

    let mut fn_param_is_float: BTreeMap<String, Vec<bool>> = BTreeMap::new();
    let mut fn_ret_is_float: BTreeMap<String, bool> = BTreeMap::new();
    // Register runtime float builtin ABI.
    fn_param_is_float.insert("println_f64".into(), vec![true]);
    fn_ret_is_float.insert("println_f64".into(), false);
    fn_param_is_float.insert("rt_load_f64".into(), vec![false, false]);
    fn_ret_is_float.insert("rt_load_f64".into(), true);
    fn_param_is_float.insert("rt_store_f64".into(), vec![false, false, true]);
    fn_ret_is_float.insert("rt_store_f64".into(), false);
    fn_param_is_float.insert("rt_f64_sqrt".into(), vec![true]);
    fn_ret_is_float.insert("rt_f64_sqrt".into(), true);
    fn_param_is_float.insert("rt_f64_to_bits".into(), vec![true]);
    fn_ret_is_float.insert("rt_f64_to_bits".into(), false);
    fn_param_is_float.insert("rt_bits_to_f64".into(), vec![false]);
    fn_ret_is_float.insert("rt_bits_to_f64".into(), true);
    for f in &module.functions {
        fn_param_is_float.insert(
            f.name.clone(),
            f.params.iter().map(|(_, _, ty)| ty.is_float()).collect(),
        );
        fn_ret_is_float.insert(f.name.clone(), f.ret_ty.is_float());
    }

    let mut emitter = X86Emitter {
        abi: target.abi(),
        target,
        debug_info,
        out: String::new(),
        strings: BTreeMap::new(),
        next_str: 0,
        has_main: false,
        fn_param_is_float,
        fn_ret_is_float,
    };

    emitter.emit_module(module);
    let assembly = peephole_x86(&emitter.out);

    CodegenOutput {
        target,
        assembly,
        has_main: emitter.has_main,
        diagnostics,
    }
}

/// Fast single-pass x86-64 peephole pass eliminating redundant back-to-back moves,
/// zero loads, oversized 32-bit movabs encodings, and dead jumps to the next label.
fn peephole_x86(asm: &str) -> String {
    let lines: Vec<&str> = asm.lines().collect();
    let mut out = String::with_capacity(asm.len());
    let mut prev_mov: Option<(&str, &str, &str)> = None; // (op, src, dst)
    for (idx, &line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with('.') || t.starts_with('#') || t.is_empty() || t.ends_with(':') {
            prev_mov = None;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        // Drop dead `jmp .Lfoo` immediately followed by `.Lfoo:`
        if let Some(target) = t.strip_prefix("jmp ") {
            let tgt = target.trim();
            let mut next_i = idx + 1;
            while next_i < lines.len() && lines[next_i].trim().is_empty() {
                next_i += 1;
            }
            if next_i < lines.len() {
                let nt = lines[next_i].trim();
                if let Some(lbl) = nt.strip_suffix(':') {
                    if lbl == tgt {
                        prev_mov = None;
                        continue;
                    }
                }
            }
        }
        let mut drop_line = false;
        let mut cur_mov = None;
        if let Some(rest) = t.strip_prefix("movsd ").or_else(|| t.strip_prefix("mov ")) {
            let op = if t.starts_with("movsd ") { "movsd" } else { "mov" };
            if let Some((src, dst)) = rest.split_once(", ") {
                if src == dst {
                    drop_line = true;
                } else if let Some((pop, psrc, pdst)) = prev_mov {
                    if pop == op && psrc == dst && pdst == src {
                        drop_line = true;
                    }
                }
                if !drop_line {
                    cur_mov = Some((op, src, dst));
                }
            }
        }
        if !drop_line {
            if let Some(rest) = t.strip_prefix("movabs $0, ") {
                out.push_str("    xor ");
                out.push_str(rest);
                out.push_str(", ");
                out.push_str(rest);
                out.push('\n');
                prev_mov = None;
            } else if let Some(rest) = t.strip_prefix("movabs $") {
                if let Some((imm_s, dst)) = rest.split_once(", ") {
                    if let Ok(v) = imm_s.parse::<u64>() {
                        if v <= u32::MAX as u64 {
                            writeln!(out, "    mov ${}, {}", v, dst).unwrap();
                            prev_mov = None;
                            continue;
                        }
                    }
                }
                out.push_str(line);
                out.push('\n');
                prev_mov = None;
            } else {
                out.push_str(line);
                out.push('\n');
                prev_mov = cur_mov;
            }
        } else {
            prev_mov = None;
        }
    }
    out
}

struct X86Emitter {
    abi: CallingConv,
    target: TargetTriple,
    debug_info: bool,
    out: String,
    strings: BTreeMap<String, u32>,
    next_str: u32,
    has_main: bool,
    fn_param_is_float: BTreeMap<String, Vec<bool>>,
    fn_ret_is_float: BTreeMap<String, bool>,
}

impl X86Emitter {
    fn arg_regs(&self) -> &'static [&'static str] {
        match self.abi {
            CallingConv::SysV64 => &["%rdi", "%rsi", "%rdx", "%rcx", "%r8", "%r9"],
            CallingConv::Win64 => &["%rcx", "%rdx", "%r8", "%r9"],
            CallingConv::Aapcs64 | CallingConv::Wasm => &[],
        }
    }

    fn shadow_space(&self) -> usize {
        match self.abi {
            CallingConv::Win64 => 32,
            _ => 0,
        }
    }

    fn intern_string(&mut self, s: &str) -> u32 {
        if let Some(&id) = self.strings.get(s) {
            return id;
        }
        let id = self.next_str;
        self.next_str += 1;
        self.strings.insert(s.to_string(), id);
        id
    }

    fn emit_module(&mut self, module: &IrModule) {
        writeln!(self.out, "# Generated by CXW Native Backend (Option A: x86-64)").unwrap();
        writeln!(self.out, "# Target: {} (ABI: {:?})", self.target.as_str(), self.abi).unwrap();
        if self.debug_info {
            writeln!(self.out, "# Debug metadata enabled").unwrap();
        }
        writeln!(self.out, ".text").unwrap();
        writeln!(self.out).unwrap();

        let entry_name: Option<String> = module
            .functions
            .iter()
            .find(|f| f.name == "cxw::test_runner::main")
            .or_else(|| {
                module
                    .functions
                    .iter()
                    .find(|f| f.name.ends_with("::main") || f.name == "main")
            })
            .map(|f| f.name.clone());

        for func in &module.functions {
            if func.is_gpu_kernel {
                writeln!(self.out, "# GPU kernel @{} skipped on CPU-only backend", func.name).unwrap();
                continue;
            }
            let is_entry = entry_name.as_deref() == Some(func.name.as_str());
            self.emit_function(func, is_entry);
        }

        if !self.strings.is_empty() {
            writeln!(self.out, ".section .rodata").unwrap();
            let entries: Vec<(String, u32)> = self
                .strings
                .iter()
                .map(|(s, id)| (s.clone(), *id))
                .collect();
            for (s, id) in entries {
                writeln!(self.out, ".Lstr_{}:", id).unwrap();
                writeln!(self.out, "    .asciz \"{}\"", asm_escape(&s)).unwrap();
            }
            writeln!(self.out).unwrap();
        }

        if self.target == TargetTriple::LinuxX86_64 {
            writeln!(self.out, ".section .note.GNU-stack,\"\",@progbits").unwrap();
        }
    }

    fn loc_str(loc: ValueLoc) -> String {
        match loc {
            ValueLoc::Reg(r) => r.to_string(),
            ValueLoc::Xmm(xr) => xr.to_string(),
            ValueLoc::Stack(off) => format!("{}(%rbp)", off),
        }
    }

    fn load_val(&mut self, loc: ValueLoc, scratch: &str) {
        match loc {
            ValueLoc::Reg(r) if r == scratch => {}
            ValueLoc::Reg(r) => writeln!(self.out, "    mov {}, {}", r, scratch).unwrap(),
            ValueLoc::Xmm(xr) => writeln!(self.out, "    movq {}, {}", xr, scratch).unwrap(),
            ValueLoc::Stack(off) => writeln!(self.out, "    mov {}(%rbp), {}", off, scratch).unwrap(),
        }
    }

    fn store_val(&mut self, src_reg: &str, loc: ValueLoc) {
        match loc {
            ValueLoc::Reg(r) if r == src_reg => {}
            ValueLoc::Reg(r) => writeln!(self.out, "    mov {}, {}", src_reg, r).unwrap(),
            ValueLoc::Xmm(xr) => writeln!(self.out, "    movq {}, {}", src_reg, xr).unwrap(),
            ValueLoc::Stack(off) => writeln!(self.out, "    mov {}, {}(%rbp)", src_reg, off).unwrap(),
        }
    }

    fn load_xmm(&mut self, loc: ValueLoc, xmm: &str) {
        match loc {
            ValueLoc::Stack(off) => writeln!(self.out, "    movsd {}(%rbp), {}", off, xmm).unwrap(),
            ValueLoc::Xmm(xr) if xr == xmm => {}
            ValueLoc::Xmm(xr) => writeln!(self.out, "    movsd {}, {}", xr, xmm).unwrap(),
            ValueLoc::Reg(r) => writeln!(self.out, "    movq {}, {}", r, xmm).unwrap(),
        }
    }

    fn store_xmm(&mut self, xmm: &str, loc: ValueLoc) {
        match loc {
            ValueLoc::Stack(off) => writeln!(self.out, "    movsd {}, {}(%rbp)", xmm, off).unwrap(),
            ValueLoc::Xmm(xr) if xr == xmm => {}
            ValueLoc::Xmm(xr) => writeln!(self.out, "    movsd {}, {}", xmm, xr).unwrap(),
            ValueLoc::Reg(r) => writeln!(self.out, "    movq {}, {}", xmm, r).unwrap(),
        }
    }

    fn emit_epilogue(&mut self, saved_regs: &[&'static str]) {
        if saved_regs.is_empty() {
            writeln!(self.out, "    mov %rbp, %rsp").unwrap();
        } else {
            let saved_bytes = saved_regs.len() * 8;
            writeln!(self.out, "    lea -{}(%rbp), %rsp", saved_bytes).unwrap();
            for reg in saved_regs.iter().rev() {
                writeln!(self.out, "    pop {}", reg).unwrap();
            }
        }
        writeln!(self.out, "    pop %rbp").unwrap();
        writeln!(self.out, "    ret").unwrap();
    }

    fn emit_function(&mut self, func: &IrFunction, is_entry: bool) {
        let sym = mangle_symbol(&func.name);
        if is_entry {
            self.has_main = true;
            writeln!(self.out, ".global cxw_main").unwrap();
        }
        writeln!(self.out, ".global {}", sym).unwrap();
        if is_entry {
            writeln!(self.out, "cxw_main:").unwrap();
        }
        writeln!(self.out, "{}:", sym).unwrap();

        let ra = allocate_registers_with_xmm(func, self.abi == CallingConv::SysV64);
        let mut val_types: BTreeMap<ValueId, IrType> = BTreeMap::new();
        for (vid, _, ty) in &func.params {
            val_types.insert(*vid, ty.clone());
        }
        for bb in &func.blocks {
            for inst in &bb.insts {
                if let Some(dst) = inst.dst {
                    val_types.insert(dst, inst.ty.clone());
                }
            }
        }

        let callee_bytes = ra.used_callee_saved.len() * 8;
        let raw_bytes = ra.slot_count * 8 + self.shadow_space();
        // Ensure (callee_bytes + frame_bytes) is 16-byte aligned for SysV64/Win64 calls.
        let total_aligned = (callee_bytes + raw_bytes + 15) & !15;
        let frame_bytes = total_aligned.saturating_sub(callee_bytes);

        // Function prologue.
        writeln!(self.out, "    push %rbp").unwrap();
        writeln!(self.out, "    mov %rsp, %rbp").unwrap();
        for reg in &ra.used_callee_saved {
            writeln!(self.out, "    push {}", reg).unwrap();
        }
        if frame_bytes > 0 {
            writeln!(self.out, "    sub ${}, %rsp", frame_bytes).unwrap();
        }

        // Move incoming parameters (GPR or XMM) into their allocated locations.
        let arg_regs = self.arg_regs();
        let xmm_limit = if self.abi == CallingConv::Win64 { 4 } else { 8 };
        if self.abi == CallingConv::Win64 {
            for (i, (vid, _, ty)) in func.params.iter().enumerate() {
                let loc = ra.value_loc[vid];
                if i < xmm_limit {
                    if ty.is_float() {
                        self.store_xmm(&format!("%xmm{}", i), loc);
                    } else {
                        self.store_val(arg_regs[i], loc);
                    }
                } else {
                    // Caller stack: saved %rbp (8) + return addr (8) + shadow space (32) = 48.
                    let caller_off = 48 + ((i - xmm_limit) as i64) * 8;
                    writeln!(self.out, "    mov {}(%rbp), %rax", caller_off).unwrap();
                    self.store_val("%rax", loc);
                }
            }
        } else {
            // SysV64: GPR (max 6) and XMM (max 8) register pools are independent;
            // every spilled parameter (GPR or FP) shares contiguous 8B slots from 16(%rbp).
            let mut gp_idx = 0usize;
            let mut fp_idx = 0usize;
            let mut stack_idx = 0usize;
            for (vid, _, ty) in &func.params {
                let loc = ra.value_loc[vid];
                if ty.is_float() {
                    if fp_idx < xmm_limit {
                        self.store_xmm(&format!("%xmm{}", fp_idx), loc);
                        fp_idx += 1;
                    } else {
                        let caller_off = 16 + (stack_idx as i64) * 8;
                        writeln!(self.out, "    mov {}(%rbp), %rax", caller_off).unwrap();
                        self.store_val("%rax", loc);
                        stack_idx += 1;
                    }
                } else if gp_idx < arg_regs.len() {
                    self.store_val(arg_regs[gp_idx], loc);
                    gp_idx += 1;
                } else {
                    let caller_off = 16 + (stack_idx as i64) * 8;
                    writeln!(self.out, "    mov {}(%rbp), %rax", caller_off).unwrap();
                    self.store_val("%rax", loc);
                    stack_idx += 1;
                }
            }
        }

        // Precompute single-def i32 constants and use counts for safe immediate folding & Cmp+CondBr fusion.
        let mut def_counts: BTreeMap<ValueId, usize> = BTreeMap::new();
        let mut use_counts: BTreeMap<ValueId, usize> = BTreeMap::new();
        let mut raw_const_i32: BTreeMap<ValueId, i32> = BTreeMap::new();
        for (vid, _, _) in &func.params {
            *def_counts.entry(*vid).or_insert(0) += 1;
        }
        for bb in &func.blocks {
            for inst in &bb.insts {
                if let Some(d) = inst.dst {
                    *def_counts.entry(d).or_insert(0) += 1;
                    if let IrOp::ConstInt(n) = &inst.op {
                        let v = *n as i64;
                        if v > i32::MIN as i64 && v <= i32::MAX as i64 && !val_types.get(&d).is_some_and(IrType::is_float) {
                            raw_const_i32.insert(d, v as i32);
                        }
                    }
                }
                for opnd in inst.op.operands() {
                    *use_counts.entry(opnd).or_insert(0) += 1;
                }
            }
            for opnd in bb.terminator.operands() {
                *use_counts.entry(opnd).or_insert(0) += 1;
            }
        }
        let const_i32: BTreeMap<ValueId, i32> = raw_const_i32
            .into_iter()
            .filter(|(vid, _)| def_counts.get(vid).copied().unwrap_or(0) == 1)
            .collect();
        // Count uses that CANNOT be folded as an immediate operand (so dead ConstInts can be skipped).
        let mut non_imm_uses: BTreeMap<ValueId, usize> = BTreeMap::new();
        for bb in &func.blocks {
            for inst in &bb.insts {
                let foldable_rhs = match &inst.op {
                    IrOp::BinOp { op, lhs, rhs } if !val_types.get(lhs).is_some_and(IrType::is_float) => {
                        if matches!(
                            op,
                            IrBinOp::Add
                                | IrBinOp::Sub
                                | IrBinOp::Eq
                                | IrBinOp::NotEq
                                | IrBinOp::Lt
                                | IrBinOp::LtEq
                                | IrBinOp::Gt
                                | IrBinOp::GtEq
                        ) && const_i32.contains_key(rhs)
                        {
                            Some(*rhs)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                for opnd in inst.op.operands() {
                    if foldable_rhs == Some(opnd) {
                        continue;
                    }
                    *non_imm_uses.entry(opnd).or_insert(0) += 1;
                }
            }
            for opnd in bb.terminator.operands() {
                *non_imm_uses.entry(opnd).or_insert(0) += 1;
            }
        }

        let ret_is_float = func.ret_ty.is_float();
        for bb in &func.blocks {
            writeln!(self.out, ".L{}_bb{}:", sym, bb.id.0).unwrap();
            let mut fused_cmp: Option<(IrBinOp, ValueId, ValueId, BlockId, BlockId)> = None;
            if let Terminator::CondBr { cond, then_bb, else_bb } = &bb.terminator {
                if use_counts.get(cond).copied().unwrap_or(0) == 1 {
                    if let Some(last) = bb.insts.last() {
                        if last.dst == Some(*cond) {
                            if let IrOp::BinOp { op, lhs, rhs } = &last.op {
                                if !val_types.get(lhs).is_some_and(IrType::is_float)
                                    && matches!(
                                        op,
                                        IrBinOp::Eq
                                            | IrBinOp::NotEq
                                            | IrBinOp::Lt
                                            | IrBinOp::LtEq
                                            | IrBinOp::Gt
                                            | IrBinOp::GtEq
                                    )
                                {
                                    fused_cmp = Some((*op, *lhs, *rhs, *then_bb, *else_bb));
                                }
                            }
                        }
                    }
                }
            }
            let emit_count = if fused_cmp.is_some() {
                bb.insts.len() - 1
            } else {
                bb.insts.len()
            };
            for inst in &bb.insts[..emit_count] {
                self.emit_inst(
                    &sym,
                    inst,
                    &ra.value_loc,
                    &ra.stack_alloc_slots,
                    &val_types,
                    &const_i32,
                    &non_imm_uses,
                );
            }
            if let Some((op, lhs, rhs, then_bb, else_bb)) = fused_cmp {
                let cc = match op {
                    IrBinOp::Eq => "e",
                    IrBinOp::NotEq => "ne",
                    IrBinOp::Lt => "l",
                    IrBinOp::LtEq => "le",
                    IrBinOp::Gt => "g",
                    IrBinOp::GtEq => "ge",
                    _ => unreachable!(),
                };
                let lloc = ra.value_loc[&lhs];
                if let Some(&imm) = const_i32.get(&rhs) {
                    match lloc {
                        ValueLoc::Reg(lr) => writeln!(self.out, "    cmp ${}, {}", imm, lr).unwrap(),
                        _ => {
                            self.load_val(lloc, "%rax");
                            writeln!(self.out, "    cmp ${}, %rax", imm).unwrap();
                        }
                    }
                } else {
                    self.load_val(lloc, "%rax");
                    writeln!(self.out, "    cmp {}, %rax", Self::loc_str(ra.value_loc[&rhs])).unwrap();
                }
                writeln!(self.out, "    j{} .L{}_bb{}", cc, sym, then_bb.0).unwrap();
                writeln!(self.out, "    jmp .L{}_bb{}", sym, else_bb.0).unwrap();
            } else {
                self.emit_terminator(&sym, &bb.terminator, &ra.value_loc, &ra.used_callee_saved, ret_is_float);
            }
        }

        writeln!(self.out).unwrap();
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_inst(
        &mut self,
        fn_sym: &str,
        inst: &IrInst,
        locs: &BTreeMap<ValueId, ValueLoc>,
        alloc_slots: &BTreeMap<ValueId, i64>,
        val_types: &BTreeMap<ValueId, IrType>,
        const_i32: &BTreeMap<ValueId, i32>,
        non_imm_uses: &BTreeMap<ValueId, usize>,
    ) {
        let _ = fn_sym;
        let dst_loc = inst.dst.and_then(|d| locs.get(&d).copied());

        if self.debug_info {
            if let Some(loc) = inst.loc {
                writeln!(self.out, "    # loc file={} byte={}", loc.file_id, loc.start).unwrap();
            }
        }

        match &inst.op {
            IrOp::ConstInt(n) => {
                if let (Some(dst), Some(loc)) = (inst.dst, dst_loc) {
                    if const_i32.contains_key(&dst) && non_imm_uses.get(&dst).copied().unwrap_or(0) == 0 {
                        return;
                    }
                    let v = *n as i64;
                    if v == 0 {
                        match loc {
                            ValueLoc::Reg(r) => writeln!(self.out, "    xor {}, {}", r, r).unwrap(),
                            ValueLoc::Xmm(xr) => writeln!(self.out, "    xorpd {}, {}", xr, xr).unwrap(),
                            ValueLoc::Stack(off) => writeln!(self.out, "    movq $0, {}(%rbp)", off).unwrap(),
                        }
                    } else if let ValueLoc::Reg(r) = loc {
                        writeln!(self.out, "    movabs ${}, {}", v, r).unwrap();
                    } else {
                        writeln!(self.out, "    movabs ${}, %rax", v).unwrap();
                        self.store_val("%rax", loc);
                    }
                }
            }
            IrOp::ConstBool(b) => {
                if let Some(loc) = dst_loc {
                    let imm = if *b { 1 } else { 0 };
                    match loc {
                        ValueLoc::Reg(r) => writeln!(self.out, "    mov ${}, {}", imm, r).unwrap(),
                        ValueLoc::Xmm(xr) => {
                            writeln!(self.out, "    mov ${}, %rax", imm).unwrap();
                            writeln!(self.out, "    movq %rax, {}", xr).unwrap();
                        }
                        ValueLoc::Stack(off) => writeln!(self.out, "    movq ${}, {}(%rbp)", imm, off).unwrap(),
                    }
                }
            }
            IrOp::ConstNone => {
                if let Some(loc) = dst_loc {
                    match loc {
                        ValueLoc::Reg(r) => writeln!(self.out, "    xor {}, {}", r, r).unwrap(),
                        ValueLoc::Xmm(xr) => writeln!(self.out, "    xorpd {}, {}", xr, xr).unwrap(),
                        ValueLoc::Stack(off) => writeln!(self.out, "    movq $0, {}(%rbp)", off).unwrap(),
                    }
                }
            }
            IrOp::ConstText(s) => {
                if let Some(loc) = dst_loc {
                    let sid = self.intern_string(s);
                    let dst = Self::loc_str(loc);
                    if matches!(loc, ValueLoc::Reg(_)) {
                        writeln!(self.out, "    lea .Lstr_{}(%rip), {}", sid, dst).unwrap();
                    } else {
                        writeln!(self.out, "    lea .Lstr_{}(%rip), %rax", sid).unwrap();
                        self.store_val("%rax", loc);
                    }
                }
            }
            IrOp::ConstFloat(raw) => {
                if let Some(loc) = dst_loc {
                    let val = parse_float_literal(raw);
                    if val == 0.0 && val.is_sign_positive() {
                        if let ValueLoc::Xmm(xr) = loc {
                            writeln!(self.out, "    xorpd {}, {}", xr, xr).unwrap();
                        } else {
                            writeln!(self.out, "    movq $0, %rax").unwrap();
                            self.store_val("%rax", loc);
                        }
                    } else {
                        let bits = val.to_bits() as i64;
                        writeln!(self.out, "    movabs ${}, %rax", bits).unwrap();
                        self.store_val("%rax", loc);
                    }
                }
            }
            IrOp::Copy(src) | IrOp::Move { src } => {
                if let Some(loc) = dst_loc {
                    let sloc = locs[src];
                    if sloc != loc {
                        match (sloc, loc) {
                            (ValueLoc::Reg(sr), ValueLoc::Reg(dr)) => {
                                writeln!(self.out, "    mov {}, {}", sr, dr).unwrap();
                            }
                            (ValueLoc::Xmm(sx), ValueLoc::Xmm(dx)) => {
                                writeln!(self.out, "    movsd {}, {}", sx, dx).unwrap();
                            }
                            (ValueLoc::Reg(sr), ValueLoc::Stack(off)) => {
                                writeln!(self.out, "    mov {}, {}(%rbp)", sr, off).unwrap();
                            }
                            (ValueLoc::Stack(off), ValueLoc::Reg(dr)) => {
                                writeln!(self.out, "    mov {}(%rbp), {}", off, dr).unwrap();
                            }
                            (ValueLoc::Xmm(sx), ValueLoc::Stack(off)) => {
                                writeln!(self.out, "    movsd {}, {}(%rbp)", sx, off).unwrap();
                            }
                            (ValueLoc::Stack(off), ValueLoc::Xmm(dx)) => {
                                writeln!(self.out, "    movsd {}(%rbp), {}", off, dx).unwrap();
                            }
                            _ => {
                                self.load_val(sloc, "%rax");
                                self.store_val("%rax", loc);
                            }
                        }
                    }
                }
            }
            IrOp::Cast { src, target } => {
                if let Some(loc) = dst_loc {
                    let sloc = locs[src];
                    let src_is_float = val_types.get(src).is_some_and(IrType::is_float);
                    let dst_is_float = target.is_float();
                    match (src_is_float, dst_is_float) {
                        (false, true) => {
                            self.load_val(sloc, "%rax");
                            writeln!(self.out, "    cvtsi2sd %rax, %xmm0").unwrap();
                            self.store_xmm("%xmm0", loc);
                        }
                        (true, false) => {
                            self.load_xmm(sloc, "%xmm0");
                            writeln!(self.out, "    cvttsd2si %xmm0, %rax").unwrap();
                            self.store_val("%rax", loc);
                        }
                        _ => {
                            self.load_val(sloc, "%rax");
                            self.store_val("%rax", loc);
                        }
                    }
                }
            }
            IrOp::StackAlloc { .. } => {
                if let (Some(dst), Some(loc)) = (inst.dst, dst_loc) {
                    let backing = alloc_slots[&dst];
                    if let ValueLoc::Reg(r) = loc {
                        writeln!(self.out, "    lea {}(%rbp), {}", backing, r).unwrap();
                    } else {
                        writeln!(self.out, "    lea {}(%rbp), %rax", backing).unwrap();
                        self.store_val("%rax", loc);
                    }
                }
            }
            IrOp::HeapAlloc { .. } => {
                if let Some(loc) = dst_loc {
                    self.emit_call_raw("cxw_rt_heap_alloc", &[CallArg::Const(64)], false);
                    self.store_val("%rax", loc);
                }
            }
            IrOp::Load { ptr } => {
                if let Some(loc) = dst_loc {
                    if let Some(&backing) = alloc_slots.get(ptr) {
                        match loc {
                            ValueLoc::Xmm(xr) => {
                                writeln!(self.out, "    movsd {}(%rbp), {}", backing, xr).unwrap();
                            }
                            ValueLoc::Reg(r) => {
                                writeln!(self.out, "    mov {}(%rbp), {}", backing, r).unwrap();
                            }
                            ValueLoc::Stack(off) => {
                                writeln!(self.out, "    mov {}(%rbp), %rax", backing).unwrap();
                                writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                            }
                        }
                    } else {
                        self.load_val(locs[ptr], "%rax");
                        writeln!(self.out, "    mov (%rax), %rax").unwrap();
                        self.store_val("%rax", loc);
                    }
                }
            }
            IrOp::Store { ptr, value } => {
                if let Some(&backing) = alloc_slots.get(ptr) {
                    match locs[value] {
                        ValueLoc::Xmm(xr) => {
                            writeln!(self.out, "    movsd {}, {}(%rbp)", xr, backing).unwrap();
                        }
                        ValueLoc::Reg(r) => {
                            writeln!(self.out, "    mov {}, {}(%rbp)", r, backing).unwrap();
                        }
                        ValueLoc::Stack(off) => {
                            writeln!(self.out, "    mov {}(%rbp), %rax", off).unwrap();
                            writeln!(self.out, "    mov %rax, {}(%rbp)", backing).unwrap();
                        }
                    }
                } else {
                    self.load_val(locs[ptr], "%rax");
                    self.load_val(locs[value], "%rcx");
                    writeln!(self.out, "    mov %rcx, (%rax)").unwrap();
                }
            }
            IrOp::BorrowShared { src } | IrOp::BorrowMut { src } => {
                if let Some(loc) = dst_loc {
                    match locs[src] {
                        ValueLoc::Stack(off) => {
                            writeln!(self.out, "    lea {}(%rbp), %rax", off).unwrap();
                            self.store_val("%rax", loc);
                        }
                        ValueLoc::Reg(r) => {
                            self.store_val(r, loc);
                        }
                        ValueLoc::Xmm(xr) => {
                            writeln!(self.out, "    movq {}, %rax", xr).unwrap();
                            self.store_val("%rax", loc);
                        }
                    }
                }
            }
            IrOp::UnaryOp { op, src } => {
                if let Some(loc) = dst_loc {
                    let is_float = inst.ty.is_float()
                        || val_types.get(src).is_some_and(IrType::is_float);
                    self.load_val(locs[src], "%rax");
                    match op {
                        IrUnaryOp::Neg if is_float => {
                            writeln!(self.out, "    movabs $0x8000000000000000, %rcx").unwrap();
                            writeln!(self.out, "    xor %rcx, %rax").unwrap();
                        }
                        IrUnaryOp::Neg => writeln!(self.out, "    neg %rax").unwrap(),
                        IrUnaryOp::Not => writeln!(self.out, "    xor $1, %rax").unwrap(),
                        IrUnaryOp::BitNot => writeln!(self.out, "    not %rax").unwrap(),
                    }
                    self.store_val("%rax", loc);
                }
            }
            IrOp::BinOp { op, lhs, rhs } => {
                if let Some(loc) = dst_loc {
                    let lhs_is_float = val_types.get(lhs).is_some_and(IrType::is_float);
                    let rhs_is_float = val_types.get(rhs).is_some_and(IrType::is_float);
                    if lhs_is_float || rhs_is_float || inst.ty.is_float() {
                        self.load_xmm(locs[lhs], "%xmm0");
                        self.load_xmm(locs[rhs], "%xmm1");
                        match op {
                            IrBinOp::Add => {
                                writeln!(self.out, "    addsd %xmm1, %xmm0").unwrap();
                                self.store_xmm("%xmm0", loc);
                            }
                            IrBinOp::Sub => {
                                writeln!(self.out, "    subsd %xmm1, %xmm0").unwrap();
                                self.store_xmm("%xmm0", loc);
                            }
                            IrBinOp::Mul => {
                                writeln!(self.out, "    mulsd %xmm1, %xmm0").unwrap();
                                self.store_xmm("%xmm0", loc);
                            }
                            IrBinOp::Div => {
                                writeln!(self.out, "    divsd %xmm1, %xmm0").unwrap();
                                self.store_xmm("%xmm0", loc);
                            }
                            IrBinOp::Eq => {
                                writeln!(self.out, "    ucomisd %xmm1, %xmm0").unwrap();
                                writeln!(self.out, "    sete %al").unwrap();
                                writeln!(self.out, "    setnp %cl").unwrap();
                                writeln!(self.out, "    and %cl, %al").unwrap();
                                writeln!(self.out, "    movzbq %al, %rax").unwrap();
                                self.store_val("%rax", loc);
                            }
                            IrBinOp::NotEq => {
                                writeln!(self.out, "    ucomisd %xmm1, %xmm0").unwrap();
                                writeln!(self.out, "    setne %al").unwrap();
                                writeln!(self.out, "    setp %cl").unwrap();
                                writeln!(self.out, "    or %cl, %al").unwrap();
                                writeln!(self.out, "    movzbq %al, %rax").unwrap();
                                self.store_val("%rax", loc);
                            }
                            IrBinOp::Gt => {
                                writeln!(self.out, "    ucomisd %xmm1, %xmm0").unwrap();
                                writeln!(self.out, "    seta %al").unwrap();
                                writeln!(self.out, "    movzbq %al, %rax").unwrap();
                                self.store_val("%rax", loc);
                            }
                            IrBinOp::GtEq => {
                                writeln!(self.out, "    ucomisd %xmm1, %xmm0").unwrap();
                                writeln!(self.out, "    setae %al").unwrap();
                                writeln!(self.out, "    movzbq %al, %rax").unwrap();
                                self.store_val("%rax", loc);
                            }
                            IrBinOp::Lt => {
                                writeln!(self.out, "    ucomisd %xmm0, %xmm1").unwrap();
                                writeln!(self.out, "    seta %al").unwrap();
                                writeln!(self.out, "    movzbq %al, %rax").unwrap();
                                self.store_val("%rax", loc);
                            }
                            IrBinOp::LtEq => {
                                writeln!(self.out, "    ucomisd %xmm0, %xmm1").unwrap();
                                writeln!(self.out, "    setae %al").unwrap();
                                writeln!(self.out, "    movzbq %al, %rax").unwrap();
                                self.store_val("%rax", loc);
                            }
                            _ => {
                                writeln!(self.out, "    # unsupported float binop {:?}", op).unwrap();
                                self.store_val("%rax", loc);
                            }
                        }
                        return;
                    }

                    // Fast immediate & register-to-register path for integer BinOps.
                    let lloc = locs[lhs];
                    let rloc = locs[rhs];
                    if let Some(&imm) = const_i32.get(rhs) {
                        match op {
                            IrBinOp::Add => {
                                if let (ValueLoc::Reg(lr), ValueLoc::Reg(dr)) = (lloc, loc) {
                                    writeln!(self.out, "    lea {}({}), {}", imm, lr, dr).unwrap();
                                    return;
                                }
                                self.load_val(lloc, "%rax");
                                writeln!(self.out, "    add ${}, %rax", imm).unwrap();
                                self.store_val("%rax", loc);
                                return;
                            }
                            IrBinOp::Sub => {
                                let neg_imm = -imm;
                                if let (ValueLoc::Reg(lr), ValueLoc::Reg(dr)) = (lloc, loc) {
                                    writeln!(self.out, "    lea {}({}), {}", neg_imm, lr, dr).unwrap();
                                    return;
                                }
                                self.load_val(lloc, "%rax");
                                writeln!(self.out, "    sub ${}, %rax", imm).unwrap();
                                self.store_val("%rax", loc);
                                return;
                            }
                            IrBinOp::Eq
                            | IrBinOp::NotEq
                            | IrBinOp::Lt
                            | IrBinOp::LtEq
                            | IrBinOp::Gt
                            | IrBinOp::GtEq => {
                                let cc = match op {
                                    IrBinOp::Eq => "e",
                                    IrBinOp::NotEq => "ne",
                                    IrBinOp::Lt => "l",
                                    IrBinOp::LtEq => "le",
                                    IrBinOp::Gt => "g",
                                    IrBinOp::GtEq => "ge",
                                    _ => unreachable!(),
                                };
                                match lloc {
                                    ValueLoc::Reg(lr) => writeln!(self.out, "    cmp ${}, {}", imm, lr).unwrap(),
                                    _ => {
                                        self.load_val(lloc, "%rax");
                                        writeln!(self.out, "    cmp ${}, %rax", imm).unwrap();
                                    }
                                }
                                writeln!(self.out, "    set{} %al", cc).unwrap();
                                writeln!(self.out, "    movzbq %al, %rax").unwrap();
                                self.store_val("%rax", loc);
                                return;
                            }
                            _ => {}
                        }
                    }
                    match (op, loc) {
                        (IrBinOp::Add, ValueLoc::Reg(dr)) if lloc == loc && rloc != loc => {
                            writeln!(self.out, "    add {}, {}", Self::loc_str(rloc), dr).unwrap();
                            return;
                        }
                        (IrBinOp::Sub, ValueLoc::Reg(dr)) if lloc == loc && rloc != loc => {
                            writeln!(self.out, "    sub {}, {}", Self::loc_str(rloc), dr).unwrap();
                            return;
                        }
                        (IrBinOp::Mul, ValueLoc::Reg(dr)) if lloc == loc && rloc != loc => {
                            writeln!(self.out, "    imul {}, {}", Self::loc_str(rloc), dr).unwrap();
                            return;
                        }
                        _ => {}
                    }

                    self.load_val(lloc, "%rax");
                    match op {
                        IrBinOp::Add => writeln!(self.out, "    add {}, %rax", Self::loc_str(rloc)).unwrap(),
                        IrBinOp::Sub => writeln!(self.out, "    sub {}, %rax", Self::loc_str(rloc)).unwrap(),
                        IrBinOp::Mul => writeln!(self.out, "    imul {}, %rax", Self::loc_str(rloc)).unwrap(),
                        IrBinOp::Div => {
                            self.load_val(rloc, "%rcx");
                            writeln!(self.out, "    cqo").unwrap();
                            writeln!(self.out, "    idiv %rcx").unwrap();
                        }
                        IrBinOp::Rem => {
                            self.load_val(rloc, "%rcx");
                            writeln!(self.out, "    cqo").unwrap();
                            writeln!(self.out, "    idiv %rcx").unwrap();
                            writeln!(self.out, "    mov %rdx, %rax").unwrap();
                        }
                        IrBinOp::Pow => {
                            self.emit_call_raw(
                                "cxw_rt_pow_i64",
                                &[CallArg::Loc(lloc, false), CallArg::Loc(rloc, false)],
                                false,
                            );
                        }
                        IrBinOp::Shl => {
                            self.load_val(rloc, "%rcx");
                            writeln!(self.out, "    shl %cl, %rax").unwrap();
                        }
                        IrBinOp::Shr => {
                            self.load_val(rloc, "%rcx");
                            writeln!(self.out, "    sar %cl, %rax").unwrap();
                        }
                        IrBinOp::BitAnd | IrBinOp::And => {
                            writeln!(self.out, "    and {}, %rax", Self::loc_str(rloc)).unwrap()
                        }
                        IrBinOp::BitOr | IrBinOp::Or => {
                            writeln!(self.out, "    or {}, %rax", Self::loc_str(rloc)).unwrap()
                        }
                        IrBinOp::BitXor => {
                            writeln!(self.out, "    xor {}, %rax", Self::loc_str(rloc)).unwrap()
                        }
                        IrBinOp::Eq
                        | IrBinOp::NotEq
                        | IrBinOp::Lt
                        | IrBinOp::LtEq
                        | IrBinOp::Gt
                        | IrBinOp::GtEq => {
                            let cc = match op {
                                IrBinOp::Eq => "e",
                                IrBinOp::NotEq => "ne",
                                IrBinOp::Lt => "l",
                                IrBinOp::LtEq => "le",
                                IrBinOp::Gt => "g",
                                IrBinOp::GtEq => "ge",
                                _ => unreachable!(),
                            };
                            writeln!(self.out, "    cmp {}, %rax", Self::loc_str(rloc)).unwrap();
                            writeln!(self.out, "    set{} %al", cc).unwrap();
                            writeln!(self.out, "    movzbq %al, %rax").unwrap();
                        }
                    }
                    self.store_val("%rax", loc);
                }
            }
            IrOp::ArenaEnter { arena_id, size } => {
                let sz_arg = match size {
                    Some(v) => CallArg::Loc(locs[v], false),
                    None => CallArg::Const(4096),
                };
                self.emit_call_raw(
                    "cxw_rt_arena_enter",
                    &[sz_arg, CallArg::Const(*arena_id as i64)],
                    false,
                );
                if let Some(loc) = dst_loc {
                    self.store_val("%rax", loc);
                }
            }
            IrOp::ArenaAlloc { arena, size } => {
                self.emit_call_raw(
                    "cxw_rt_arena_alloc",
                    &[CallArg::Loc(locs[arena], false), CallArg::Loc(locs[size], false)],
                    false,
                );
                if let Some(loc) = dst_loc {
                    self.store_val("%rax", loc);
                }
            }
            IrOp::ArenaReset { arena } => {
                self.emit_call_raw("cxw_rt_arena_reset", &[CallArg::Loc(locs[arena], false)], false);
            }
            IrOp::LeaseAcquire { resource } => {
                self.emit_call_raw("cxw_rt_lease_acquire", &[CallArg::Loc(locs[resource], false)], false);
                if let Some(loc) = dst_loc {
                    self.store_val("%rax", loc);
                }
            }
            IrOp::LeaseRelease { lease } => {
                self.emit_call_raw("cxw_rt_lease_release", &[CallArg::Loc(locs[lease], false)], false);
            }
            IrOp::Call { callee, args } => {
                let param_floats = self.fn_param_is_float.get(callee).cloned();
                let call_args: Vec<CallArg> = args
                    .iter()
                    .enumerate()
                    .map(|(idx, v)| {
                        let is_fp = param_floats
                            .as_ref()
                            .and_then(|pf| pf.get(idx).copied())
                            .unwrap_or_else(|| val_types.get(v).is_some_and(IrType::is_float));
                        CallArg::Loc(locs[v], is_fp)
                    })
                    .collect();
                let ret_fp = self
                    .fn_ret_is_float
                    .get(callee)
                    .copied()
                    .unwrap_or_else(|| inst.ty.is_float());
                let target_sym = mangle_symbol(callee);
                self.emit_call_raw(&target_sym, &call_args, ret_fp);
                if let Some(loc) = dst_loc {
                    if ret_fp {
                        self.store_xmm("%xmm0", loc);
                    } else {
                        self.store_val("%rax", loc);
                    }
                }
            }
            IrOp::ExternCall { callee, args, .. } => {
                let call_args: Vec<CallArg> = args
                    .iter()
                    .map(|v| CallArg::Loc(locs[v], val_types.get(v).is_some_and(IrType::is_float)))
                    .collect();
                let ret_fp = inst.ty.is_float();
                let short = callee.rsplit("::").next().unwrap_or(callee);
                self.emit_call_raw(short, &call_args, ret_fp);
                if let Some(loc) = dst_loc {
                    if ret_fp {
                        self.store_xmm("%xmm0", loc);
                    } else {
                        self.store_val("%rax", loc);
                    }
                }
            }
            IrOp::Drop { .. } => {
                writeln!(self.out, "    # deterministic drop").unwrap();
            }
            IrOp::FieldAddr { base, .. } => {
                if let Some(loc) = dst_loc {
                    self.load_val(locs[base], "%rax");
                    self.store_val("%rax", loc);
                }
            }
            IrOp::IndexAddr { base, index } => {
                if let Some(loc) = dst_loc {
                    self.load_val(locs[base], "%rax");
                    self.load_val(locs[index], "%rcx");
                    writeln!(self.out, "    lea (%rax, %rcx, 8), %rax").unwrap();
                    self.store_val("%rax", loc);
                }
            }
            IrOp::GpuAlloc { .. }
            | IrOp::GpuFree { .. }
            | IrOp::GpuCopyH2D { .. }
            | IrOp::GpuCopyD2H { .. }
            | IrOp::GpuLaunch { .. }
            | IrOp::GpuSync
            | IrOp::Phi(_) => {
                writeln!(self.out, "    # unhandled IR op in CPU backend").unwrap();
            }
        }
    }

    fn emit_call_raw(&mut self, sym: &str, args: &[CallArg], _ret_float: bool) {
        let arg_regs = self.arg_regs();
        let xmm_limit = if self.abi == CallingConv::Win64 { 4 } else { 8 };
        let mut reg_gp: Vec<(usize, &CallArg)> = Vec::new();
        let mut reg_fp: Vec<(usize, &CallArg)> = Vec::new();
        let mut stack_args: Vec<&CallArg> = Vec::new();

        if self.abi == CallingConv::Win64 {
            for (i, arg) in args.iter().enumerate() {
                if i < xmm_limit {
                    match arg {
                        CallArg::Loc(_, true) => reg_fp.push((i, arg)),
                        _ => reg_gp.push((i, arg)),
                    }
                } else {
                    stack_args.push(arg);
                }
            }
        } else {
            let mut gp_idx = 0usize;
            let mut fp_idx = 0usize;
            for arg in args {
                match arg {
                    CallArg::Loc(_, true) => {
                        if fp_idx < xmm_limit {
                            reg_fp.push((fp_idx, arg));
                            fp_idx += 1;
                        } else {
                            stack_args.push(arg);
                        }
                    }
                    _ => {
                        if gp_idx < arg_regs.len() {
                            reg_gp.push((gp_idx, arg));
                            gp_idx += 1;
                        } else {
                            stack_args.push(arg);
                        }
                    }
                }
            }
        }

        let extra = stack_args.len();
        let shadow = self.shadow_space();
        let pad = if extra % 2 == 1 { 8 } else { 0 };
        if pad > 0 {
            writeln!(self.out, "    sub ${}, %rsp", pad).unwrap();
        }
        for arg in stack_args.iter().rev() {
            match arg {
                CallArg::Loc(loc, _) => writeln!(self.out, "    pushq {}", Self::loc_str(*loc)).unwrap(),
                CallArg::Const(n) => writeln!(self.out, "    pushq ${}", n).unwrap(),
            }
        }
        if shadow > 0 {
            writeln!(self.out, "    sub ${}, %rsp", shadow).unwrap();
        }
        for (i, arg) in reg_gp {
            let reg = arg_regs[i];
            match arg {
                CallArg::Loc(loc, _) => self.load_val(*loc, reg),
                CallArg::Const(n) => writeln!(self.out, "    mov ${}, {}", n, reg).unwrap(),
            }
        }
        for (i, arg) in reg_fp {
            if let CallArg::Loc(loc, _) = arg {
                self.load_xmm(*loc, &format!("%xmm{}", i));
            }
        }
        writeln!(self.out, "    call {}", sym).unwrap();
        let cleanup = shadow + extra * 8 + pad;
        if cleanup > 0 {
            writeln!(self.out, "    add ${}, %rsp", cleanup).unwrap();
        }
    }

    fn emit_terminator(
        &mut self,
        fn_sym: &str,
        term: &Terminator,
        locs: &BTreeMap<ValueId, ValueLoc>,
        saved_regs: &[&'static str],
        ret_is_float: bool,
    ) {
        match term {
            Terminator::Br(target) => {
                writeln!(self.out, "    jmp .L{}_bb{}", fn_sym, target.0).unwrap();
            }
            Terminator::CondBr { cond, then_bb, else_bb } => {
                let c = locs[cond];
                match c {
                    ValueLoc::Reg(r) => writeln!(self.out, "    test {}, {}", r, r).unwrap(),
                    ValueLoc::Xmm(xr) => {
                        writeln!(self.out, "    movq {}, %rax", xr).unwrap();
                        writeln!(self.out, "    test %rax, %rax").unwrap();
                    }
                    ValueLoc::Stack(off) => {
                        writeln!(self.out, "    mov {}(%rbp), %rax", off).unwrap();
                        writeln!(self.out, "    test %rax, %rax").unwrap();
                    }
                }
                writeln!(self.out, "    jnz .L{}_bb{}", fn_sym, then_bb.0).unwrap();
                writeln!(self.out, "    jmp .L{}_bb{}", fn_sym, else_bb.0).unwrap();
            }
            Terminator::Switch { scrutinee, cases, default } => {
                self.load_val(locs[scrutinee], "%rax");
                for (val, bb) in cases {
                    writeln!(self.out, "    cmp ${}, %rax", *val as i64).unwrap();
                    writeln!(self.out, "    je .L{}_bb{}", fn_sym, bb.0).unwrap();
                }
                writeln!(self.out, "    jmp .L{}_bb{}", fn_sym, default.0).unwrap();
            }
            Terminator::Ret(Some(val)) => {
                if ret_is_float {
                    self.load_xmm(locs[val], "%xmm0");
                } else {
                    self.load_val(locs[val], "%rax");
                }
                self.emit_epilogue(saved_regs);
            }
            Terminator::Ret(None) => {
                writeln!(self.out, "    xor %rax, %rax").unwrap();
                self.emit_epilogue(saved_regs);
            }
            Terminator::FailRet(val) => {
                self.load_val(locs[val], "%rax");
                self.emit_epilogue(saved_regs);
            }
            Terminator::Unreachable => {
                writeln!(self.out, "    ud2").unwrap();
            }
        }
    }
}

enum CallArg {
    Loc(ValueLoc, bool),
    Const(i64),
}

fn parse_float_literal(raw: &str) -> f64 {
    let cleaned = raw.replace('_', "");
    if let Some(s) = cleaned.strip_suffix("f32") {
        s.parse::<f32>().unwrap_or(0.0) as f64
    } else if let Some(s) = cleaned.strip_suffix("f64") {
        s.parse::<f64>().unwrap_or(0.0)
    } else {
        cleaned.parse::<f64>().unwrap_or(0.0)
    }
}

fn asm_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            other => {
                write!(out, "\\{:03o}", other).unwrap();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win64_emitter_reserves_shadow_space_and_uses_rcx_rdx() {
        let module = IrModule {
            format_version: "0.1",
            functions: vec![IrFunction {
                name: "demo::add".into(),
                is_gpu_kernel: false,
                params: vec![
                    (ValueId(0), "a".into(), IrType::I64),
                    (ValueId(1), "b".into(), IrType::I64),
                ],
                ret_ty: IrType::I64,
                effects: Vec::new(),
                next_val: 3,
                blocks: vec![BasicBlock {
                    id: BlockId(0),
                    label: "entry".into(),
                    insts: vec![IrInst {
                        dst: Some(ValueId(2)),
                        ty: IrType::I64,
                        op: IrOp::BinOp {
                            op: IrBinOp::Add,
                            lhs: ValueId(0),
                            rhs: ValueId(1),
                        },
                        loc: None,
                    }],
                    terminator: Terminator::Ret(Some(ValueId(2))),
                }],
            }],
        };

        let out = emit_assembly(&module, TargetTriple::WindowsX86_64Msvc, false);
        assert!(!out.diagnostics.has_errors());
        assert!(out.assembly.contains("mov %rcx,"));
        assert!(out.assembly.contains("mov %rdx,"));
        // Shadow space (32B) aligned with saved callee-saved regs (3 * 8 = 24B -> total 64B -> sub $40).
        assert!(out.assembly.contains("push %rbx"));
        assert!(out.assembly.contains("sub $40, %rsp"));
    }

    #[test]
    fn sse2_float_codegen_emits_addsd_and_nan_safe_ucomisd() {
        let module = IrModule {
            format_version: "0.1",
            functions: vec![IrFunction {
                name: "demo::fmath".into(),
                is_gpu_kernel: false,
                params: vec![
                    (ValueId(0), "x".into(), IrType::F64),
                    (ValueId(1), "y".into(), IrType::F64),
                ],
                ret_ty: IrType::Bool,
                effects: Vec::new(),
                next_val: 4,
                blocks: vec![BasicBlock {
                    id: BlockId(0),
                    label: "entry".into(),
                    insts: vec![
                        IrInst {
                            dst: Some(ValueId(2)),
                            ty: IrType::F64,
                            op: IrOp::BinOp { op: IrBinOp::Add, lhs: ValueId(0), rhs: ValueId(1) },
                            loc: None,
                        },
                        IrInst {
                            dst: Some(ValueId(3)),
                            ty: IrType::Bool,
                            op: IrOp::BinOp { op: IrBinOp::Eq, lhs: ValueId(2), rhs: ValueId(0) },
                            loc: None,
                        },
                    ],
                    terminator: Terminator::Ret(Some(ValueId(3))),
                }],
            }],
        };
        let out = emit_assembly(&module, TargetTriple::LinuxX86_64, false);
        assert!(!out.diagnostics.has_errors());
        assert!(out.assembly.contains("movsd %xmm0,"));
        assert!(out.assembly.contains("addsd %xmm1, %xmm0"));
        assert!(out.assembly.contains("ucomisd %xmm1, %xmm0"));
        assert!(out.assembly.contains("setnp %cl"));
    }

    #[test]
    fn sysv64_many_float_and_mixed_params_use_exact_stack_slots() {
        let mut params = Vec::new();
        for i in 0..10 {
            params.push((ValueId(i), format!("f{}", i), IrType::F64));
        }
        let module = IrModule {
            format_version: "0.1",
            functions: vec![IrFunction {
                name: "demo::sum10".into(),
                is_gpu_kernel: false,
                params,
                ret_ty: IrType::F64,
                effects: Vec::new(),
                next_val: 12,
                blocks: vec![BasicBlock {
                    id: BlockId(0),
                    label: "entry".into(),
                    insts: vec![IrInst {
                        dst: Some(ValueId(10)),
                        ty: IrType::F64,
                        op: IrOp::BinOp { op: IrBinOp::Add, lhs: ValueId(8), rhs: ValueId(9) },
                        loc: None,
                    }],
                    terminator: Terminator::Ret(Some(ValueId(10))),
                }],
            }],
        };
        let out = emit_assembly(&module, TargetTriple::LinuxX86_64, false);
        assert!(!out.diagnostics.has_errors());
        assert!(out.assembly.contains("movsd %xmm7,"));
        // 9th and 10th f64 params must be read at 16(%rbp) and 24(%rbp), NOT 32/40!
        assert!(out.assembly.contains("mov 16(%rbp), %rax"));
        assert!(out.assembly.contains("mov 24(%rbp), %rax"));
        assert!(!out.assembly.contains("mov 32(%rbp), %rax"));
    }

    #[test]
    fn arm64_and_wasm32_emit_real_code_with_zero_external_deps() {
        let module = IrModule {
            format_version: "0.1",
            functions: vec![IrFunction {
                name: "demo::add".into(),
                is_gpu_kernel: false,
                params: vec![
                    (ValueId(0), "a".into(), IrType::I64),
                    (ValueId(1), "b".into(), IrType::I64),
                ],
                ret_ty: IrType::I64,
                effects: Vec::new(),
                next_val: 3,
                blocks: vec![BasicBlock {
                    id: BlockId(0),
                    label: "entry".into(),
                    insts: vec![IrInst {
                        dst: Some(ValueId(2)),
                        ty: IrType::I64,
                        op: IrOp::BinOp { op: IrBinOp::Add, lhs: ValueId(0), rhs: ValueId(1) },
                        loc: None,
                    }],
                    terminator: Terminator::Ret(Some(ValueId(2))),
                }],
            }],
        };
        let arm = emit_assembly(&module, TargetTriple::AndroidAarch64, false);
        assert!(!arm.diagnostics.has_errors());
        assert!(arm.assembly.contains("stp x29, x30, [sp, #-16]!"));
        assert!(arm.assembly.contains("add x9, x9, x10"));

        let wat = emit_assembly(&module, TargetTriple::Wasm32, false);
        assert!(!wat.diagnostics.has_errors());
        assert!(wat.assembly.contains("(module"));
        assert!(wat.assembly.contains("(export \"add\")"));

        let wasm_bytes = emit_wasm_bytes(&module);
        assert_eq!(&wasm_bytes[0..8], &[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);
    }
}
