//! CXW Compiler & Toolchain CLI (Phase 4 — Native Backend & Runtime).

use cxw_backend::{emit_assembly, TargetTriple};
use cxw_diagnostics::{DiagnosticBag, SourceMap};
use cxw_effects::check_effects;
use cxw_ir::{lower_to_ir, validate_ir};
use cxw_linker::{link_artifact, BuildProfile, EmitKind, LinkConfig};
use cxw_memory::analyze_memory;
use cxw_optimizer::{format_liveness, optimize_module};
use cxw_parser::parse_source;
use cxw_resolver::{resolve_modules, ModuleInput};
use cxw_types::check_types;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const CXW_VERSION: &str = "0.4.0-phase4";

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
        "compile" => cmd_compile(&args[1..], false),
        "build" => cmd_compile(&args[1..], false),
        "run" => cmd_compile(&args[1..], true),
        "doctor" => cmd_doctor(),
        "new" | "test" | "fmt" | "clean" => not_yet_implemented(&args[0], "Phase 5"),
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
        "error: 'cxw {}' is not yet implemented (scheduled for {}).\nRun 'cxw help' to see commands active in Phase 4.",
        cmd, phase
    );
    ExitCode::from(2)
}

fn print_help() {
    println!(
        "\
CXW Compiler & Toolchain v{CXW_VERSION}
Independent, universal, AI-oriented programming language (zero-Python foundation).

ACTIVE COMMANDS (Phases 1-4):
  cxw build <file.cxw...> [-o <out>] [--release|--debug] [--target=<triple>]
      Compile and link a standalone native executable (zero libc / zero Rust runtime).
  cxw run <file.cxw...> [--release|--debug] [-- args...]
      Compile and immediately execute a CXW program natively.
  cxw compile <file.cxw...> [-o <out>] [--emit=exe|obj|staticlib|dylib|asm] [--target=<triple>] [--release|--debug]
      Emit native assembly, object file, static library, dynamic library, or executable.
  cxw check <file.cxw...> [--syntax-only] [--diagnostics=json]
      Run lex, parse, resolve, type-check, effects, memory/escape, and IR validation.
  cxw inspect tokens|ast|types|ir <file.cxw...> [--opt] [--liveness] [--emit-ir=<path>]
      Inspect compiler pipeline stages.
  cxw doctor
      Inspect host OS/architecture, native toolchain, and zero-Python policy.
  cxw version
      Print compiler version and host target.
  cxw help
      Show this help message.

PLANNED COMMANDS (not yet implemented):
  Phase 5: new, test, fmt, clean
  Phase 6: bind, add, import, convert, verify"
    );
}

fn load_file(path_str: &str) -> Result<String, String> {
    fs::read_to_string(path_str).map_err(|e| format!("failed to read '{}': {}", path_str, e))
}

fn find_runtime_dir(explicit: Option<&str>) -> PathBuf {
    if let Some(dir) = explicit {
        return PathBuf::from(dir);
    }
    let cwd_rt = PathBuf::from("runtime");
    if cwd_rt.join("core_entry.s").exists() {
        return cwd_rt;
    }
    if let Ok(exe) = env::current_exe() {
        // target/debug/cxw -> ../../runtime
        if let Some(root) = exe.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
            let candidate = root.join("runtime");
            if candidate.join("core_entry.s").exists() {
                return candidate;
            }
        }
    }
    cwd_rt
}

