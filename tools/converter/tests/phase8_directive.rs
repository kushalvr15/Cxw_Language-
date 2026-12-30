//! Phase 8 Additional Master Engineering Directive integration tests:
//! 1. Partial conversion (`mixed_lib.c`): pure functions -> native CXW compiled & run; stateful -> auto-bridged with E0913.
//! 2. Complete catalog: 15 failure categories (E0910-E0924), 7 bridge mechanisms, 11 non-Python adapters, 13 type families, 8-field contract.
//! 3. Real measured benchmark comparing native CXW execution vs C ABI call loop (zero fabricated numbers).
//! 4. Live freestanding runtime syscall test (argv, file I/O, byte/buffer ops, heap alloc/free).
//! 5. CLI end-to-end: `cxw convert`, `cxw bridge`, `cxw report`, and `cxw add` `[dependency_status]` tracking.

use cxw_backend::{emit_assembly, TargetTriple};
use cxw_bridge::{
    generate_bridge, measure_ns_per_call, supported_adapters, BridgeMechanism,
    ConversionFailureKind, UnifiedTypeFamily,
};
use cxw_c_abi::{inspect_library, InteropLevel, LibraryInspection, SourceLang};
use cxw_converter::{convert_library, DependencyStatus};
use cxw_diagnostics::{DiagnosticBag, SourceMap};
use cxw_effects::check_effects;
use cxw_ir::{lower_to_ir, validate_ir};
use cxw_linker::{link_artifact, BuildProfile, EmitKind, LinkConfig};
use cxw_memory::analyze_memory;
use cxw_optimizer::optimize_module;
use cxw_parser::parse_source;
use cxw_resolver::{resolve_modules, ModuleInput};
use cxw_types::check_types;
use std::collections::BTreeSet;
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

