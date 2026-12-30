//! Phase 9 verification:
//! 1. Live SSE2 f64 codegen: arithmetic, negation, IEEE-754 NaN-safe comparisons, int<->float casts, and println_f64.
//! 2. Loop-aware linear-scan register allocator: callee-saved GPR preservation across nested calls + stack spill fallback.
//! 3. Live owned growable CXW collections: vec_i64, byte_buf, and map_i64 (multiple geometric growths & rehashes, zero libc).

use cxw_backend::{emit_assembly, TargetTriple};
use cxw_diagnostics::{DiagnosticBag, SourceMap};
use cxw_effects::check_effects;
use cxw_ir::{lower_to_ir, validate_ir};
use cxw_linker::{link_artifact, BuildProfile, EmitKind, LinkConfig};
use cxw_memory::analyze_memory;
use cxw_optimizer::optimize_module;
use cxw_parser::parse_source;
use cxw_resolver::{resolve_modules, ModuleInput};
use cxw_types::check_types;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn compile_and_run(name: &str, files: &[(&str, &str)]) -> (i32, String, String) {
    let out_dir = std::env::temp_dir().join(format!("cxw_p9_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    let mut sm = SourceMap::new();
    let mut diags = DiagnosticBag::new();
    let mut inputs = Vec::new();
    for (fname, text) in files {
        let id = sm.add(*fname, *text);
        let parsed = parse_source(id, text);
        diags.extend(parsed.diagnostics);
        inputs.push(ModuleInput {
            fallback_name: (*fname).into(),
            program: parsed.program,
        });
    }
    let resolved = resolve_modules(inputs);
    diags.extend(resolved.diagnostics.clone());
    let types = check_types(&resolved);
    diags.extend(types.diagnostics.clone());
    let effects = check_effects(&resolved, &types);
    diags.extend(effects.diagnostics);
    let memory = analyze_memory(&resolved, &types);
    diags.extend(memory.diagnostics);
    assert!(!diags.has_errors(), "compile errors:\n{}", diags.render_all_human(&sm));

    let mut ir = lower_to_ir(&resolved, &types);
    let vdiags = validate_ir(&ir);
    assert!(!vdiags.has_errors(), "IR validation failed: {:?}", vdiags.items());
    optimize_module(&mut ir);
    let cg = emit_assembly(&ir, TargetTriple::LinuxX86_64, false);
    assert!(!cg.diagnostics.has_errors());
    let asm = cg.assembly.clone();

    let bin = out_dir.join(name);
    let link = link_artifact(&LinkConfig {
        target: TargetTriple::LinuxX86_64,
        emit: EmitKind::Exe,
        profile: BuildProfile::Release,
        output_path: bin.clone(),
        work_dir: out_dir.join("work"),
        runtime_dir: repo_root().join("runtime"),
        assembly: cg.assembly,
        has_main: cg.has_main,
    });
    assert!(!link.diagnostics.has_errors(), "link failed: {:?}", link.diagnostics.items());

    let out = Command::new(&bin).output().expect("run binary");
    let _ = fs::remove_dir_all(&out_dir);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        asm,
    )
}

#[test]
fn sse2_f64_arithmetic_nan_comparisons_and_casts_execute_natively() {
    let prog = r#"
unit sse2.verify

op fadd_scaled(a: f64, b: f64) -> f64
    give (a + b) * 2.0

op main() -> i32
    bind sum: f64 = fadd_scaled(1.5, 2.25)
    println_f64(sum)
    bind neg: f64 = -3.125
    println_f64(neg)
    bind q: f64 = 7.0 / 2.0
    println_f64(q)
    bind n: f64 = 0.0 / 0.0
    println_f64(n)
    println_bool(n == n)
    println_bool(n != n)
    println_bool(n < 1.0)
    println_bool(n > 1.0)
    println_bool(sum > q)
    println_bool(q <= 3.5)
    bind i_from_f: i64 = (sum as i64)
    println_i64(i_from_f)
    bind f_from_i: f64 = (42 as f64) / 4.0
    println_f64(f_from_i)
    give 0
"#;
    let (ec, stdout, asm) = compile_and_run("sse2", &[("sse2_verify.cxw", prog)]);
    assert_eq!(ec, 0, "sse2 exited with {}", ec);
    assert!(asm.contains("addsd") && asm.contains("mulsd") && asm.contains("divsd"));
    assert!(asm.contains("ucomisd") && asm.contains("cvtsi2sd") && asm.contains("cvttsd2si"));
    assert_eq!(
        stdout,
        "7.500000\n-3.125000\n3.500000\nNaN\nfalse\ntrue\nfalse\nfalse\ntrue\ntrue\n7\n10.500000\n"
    );
}

#[test]
fn register_allocator_preserves_callee_saved_regs_across_nested_calls() {
    let prog = r#"
unit regalloc.verify

op leaf_mix(a: i64, b: i64) -> i64
    give (a * 3) + (b * 5)

op deep_sum(x: i64, y: i64, z: i64, w: i64, u: i64, v: i64) -> i64
    bind r1: i64 = leaf_mix(x, y)
    bind r2: i64 = leaf_mix(z, w)
    bind r3: i64 = leaf_mix(u, v)
    bind r4: i64 = leaf_mix(r1, r2)
    give r4 + r3 + x + y + z + w + u + v

op main() -> i32
    bind ans: i64 = deep_sum(1, 2, 3, 4, 5, 6)
    println_i64(ans)
    give 0
"#;
    let (ec, stdout, asm) = compile_and_run("regalloc", &[("regalloc_verify.cxw", prog)]);
    assert_eq!(ec, 0);
    // leaf_mix(1,2)=13, leaf_mix(3,4)=29, leaf_mix(5,6)=45
    // leaf_mix(13,29)=39+145=184; 184+45+21 = 250
    assert_eq!(stdout, "250\n");
    assert!(
        asm.contains("push %rbx") && asm.contains("pop %rbx"),
        "expected callee-saved register allocation in generated asm:\n{}",
        asm
    );
}

#[test]
fn growable_cxw_collections_vec_bytebuf_and_map_execute_natively() {
    let vec_src = fs::read_to_string(repo_root().join("std/collections/vec_i64.cxw")).unwrap();
    let sbuf_src = fs::read_to_string(repo_root().join("std/collections/byte_buf.cxw")).unwrap();
    let map_src = fs::read_to_string(repo_root().join("std/collections/map_i64.cxw")).unwrap();

    let driver = r#"
unit collections.verify

use std.collections.vec_i64
use std.collections.byte_buf
use std.collections.map_i64

op main() -> i32
    -- 1. Test vec_i64 geometric growth (8 -> 16 -> 32 -> 64 -> 128 -> 256)
    bind v: i64 = vec_i64.vec_new(8)
    var i: i64 = 1
    loop while i <= 200
        vec_i64.vec_push(v, i)
        i += 1
    var sum: i64 = 0
    var j: i64 = 0
    loop while j < vec_i64.vec_len(v)
        sum += vec_i64.vec_get(v, j)
        j += 1
    bind popped: i64 = vec_i64.vec_pop(v)
    println_i64(sum)
    println_i64(popped)
    println_i64(vec_i64.vec_capacity(v))
    vec_i64.vec_free(v)

    -- 2. Test byte_buf dynamic growth past 5 KB
    bind b: i64 = byte_buf.sbuf_new(256)
    var k: i64 = 0
    loop while k < 500
        byte_buf.sbuf_append_cstr(b, "CXW_012345")
        k += 1
    println_i64(byte_buf.sbuf_len(b))
    byte_buf.sbuf_clear(b)
    byte_buf.sbuf_append_i64(b, 123456)
    println_i64(byte_buf.sbuf_len(b))
    byte_buf.sbuf_free(b)

    -- 3. Test map_i64 open addressing, growth/rehash, overwrite & negative keys
    bind m: i64 = map_i64.map_new(16)
    var n: i64 = 0
    loop while n < 150
        map_i64.map_put(m, n, n * n)
        n += 1
    map_i64.map_put(m, 42, 9999)
    map_i64.map_put(m, -7, 777)
    var ok: bool = map_i64.map_len(m) == 151 and map_i64.map_get(m, 42, -1) == 9999 and map_i64.map_get(m, -7, -1) == 777 and map_i64.map_get(m, 149, -1) == 22201 and !map_i64.map_has(m, 9999)
    println_bool(ok)
    println_i64(map_i64.map_len(m))
    map_i64.map_free(m)
    give 0
"#;
    let (ec, stdout, _) = compile_and_run(
        "collections",
        &[
            ("vec_i64.cxw", &vec_src),
            ("byte_buf.cxw", &sbuf_src),
            ("map_i64.cxw", &map_src),
            ("driver.cxw", driver),
        ],
    );
    assert_eq!(ec, 0, "collections test failed with exit {}", ec);
    // sum(1..=200) = 20100, popped = 200, cap = 256, 500*10 = 5000, "123456" len = 6, map ok = true, len = 151
    assert_eq!(stdout, "20100\n200\n256\n5000\n6\ntrue\n151\n");
}