fn cmd_compile(args: &[String], execute: bool) -> ExitCode {
    let mut files: Vec<&str> = Vec::new();
    let mut prog_args: Vec<&str> = Vec::new();
    let mut out_path: Option<PathBuf> = None;
    let mut emit = EmitKind::Exe;
    let mut profile = BuildProfile::Debug;
    let mut target = TargetTriple::host();
    let mut runtime_dir_opt: Option<&str> = None;
    let mut json_mode = false;
    let mut after_sep = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if after_sep {
            prog_args.push(arg);
            i += 1;
            continue;
        }
        if arg == "--" {
            after_sep = true;
        } else if arg == "--release" {
            profile = BuildProfile::Release;
        } else if arg == "--debug" || arg == "-g" {
            profile = BuildProfile::Debug;
        } else if arg == "--diagnostics=json" || arg == "--json" {
            json_mode = true;
        } else if arg == "-o" {
            if i + 1 >= args.len() {
                eprintln!("error: '-o' requires an output file path");
                return ExitCode::from(2);
            }
            out_path = Some(PathBuf::from(&args[i + 1]));
            i += 1;
        } else if let Some(val) = arg.strip_prefix("--emit=") {
            match EmitKind::parse(val) {
                Some(k) => emit = k,
                None => {
                    eprintln!("error: unknown emit kind '{}' (expected exe, obj, staticlib, dylib, or asm)", val);
                    return ExitCode::from(2);
                }
            }
        } else if let Some(val) = arg.strip_prefix("--target=") {
            match TargetTriple::parse(val) {
                Some(t) => target = t,
                None => {
                    eprintln!("error: unknown target triple '{}'", val);
                    return ExitCode::from(2);
                }
            }
        } else if let Some(val) = arg.strip_prefix("--runtime-dir=") {
            runtime_dir_opt = Some(val);
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            files.push(arg);
        }
        i += 1;
    }

    if files.is_empty() {
        eprintln!("error: missing source file path");
        return ExitCode::from(2);
    }

    let mut sources = SourceMap::new();
    let mut all_diags = DiagnosticBag::new();
    let mut module_inputs = Vec::new();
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
        module_inputs.push(ModuleInput {
            fallback_name: path.to_string(),
            program: parsed.program,
        });
    }

    if all_diags.has_errors() {
        report_diags(&all_diags, &sources, json_mode);
        return ExitCode::from(1);
    }

    let resolved = resolve_modules(module_inputs);
    all_diags.extend(resolved.diagnostics.clone());
    let types = check_types(&resolved);
    all_diags.extend(types.diagnostics.clone());
    let effects = check_effects(&resolved, &types);
    all_diags.extend(effects.diagnostics);
    let memory = analyze_memory(&resolved, &types);
    all_diags.extend(memory.diagnostics);

    if all_diags.has_errors() {
        report_diags(&all_diags, &sources, json_mode);
        return ExitCode::from(1);
    }

    let mut ir = lower_to_ir(&resolved, &types);
    all_diags.extend(validate_ir(&ir));
    if all_diags.has_errors() {
        report_diags(&all_diags, &sources, json_mode);
        return ExitCode::from(1);
    }

    if profile == BuildProfile::Release {
        optimize_module(&mut ir);
        all_diags.extend(validate_ir(&ir));
    }

    let cg = emit_assembly(&ir, target, profile == BuildProfile::Debug);
    all_diags.extend(cg.diagnostics);
    if all_diags.has_errors() {
        report_diags(&all_diags, &sources, json_mode);
        return ExitCode::from(1);
    }

    let stem = Path::new(files[0])
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("cxw_out");
    let default_ext = match emit {
        EmitKind::Asm => "s",
        EmitKind::Obj => "o",
        EmitKind::StaticLib => "a",
        EmitKind::Dylib => "so",
        EmitKind::Exe => "",
    };
    let output_path = out_path.unwrap_or_else(|| {
        let dir = if execute {
            env::temp_dir().join("cxw_run")
        } else {
            PathBuf::from("target/cxw")
        };
        let fname = if default_ext.is_empty() {
            stem.to_string()
        } else {
            format!("{}.{}", stem, default_ext)
        };
        dir.join(fname)
    });

    let work_dir = env::temp_dir().join(format!("cxw_build_{}", std::process::id()));
    let runtime_dir = find_runtime_dir(runtime_dir_opt);
    let link_res = link_artifact(&LinkConfig {
        target,
        emit,
        profile,
        output_path: output_path.clone(),
        work_dir,
        runtime_dir,
        assembly: cg.assembly,
        has_main: cg.has_main,
    });
    all_diags.extend(link_res.diagnostics);
    if all_diags.has_errors() {
        report_diags(&all_diags, &sources, json_mode);
        return ExitCode::from(1);
    }

    if !execute {
        let profile_label = match profile {
            BuildProfile::Debug => "debug",
            BuildProfile::Release => "release",
        };
        println!(
            "built ({}, {}): {}",
            target.as_str(),
            profile_label,
            link_res.artifact.display()
        );
        return ExitCode::SUCCESS;
    }

    match Command::new(&link_res.artifact).args(&prog_args).status() {
        Ok(status) => {
            let code = status.code().unwrap_or(1) as u8;
            ExitCode::from(code)
        }
        Err(e) => {
            eprintln!("error: failed to execute '{}': {}", link_res.artifact.display(), e);
            ExitCode::from(1)
        }
    }
}

