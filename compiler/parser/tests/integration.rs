//! Phase 1 integration tests covering real example files, error diagnostics,
//! deterministic AST output, and the zero-Python repository policy.

use cxw_diagnostics::SourceMap;
use cxw_parser::parse_source;
use std::fs;
use std::path::Path;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

#[test]
fn parses_hello_example_deterministically() {
    let path = repo_root().join("examples/hello.cxw");
    let text = fs::read_to_string(&path).expect("hello.cxw must exist");
    let mut sm = SourceMap::new();
    let id = sm.add("examples/hello.cxw", text.clone());

    let run1 = parse_source(id, &text);
    let run2 = parse_source(id, &text);
    assert!(
        !run1.diagnostics.has_errors(),
        "hello.cxw errors:\n{}",
        run1.diagnostics.render_all_human(&sm)
    );
    assert_eq!(run1.program.dump(), run2.program.dump());
}

#[test]
fn parses_showcase_example_cleanly() {
    let path = repo_root().join("examples/showcase.cxw");
    let text = fs::read_to_string(&path).expect("showcase.cxw must exist");
    let mut sm = SourceMap::new();
    let id = sm.add("examples/showcase.cxw", text.clone());

    let out = parse_source(id, &text);
    assert!(
        !out.diagnostics.has_errors(),
        "showcase.cxw errors:\n{}",
        out.diagnostics.render_all_human(&sm)
    );
    let dump = out.program.dump();
    for expected in [
        "Unit demo.showcase",
        "Use ext.graphics from \"c_abi\"",
        "Shape Vec2[T: Numeric]",
        "Entity Counter",
        "Choice ParseError",
        "Cap Serializable",
        "Grant Serializable for Vec2[f64]",
        "Extern \"c_abi\"",
        "LeaseShape TextureHandle",
        "GpuKernel vector_add",
        "Meta derive_default",
    ] {
        assert!(dump.contains(expected), "AST dump missing '{}':\n{}", expected, dump);
    }
}

#[test]
fn rejects_invalid_indent_example_with_e0105() {
    let path = repo_root().join("examples/invalid_indent.cxw");
    let text = fs::read_to_string(&path).expect("invalid_indent.cxw must exist");
    let mut sm = SourceMap::new();
    let id = sm.add("examples/invalid_indent.cxw", text.clone());
    let out = parse_source(id, &text);
    assert!(out.diagnostics.has_errors());
    assert!(out.diagnostics.items().iter().any(|d| d.code == "E0105"));
    let rendered = out.diagnostics.render_all_human(&sm);
    assert!(rendered.contains("invalid_indent.cxw:4:1"));
}

#[test]
fn rejects_invalid_syntax_example_with_expected_codes() {
    let path = repo_root().join("examples/invalid_syntax.cxw");
    let text = fs::read_to_string(&path).expect("invalid_syntax.cxw must exist");
    let mut sm = SourceMap::new();
    let id = sm.add("examples/invalid_syntax.cxw", text.clone());
    let out = parse_source(id, &text);
    assert!(out.diagnostics.has_errors());
    let codes: Vec<&str> = out.diagnostics.items().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"E0205"), "expected E0205 in {:?}", codes);
    assert!(codes.contains(&"E0109"), "expected E0109 in {:?}", codes);
}

#[test]
fn handles_complex_interpolation_and_generic_calls() {
    let src = r#"
unit edge.cases

op compute(a: i64, b: i64) -> i64
    bind xs = [10, 20, 30]
    bind first = xs[0]
    bind scaled = helper[f64](first as f64)
    bind msg = "nested={"inner {a + b}"}!"
    bind neg = a - (-b)
    bind ok = (a < b) and (b > 0) or false
    bind raw = r"C:\Users\dev\app.cxw"
    give neg
"#;
    let mut sm = SourceMap::new();
    let id = sm.add("edge.cxw", src);
    let out = parse_source(id, src);
    assert!(
        !out.diagnostics.has_errors(),
        "edge cases failed:\n{}",
        out.diagnostics.render_all_human(&sm)
    );
    let dump = out.program.dump();
    assert!(dump.contains("xs[0]"));
    assert!(dump.contains("helper[f64]"));
}

#[test]
fn enforces_zero_python_repository_policy() {
    fn walk(dir: &Path, offenders: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name();
            if name == ".git" || name == "target" {
                continue;
            }
            if p.is_dir() {
                walk(&p, offenders);
            } else if let Some(ext) = p.extension() {
                if ext == "py" || ext == "pyw" || ext == "pyc" {
                    offenders.push(p.display().to_string());
                }
            }
        }
    }

    let mut offenders = Vec::new();
    walk(repo_root(), &mut offenders);
    assert!(
        offenders.is_empty(),
        "forbidden Python files found in CXW repo: {:?}",
        offenders
    );
}
