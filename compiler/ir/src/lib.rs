//! CXW Typed Three-Address SSA-Compatible Intermediate Representation (`.cxw.ir`).

pub mod lower;
pub mod validate;

use std::fmt::Write;

pub use lower::lower_to_ir;
pub use validate::validate_ir;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ValueId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DebugLoc {
    pub file_id: u32,
    pub start: usize,
}

/// Explicit IR type system.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IrType {
    Void,
    Bool,
    Char,
    Text,
    I8,
    I16,
    I32,
    I64,
    I128,
    U8,
    U16,
    U32,
    U64,
    U128,
    Isize,
    Usize,
    F32,
    F64,
    Ptr(Box<IrType>),
    Arena,
    Lease(Box<IrType>),
    Tensor(Box<IrType>),
    Named(String),
    Tuple(Vec<IrType>),
}

impl IrType {
    pub fn display(&self) -> String {
        match self {
            IrType::Void => "void".into(),
            IrType::Bool => "bool".into(),
            IrType::Char => "char".into(),
            IrType::Text => "text".into(),
            IrType::I8 => "i8".into(),
            IrType::I16 => "i16".into(),
            IrType::I32 => "i32".into(),
            IrType::I64 => "i64".into(),
            IrType::I128 => "i128".into(),
            IrType::U8 => "u8".into(),
            IrType::U16 => "u16".into(),
            IrType::U32 => "u32".into(),
            IrType::U64 => "u64".into(),
            IrType::U128 => "u128".into(),
            IrType::Isize => "isize".into(),
            IrType::Usize => "usize".into(),
            IrType::F32 => "f32".into(),
            IrType::F64 => "f64".into(),
            IrType::Ptr(t) => format!("ptr<{}>", t.display()),
            IrType::Arena => "arena".into(),
            IrType::Lease(t) => format!("lease<{}>", t.display()),
            IrType::Tensor(t) => format!("tensor<{}>", t.display()),
            IrType::Named(n) => n.clone(),
            IrType::Tuple(ts) => format!(
                "({})",
                ts.iter().map(IrType::display).collect::<Vec<_>>().join(", ")
            ),
        }
    }

    pub fn is_int(&self) -> bool {
        matches!(
            self,
            IrType::I8
                | IrType::I16
                | IrType::I32
                | IrType::I64
                | IrType::I128
                | IrType::U8
                | IrType::U16
                | IrType::U32
                | IrType::U64
                | IrType::U128
                | IrType::Isize
                | IrType::Usize
        )
    }