fn report_diags(diags: &DiagnosticBag, sources: &SourceMap, json_mode: bool) {
    if json_mode {
        eprintln!("{}", diags.render_all_json(sources));
    } else {
        eprint!("{}", diags.render_all_human(sources));
        eprintln!(
            "summary: {} error(s), {} warning(s)",
            diags.error_count(),
            diags.warning_count()
        );
    }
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
    let mut ir_fn_count = 0usize;
    let mut arena_count = 0u32;
    let mut lease_count = 0u32;

    if !syntax_only && !all_diags.has_errors() {
        let resolved = resolve_modules(module_inputs);
        all_diags.extend(resolved.diagnostics.clone());
        let types = check_types(&resolved);
        spec_count = types.specializations.len();
        all_diags.extend(types.diagnostics.clone());
        let effects = check_effects(&resolved, &types);
        all_diags.extend(effects.diagnostics);
        let memory = analyze_memory(&resolved, &types);
        arena_count = memory.arena_count;
        lease_count = memory.lease_count;
        all_diags.extend(memory.diagnostics);
        if !all_diags.has_errors() {
            let ir = lower_to_ir(&resolved, &types);
            ir_fn_count = ir.functions.len();
            all_diags.extend(validate_ir(&ir));
        }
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
            "ok: {} file(s), {} token(s), {} item(s), {} specialization(s), {} arena(s), {} lease(s), {} IR fn(s)",
            files.len(),
            total_tokens,
            total_items,
            spec_count,
            arena_count,
            lease_count,
            ir_fn_count
        );
    }

    if all_diags.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn cmd_inspect(args: &[String]) -> ExitCode {
    if args.len() < 2 {
        eprintln!("error: usage: cxw inspect <tokens|ast|types|ir> <file.cxw...> [flags]");
        return ExitCode::from(2);
    }

    let mode = args[0].as_str();
    let mut files: Vec<&str> = Vec::new();
    let mut json_mode = false;
    let mut opt_mode = false;
    let mut liveness_mode = false;
    let mut emit_ir_path: Option<String> = None;

    for arg in &args[1..] {
        if arg == "--diagnostics=json" || arg == "--json" {
            json_mode = true;
        } else if arg == "--opt" {
            opt_mode = true;
        } else if arg == "--liveness" {
            liveness_mode = true;
        } else if let Some(p) = arg.strip_prefix("--emit-ir=") {
            emit_ir_path = Some(p.to_string());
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
                Err(msg) => { eprintln!("error: {}", msg); return ExitCode::from(1); }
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
            if !out.diagnostics.is_empty() { report_diags(&out.diagnostics, &sources, json_mode); }
            if out.diagnostics.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        "ast" => {
            let path = files[0];
            let content = match load_file(path) {
                Ok(c) => c,
                Err(msg) => { eprintln!("error: {}", msg); return ExitCode::from(1); }
            };
            let mut sources = SourceMap::new();
            let src_id = sources.add(path, content);
            let src_text = sources.get(src_id).content.clone();
            let out = parse_source(src_id, &src_text);
            print!("{}", out.program.dump());
            if !out.diagnostics.is_empty() { report_diags(&out.diagnostics, &sources, json_mode); }
            if out.diagnostics.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        "types" | "ir" => {
            let mut sources = SourceMap::new();
            let mut all_diags = DiagnosticBag::new();
            let mut inputs = Vec::new();
            for &path in &files {
                let content = match load_file(path) {
                    Ok(c) => c,
                    Err(msg) => { eprintln!("error: {}", msg); return ExitCode::from(1); }
                };
                let src_id = sources.add(path, content);
                let src_text = sources.get(src_id).content.clone();
                let parsed = parse_source(src_id, &src_text);
                all_diags.extend(parsed.diagnostics);
                inputs.push(ModuleInput { fallback_name: path.to_string(), program: parsed.program });
            }
            let resolved = resolve_modules(inputs);
            all_diags.extend(resolved.diagnostics.clone());
            let types = check_types(&resolved);
            all_diags.extend(types.diagnostics.clone());
            let effects = check_effects(&resolved, &types);
            all_diags.extend(effects.diagnostics);

            if mode == "types" {
                print!("{}", types.dump_summary());
            } else {
                let memory = analyze_memory(&resolved, &types);
                all_diags.extend(memory.diagnostics);
                let mut ir = lower_to_ir(&resolved, &types);
                all_diags.extend(validate_ir(&ir));
                if opt_mode && !all_diags.has_errors() {
                    let stats = optimize_module(&mut ir);
                    all_diags.extend(validate_ir(&ir));
                    eprintln!(
                        "opt: folded={} cse={} cfg={} rm_blocks={} dce={} inlined={}",
                        stats.constants_folded, stats.cse_eliminated, stats.cfg_simplified,
                        stats.blocks_removed, stats.dead_removed, stats.calls_inlined
                    );
                }
                let text = ir.emit_text();
                if let Some(out_path) = emit_ir_path {
                    if let Err(e) = fs::write(&out_path, &text) {
                        eprintln!("error: failed to write '{}': {}", out_path, e);
                        return ExitCode::from(1);
                    }
                    eprintln!("wrote deterministic IR to {}", out_path);
                } else {
                    print!("{}", text);
                }
                if liveness_mode { print!("{}", format_liveness(&ir)); }
            }
            if !all_diags.is_empty() { report_diags(&all_diags, &sources, json_mode); }
            if all_diags.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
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
            let line = stdout.lines().next().or_else(|| stderr.lines().next()).unwrap_or("(no version output)");
            if out.status.success() { format!("found ({})", line.trim()) } else { format!("error exit ({})", line.trim()) }
        }
        Err(_) => "missing".to_string(),
    }
}

fn scan_for_python_files(dir: &Path, found: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name == ".git" || name == "target" { continue; }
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
    println!("ar (archiver)      : {}", probe_tool("ar", "--version"));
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
        for f in &py_files { println!("  - {}", f); }
        ExitCode::from(1)
    }
}
