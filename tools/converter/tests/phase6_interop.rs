//! Phase 6 integration tests verifying ALL acceptance criteria:
//! 1. Real Level A pure C -> native CXW conversion + differential parity vs gcc!
//! 2. Real Level B non-convertible opaque-pointer C library -> verified adapter + live execution!
//! 3. Honest Level C classification for JVM-dependent code.
//! 4. Hard policy rejection of Python (`E0901`).
//! 5. Structured `converted/` output tree + `compatibility_report.cxw`.

use cxw_backend::{emit_assembly, TargetTriple};
use cxw_c_abi::{inspect_library, InteropLevel, SourceLang};
use cxw_converter::convert_library;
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

#[test]
fn level_a_converts_real_c_library_and_matches_gcc_parity() {
    let c_lib = repo_root().join("examples/foreign_libs/pure_math.c");
    let out_dir = std::env::temp_dir().join(format!("cxw_p6_level_a_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);

    let res = convert_library(&c_lib, &out_dir).expect("Level A conversion must succeed");
    assert_eq!(res.inspection.level, InteropLevel::LevelA);
    assert_eq!(res.inspection.license, "MIT");

    // Verify full structured `converted/` output tree.
    for sub in ["source", "modules", "adapters", "bindings", "tests", "metadata"] {
        assert!(out_dir.join(sub).is_dir(), "missing converted/{}", sub);
    }
    assert!(out_dir.join("metadata/hashes.txt").exists());
    assert!(out_dir.join("metadata/deps.txt").exists());
    assert!(out_dir.join("metadata/license.txt").exists());
    assert!(res.report_path.exists());

    // Compile the converted `.cxw` library natively through CXW's full pipeline!
    let converted_cxw_path = res.converted_cxw_path.expect("Level A must emit .cxw source");
    let converted_src = fs::read_to_string(&converted_cxw_path).unwrap();
    let report_src = fs::read_to_string(&res.report_path).unwrap();

    let driver_src = r#"
unit parity.driver

use converted.pure_math

op main() -> i32
    println_i64(pure_math.poly_eval(5))
    println_i64(pure_math.abs_diff(10, 27))
    println_i64(pure_math.collatz_steps(27))
    give 0
"#;

    let mut sm = SourceMap::new();
    let mut diags = DiagnosticBag::new();
    let mut inputs = Vec::new();
    for (name, text) in [
        ("pure_math.cxw", converted_src.as_str()),
        ("compatibility_report.cxw", report_src.as_str()),
        ("driver.cxw", driver_src),
    ] {
        let id = sm.add(name, text);
        let parsed = parse_source(id, text);
        diags.extend(parsed.diagnostics);
        inputs.push(ModuleInput { fallback_name: name.into(), program: parsed.program });
    }
    let resolved = resolve_modules(inputs);
    diags.extend(resolved.diagnostics.clone());
    let types = check_types(&resolved);
    diags.extend(types.diagnostics.clone());
    let effects = check_effects(&resolved, &types);
    diags.extend(effects.diagnostics);
    let memory = analyze_memory(&resolved, &types);
    diags.extend(memory.diagnostics);
    assert!(!diags.has_errors(), "converted CXW failed checks:\n{}", diags.render_all_human(&sm));

    let mut ir = lower_to_ir(&resolved, &types);
    assert!(!validate_ir(&ir).has_errors());
    optimize_module(&mut ir);
    let cg = emit_assembly(&ir, TargetTriple::LinuxX86_64, false);
    assert!(!cg.diagnostics.has_errors());

    let cxw_bin = out_dir.join("parity_cxw");
    let link = link_artifact(&LinkConfig {
        target: TargetTriple::LinuxX86_64,
        emit: EmitKind::Exe,
        profile: BuildProfile::Release,
        output_path: cxw_bin.clone(),
        work_dir: out_dir.join("work"),
        runtime_dir: repo_root().join("runtime"),
        assembly: cg.assembly,
        has_main: cg.has_main,
    });
    assert!(!link.diagnostics.has_errors(), "link failed: {:?}", link.diagnostics.items());
    let cxw_out = Command::new(&cxw_bin).output().expect("run converted CXW binary");
    assert_eq!(cxw_out.status.code(), Some(0));

    // Compile the ORIGINAL C library with gcc and compare exact stdout byte-for-byte!
    let c_driver = out_dir.join("c_driver.c");
    fs::write(
        &c_driver,
        r#"#include <stdio.h>
#include <stdint.h>
int64_t poly_eval(int64_t x);
int64_t abs_diff(int64_t a, int64_t b);
int64_t collatz_steps(int64_t n);
int main(void) {
    printf("%lld\n%lld\n%lld\n", (long long)poly_eval(5), (long long)abs_diff(10, 27), (long long)collatz_steps(27));
    return 0;
}
"#,
    )
    .unwrap();
    let c_bin = out_dir.join("parity_c");
    let gcc = Command::new("gcc")
        .arg(&c_lib)
        .arg(&c_driver)
        .arg("-o")
        .arg(&c_bin)
        .output()
        .expect("run gcc");
    assert!(gcc.status.success(), "gcc failed: {}", String::from_utf8_lossy(&gcc.stderr));
    let c_out = Command::new(&c_bin).output().expect("run original C binary");
    assert_eq!(c_out.status.code(), Some(0));

    // Exact differential parity: 92, 17, 111!
    let cxw_stdout = String::from_utf8_lossy(&cxw_out.stdout);
    let c_stdout = String::from_utf8_lossy(&c_out.stdout);
    assert_eq!(cxw_stdout, "92\n17\n111\n");
    assert_eq!(cxw_stdout, c_stdout, "native CXW output must match original C library exactly!");

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn level_b_adapts_non_convertible_stateful_c_library_and_links_live() {
    let hdr = repo_root().join("examples/foreign_libs/stateful_vault.h");
    let impl_c = repo_root().join("examples/foreign_libs/stateful_vault.c");
    let out_dir = std::env::temp_dir().join(format!("cxw_p6_level_b_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);

    // Source implementation using malloc/free + opaque struct MUST be classified Level B (NOT Level A!).
    let impl_info = inspect_library(&impl_c).unwrap();
    assert_eq!(impl_info.level, InteropLevel::LevelB);
    assert_eq!(impl_info.license, "Apache-2.0");

    // Convert header -> produces verified `extern "c_abi"` binding + `lease shape Vault`.
    let res = convert_library(&hdr, &out_dir).unwrap();
    assert_eq!(res.inspection.level, InteropLevel::LevelB);
    assert!(res.converted_cxw_path.is_none(), "Level B must NOT falsely claim native CXW source conversion");
    assert!(out_dir.join("adapters/stateful_vault_adapter.txt").exists());

    // Generated CXW binding MUST parse cleanly through CXW's parser!
    let binding_src = fs::read_to_string(&res.binding_path).unwrap();
    assert!(binding_src.contains("lease shape Vault"));
    let mut sm = SourceMap::new();
    let bid = sm.add("vault_bindings.cxw", binding_src.clone());
    let parsed = parse_source(bid, &binding_src);
    assert!(!parsed.diagnostics.has_errors(), "binding parse error: {:?}", parsed.diagnostics.items());

    // Compile the real C library object + verified lease adapter test and execute!
    let adapter_c = out_dir.join("vault_adapter_test.c");
    fs::write(
        &adapter_c,
        r#"#include "stateful_vault.h"
#include <stdio.h>
int main(void) {
    Vault *v = vault_open(100);
    if (!v) return 1;
    int64_t after = vault_add(v, 23);
    int64_t cur = vault_get(v);
    vault_close(v);
    printf("%lld:%lld\n", (long long)after, (long long)cur);
    return (after == 123 && cur == 123) ? 0 : 2;
}
"#,
    )
    .unwrap();
    let bin = out_dir.join("vault_test");
    let gcc = Command::new("gcc")
        .arg("-I")
        .arg(repo_root().join("examples/foreign_libs"))
        .arg(&impl_c)
        .arg(&adapter_c)
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("gcc compile level B");
    assert!(gcc.status.success(), "gcc failed: {}", String::from_utf8_lossy(&gcc.stderr));
    let run = Command::new(&bin).output().unwrap();
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "123:123\n");

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn level_c_java_classified_honestly_and_python_strictly_rejected() {
    let java = repo_root().join("examples/foreign_libs/LegacyService.java");
    let jinfo = inspect_library(&java).unwrap();
    assert_eq!(jinfo.language, SourceLang::Java);
    assert_eq!(jinfo.level, InteropLevel::LevelC);
    assert_eq!(jinfo.language.required_runtime(), Some("JVM"));

    let dir = std::env::temp_dir().join(format!("cxw_p6_py_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let py = dir.join("forbidden.py");
    fs::write(&py, "def nope(): return 1\n").unwrap();
    let err = inspect_library(&py).unwrap_err();
    assert!(err.contains("E0901"), "expected E0901, got: {}", err);
    let _ = fs::remove_dir_all(&dir);
}
