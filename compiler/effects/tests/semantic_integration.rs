//! Phase 2 semantic compiler integration tests covering resolver, module graph,
//! type checker, generics, mutability, match exhaustiveness, effects, and caps.

use cxw_diagnostics::{DiagnosticBag, SourceMap};
use cxw_effects::check_effects;
use cxw_parser::parse_source;
use cxw_resolver::{resolve_modules, ModuleInput};
use cxw_types::{check_types, Specialization};
use std::fs;
use std::path::Path;

fn run_pipeline(files: &[(&str, &str)]) -> (SourceMap, DiagnosticBag, cxw_types::TypeTable) {
    let mut sm = SourceMap::new();
    let mut diags = DiagnosticBag::new();
    let mut inputs = Vec::new();
    for &(name, src) in files {
        let id = sm.add(name, src);
        let text = sm.get(id).content.clone();
        let parsed = parse_source(id, &text);
        diags.extend(parsed.diagnostics);
        inputs.push(ModuleInput {
            fallback_name: name.to_string(),
            program: parsed.program,
        });
    }
    let resolved = resolve_modules(inputs);
    diags.extend(resolved.diagnostics.clone());
    let types = check_types(&resolved);
    diags.extend(types.diagnostics.clone());
    let effects = check_effects(&resolved, &types);
    diags.extend(effects.diagnostics);
    (sm, diags, types)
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
fn phase2_multi_module_examples_pass_cleanly() {
    let math_src = fs::read_to_string(repo_root().join("examples/p2_math.cxw")).unwrap();
    let main_src = fs::read_to_string(repo_root().join("examples/p2_main.cxw")).unwrap();
    let (sm, diags, types) = run_pipeline(&[
        ("examples/p2_math.cxw", &math_src),
        ("examples/p2_main.cxw", &main_src),
    ]);
    assert!(
        !diags.has_errors(),
        "unexpected semantic errors:\n{}",
        diags.render_all_human(&sm)
    );
    assert!(types.specializations.contains(&Specialization {
        target_name: "identity".to_string(),
        type_args: vec!["i64".to_string()],
    }));
    assert!(types.specializations.contains(&Specialization {
        target_name: "Vec2".to_string(),
        type_args: vec!["f64".to_string()],
    }));
}

#[test]
fn detects_circular_module_dependency() {
    let a = fs::read_to_string(repo_root().join("examples/p2_cycle_a.cxw")).unwrap();
    let b = fs::read_to_string(repo_root().join("examples/p2_cycle_b.cxw")).unwrap();
    let (_sm, diags, _types) = run_pipeline(&[
        ("p2_cycle_a.cxw", &a),
        ("p2_cycle_b.cxw", &b),
    ]);
    assert!(codes(&diags).contains(&"E0305"), "got {:?}", codes(&diags));
    assert!(diags
        .items()
        .iter()
        .any(|d| d.message.contains("p2.cycle.a -> p2.cycle.b -> p2.cycle.a")));
}

#[test]
fn enforces_module_visibility_and_missing_import() {
    let lib = "unit lib.core\nop secret() -> i64\n    give 7\n";
    let app = "unit app.main\nuse lib.core\nuse missing.mod\nop main() -> i64\n    give core.secret()\n";
    let (_sm, diags, _) = run_pipeline(&[("lib.cxw", lib), ("app.cxw", app)]);
    let cs = codes(&diags);
    assert!(cs.contains(&"E0304"), "expected E0304 private access, got {:?}", cs);
    assert!(cs.contains(&"E0306"), "expected E0306 missing module, got {:?}", cs);
}

#[test]
fn rejects_duplicate_locals_and_undefined_symbols() {
    let src = "unit bad.scope\nop f() -> i64\n    bind x: i64 = 1\n    bind x: i64 = 2\n    give ghost\n";
    let (_sm, diags, _) = run_pipeline(&[("bad.cxw", src)]);
    let cs = codes(&diags);
    assert!(cs.contains(&"E0303"), "expected E0303, got {:?}", cs);
    assert!(cs.contains(&"E0301"), "expected E0301, got {:?}", cs);
}

#[test]
fn rejects_implicit_narrowing_bad_cast_non_bool_when_and_immutable_assign() {
    let src = r#"
unit bad.types
op f() -> i32
    bind a: i64 = 10
    bind b: i32 = a
    bind c: i64 = "oops" as i64
    a = 20
    when 123
        give 1
    give b
"#;
    let (_sm, diags, _) = run_pipeline(&[("bad_types.cxw", src)]);
    let cs = codes(&diags);
    assert!(cs.contains(&"E0402"), "expected E0402, got {:?}", cs);
    assert!(cs.contains(&"E0406"), "expected E0406, got {:?}", cs);
    assert!(cs.contains(&"E0407"), "expected E0407, got {:?}", cs);
    assert!(cs.contains(&"E0403"), "expected E0403, got {:?}", cs);
}

#[test]
fn rejects_non_exhaustive_match_and_invalid_fail() {
    let src = r#"
unit bad.match
choice Color
    Red
    Green
    Blue

op check_color(c: Color) -> i64
    match c
        case Color.Red -> 1
        case Color.Green -> 2
    fail "nope"
"#;
    let (_sm, diags, _) = run_pipeline(&[("bad_match.cxw", src)]);
    let cs = codes(&diags);
    assert!(cs.contains(&"E0408"), "expected E0408, got {:?}", cs);
    assert!(cs.contains(&"E0409"), "expected E0409, got {:?}", cs);
}

#[test]
fn enforces_effects_unsafe_abi_async_await_and_grant_conformance() {
    let src = r#"
unit bad.effects

extern "c_abi"
    op raw_hook(x: i32) -> i32

cap Renderable
    op draw(ref self) -> ()
    op bounds(ref self) -> i32

shape Box
    w: i32

grant Renderable for Box
    op draw(ref self) -> ()
        give

op io_op() -> i32 with io.Write
    give 1

op pure_op() -> i32
    bind a = io_op()
    bind b = raw_hook(1)
    bind c = await a
    give c
"#;
    let (_sm, diags, _) = run_pipeline(&[("bad_effects.cxw", src)]);
    let cs = codes(&diags);
    assert!(cs.contains(&"E0504"), "expected E0504 missing cap method, got {:?}", cs);
    assert!(cs.contains(&"E0502"), "expected E0502 await in sync op, got {:?}", cs);
    let e0501_count = cs.iter().filter(|&&c| c == "E0501").count();
    assert!(e0501_count >= 2, "expected >=2 E0501 (io.Write + unsafe_abi), got {:?}", cs);
}

#[test]
fn allows_valid_result_fail_and_try_propagation() {
    let src = r#"
unit good.result
op step(flag: bool) -> i64!text
    when flag
        fail "boom"
    give 42

op run() -> i64!text
    bind v = step(false)?
    give v + 1
"#;
    let (sm, diags, _) = run_pipeline(&[("result.cxw", src)]);
    assert!(
        !diags.has_errors(),
        "unexpected errors:\n{}",
        diags.render_all_human(&sm)
    );
}
