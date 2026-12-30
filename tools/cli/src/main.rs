//! CXW Compiler & Toolchain CLI (Phase 2 — Semantic Compiler).

use cxw_diagnostics::{DiagnosticBag, SourceMap};
use cxw_effects::check_effects;
use cxw_parser::parse_source;
use cxw_resolver::{resolve_modules, ModuleInput};
use cxw_types::check_types;
use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

const CXW_VERSION: &str = "0.2.0-phase2";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_help();
        return ExitCode::SUCCESS;
    }

    match args[0].as_str() {
        "help" | "--help" | "-h" => {
            print_help();
            ExitCode::SUCCESS
        }
        "version" | "--version" | "-V" => {
            println!("cxw {} (host: {}-{})", CXW_VERSION, env::consts::OS, env::consts::ARCH);
            ExitCode::SUCCESS
        }
        "check" => cmd_check(&args[1..]),
        "inspect" => cmd_inspect(&args[1..]),
        "doctor" => cmd_doctor(),
        "new" | "test" | "fmt" | "clean" => not_yet_implemented(&args[0], "Phase 5"),
        "build" | "run" | "compile" => not_yet_implemented(&args[0], "Phase 4"),
        "bind" | "add" | "import" | "convert" | "verify" => not_yet_implemented(&args[0], "Phase 6"),
        other => {
            eprintln!("error: unknown command '{}'\n", other);
            print_help();
            ExitCode::from(2)
        }
    }
}

fn not_yet_implemented(cmd: &str, phase: &str) -> ExitCode {
    eprintln!(
        "error: 'cxw {}' is not yet implemented (scheduled for {}).\nRun 'cxw help' to see commands active in Phase 2.",
        cmd, phase
    );
    ExitCode::from(2)
}

fn print_help() {
    println!(
        "\
CXW Compiler & Toolchain v{CXW_VERSION}
Independent, universal, AI-oriented programming language (zero-Python foundation).

ACTIVE COMMANDS (Phases 1-2):
  cxw check <file.cxw...> [--syntax-only] [--diagnostics=json]
      Lex, parse, resolve modules, type-check, and verify effects/capabilities.
  cxw inspect tokens <file.cxw>
      Print the tokenized stream with line and column positions.
  cxw inspect ast <file.cxw> [--diagnostics=json]
      Print the deterministic AST dump for a CXW source file.
  cxw inspect types <file.cxw...> [--diagnostics=json]
      Print resolved signatures, shapes, choices, and generic specializations.
  cxw doctor
      Inspect host OS/architecture, native toolchain, and zero-Python policy.
  cxw version
      Print compiler version and host target.
  cxw help
      Show this help message.

PLANNED COMMANDS (not yet implemented):
  Phase 3: inspect ir
  Phase 4: build, run, compile
  Phase 5: new, test, fmt, clean
  Phase 6: bind, add, import, convert, verify"
    );
}

fn load_file(path_str: &str) -> Result<String, String> {
    fs::read_to_string(path_str).map_err(|e| format!("failed to read '{}': {}", path_str, e))
}

