//! Phase 4 end-to-end native compilation, linking, and execution tests.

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

fn compile_source(src: &str, target: TargetTriple, profile: BuildProfile, emit: EmitKind, out_name: &str) -> (PathBuf, DiagnosticBag) {
    let mut sm = SourceMap::new();
    let mut diags = DiagnosticBag::new();
    let id = sm.add("test.cxw", src);
    let parsed = parse_source(id, src);
    diags.extend(parsed.diagnostics);
    let resolved = resolve_modules(vec![ModuleInput {
        fallback_name: "test".into(),
        program: parsed.program,
    }]);
    diags.extend(resolved.diagnostics.clone());
    let types = check_types(&resolved);
    diags.extend(types.diagnostics.clone());
    let effects = check_effects(&resolved, &types);
    diags.extend(effects.diagnostics);
    let mem = analyze_memory(&resolved, &types);
    diags.extend(mem.diagnostics);
    let mut ir = lower_to_ir(&resolved, &types);
    diags.extend(validate_ir(&ir));
    if profile == BuildProfile::Release {
        optimize_module(&mut ir);
        diags.extend(validate_ir(&ir));
    }
    let cg = emit_assembly(&ir, target, profile == BuildProfile::Debug);
    diags.extend(cg.diagnostics);

    let work_dir = std::env::temp_dir().join(format!("cxw_p4_test_{}_{}", out_name, std::process::id()));
    let output_path = work_dir.join(out_name);
    if !diags.has_errors() {
        let res = link_artifact(&LinkConfig {
            target,
            emit,
            profile,
            output_path: output_path.clone(),
            work_dir: work_dir.clone(),
            runtime_dir: repo_root().join("runtime"),
            assembly: cg.assembly,
            has_main: cg.has_main,
        });
        diags.extend(res.diagnostics);
    }
    (output_path, diags)
}

#[test]
fn compiles_and_executes_native_debug_and_release_elf64() {
    let src = fs::read_to_string(repo_root().join("examples/p4_native_app.cxw")).unwrap();

    for (profile, name) in [
        (BuildProfile::Debug, "p4_debug"),
        (BuildProfile::Release, "p4_release"),
    ] {
        let (bin, diags) = compile_source(&src, TargetTriple::LinuxX86_64, profile, EmitKind::Exe, name);
        assert!(
            !diags.has_errors(),
            "build failed for {}: {:?}",
            name,
            diags.items()
        );
        assert!(bin.exists());

        let run = Command::new(&bin).output().expect("execute native CXW binary");
        assert_eq!(run.status.code(), Some(42), "unexpected exit code for {}", name);
        let stdout = String::from_utf8_lossy(&run.stdout);
        assert_eq!(
            stdout,
            "Hello from native CXW!\n55\n55\ntrue\n0\n",
            "unexpected stdout for {}",
            name
        );

        // Verify zero dynamic library dependencies (standalone static ELF64!).
        let ldd = Command::new("ldd").arg(&bin).output();
        if let Ok(ldd_out) = ldd {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&ldd_out.stdout),
                String::from_utf8_lossy(&ldd_out.stderr)
            );
            assert!(
                combined.contains("not a dynamic executable") || combined.contains("statically linked"),
                "expected static freestanding binary, got: {}",
                combined
            );
        }
    }
}

#[test]
fn emits_obj_staticlib_dylib_and_asm_artifacts() {
    let src = "unit lib.math\npub op square(n: i64) -> i64\n    give n * n\n";

    let (asm, d1) = compile_source(src, TargetTriple::LinuxX86_64, BuildProfile::Release, EmitKind::Asm, "math.s");
    assert!(!d1.has_errors() && asm.exists());

    let (obj, d2) = compile_source(src, TargetTriple::LinuxX86_64, BuildProfile::Release, EmitKind::Obj, "math.o");
    assert!(!d2.has_errors() && obj.exists());

    let (lib, d3) = compile_source(src, TargetTriple::LinuxX86_64, BuildProfile::Release, EmitKind::StaticLib, "libmath.a");
    assert!(!d3.has_errors() && lib.exists());

    let (so, d4) = compile_source(src, TargetTriple::LinuxX86_64, BuildProfile::Release, EmitKind::Dylib, "libmath.so");
    assert!(!d4.has_errors() && so.exists());
}

#[test]
fn win64_cross_link_fails_honestly_on_linux_and_asm_succeeds() {
    let src = "unit win.demo\nop add(a: i64, b: i64) -> i64\n    give a + b\n";

    let (asm, d_asm) = compile_source(src, TargetTriple::WindowsX86_64Gnu, BuildProfile::Debug, EmitKind::Asm, "win.s");
    assert!(!d_asm.has_errors() && asm.exists());
    let text = fs::read_to_string(&asm).unwrap();
    assert!(text.contains("ABI: Win64"));

    let (_exe, d_exe) = compile_source(src, TargetTriple::WindowsX86_64Gnu, BuildProfile::Debug, EmitKind::Exe, "win.exe");
    assert!(d_exe.items().iter().any(|d| d.code == "E0802"));
}
