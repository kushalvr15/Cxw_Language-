//! CXW Phase 4 Native Backend (Option A: zero-dependency x86-64 assembly emitter).
//! Supports live SysV64 Linux x86-64 code generation and Win64 ABI emission,
//! with honest target descriptors for all 6 planned platforms.

use cxw_diagnostics::{Diagnostic, DiagnosticBag, SourceId, Span};
use cxw_ir::*;
use std::collections::BTreeMap;
use std::fmt::Write;

/// Supported target architecture & OS descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetTriple {
    LinuxX86_64,
    WindowsX86_64Msvc,
    WindowsX86_64Gnu,
    LinuxAarch64,
    WindowsAarch64,
    MacosAarch64,
    MacosX86_64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallingConv {
    SysV64,
    Win64,
    Aapcs64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetSupport {
    /// Codegen + linking + execution verified on this platform.
    NativeEmitter,
    /// Calling convention & assembly emitter implemented; linking requires Windows/MinGW host.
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
            "aarch64-pc-windows-msvc" | "windows-arm64" => TargetTriple::WindowsAarch64,
            "aarch64-apple-darwin" | "macos-arm64" => TargetTriple::MacosAarch64,
            "x86_64-apple-darwin" | "macos-x86_64" => TargetTriple::MacosX86_64,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TargetTriple::LinuxX86_64 => "x86_64-unknown-linux-gnu",
            TargetTriple::WindowsX86_64Msvc => "x86_64-pc-windows-msvc",
            TargetTriple::WindowsX86_64Gnu => "x86_64-pc-windows-gnu",
            TargetTriple::LinuxAarch64 => "aarch64-unknown-linux-gnu",
            TargetTriple::WindowsAarch64 => "aarch64-pc-windows-msvc",
            TargetTriple::MacosAarch64 => "aarch64-apple-darwin",
            TargetTriple::MacosX86_64 => "x86_64-apple-darwin",
        }
    }

    pub fn abi(self) -> CallingConv {
        match self {
            TargetTriple::LinuxX86_64 | TargetTriple::MacosX86_64 => CallingConv::SysV64,
            TargetTriple::WindowsX86_64Msvc | TargetTriple::WindowsX86_64Gnu => CallingConv::Win64,
            TargetTriple::LinuxAarch64 | TargetTriple::WindowsAarch64 | TargetTriple::MacosAarch64 => {
                CallingConv::Aapcs64
            }
        }
    }

    pub fn support(self) -> TargetSupport {
        match self {
            TargetTriple::LinuxX86_64 => TargetSupport::NativeEmitter,
            TargetTriple::WindowsX86_64Msvc | TargetTriple::WindowsX86_64Gnu => {
                TargetSupport::AsmOnlyCross
            }
            _ => TargetSupport::Planned,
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
        "rt_strlen" => "cxw_rt_strlen".into(),
        "rt_streq" => "cxw_rt_streq".into(),
        "rt_buf_append_byte" => "cxw_rt_buf_append_byte".into(),
        "rt_buf_append_cstr" => "cxw_rt_buf_append_cstr".into(),
        "rt_buf_append_i64" => "cxw_rt_buf_append_i64".into(),
        "rt_heap_alloc" => "cxw_rt_heap_alloc".into(),
        "rt_heap_free" => "cxw_rt_heap_free".into(),
        other => format!("cxw_fn_{}", other.replace("::", "__").replace('.', "_")),
    }
}

/// Emits x86-64 GAS AT&T assembly for an [`IrModule`].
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
            .with_suggestion("use 'x86_64-unknown-linux-gnu' (verified) or 'x86_64-pc-windows-gnu' (asm emitter)"),
        );
        return CodegenOutput {
            target,
            assembly: String::new(),
            has_main: false,
            diagnostics,
        };
    }

    let mut emitter = X86Emitter {
        abi: target.abi(),
        target,
        debug_info,
        out: String::new(),
        strings: BTreeMap::new(),
        next_str: 0,
        has_main: false,
    };

    emitter.emit_module(module);

    CodegenOutput {
        target,
        assembly: emitter.out,
        has_main: emitter.has_main,
        diagnostics,
    }
}