    pub fn is_float(&self) -> bool {
        matches!(self, IrType::F32 | IrType::F64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IrBinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Shl,
    Shr,
    BitAnd,
    BitXor,
    BitOr,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
}

impl IrBinOp {
    pub fn as_str(self) -> &'static str {
        match self {
            IrBinOp::Add => "add",
            IrBinOp::Sub => "sub",
            IrBinOp::Mul => "mul",
            IrBinOp::Div => "div",
            IrBinOp::Rem => "rem",
            IrBinOp::Pow => "pow",
            IrBinOp::Shl => "shl",
            IrBinOp::Shr => "shr",
            IrBinOp::BitAnd => "bit_and",
            IrBinOp::BitXor => "bit_xor",
            IrBinOp::BitOr => "bit_or",
            IrBinOp::Eq => "eq",
            IrBinOp::NotEq => "ne",
            IrBinOp::Lt => "lt",
            IrBinOp::LtEq => "le",
            IrBinOp::Gt => "gt",
            IrBinOp::GtEq => "ge",
            IrBinOp::And => "and",
            IrBinOp::Or => "or",
        }
    }

    pub fn is_cmp(self) -> bool {
        matches!(
            self,
            IrBinOp::Eq
                | IrBinOp::NotEq
                | IrBinOp::Lt
                | IrBinOp::LtEq
                | IrBinOp::Gt
                | IrBinOp::GtEq
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IrUnaryOp {
    Neg,
    Not,
    BitNot,
}

impl IrUnaryOp {
    pub fn as_str(self) -> &'static str {
        match self {
            IrUnaryOp::Neg => "neg",
            IrUnaryOp::Not => "not",
            IrUnaryOp::BitNot => "bit_not",
        }
    }
}

/// Three-address IR instruction.
#[derive(Debug, Clone, PartialEq)]
pub struct IrInst {
    pub dst: Option<ValueId>,
    pub ty: IrType,
    pub op: IrOp,
    pub loc: Option<DebugLoc>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum IrOp {
    ConstInt(i128),
    ConstFloat(String),
    ConstBool(bool),
    ConstText(String),
    ConstNone,
    Copy(ValueId),
    BinOp { op: IrBinOp, lhs: ValueId, rhs: ValueId },
    UnaryOp { op: IrUnaryOp, src: ValueId },
    Cast { src: ValueId, target: IrType },
    StackAlloc { name: String, alloc_ty: IrType },
    HeapAlloc { alloc_ty: IrType },
    Load { ptr: ValueId },
    Store { ptr: ValueId, value: ValueId },
    FieldAddr { base: ValueId, field: String },
    IndexAddr { base: ValueId, index: ValueId },
    Move { src: ValueId },
    Drop { src: ValueId },
    BorrowShared { src: ValueId },
    BorrowMut { src: ValueId },
    ArenaEnter { arena_id: u32, size: Option<ValueId> },
    ArenaAlloc { arena: ValueId, size: ValueId },
    ArenaReset { arena: ValueId },
    LeaseAcquire { resource: ValueId },
    LeaseRelease { lease: ValueId },
    GpuAlloc { elem_ty: IrType, count: ValueId },
    GpuFree { buf: ValueId },
    GpuCopyH2D { dst: ValueId, src: ValueId },
    GpuCopyD2H { dst: ValueId, src: ValueId },
    GpuLaunch { kernel: String, args: Vec<ValueId> },
    GpuSync,
    Call { callee: String, args: Vec<ValueId> },
    ExternCall { abi: String, callee: String, args: Vec<ValueId> },
    Phi(Vec<(BlockId, ValueId)>),
}

impl IrOp {
    /// Returns every `ValueId` read by this instruction.
    pub fn operands(&self) -> Vec<ValueId> {
        match self {
            IrOp::ConstInt(_)
            | IrOp::ConstFloat(_)
            | IrOp::ConstBool(_)
            | IrOp::ConstText(_)
            | IrOp::ConstNone
            | IrOp::StackAlloc { .. }
            | IrOp::HeapAlloc { .. }
            | IrOp::GpuSync => Vec::new(),
            IrOp::Copy(v)
            | IrOp::Cast { src: v, .. }
            | IrOp::Load { ptr: v }
            | IrOp::FieldAddr { base: v, .. }
            | IrOp::Move { src: v }
            | IrOp::Drop { src: v }
            | IrOp::BorrowShared { src: v }
            | IrOp::BorrowMut { src: v }
            | IrOp::ArenaReset { arena: v }
            | IrOp::LeaseAcquire { resource: v }
            | IrOp::LeaseRelease { lease: v }
            | IrOp::GpuAlloc { count: v, .. }
            | IrOp::GpuFree { buf: v } => vec![*v],
            IrOp::ArenaEnter { size, .. } => size.iter().copied().collect(),
            IrOp::BinOp { lhs, rhs, .. } => vec![*lhs, *rhs],
            IrOp::UnaryOp { src, .. } => vec![*src],
            IrOp::Store { ptr, value } => vec![*ptr, *value],
            IrOp::IndexAddr { base, index } => vec![*base, *index],
            IrOp::ArenaAlloc { arena, size } => vec![*arena, *size],
            IrOp::GpuCopyH2D { dst, src } | IrOp::GpuCopyD2H { dst, src } => vec![*dst, *src],
            IrOp::GpuLaunch { args, .. }
            | IrOp::Call { args, .. }
            | IrOp::ExternCall { args, .. } => args.clone(),
            IrOp::Phi(entries) => entries.iter().map(|(_, v)| *v).collect(),
        }
    }

    /// Rewrites every operand `ValueId` using the provided closure.
    pub fn remap_operands(&mut self, mut f: impl FnMut(ValueId) -> ValueId) {
        match self {
            IrOp::ConstInt(_)
            | IrOp::ConstFloat(_)
            | IrOp::ConstBool(_)
            | IrOp::ConstText(_)
            | IrOp::ConstNone
            | IrOp::StackAlloc { .. }
            | IrOp::HeapAlloc { .. }
            | IrOp::GpuSync => {}
            IrOp::Copy(v)
            | IrOp::Cast { src: v, .. }
            | IrOp::Load { ptr: v }
            | IrOp::FieldAddr { base: v, .. }
            | IrOp::Move { src: v }
            | IrOp::Drop { src: v }
            | IrOp::BorrowShared { src: v }
            | IrOp::BorrowMut { src: v }
            | IrOp::ArenaReset { arena: v }
            | IrOp::LeaseAcquire { resource: v }
            | IrOp::LeaseRelease { lease: v }
            | IrOp::GpuAlloc { count: v, .. }
            | IrOp::GpuFree { buf: v } => *v = f(*v),
            IrOp::ArenaEnter { size: Some(v), .. } => *v = f(*v),
            IrOp::ArenaEnter { size: None, .. } => {}
            IrOp::BinOp { lhs, rhs, .. } => {
                *lhs = f(*lhs);
                *rhs = f(*rhs);
            }
            IrOp::UnaryOp { src, .. } => *src = f(*src),
            IrOp::Store { ptr, value } => {
                *ptr = f(*ptr);
                *value = f(*value);
            }
            IrOp::IndexAddr { base, index } => {
                *base = f(*base);
                *index = f(*index);
            }
            IrOp::ArenaAlloc { arena, size } => {
                *arena = f(*arena);
                *size = f(*size);
            }
            IrOp::GpuCopyH2D { dst, src } | IrOp::GpuCopyD2H { dst, src } => {
                *dst = f(*dst);
                *src = f(*src);
            }
            IrOp::GpuLaunch { args, .. }
            | IrOp::Call { args, .. }
            | IrOp::ExternCall { args, .. } => {
                for a in args {
                    *a = f(*a);
                }
            }
            IrOp::Phi(entries) => {
                for (_, v) in entries {
                    *v = f(*v);
                }
            }
        }
    }

    /// Returns true if removing this instruction when unused would change observable behavior.
    pub fn has_side_effects(&self) -> bool {
        matches!(
            self,
            IrOp::Store { .. }
                | IrOp::Drop { .. }
                | IrOp::ArenaEnter { .. }
                | IrOp::ArenaReset { .. }
                | IrOp::LeaseAcquire { .. }
                | IrOp::LeaseRelease { .. }
                | IrOp::GpuAlloc { .. }
                | IrOp::GpuFree { .. }
                | IrOp::GpuCopyH2D { .. }
                | IrOp::GpuCopyD2H { .. }
                | IrOp::GpuLaunch { .. }
                | IrOp::GpuSync
                | IrOp::Call { .. }
                | IrOp::ExternCall { .. }
                | IrOp::Move { .. }
        )
    }
}

/// Basic block control-flow terminator.
#[derive(Debug, Clone, PartialEq)]
pub enum Terminator {
    Br(BlockId),
    CondBr {
        cond: ValueId,
        then_bb: BlockId,
        else_bb: BlockId,
    },
    Switch {
        scrutinee: ValueId,
        cases: Vec<(i128, BlockId)>,
        default: BlockId,
    },
    Ret(Option<ValueId>),
    FailRet(ValueId),
    Unreachable,
}

impl Terminator {
    pub fn targets(&self) -> Vec<BlockId> {
        match self {
            Terminator::Br(t) => vec![*t],
            Terminator::CondBr { then_bb, else_bb, .. } => vec![*then_bb, *else_bb],
            Terminator::Switch { cases, default, .. } => {
                let mut v: Vec<BlockId> = cases.iter().map(|(_, b)| *b).collect();
                v.push(*default);
                v
            }
            Terminator::Ret(_) | Terminator::FailRet(_) | Terminator::Unreachable => Vec::new(),
        }
    }

    pub fn operands(&self) -> Vec<ValueId> {
        match self {
            Terminator::CondBr { cond, .. } => vec![*cond],
            Terminator::Switch { scrutinee, .. } => vec![*scrutinee],
            Terminator::Ret(Some(v)) | Terminator::FailRet(v) => vec![*v],
            Terminator::Br(_) | Terminator::Ret(None) | Terminator::Unreachable => Vec::new(),
        }
    }

    pub fn remap_operands(&mut self, mut f: impl FnMut(ValueId) -> ValueId) {
        match self {
            Terminator::CondBr { cond, .. } => *cond = f(*cond),
            Terminator::Switch { scrutinee, .. } => *scrutinee = f(*scrutinee),
            Terminator::Ret(Some(v)) | Terminator::FailRet(v) => *v = f(*v),
            Terminator::Br(_) | Terminator::Ret(None) | Terminator::Unreachable => {}
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BasicBlock {
    pub id: BlockId,
    pub label: String,
    pub insts: Vec<IrInst>,
    pub terminator: Terminator,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrFunction {
    pub name: String,
    pub is_gpu_kernel: bool,
    pub params: Vec<(ValueId, String, IrType)>,
    pub ret_ty: IrType,
    pub effects: Vec<String>,
    pub blocks: Vec<BasicBlock>,
    pub next_val: u32,
}

/// Complete deterministic IR compilation unit.
#[derive(Debug, Clone, PartialEq)]
pub struct IrModule {
    pub format_version: &'static str,
    pub functions: Vec<IrFunction>,
}

impl IrModule {
    /// Emits deterministic, reproducible `.cxw.ir` text format.
    pub fn emit_text(&self) -> String {
        let mut out = String::new();
        writeln!(out, "; CXW Intermediate Representation v{}", self.format_version).unwrap();
        writeln!(out, "; deterministic=true\n").unwrap();

        for func in &self.functions {
            let kind = if func.is_gpu_kernel { "gpu_kernel" } else { "op" };
            let params: Vec<String> = func
                .params
                .iter()
                .map(|(vid, pname, pty)| format!("%{} {}: {}", vid.0, pname, pty.display()))
                .collect();
            let eff = if func.effects.is_empty() {
                String::new()
            } else {
                format!(" with {}", func.effects.join(", "))
            };
            writeln!(
                out,
                "{} @{}({}) -> {}{} {{",
                kind,
                func.name,
                params.join(", "),
                func.ret_ty.display(),
                eff
            )
            .unwrap();

            for bb in &func.blocks {
                writeln!(out, "  bb{} ({}):", bb.id.0, bb.label).unwrap();
                for inst in &bb.insts {
                    let dst = inst
                        .dst
                        .map(|v| format!("%{} = ", v.0))
                        .unwrap_or_default();
                    let loc = inst
                        .loc
                        .map(|l| format!(" !loc({},{})", l.file_id, l.start))
                        .unwrap_or_default();
                    writeln!(
                        out,
                        "    {}{}: {}{}",
                        dst,
                        fmt_op(&inst.op),
                        inst.ty.display(),
                        loc
                    )
                    .unwrap();
                }
                writeln!(out, "    {}", fmt_term(&bb.terminator)).unwrap();
            }
            writeln!(out, "}}\n").unwrap();
        }
        out
    }
}

fn fmt_op(op: &IrOp) -> String {
    match op {
        IrOp::ConstInt(n) => format!("const.int {}", n),
        IrOp::ConstFloat(s) => format!("const.float {}", s),
        IrOp::ConstBool(b) => format!("const.bool {}", b),
        IrOp::ConstText(s) => format!("const.text {:?}", s),
        IrOp::ConstNone => "const.none".into(),
        IrOp::Copy(v) => format!("copy %{}", v.0),
        IrOp::BinOp { op, lhs, rhs } => format!("{} %{}, %{}", op.as_str(), lhs.0, rhs.0),
        IrOp::UnaryOp { op, src } => format!("{} %{}", op.as_str(), src.0),
        IrOp::Cast { src, target } => format!("cast %{} to {}", src.0, target.display()),
        IrOp::StackAlloc { name, alloc_ty } => format!("stack_alloc {:?}, {}", name, alloc_ty.display()),
        IrOp::HeapAlloc { alloc_ty } => format!("heap_alloc {}", alloc_ty.display()),
        IrOp::Load { ptr } => format!("load %{}", ptr.0),
        IrOp::Store { ptr, value } => format!("store %{}, %{}", ptr.0, value.0),
        IrOp::FieldAddr { base, field } => format!("field_addr %{}, {:?}", base.0, field),
        IrOp::IndexAddr { base, index } => format!("index_addr %{}, %{}", base.0, index.0),
        IrOp::Move { src } => format!("move %{}", src.0),
        IrOp::Drop { src } => format!("drop %{}", src.0),
        IrOp::BorrowShared { src } => format!("borrow_shared %{}", src.0),
        IrOp::BorrowMut { src } => format!("borrow_mut %{}", src.0),
        IrOp::ArenaEnter { arena_id, size } => match size {
            Some(s) => format!("ArenaEnter #{}, size=%{}", arena_id, s.0),
            None => format!("ArenaEnter #{}", arena_id),
        },
        IrOp::ArenaAlloc { arena, size } => format!("ArenaAlloc %{}, size=%{}", arena.0, size.0),
        IrOp::ArenaReset { arena } => format!("ArenaReset %{}", arena.0),
        IrOp::LeaseAcquire { resource } => format!("LeaseAcquire %{}", resource.0),
        IrOp::LeaseRelease { lease } => format!("LeaseRelease %{}", lease.0),
        IrOp::GpuAlloc { elem_ty, count } => format!("gpu_alloc {}, %{}", elem_ty.display(), count.0),
        IrOp::GpuFree { buf } => format!("gpu_free %{}", buf.0),
        IrOp::GpuCopyH2D { dst, src } => format!("gpu_copy_h2d %{}, %{}", dst.0, src.0),
        IrOp::GpuCopyD2H { dst, src } => format!("gpu_copy_d2h %{}, %{}", dst.0, src.0),
        IrOp::GpuLaunch { kernel, args } => {
            let as_: Vec<String> = args.iter().map(|a| format!("%{}", a.0)).collect();
            format!("gpu_launch @{}({})", kernel, as_.join(", "))
        }
        IrOp::GpuSync => "gpu_sync".into(),
        IrOp::Call { callee, args } => {
            let as_: Vec<String> = args.iter().map(|a| format!("%{}", a.0)).collect();
            format!("call @{}({})", callee, as_.join(", "))
        }
        IrOp::ExternCall { abi, callee, args } => {
            let as_: Vec<String> = args.iter().map(|a| format!("%{}", a.0)).collect();
            format!("extern_call {:?} @{}({})", abi, callee, as_.join(", "))
        }
        IrOp::Phi(entries) => {
            let ps: Vec<String> = entries
                .iter()
                .map(|(b, v)| format!("[bb{}: %{}]", b.0, v.0))
                .collect();
            format!("phi {}", ps.join(", "))
        }
    }
}

fn fmt_term(term: &Terminator) -> String {
    match term {
        Terminator::Br(t) => format!("br bb{}", t.0),
        Terminator::CondBr { cond, then_bb, else_bb } => {
            format!("cond_br %{}, bb{}, bb{}", cond.0, then_bb.0, else_bb.0)
        }
        Terminator::Switch { scrutinee, cases, default } => {
            let cs: Vec<String> = cases
                .iter()
                .map(|(v, b)| format!("{} => bb{}", v, b.0))
                .collect();
            format!("switch %{} [{} | _ => bb{}]", scrutinee.0, cs.join(", "), default.0)
        }
        Terminator::Ret(Some(v)) => format!("ret %{}", v.0),
        Terminator::Ret(None) => "ret void".into(),
        Terminator::FailRet(v) => format!("fail_ret %{}", v.0),
        Terminator::Unreachable => "unreachable".into(),
    }
}