fn cmd_check(args: &[String]) -> ExitCode {
    let mut files: Vec<&str> = Vec::new();
    let mut json_mode = false;
    let mut syntax_only = false;

    for arg in args {
        if arg == "--diagnostics=json" || arg == "--json" {
            json_mode = true;
        } else if arg == "--syntax-only" {
            syntax_only = true;
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            files.push(arg.as_str());
        }
    }

    if files.is_empty() {
        eprintln!("error: missing source file path\nusage: cxw check <file.cxw...> [--syntax-only] [--diagnostics=json]");
        return ExitCode::from(2);
    }

    let mut sources = SourceMap::new();
    let mut all_diags = DiagnosticBag::new();
    let mut module_inputs = Vec::new();
    let mut total_tokens = 0usize;
    let mut total_items = 0usize;

    for &path in &files {
        let content = match load_file(path) {
            Ok(c) => c,
            Err(msg) => {
                eprintln!("error: {}", msg);
                return ExitCode::from(1);
            }
        };
        let src_id = sources.add(path, content);
        let src_text = sources.get(src_id).content.clone();
        let parsed = parse_source(src_id, &src_text);
        total_tokens += parsed.tokens.len();
        total_items += parsed.program.items.len();
        all_diags.extend(parsed.diagnostics);
        module_inputs.push(ModuleInput {
            fallback_name: path.to_string(),
            program: parsed.program,
        });
    }

    let mut spec_count = 0usize;
    if !syntax_only && !all_diags.has_errors() {
        let resolved = resolve_modules(module_inputs);
        all_diags.extend(resolved.diagnostics.clone());
        let types = check_types(&resolved);
        spec_count = types.specializations.len();
        all_diags.extend(types.diagnostics.clone());
        let effects = check_effects(&resolved, &types);
        all_diags.extend(effects.diagnostics);
    }

    if json_mode {
        println!("{}", all_diags.render_all_json(&sources));
    } else if !all_diags.is_empty() {
        eprint!("{}", all_diags.render_all_human(&sources));
        eprintln!(
            "summary: {} error(s), {} warning(s)",
            all_diags.error_count(),
            all_diags.warning_count()
        );
    } else if syntax_only {
        println!(
            "ok (syntax-only): {} file(s), {} token(s), {} top-level item(s)",
            files.len(),
            total_tokens,
            total_items
        );
    } else {
        println!(
            "ok: {} file(s), {} token(s), {} top-level item(s), {} generic specialization(s)",
            files.len(),
            total_tokens,
            total_items,
            spec_count
        );
    }

    if all_diags.has_errors() {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn cmd_inspect(args: &[String]) -> ExitCode {
    if args.len() < 2 {
        eprintln!("error: usage: cxw inspect <tokens|ast|types> <file.cxw...> [--diagnostics=json]");
        return ExitCode::from(2);
    }

    let mode = args[0].as_str();
    let mut files: Vec<&str> = Vec::new();
    let mut json_mode = false;
    for arg in &args[1..] {
        if arg == "--diagnostics=json" || arg == "--json" {
            json_mode = true;
        } else {
            files.push(arg.as_str());
        }
    }

    if files.is_empty() {
        eprintln!("error: missing source file path");
        return ExitCode::from(2);
    }

    match mode {
        "tokens" => {
            let path = files[0];
            let content = match load_file(path) {
                Ok(c) => c,
                Err(msg) => {
                    eprintln!("error: {}", msg);
                    return ExitCode::from(1);
                }
            };
            let mut sources = SourceMap::new();
            let src_id = sources.add(path, content);
            let src_text = sources.get(src_id).content.clone();
            let file = sources.get(src_id);
            let out = cxw_lexer::lex(src_id, &src_text);
            for tok in &out.tokens {
                let lc = file.line_col(tok.span.start);
                println!("{:>4}:{:<3} {}", lc.line, lc.col, tok.kind.describe());
            }
            if !out.diagnostics.is_empty() {
                if json_mode {
                    eprintln!("{}", out.diagnostics.render_all_json(&sources));
                } else {
                    eprint!("{}", out.diagnostics.render_all_human(&sources));
                }
            }
            if out.diagnostics.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        "ast" => {
            let path = files[0];
            let content = match load_file(path) {
                Ok(c) => c,
                Err(msg) => {
                    eprintln!("error: {}", msg);
                    return ExitCode::from(1);
                }
            };
            let mut sources = SourceMap::new();
            let src_id = sources.add(path, content);
            let src_text = sources.get(src_id).content.clone();
            let out = parse_source(src_id, &src_text);
            print!("{}", out.program.dump());
            if !out.diagnostics.is_empty() {
                if json_mode {
                    eprintln!("{}", out.diagnostics.render_all_json(&sources));
                } else {
                    eprint!("{}", out.diagnostics.render_all_human(&sources));
                }
            }
            if out.diagnostics.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        "types" => {
            let mut sources = SourceMap::new();
            let mut all_diags = DiagnosticBag::new();
            let mut inputs = Vec::new();
            for &path in &files {
                let content = match load_file(path) {
                    Ok(c) => c,
                    Err(msg) => {
                        eprintln!("error: {}", msg);
                        return ExitCode::from(1);
                    }
                };
                let src_id = sources.add(path, content);
                let src_text = sources.get(src_id).content.clone();
                let parsed = parse_source(src_id, &src_text);
                all_diags.extend(parsed.diagnostics);
                inputs.push(ModuleInput {
                    fallback_name: path.to_string(),
                    program: parsed.program,
                });
            }
            let resolved = resolve_modules(inputs);
            all_diags.extend(resolved.diagnostics.clone());
            let types = check_types(&resolved);
            all_diags.extend(types.diagnostics.clone());
            let effects = check_effects(&resolved, &types);
            all_diags.extend(effects.diagnostics);

            print!("{}", types.dump_summary());
            if !all_diags.is_empty() {
                if json_mode {
                    eprintln!("{}", all_diags.render_all_json(&sources));
                } else {
                    eprint!("{}", all_diags.render_all_human(&sources));
                }
            }
            if all_diags.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        "ir" => not_yet_implemented("inspect ir", "Phase 3"),
        other => {
            eprintln!("error: unknown inspect mode '{}' (expected 'tokens', 'ast', 'types', or 'ir')", other);
            ExitCode::from(2)
        }
    }
}

fn probe_tool(bin: &str, arg: &str) -> String {
    match Command::new(bin).arg(arg).output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let line = stdout
                .lines()
                .next()
                .or_else(|| stderr.lines().next())
                .unwrap_or("(no version output)");
            if out.status.success() {
                format!("found ({})", line.trim())
            } else {
                format!("error exit ({})", line.trim())
            }
        }
        Err(_) => "missing".to_string(),
    }
}

fn scan_for_python_files(dir: &Path, found: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name == ".git" || name == "target" {
            continue;
        }
        if path.is_dir() {
            scan_for_python_files(&path, found);
        } else if let Some(ext) = path.extension() {
            if ext == "py" || ext == "pyw" || ext == "pyc" {
                found.push(path.display().to_string());
            }
        }
    }
}

fn cmd_doctor() -> ExitCode {
    println!("CXW Environment Doctor (v{CXW_VERSION})");
    println!("---------------------------------------");
    println!("host OS/arch       : {}-{}", env::consts::OS, env::consts::ARCH);
    println!("rustc              : {}", probe_tool("rustc", "--version"));
    println!("cargo              : {}", probe_tool("cargo", "--version"));
    println!("gcc                : {}", probe_tool("gcc", "--version"));
    println!("clang              : {}", probe_tool("clang", "--version"));
    println!("as (assembler)     : {}", probe_tool("as", "--version"));
    println!("ld (linker)        : {}", probe_tool("ld", "--version"));
    println!("llvm-config        : {}", probe_tool("llvm-config", "--version"));
    println!("mingw-w64 cross    : {}", probe_tool("x86_64-w64-mingw32-gcc", "--version"));
    println!("nvidia-smi (GPU)   : {}", probe_tool("nvidia-smi", "--version"));
    println!("git                : {}", probe_tool("git", "--version"));

    let cwd = env::current_dir().unwrap_or_else(|_| Path::new(".").to_path_buf());
    let mut py_files = Vec::new();
    scan_for_python_files(&cwd, &mut py_files);
    if py_files.is_empty() {
        println!("zero-Python policy : PASS (no .py/.pyw/.pyc files in {})", cwd.display());
        ExitCode::SUCCESS
    } else {
        println!("zero-Python policy : FAIL ({} forbidden file(s) found)", py_files.len());
        for f in &py_files {
            println!("  - {}", f);
        }
        ExitCode::from(1)
    }
}