struct X86Emitter {
    abi: CallingConv,
    target: TargetTriple,
    debug_info: bool,
    out: String,
    strings: BTreeMap<String, u32>,
    next_str: u32,
    has_main: bool,
}

impl X86Emitter {
    fn arg_regs(&self) -> &'static [&'static str] {
        match self.abi {
            CallingConv::SysV64 => &["%rdi", "%rsi", "%rdx", "%rcx", "%r8", "%r9"],
            CallingConv::Win64 => &["%rcx", "%rdx", "%r8", "%r9"],
            CallingConv::Aapcs64 => &[],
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

        // Assign every ValueId and every StackAlloc backing cell an 8-byte stack slot.
        let mut val_slots: BTreeMap<ValueId, i64> = BTreeMap::new();
        let mut stack_alloc_slots: BTreeMap<ValueId, i64> = BTreeMap::new();
        let mut slot_idx = 0i64;

        let mut alloc_slot = || {
            slot_idx += 1;
            -slot_idx * 8
        };

        for (vid, _, _) in &func.params {
            val_slots.insert(*vid, alloc_slot());
        }
        for bb in &func.blocks {
            for inst in &bb.insts {
                if let Some(dst) = inst.dst {
                    val_slots.entry(dst).or_insert_with(&mut alloc_slot);
                    if matches!(inst.op, IrOp::StackAlloc { .. }) {
                        stack_alloc_slots.insert(dst, alloc_slot());
                    }
                }
            }
        }

        let raw_bytes = (slot_idx as usize) * 8 + self.shadow_space();
        let frame_bytes = (raw_bytes + 15) & !15;

        // Function prologue.
        writeln!(self.out, "    push %rbp").unwrap();
        writeln!(self.out, "    mov %rsp, %rbp").unwrap();
        if frame_bytes > 0 {
            writeln!(self.out, "    sub ${}, %rsp", frame_bytes).unwrap();
        }

        // Spill incoming parameters into their dedicated stack slots.
        let arg_regs = self.arg_regs();
        for (i, (vid, _, _)) in func.params.iter().enumerate() {
            let off = val_slots[vid];
            if i < arg_regs.len() {
                writeln!(self.out, "    mov {}, {}(%rbp)", arg_regs[i], off).unwrap();
            } else {
                // Caller stack argument offset above saved %rbp + return address.
                let extra_idx = i - arg_regs.len();
                let caller_off = 16 + (extra_idx as i64) * 8;
                writeln!(self.out, "    mov {}(%rbp), %rax", caller_off).unwrap();
                writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
            }
        }

        for bb in &func.blocks {
            writeln!(self.out, ".L{}_bb{}:", sym, bb.id.0).unwrap();
            for inst in &bb.insts {
                self.emit_inst(&sym, inst, &val_slots, &stack_alloc_slots);
            }
            self.emit_terminator(&sym, &bb.terminator, &val_slots);
        }

        writeln!(self.out).unwrap();
    }

    fn emit_inst(
        &mut self,
        fn_sym: &str,
        inst: &IrInst,
        slots: &BTreeMap<ValueId, i64>,
        alloc_slots: &BTreeMap<ValueId, i64>,
    ) {
        let _ = fn_sym;
        let dst_off = inst.dst.and_then(|d| slots.get(&d).copied());

        if self.debug_info {
            if let Some(loc) = inst.loc {
                writeln!(self.out, "    # loc file={} byte={}", loc.file_id, loc.start).unwrap();
            }
        }

        match &inst.op {
            IrOp::ConstInt(n) => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    movabs ${}, %rax", *n as i64).unwrap();
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::ConstBool(b) => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov ${}, %rax", if *b { 1 } else { 0 }).unwrap();
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::ConstNone => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    movq $0, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::ConstText(s) => {
                if let Some(off) = dst_off {
                    let sid = self.intern_string(s);
                    writeln!(self.out, "    lea .Lstr_{}(%rip), %rax", sid).unwrap();
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::ConstFloat(_) => {
                // Float codegen uses SSE2 in a follow-up increment; reserve zero slot honestly.
                if let Some(off) = dst_off {
                    writeln!(self.out, "    movq $0, {}(%rbp) # float stub", off).unwrap();
                }
            }
            IrOp::Copy(src) | IrOp::Move { src } | IrOp::Cast { src, .. } => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov {}(%rbp), %rax", slots[src]).unwrap();
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::StackAlloc { .. } => {
                if let (Some(dst), Some(off)) = (inst.dst, dst_off) {
                    let backing = alloc_slots[&dst];
                    writeln!(self.out, "    lea {}(%rbp), %rax", backing).unwrap();
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::HeapAlloc { .. } => {
                if let Some(off) = dst_off {
                    self.emit_call_raw("cxw_rt_heap_alloc", &[ImmediateArg::Const(64)]);
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::Load { ptr } => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov {}(%rbp), %rax", slots[ptr]).unwrap();
                    writeln!(self.out, "    mov (%rax), %rax").unwrap();
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::Store { ptr, value } => {
                writeln!(self.out, "    mov {}(%rbp), %rax", slots[ptr]).unwrap();
                writeln!(self.out, "    mov {}(%rbp), %rcx", slots[value]).unwrap();
                writeln!(self.out, "    mov %rcx, (%rax)").unwrap();
            }
            IrOp::BorrowShared { src } | IrOp::BorrowMut { src } => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    lea {}(%rbp), %rax", slots[src]).unwrap();
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::UnaryOp { op, src } => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov {}(%rbp), %rax", slots[src]).unwrap();
                    match op {
                        IrUnaryOp::Neg => writeln!(self.out, "    neg %rax").unwrap(),
                        IrUnaryOp::Not => writeln!(self.out, "    xor $1, %rax").unwrap(),
                        IrUnaryOp::BitNot => writeln!(self.out, "    not %rax").unwrap(),
                    }
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::BinOp { op, lhs, rhs } => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov {}(%rbp), %rax", slots[lhs]).unwrap();
                    writeln!(self.out, "    mov {}(%rbp), %rcx", slots[rhs]).unwrap();
                    match op {
                        IrBinOp::Add => writeln!(self.out, "    add %rcx, %rax").unwrap(),
                        IrBinOp::Sub => writeln!(self.out, "    sub %rcx, %rax").unwrap(),
                        IrBinOp::Mul => writeln!(self.out, "    imul %rcx, %rax").unwrap(),
                        IrBinOp::Div => {
                            writeln!(self.out, "    cqo").unwrap();
                            writeln!(self.out, "    idiv %rcx").unwrap();
                        }
                        IrBinOp::Rem => {
                            writeln!(self.out, "    cqo").unwrap();
                            writeln!(self.out, "    idiv %rcx").unwrap();
                            writeln!(self.out, "    mov %rdx, %rax").unwrap();
                        }
                        IrBinOp::Pow => {
                            self.emit_call_raw(
                                "cxw_rt_pow_i64",
                                &[ImmediateArg::Slot(slots[lhs]), ImmediateArg::Slot(slots[rhs])],
                            );
                        }
                        IrBinOp::Shl => writeln!(self.out, "    shl %cl, %rax").unwrap(),
                        IrBinOp::Shr => writeln!(self.out, "    sar %cl, %rax").unwrap(),
                        IrBinOp::BitAnd | IrBinOp::And => {
                            writeln!(self.out, "    and %rcx, %rax").unwrap()
                        }
                        IrBinOp::BitOr | IrBinOp::Or => {
                            writeln!(self.out, "    or %rcx, %rax").unwrap()
                        }
                        IrBinOp::BitXor => writeln!(self.out, "    xor %rcx, %rax").unwrap(),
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
                            writeln!(self.out, "    cmp %rcx, %rax").unwrap();
                            writeln!(self.out, "    set{} %al", cc).unwrap();
                            writeln!(self.out, "    movzbq %al, %rax").unwrap();
                        }
                    }
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::ArenaEnter { arena_id, size } => {
                let sz_arg = match size {
                    Some(v) => ImmediateArg::Slot(slots[v]),
                    None => ImmediateArg::Const(4096),
                };
                self.emit_call_raw(
                    "cxw_rt_arena_enter",
                    &[sz_arg, ImmediateArg::Const(*arena_id as i64)],
                );
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::ArenaAlloc { arena, size } => {
                self.emit_call_raw(
                    "cxw_rt_arena_alloc",
                    &[ImmediateArg::Slot(slots[arena]), ImmediateArg::Slot(slots[size])],
                );
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::ArenaReset { arena } => {
                self.emit_call_raw("cxw_rt_arena_reset", &[ImmediateArg::Slot(slots[arena])]);
            }
            IrOp::LeaseAcquire { resource } => {
                self.emit_call_raw("cxw_rt_lease_acquire", &[ImmediateArg::Slot(slots[resource])]);
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::LeaseRelease { lease } => {
                self.emit_call_raw("cxw_rt_lease_release", &[ImmediateArg::Slot(slots[lease])]);
            }
            IrOp::Call { callee, args } => {
                let imm_args: Vec<ImmediateArg> =
                    args.iter().map(|v| ImmediateArg::Slot(slots[v])).collect();
                let target_sym = mangle_symbol(callee);
                self.emit_call_raw(&target_sym, &imm_args);
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::ExternCall { callee, args, .. } => {
                let imm_args: Vec<ImmediateArg> =
                    args.iter().map(|v| ImmediateArg::Slot(slots[v])).collect();
                let short = callee.rsplit("::").next().unwrap_or(callee);
                self.emit_call_raw(short, &imm_args);
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::Drop { .. } => {
                // Inline/text literals are static or stack-scoped in Phase 4 baseline.
                writeln!(self.out, "    # deterministic drop").unwrap();
            }
            IrOp::FieldAddr { base, .. } => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov {}(%rbp), %rax", slots[base]).unwrap();
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::IndexAddr { base, index } => {
                if let Some(off) = dst_off {
                    writeln!(self.out, "    mov {}(%rbp), %rax", slots[base]).unwrap();
                    writeln!(self.out, "    mov {}(%rbp), %rcx", slots[index]).unwrap();
                    writeln!(self.out, "    lea (%rax, %rcx, 8), %rax").unwrap();
                    writeln!(self.out, "    mov %rax, {}(%rbp)", off).unwrap();
                }
            }
            IrOp::GpuAlloc { .. }
            | IrOp::GpuFree { .. }
            | IrOp::GpuCopyH2D { .. }
            | IrOp::GpuCopyD2H { .. }
            | IrOp::GpuLaunch { .. }
            | IrOp::GpuSync
            | IrOp::Phi(_) => {
                writeln!(self.out, "    # unhandled IR op in Phase 4 CPU baseline").unwrap();
            }
        }
    }

    fn emit_call_raw(&mut self, sym: &str, args: &[ImmediateArg]) {
        let arg_regs = self.arg_regs();
        let extra = args.len().saturating_sub(arg_regs.len());
        let pad = if extra % 2 == 1 { 8 } else { 0 };
        if pad > 0 {
            writeln!(self.out, "    sub ${}, %rsp", pad).unwrap();
        }
        // Push extra args right-to-left.
        for arg in args.iter().skip(arg_regs.len()).rev() {
            match arg {
                ImmediateArg::Slot(off) => {
                    writeln!(self.out, "    pushq {}(%rbp)", off).unwrap();
                }
                ImmediateArg::Const(n) => {
                    writeln!(self.out, "    pushq ${}", n).unwrap();
                }
            }
        }
        // Load register args.
        for (i, arg) in args.iter().take(arg_regs.len()).enumerate() {
            let reg = arg_regs[i];
            match arg {
                ImmediateArg::Slot(off) => {
                    writeln!(self.out, "    mov {}(%rbp), {}", off, reg).unwrap();
                }
                ImmediateArg::Const(n) => {
                    writeln!(self.out, "    mov ${}, {}", n, reg).unwrap();
                }
            }
        }
        writeln!(self.out, "    call {}", sym).unwrap();
        let cleanup = extra * 8 + pad;
        if cleanup > 0 {
            writeln!(self.out, "    add ${}, %rsp", cleanup).unwrap();
        }
    }

    fn emit_terminator(
        &mut self,
        fn_sym: &str,
        term: &Terminator,
        slots: &BTreeMap<ValueId, i64>,
    ) {
        match term {
            Terminator::Br(target) => {
                writeln!(self.out, "    jmp .L{}_bb{}", fn_sym, target.0).unwrap();
            }
            Terminator::CondBr { cond, then_bb, else_bb } => {
                writeln!(self.out, "    mov {}(%rbp), %rax", slots[cond]).unwrap();
                writeln!(self.out, "    test %rax, %rax").unwrap();
                writeln!(self.out, "    jnz .L{}_bb{}", fn_sym, then_bb.0).unwrap();
                writeln!(self.out, "    jmp .L{}_bb{}", fn_sym, else_bb.0).unwrap();
            }
            Terminator::Switch { scrutinee, cases, default } => {
                writeln!(self.out, "    mov {}(%rbp), %rax", slots[scrutinee]).unwrap();
                for (val, bb) in cases {
                    writeln!(self.out, "    cmp ${}, %rax", *val as i64).unwrap();
                    writeln!(self.out, "    je .L{}_bb{}", fn_sym, bb.0).unwrap();
                }
                writeln!(self.out, "    jmp .L{}_bb{}", fn_sym, default.0).unwrap();
            }
            Terminator::Ret(Some(val)) => {
                writeln!(self.out, "    mov {}(%rbp), %rax", slots[val]).unwrap();
                writeln!(self.out, "    mov %rbp, %rsp").unwrap();
                writeln!(self.out, "    pop %rbp").unwrap();
                writeln!(self.out, "    ret").unwrap();
            }
            Terminator::Ret(None) => {
                writeln!(self.out, "    xor %rax, %rax").unwrap();
                writeln!(self.out, "    mov %rbp, %rsp").unwrap();
                writeln!(self.out, "    pop %rbp").unwrap();
                writeln!(self.out, "    ret").unwrap();
            }
            Terminator::FailRet(val) => {
                writeln!(self.out, "    mov {}(%rbp), %rax", slots[val]).unwrap();
                writeln!(self.out, "    mov %rbp, %rsp").unwrap();
                writeln!(self.out, "    pop %rbp").unwrap();
                writeln!(self.out, "    ret").unwrap();
            }
            Terminator::Unreachable => {
                writeln!(self.out, "    ud2").unwrap();
            }
        }
    }
}

enum ImmediateArg {
    Slot(i64),
    Const(i64),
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
        assert!(out.assembly.contains("sub $64, %rsp")); // 24B slots + 32B Win64 shadow aligned to 64
    }

    #[test]
    fn planned_arm64_target_reports_e0801_honestly() {
        let module = IrModule { format_version: "0.1", functions: vec![] };
        let out = emit_assembly(&module, TargetTriple::LinuxAarch64, false);
        assert!(out.diagnostics.items().iter().any(|d| d.code == "E0801"));
    }
}
