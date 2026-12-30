//! Deterministic pretty-printer for CXW AST inspection and snapshot tests.

use crate::*;
use std::fmt::Write;

pub fn dump_program(program: &Program) -> String {
    let mut out = String::new();
    writeln!(out, "Program").unwrap();
    if let Some(unit) = &program.unit {
        writeln!(out, "  Unit {}", unit.path.joined()).unwrap();
    }
    for imp in &program.imports {
        write!(out, "  Use {}", imp.path.joined()).unwrap();
        if let Some(alias) = &imp.alias {
            write!(out, " as {}", alias.name).unwrap();
        }
        if let Some(from) = &imp.from {
            write!(out, " from {:?}", from).unwrap();
        }
        writeln!(out).unwrap();
    }
    for item in &program.items {
        dump_top_item(&mut out, item, 1);
    }
    out
}

fn pad(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn dump_top_item(out: &mut String, item: &TopItem, depth: usize) {
    for attr in &item.attrs {
        pad(out, depth);
        writeln!(out, "@{}({} args)", attr.name.name, attr.args.len()).unwrap();
    }
    let vis = if item.is_pub { "pub " } else { "" };
    match &item.kind {
        TopItemKind::Const(c) => {
            pad(out, depth);
            writeln!(out, "{}Const {}: {} = {}", vis, c.name.name, fmt_type(&c.ty), fmt_expr(&c.value)).unwrap();
        }
        TopItemKind::Alias(a) => {
            pad(out, depth);
            writeln!(out, "{}Alias {}{} = {}", vis, a.name.name, fmt_generics(&a.generics), fmt_type(&a.target)).unwrap();
        }
        TopItemKind::Op(op) => {
            dump_op(out, vis, op, depth);
        }
        TopItemKind::Shape(s) => {
            pad(out, depth);
            writeln!(out, "{}Shape {}{}", vis, s.name.name, fmt_generics(&s.generics)).unwrap();
            for f in &s.fields {
                pad(out, depth + 1);
                let fv = if f.is_pub { "pub " } else { "" };
                writeln!(out, "{}Field {}: {}", fv, f.name.name, fmt_type(&f.ty)).unwrap();
            }
        }
        TopItemKind::Entity(e) => {
            pad(out, depth);
            writeln!(out, "{}Entity {}{}", vis, e.name.name, fmt_generics(&e.generics)).unwrap();
            for m in &e.members {
                match m {
                    EntityMember::Field(f) => {
                        pad(out, depth + 1);
                        let fv = if f.is_pub { "pub " } else { "" };
                        writeln!(out, "{}Field {}: {}", fv, f.name.name, fmt_type(&f.ty)).unwrap();
                    }
                    EntityMember::Method { is_pub, op, .. } => {
                        let mv = if *is_pub { "pub " } else { "" };
                        dump_op(out, mv, op, depth + 1);
                    }
                }
            }
        }
        TopItemKind::Choice(c) => {
            pad(out, depth);
            writeln!(out, "{}Choice {}{}", vis, c.name.name, fmt_generics(&c.generics)).unwrap();
            for v in &c.variants {
                pad(out, depth + 1);
                if v.fields.is_empty() {
                    writeln!(out, "Variant {}", v.name.name).unwrap();
                } else {
                    let fs: Vec<String> = v
                        .fields
                        .iter()
                        .map(|f| match &f.name {
                            Some(n) => format!("{}: {}", n.name, fmt_type(&f.ty)),
                            None => fmt_type(&f.ty),
                        })
                        .collect();
                    writeln!(out, "Variant {}({})", v.name.name, fs.join(", ")).unwrap();
                }
            }
        }
        TopItemKind::Cap(c) => {
            pad(out, depth);
            writeln!(out, "{}Cap {}{}", vis, c.name.name, fmt_generics(&c.generics)).unwrap();
            for m in &c.methods {
                pad(out, depth + 1);
                writeln!(out, "Sig {}", fmt_op_sig(m)).unwrap();
            }
        }
        TopItemKind::Grant(g) => {
            pad(out, depth);
            writeln!(out, "{}Grant{} {} for {}", vis, fmt_generics(&g.generics), fmt_type(&g.capability), fmt_type(&g.target)).unwrap();
            for m in &g.methods {
                dump_op(out, "", m, depth + 1);
            }
        }
        TopItemKind::Extern(e) => {
            pad(out, depth);
            writeln!(out, "{}Extern {:?}", vis, e.abi).unwrap();
            for m in &e.members {
                pad(out, depth + 1);
                match m {
                    ExternMember::Op(sig) => writeln!(out, "Sig {}", fmt_op_sig(sig)).unwrap(),
                    ExternMember::LeaseShape { name, .. } => writeln!(out, "LeaseShape {}", name.name).unwrap(),
                }
            }
        }
        TopItemKind::GpuKernel(k) => {
            pad(out, depth);
            writeln!(out, "{}GpuKernel {}{}({})", vis, k.name.name, fmt_generics(&k.generics), fmt_params(&k.params)).unwrap();
            dump_block(out, &k.body, depth + 1);
        }
        TopItemKind::Meta(m) => {
            pad(out, depth);
            writeln!(out, "{}Meta {}({})", vis, m.name.name, fmt_params(&m.params)).unwrap();
            dump_block(out, &m.body, depth + 1);
        }
    }
}

fn dump_op(out: &mut String, vis: &str, op: &OpDecl, depth: usize) {
    pad(out, depth);
    writeln!(out, "{}Op {}", vis, fmt_op_sig(&op.sig)).unwrap();
    dump_block(out, &op.body, depth + 1);
}

fn fmt_op_sig(sig: &OpSig) -> String {
    let mode = match sig.mode {
        OpMode::Sync => "",
        OpMode::Async => "async ",
        OpMode::Gpu => "gpu ",
    };
    let ret = match &sig.ret {
        Some(t) => format!(" -> {}", fmt_type(t)),
        None => String::new(),
    };
    let eff = if sig.effects.is_empty() {
        String::new()
    } else {
        let es: Vec<String> = sig.effects.iter().map(|p| p.joined()).collect();
        format!(" with {}", es.join(", "))
    };
    format!("{}{}{}({}){}{}", mode, sig.name.name, fmt_generics(&sig.generics), fmt_params(&sig.params), ret, eff)
}

fn fmt_generics(gs: &[GenericParam]) -> String {
    if gs.is_empty() {
        return String::new();
    }
    let items: Vec<String> = gs
        .iter()
        .map(|g| {
            if g.bounds.is_empty() {
                g.name.name.clone()
            } else {
                let bs: Vec<String> = g.bounds.iter().map(fmt_type).collect();
                format!("{}: {}", g.name.name, bs.join(" + "))
            }
        })
        .collect();
    format!("[{}]", items.join(", "))
}

fn fmt_params(ps: &[Param]) -> String {
    ps.iter()
        .map(|p| {
            let mode = match p.mode {
                ParamMode::Default => "",
                ParamMode::Ref => "ref ",
                ParamMode::Mut => "mut ",
                ParamMode::Own => "own ",
                ParamMode::Lease => "lease ",
            };
            match &p.ty {
                Some(t) => format!("{}{}: {}", mode, p.name.name, fmt_type(t)),
                None => format!("{}{}", mode, p.name.name),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn dump_block(out: &mut String, block: &Block, depth: usize) {
    for stmt in &block.stmts {
        dump_stmt(out, stmt, depth);
    }
}

fn dump_stmt(out: &mut String, stmt: &Stmt, depth: usize) {
    pad(out, depth);
    match &stmt.kind {
        StmtKind::Bind { pattern, ty, value } => {
            let t = ty.as_ref().map(|t| format!(": {}", fmt_type(t))).unwrap_or_default();
            writeln!(out, "Bind {}{} = {}", fmt_pat(pattern), t, fmt_expr(value)).unwrap();
        }
        StmtKind::Var { name, ty, value } => {
            let t = ty.as_ref().map(|t| format!(": {}", fmt_type(t))).unwrap_or_default();
            writeln!(out, "Var {}{} = {}", name.name, t, fmt_expr(value)).unwrap();
        }
        StmtKind::Assign { target, op, value } => {
            writeln!(out, "Assign({:?}) {} = {}", op, fmt_expr(target), fmt_expr(value)).unwrap();
        }
        StmtKind::When { branches, else_block } => {
            writeln!(out, "When").unwrap();
            for (cond, blk) in branches {
                pad(out, depth + 1);
                writeln!(out, "Branch {}", fmt_expr(cond)).unwrap();
                dump_block(out, blk, depth + 2);
            }
            if let Some(eb) = else_block {
                pad(out, depth + 1);
                writeln!(out, "Else").unwrap();
                dump_block(out, eb, depth + 2);
            }
        }
        StmtKind::Match { subject, arms } => {
            writeln!(out, "Match {}", fmt_expr(subject)).unwrap();
            for arm in arms {
                pad(out, depth + 1);
                writeln!(out, "Case {}", fmt_pat(&arm.pattern)).unwrap();
                match &arm.body {
                    CaseBody::Block(b) => dump_block(out, b, depth + 2),
                    CaseBody::Expr(e) => {
                        pad(out, depth + 2);
                        writeln!(out, "{}", fmt_expr(e)).unwrap();
                    }
                }
            }
        }
        StmtKind::Loop(kind, body) => {
            match kind {
                LoopKind::Forever => writeln!(out, "Loop").unwrap(),
                LoopKind::While(c) => writeln!(out, "LoopWhile {}", fmt_expr(c)).unwrap(),
                LoopKind::ForIn { item, iter } => writeln!(out, "LoopFor {} in {}", item.name, fmt_expr(iter)).unwrap(),
            }
            dump_block(out, body, depth + 1);
        }
        StmtKind::Arena { name, size, body } => {
            let sz = size.as_ref().map(|s| format!("({})", fmt_expr(s))).unwrap_or_default();
            writeln!(out, "Arena {}{}", name.name, sz).unwrap();
            dump_block(out, body, depth + 1);
        }
        StmtKind::Lease { name, value, body } => {
            writeln!(out, "Lease {} = {}", name.name, fmt_expr(value)).unwrap();
            dump_block(out, body, depth + 1);
        }
        StmtKind::Give(expr) => match expr {
            Some(e) => writeln!(out, "Give {}", fmt_expr(e)).unwrap(),
            None => writeln!(out, "Give").unwrap(),
        },
        StmtKind::Fail(e) => writeln!(out, "Fail {}", fmt_expr(e)).unwrap(),
        StmtKind::Stop => writeln!(out, "Stop").unwrap(),
        StmtKind::Skip => writeln!(out, "Skip").unwrap(),
        StmtKind::Drop(e) => writeln!(out, "Drop {}", fmt_expr(e)).unwrap(),
        StmtKind::Expr(e) => writeln!(out, "Expr {}", fmt_expr(e)).unwrap(),
    }
}

fn fmt_type(t: &TypeExpr) -> String {
    match &t.kind {
        TypeExprKind::Named { path, args } => {
            if args.is_empty() {
                path.joined()
            } else {
                format!("{}[{}]", path.joined(), args.iter().map(fmt_type).collect::<Vec<_>>().join(", "))
            }
        }
        TypeExprKind::Borrow { kind, inner } => format!("{:?}({})", kind, fmt_type(inner)),
        TypeExprKind::Tensor(inner) => format!("tensor[{}]", fmt_type(inner)),
        TypeExprKind::Fn { params, ret } => format!("op({}) -> {}", params.iter().map(fmt_type).collect::<Vec<_>>().join(", "), fmt_type(ret)),
        TypeExprKind::Tuple(elems) => format!("({})", elems.iter().map(fmt_type).collect::<Vec<_>>().join(", ")),
        TypeExprKind::Array { elem, len } => match len {
            Some(l) => format!("[{}; {}]", fmt_type(elem), fmt_expr(l)),
            None => format!("[{}]", fmt_type(elem)),
        },
        TypeExprKind::Optional(inner) => format!("{}?", fmt_type(inner)),
        TypeExprKind::Result { ok, err } => format!("{}!{}", fmt_type(ok), fmt_type(err)),
    }
}

fn fmt_pat(p: &Pattern) -> String {
    match &p.kind {
        PatternKind::Wildcard => "_".into(),
        PatternKind::Bool(b) => b.to_string(),
        PatternKind::None => "none".into(),
        PatternKind::Int(i) => i.clone(),
        PatternKind::Float(f) => f.clone(),
        PatternKind::Char(c) => format!("{:?}", c),
        PatternKind::Text(s) => format!("{:?}", s),
        PatternKind::Path(p) => p.joined(),
        PatternKind::Call { path, fields } => {
            format!("{}({})", path.joined(), fields.iter().map(fmt_pat).collect::<Vec<_>>().join(", "))
        }
        PatternKind::Tuple(ps) => format!("({})", ps.iter().map(fmt_pat).collect::<Vec<_>>().join(", ")),
    }
}

fn fmt_expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int { raw, suffix } => format!("{}{}", raw, suffix.as_deref().unwrap_or("")),
        ExprKind::Float { raw, suffix } => format!("{}{}", raw, suffix.as_deref().unwrap_or("")),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::None => "none".into(),
        ExprKind::Char(c) => format!("{:?}", c),
        ExprKind::Text(s) => format!("{:?}", s),
        ExprKind::Interpolated(parts) => {
            let ps: Vec<String> = parts
                .iter()
                .map(|p| match p {
                    TextPart::Literal(s) => format!("{:?}", s),
                    TextPart::Expr(ex) => format!("{{{}}}", fmt_expr(ex)),
                })
                .collect();
            format!("Interp({})", ps.join(" + "))
        }
        ExprKind::Ident(n) => n.clone(),
        ExprKind::SelfVal => "self".into(),
        ExprKind::Tuple(es) => format!("({})", es.iter().map(fmt_expr).collect::<Vec<_>>().join(", ")),
        ExprKind::Array(es) => format!("[{}]", es.iter().map(fmt_expr).collect::<Vec<_>>().join(", ")),
        ExprKind::Unary { op, expr } => format!("({:?} {})", op, fmt_expr(expr)),
        ExprKind::Binary { op, left, right } => format!("({:?} {} {})", op, fmt_expr(left), fmt_expr(right)),
        ExprKind::Cast { expr, ty } => format!("({} as {})", fmt_expr(expr), fmt_type(ty)),
        ExprKind::Is { expr, ty } => format!("({} is {})", fmt_expr(expr), fmt_type(ty)),
        ExprKind::Call { callee, generics, args } => {
            let g = if generics.is_empty() {
                String::new()
            } else {
                format!("[{}]", generics.iter().map(fmt_type).collect::<Vec<_>>().join(", "))
            };
            let as_: Vec<String> = args
                .iter()
                .map(|a| match &a.name {
                    Some(n) => format!("{}: {}", n.name, fmt_expr(&a.value)),
                    None => fmt_expr(&a.value),
                })
                .collect();
            format!("{}{}({})", fmt_expr(callee), g, as_.join(", "))
        }
        ExprKind::Index { target, index } => format!("{}[{}]", fmt_expr(target), fmt_expr(index)),
        ExprKind::Field { target, field } => format!("{}.{}", fmt_expr(target), field.name),
        ExprKind::OptionalField { target, field } => format!("{}?.{}", fmt_expr(target), field.name),
        ExprKind::TryProp(inner) => format!("{}?", fmt_expr(inner)),
    }
}