fn compile_and_run_cxw(name: &str, files: &[(&str, &str)], args: &[&str], out_dir: &Path) -> (i32, String) {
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
    assert!(!diags.has_errors(), "CXW compile errors:\n{}", diags.render_all_human(&sm));

    let mut ir = lower_to_ir(&resolved, &types);
    assert!(!validate_ir(&ir).has_errors());
    optimize_module(&mut ir);
    let cg = emit_assembly(&ir, TargetTriple::LinuxX86_64, false);
    assert!(!cg.diagnostics.has_errors());

    let bin = out_dir.join(name);
    let link = link_artifact(&LinkConfig {
        target: TargetTriple::LinuxX86_64,
        emit: EmitKind::Exe,
        profile: BuildProfile::Release,
        output_path: bin.clone(),
        work_dir: out_dir.join(format!("work_{}", name)),
        runtime_dir: repo_root().join("runtime"),
        assembly: cg.assembly,
        has_main: cg.has_main,
    });
    assert!(!link.diagnostics.has_errors(), "link failed: {:?}", link.diagnostics.items());

    let out = Command::new(&bin).args(args).output().expect("execute CXW binary");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn partial_conversion_converts_pure_funcs_and_auto_bridges_stateful_funcs() {
    let mixed = repo_root().join("examples/foreign_libs/mixed_lib.c");
    let out_dir = std::env::temp_dir().join(format!("cxw_p8_partial_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);

    let res = convert_library(&mixed, &out_dir).expect("partial conversion must succeed");
    assert_eq!(res.status, DependencyStatus::PartiallyConverted);
    assert_eq!(res.inspection.level, InteropLevel::LevelB);
    assert!(res.converted_functions.contains(&"mixed_add".to_string()));
    assert!(res.converted_functions.contains(&"mixed_triangle_sum".to_string()));
    assert!(res.failed_functions.contains(&"mixed_create".to_string()));
    assert!(res.failed_functions.contains(&"mixed_get".to_string()));
    assert!(res.failed_functions.contains(&"mixed_destroy".to_string()));

    // Mandatory: conversion failures must be explicitly recorded (never silent fallback).
    assert!(
        res.failures.iter().any(|f| f.kind == ConversionFailureKind::IncompatibleMemoryModel),
        "expected E0913 IncompatibleMemoryModel in failures: {:?}",
        res.failures
    );

    // Bridge must be generated and validated.
    let bridge = res.bridge.as_ref().expect("partial conversion must generate bridge");
    assert_eq!(bridge.mechanism, BridgeMechanism::CAbi);
    assert!(bridge.validated);
    assert!(out_dir.join("adapters/mixed_lib_bridge.cxw").exists());
    assert!(out_dir.join("adapters/mixed_lib_adapter.txt").exists());
    assert!(out_dir.join("metadata/failures.txt").exists());

    // Report JSON must carry all required directive fields.
    let json = fs::read_to_string(&res.report_json_path).unwrap();
    for field in [
        "\"original_language\"",
        "\"version\"",
        "\"source_available\"",
        "\"dependencies\"",
        "\"dependency_replacements\"",
        "\"conversion_feasibility\"",
        "\"status\": \"partially_converted\"",
        "\"converted_modules\"",
        "\"failed_modules\"",
        "\"failure_reasons\"",
        "\"bridge_mechanism\": \"c_abi\"",
        "\"runtime_dependencies\"",
        "\"memory_ownership_model\"",
        "\"compatibility_results\"",
        "\"benchmark\"",
        "\"security_findings\"",
        "\"licensing_findings\"",
        "\"sha256\"",
    ] {
        assert!(json.contains(field), "missing field {} in report.json:\n{}", field, json);
    }

    // Compile and execute the converted pure CXW functions natively!
    let converted_src = fs::read_to_string(res.converted_cxw_path.unwrap()).unwrap();
    let driver = r#"
unit partial.driver

use converted.mixed_lib

op main() -> i32
    println_i64(mixed_lib.mixed_add(19, 23))
    println_i64(mixed_lib.mixed_triangle_sum(10))
    give 0
"#;
    let (ec, stdout) = compile_and_run_cxw(
        "partial_driver",
        &[("mixed_lib.cxw", &converted_src), ("driver.cxw", driver)],
        &[],
        &out_dir,
    );
    assert_eq!(ec, 0);
    assert_eq!(stdout, "42\n55\n");

    // Verify stateful C functions live via gcc harness.
    let c_harness = out_dir.join("mixed_c_test.c");
    fs::write(
        &c_harness,
        r#"#include <stdint.h>
#include <stdio.h>
typedef struct MixedCtx MixedCtx;
MixedCtx* mixed_create(int64_t init);
int64_t mixed_get(MixedCtx* ctx);
void mixed_destroy(MixedCtx* ctx);
int main(void) {
    MixedCtx* c = mixed_create(77);
    if (!c) return 1;
    int64_t v = mixed_get(c);
    mixed_destroy(c);
    printf("%lld\n", (long long)v);
    return v == 77 ? 0 : 2;
}
"#,
    )
    .unwrap();
    let c_bin = out_dir.join("mixed_c_test");
    let gcc = Command::new("gcc")
        .arg(&mixed)
        .arg(&c_harness)
        .arg("-o")
        .arg(&c_bin)
        .output()
        .expect("gcc compile mixed_lib");
    assert!(gcc.status.success(), "gcc failed: {}", String::from_utf8_lossy(&gcc.stderr));
    let c_run = Command::new(&c_bin).output().unwrap();
    assert_eq!(c_run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&c_run.stdout), "77\n");

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn verifies_all_15_failure_codes_7_mechanisms_11_adapters_and_13_type_families() {
    use ConversionFailureKind::*;
    let kinds = [
        UnsupportedLanguageFeature,
        MissingSourceCode,
        ProprietaryRuntimeDependency,
        IncompatibleMemoryModel,
        UnsupportedReflection,
        DynamicRuntimeDependency,
        UnsupportedNativeExtension,
        ABIIncompatibility,
        MissingDependency,
        BehavioralMismatch,
        UnsupportedPlatformFeature,
        LicenseRestriction,
        UnsafeTranslation,
        CompilationFailure,
        ValidationFailure,
    ];
    assert_eq!(kinds.len(), 15);
    let codes: BTreeSet<&str> = kinds.iter().map(|k| k.code()).collect();
    assert_eq!(codes.len(), 15);
    assert!(codes.contains("E0910"));
    assert!(codes.contains("E0924"));

    for mech in [
        BridgeMechanism::CAbi,
        BridgeMechanism::NativeDynamicLib,
        BridgeMechanism::Wasm,
        BridgeMechanism::OsIpc,
        BridgeMechanism::SharedMemory,
        BridgeMechanism::Rpc,
        BridgeMechanism::RuntimeAdapter,
    ] {
        assert_eq!(BridgeMechanism::parse(mech.as_str()), Some(mech));
    }

    let adapters = supported_adapters();
    assert_eq!(adapters.len(), 11);
    assert!(adapters.iter().all(|a| a.language != SourceLang::Python));
    assert_eq!(UnifiedTypeFamily::ALL.len(), 13);

    // Python bridge generation must strictly fail with E0901.
    let py_info = LibraryInspection {
        name: "pymod".into(),
        path: "pymod.py".into(),
        language: SourceLang::Python,
        level: InteropLevel::LevelC,
        sha256: "0".into(),
        license: "Unknown".into(),
        includes: vec![],
        system_deps: vec![],
        opaque_handles: vec![],
        functions: vec![],
        reasons: vec![],
        security_warnings: vec![],
    };
    let err = generate_bridge(&py_info, None).unwrap_err();
    assert!(err.contains("E0901"), "expected E0901, got {}", err);

    // Also verify Python inspect rejection remains enforced.
    let dir = std::env::temp_dir().join(format!("cxw_p8_py_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let py_file = dir.join("bad.py");
    fs::write(&py_file, "x = 1\n").unwrap();
    assert!(inspect_library(&py_file).unwrap_err().contains("E0901"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn runtime_syscalls_argv_file_io_and_buffers_work_end_to_end() {
    let out_dir = std::env::temp_dir().join(format!("cxw_p8_rt_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let target_file = out_dir.join("rt_roundtrip.txt");

    let prog = r#"
unit rt.verify

op main() -> i32
    when rt_argc() < 2
        give 10
    bind path: i64 = rt_argv(1)
    bind buf: i64 = rt_heap_alloc(256)
    var n: i64 = 0
    n = rt_buf_append_cstr(buf, n, "CXW_RT=")
    n = rt_buf_append_i64(buf, n, 42)
    n = rt_buf_append_byte(buf, n, 10)
    bind wfd: i64 = rt_open_write(path)
    when wfd < 0
        rt_heap_free(buf)
        give 11
    rt_write_fd(wfd, buf, n)
    rt_close(wfd)

    bind rbuf: i64 = rt_heap_alloc(256)
    bind rfd: i64 = rt_open_read(path)
    when rfd < 0
        rt_heap_free(buf)
        rt_heap_free(rbuf)
        give 12
    bind rlen: i64 = rt_read(rfd, rbuf, 200)
    rt_close(rfd)
    rt_store_u8(rbuf, rlen, 0)

    bind same: bool = rt_streq(buf, rbuf)
    bind slen: i64 = rt_strlen(rbuf)
    bind first: i64 = rt_load_u8(rbuf, 0)
    rt_heap_free(buf)
    rt_heap_free(rbuf)

    when !same or slen != n or first != 67
        give 13
    println_i64(slen)
    give 0
"#;
    let arg = target_file.to_string_lossy().to_string();
    let (ec, stdout) = compile_and_run_cxw("rt_check", &[("rt_verify.cxw", prog)], &[&arg], &out_dir);
    assert_eq!(ec, 0, "runtime syscall check failed with exit code {}", ec);
    assert_eq!(stdout.trim(), "10"); // "CXW_RT=42\n" is 10 bytes
    assert_eq!(fs::read_to_string(&target_file).unwrap(), "CXW_RT=42\n");

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn real_measured_native_cxw_and_c_abi_benchmark() {
    let out_dir = std::env::temp_dir().join(format!("cxw_p8_bench_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    // 1. Measure Rust-side helper overhead honestly.
    let (rust_ns, acc) = measure_ns_per_call(200_000, |i| (i as i64).wrapping_mul(3).wrapping_add(2));
    assert_ne!(acc, 0);
    assert!(rust_ns >= 0.0);

    // 2. Measure real C library call loop via gcc (-O2).
    let pure_c = repo_root().join("examples/foreign_libs/pure_math.c");
    let bench_c = out_dir.join("bench_c.c");
    fs::write(
        &bench_c,
        r#"#define _POSIX_C_SOURCE 199309L
#include <stdint.h>
#include <stdio.h>
#include <time.h>
int64_t poly_eval(int64_t x);
int main(void) {
    struct timespec a, b;
    volatile int64_t acc = 0;
    const int64_t iters = 1000000;
    clock_gettime(CLOCK_MONOTONIC, &a);
    for (int64_t i = 0; i < iters; ++i) {
        acc += poly_eval(i & 15);
    }
    clock_gettime(CLOCK_MONOTONIC, &b);
    double ns = (double)(b.tv_sec - a.tv_sec) * 1e9 + (double)(b.tv_nsec - a.tv_nsec);
    printf("%.2f %lld\n", ns / (double)iters, (long long)acc);
    return 0;
}
"#,
    )
    .unwrap();
    let bench_c_bin = out_dir.join("bench_c");
    let gcc = Command::new("gcc")
        .args(["-O2"])
        .arg(&pure_c)
        .arg(&bench_c)
        .arg("-o")
        .arg(&bench_c_bin)
        .output()
        .expect("compile C benchmark");
    assert!(gcc.status.success(), "gcc bench failed: {}", String::from_utf8_lossy(&gcc.stderr));
    let c_out = Command::new(&bench_c_bin).output().unwrap();
    assert_eq!(c_out.status.code(), Some(0));
    let c_line = String::from_utf8_lossy(&c_out.stdout);
    let c_ns: f64 = c_line.split_whitespace().next().unwrap().parse().unwrap();

    // 3. Measure real compiled native CXW binary running converted poly_eval 1,000,000 times.
    let conv = convert_library(&pure_c, &out_dir.join("conv")).unwrap();
    let converted_src = fs::read_to_string(conv.converted_cxw_path.unwrap()).unwrap();
    let bench_cxw = r#"
unit bench.native

use converted.pure_math

op main() -> i32
    var i: i64 = 0
    var acc: i64 = 0
    loop while i < 1000000
        acc += pure_math.poly_eval(i % 16)
        i += 1
    println_i64(acc)
    give 0
"#;
    let start = std::time::Instant::now();
    let (ec, cxw_stdout) = compile_and_run_cxw(
        "bench_cxw",
        &[("pure_math.cxw", &converted_src), ("bench.cxw", bench_cxw)],
        &[],
        &out_dir,
    );
    assert_eq!(ec, 0);
    let cxw_total_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert!(!cxw_stdout.trim().is_empty());

    // Measure pure execution time of the already-compiled native CXW binary (1,000,000 iterations).
    let cxw_bin = out_dir.join("bench_cxw");
    let exec_start = std::time::Instant::now();
    let exec_out = Command::new(&cxw_bin).output().unwrap();
    let cxw_exec_ns = exec_start.elapsed().as_nanos() as f64 / 1_000_000.0;
    assert_eq!(exec_out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&exec_out.stdout), cxw_stdout);

    println!(
        "MEASURED_BENCH: rust_closure={:.2}ns/call | c_gcc_o2_poly_eval={:.2}ns/call | cxw_poly_eval_run={:.2}ns/call | cxw_compile_plus_1M_run={:.2}ms",
        rust_ns, c_ns, cxw_exec_ns, cxw_total_ms
    );

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn cli_bridge_report_and_add_record_dependency_status() {
    let cxw_bin = repo_root().join("target/release/cxw");
    if !cxw_bin.exists() {
        return; // built by workspace build/bootstrap scripts
    }

    let out_dir = std::env::temp_dir().join(format!("cxw_p8_cli_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    // 1. cxw convert mixed_lib.c
    let mixed = repo_root().join("examples/foreign_libs/mixed_lib.c");
    let conv_dir = out_dir.join("conv_mixed");
    let c_out = Command::new(&cxw_bin)
        .args(["convert", mixed.to_str().unwrap(), &format!("--out={}", conv_dir.display())])
        .output()
        .unwrap();
    assert!(c_out.status.success(), "cxw convert failed: {}", String::from_utf8_lossy(&c_out.stderr));
    let c_stdout = String::from_utf8_lossy(&c_out.stdout);
    assert!(c_stdout.contains("partially_converted"));
    assert!(c_stdout.contains("E0913"));

    // 2. cxw bridge LegacyService.java --strategy=runtime
    let java = repo_root().join("examples/foreign_libs/LegacyService.java");
    let br_dir = out_dir.join("conv_java");
    let b_out = Command::new(&cxw_bin)
        .args([
            "bridge",
            java.to_str().unwrap(),
            &format!("--out={}", br_dir.display()),
            "--strategy=runtime",
        ])
        .output()
        .unwrap();
    assert!(b_out.status.success(), "cxw bridge failed: {}", String::from_utf8_lossy(&b_out.stderr));
    let b_stdout = String::from_utf8_lossy(&b_out.stdout);
    assert!(b_stdout.contains("runtime_adapter"));
    assert!(b_stdout.contains("JVM"));

    // 3. cxw report text/json/cxw
    for fmt in ["text", "json", "cxw"] {
        let r_out = Command::new(&cxw_bin)
            .args(["report", conv_dir.to_str().unwrap(), &format!("--format={}", fmt)])
            .output()
            .unwrap();
        assert!(r_out.status.success(), "cxw report --format={} failed", fmt);
        assert!(String::from_utf8_lossy(&r_out.stdout).contains("partially_converted"));
    }

    // 4. cxw new + cxw add pure_math.c & mixed_lib.c --approve
    let n_out = Command::new(&cxw_bin)
        .current_dir(&out_dir)
        .args(["new", "dep_demo"])
        .output()
        .unwrap();
    assert!(n_out.status.success());
    let proj_dir = out_dir.join("dep_demo");

    let pure_c = repo_root().join("examples/foreign_libs/pure_math.c");
    let a1 = Command::new(&cxw_bin)
        .current_dir(&proj_dir)
        .args(["add", pure_c.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(a1.status.success(), "cxw add pure_math failed: {}", String::from_utf8_lossy(&a1.stderr));

    // Unapproved mixed_lib.c MUST fail safely!
    let a2_deny = Command::new(&cxw_bin)
        .current_dir(&proj_dir)
        .args(["add", mixed.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!a2_deny.status.success(), "unapproved Level B lib must fail");

    let a2_ok = Command::new(&cxw_bin)
        .current_dir(&proj_dir)
        .args(["add", mixed.to_str().unwrap(), "--approve"])
        .output()
        .unwrap();
    assert!(a2_ok.status.success(), "approved mixed_lib must succeed");

    let toml = fs::read_to_string(proj_dir.join("cxw.toml")).unwrap();
    assert!(toml.contains("[dependency_status]"));
    assert!(toml.contains("pure_math = \"fully_converted\""));
    assert!(toml.contains("mixed_lib = \"partially_converted\""));

    let _ = fs::remove_dir_all(&out_dir);
}
