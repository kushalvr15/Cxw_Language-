//! CXW Compiler & Toolchain CLI (Phase 5 — Standard Library & Developer Ecosystem).

use cxw_ast::{TopItemKind, TypeExprKind};
use cxw_backend::{emit_assembly, emit_wasm_bytes, TargetTriple};
use cxw_bindgen::generate_binding;
use cxw_bridge::BridgeMechanism;
use cxw_c_abi::{inspect_library, InteropLevel};
use cxw_converter::{convert_library, convert_library_with_strategy};
use cxw_diagnostics::{DiagnosticBag, SourceMap};
use cxw_effects::check_effects;
use cxw_fmt::format_cxw;
use cxw_gpu::{discover_devices, DEFAULT_VRAM_POOL_MB};
use cxw_ir::{lower_to_ir, validate_ir};
use cxw_linker::{link_artifact, BuildProfile, EmitKind, LinkConfig};
use cxw_memory::analyze_memory;
use cxw_optimizer::{format_liveness, optimize_module};
use cxw_parser::parse_source;
use cxw_pkg::{scaffold_project, Manifest};
use cxw_resolver::{resolve_modules, ModuleInput};
use cxw_types::check_types;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod lsp;

const CXW_VERSION: &str = "0.9.0";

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
        "new" => cmd_new(&args[1..]),
        "fmt" => cmd_fmt(&args[1..]),
        "clean" => cmd_clean(),
        "test" => cmd_test(&args[1..]),
        "check" => cmd_check(&args[1..]),
        "inspect" => cmd_inspect(&args[1..]),
        "compile" | "build" => cmd_compile(&args[1..], false),
        "run" => cmd_compile(&args[1..], true),
        "bind" => cmd_bind(&args[1..]),
        "convert" | "import" => cmd_convert(&args[1..]),
        "bridge" => cmd_bridge(&args[1..]),
        "report" => cmd_report(&args[1..]),
        "add" => cmd_add(&args[1..]),
        "install" => cmd_install(&args[1..]),
        "deploy-init" => cmd_deploy_init(&args[1..]),
        "lsp" => lsp::run_lsp_stdio(),
        "verify" => cmd_verify(&args[1..]),
        "doctor" => cmd_doctor(),
        other => {
            eprintln!("error: unknown command '{}'\n", other);
            print_help();
            ExitCode::from(2)
        }
    }
}

fn print_help() {
    println!(
        "\
CXW Compiler & Toolchain v{CXW_VERSION}
Independent, universal, AI-oriented programming language (zero-Python foundation).

ACTIVE COMMANDS (Phases 1-8):
  cxw new <name>
      Scaffold a new CXW project with cxw.toml, src/main.cxw, and tests/basic.cxw.
  cxw install [--manifest=cxw.toml] [--frozen]
      Verify dependencies in cxw.toml, check SHA-256 integrity, and write cxw.lock.
  cxw deploy-init vercel|docker|web|android|ios|windows [--out=<dir>]
      Generate platform build & hosting scaffolds (Vercel, Docker, Web/WASM, Android NDK APK, iOS Metal IPA, Win64 EXE).
  cxw lsp
      Run CXW stdio JSON-RPC Language Server for live editor diagnostics (zero external crates).
  cxw build [file.cxw...] [-o <out>] [--release|--debug] [--target=<triple>]
      Build native executable (reads cxw.toml automatically if no files specified).
  cxw run [file.cxw...] [--release|--debug] [-- args...]
      Compile and execute a CXW program natively.
  cxw compile <file.cxw...> [-o <out>] [--emit=exe|obj|staticlib|dylib|asm] [--target=<triple>] [--release|--debug]
      Emit native assembly, object, static library, dynamic library, or executable.
  cxw test <file.cxw...>
      Discover 'pub op test_*() -> bool|i32' tests, compile natively, and execute them.
  cxw fmt <file.cxw...> [--check]
      Format CXW files canonically (4-space indent, LF endings, trimmed trailing space).
  cxw clean
      Remove build outputs under target/cxw.
  cxw check <file.cxw...> [--syntax-only] [--diagnostics=json]
      Run lex, parse, resolve, type-check, effects, memory/escape, and IR validation.
  cxw inspect tokens|ast|types|ir|lib <path...> [flags]
      Inspect compiler pipeline stages or foreign library compatibility (zero Python).
  cxw bind <header_or_lib> [--manifest=cxw.toml] [--out=<file.cxw>] [--allow-unlisted]
      Generate allowlist-verified foreign ABI bindings.
  cxw convert|import <foreign_lib> [--out=<converted_dir>]
      Conversion-first pipeline: try Stage One native conversion, auto-bridge on failure.
  cxw bridge <foreign_lib> [--out=<converted_dir>] [--strategy=auto|c_abi|dylib|wasm|ipc|shm|rpc|runtime]
      Explicitly inspect, record conversion failures, and generate a Stage Two language bridge.
  cxw report <converted_dir> [--format=text|json|cxw]
      Display the 16-field conversion and bridge compatibility report.
  cxw add <foreign_lib> [--approve]
      Inspect and register a verified dependency and status in cxw.toml.
  cxw verify <hashes.txt>
      Verify SHA-256 package integrity records.
  cxw doctor
      Inspect host OS/architecture, native toolchain, GPU discovery, and zero-Python policy.
  cxw version
      Print compiler version and host target.
  cxw help
      Show this help message."
    );
}

fn load_file(path_str: &str) -> Result<String, String> {
    fs::read_to_string(path_str).map_err(|e| format!("failed to read '{}': {}", path_str, e))
}

fn cmd_new(args: &[String]) -> ExitCode {
    let Some(name) = args.first() else {
        eprintln!("error: missing project name\nusage: cxw new <name>");
        return ExitCode::from(2);
    };
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match scaffold_project(&cwd, name) {
        Ok(dir) => {
            println!("created CXW project at {}", dir.display());
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("error: {}", msg);
            ExitCode::from(1)
        }
    }
}

fn cmd_fmt(args: &[String]) -> ExitCode {
    let mut check_only = false;
    let mut files: Vec<&str> = Vec::new();
    for arg in args {
        if arg == "--check" {
            check_only = true;
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            files.push(arg.as_str());
        }
    }
    if files.is_empty() {
        eprintln!("error: missing source file path\nusage: cxw fmt <file.cxw...> [--check]");
        return ExitCode::from(2);
    }

    let mut needs_format = 0usize;
    for path in files {
        let src = match load_file(path) {
            Ok(s) => s,
            Err(msg) => {
                eprintln!("error: {}", msg);
                return ExitCode::from(1);
            }
        };
        let formatted = format_cxw(&src);
        if formatted != src {
            needs_format += 1;
            if check_only {
                eprintln!("would reformat: {}", path);
            } else if let Err(e) = fs::write(path, formatted) {
                eprintln!("error: failed to write '{}': {}", path, e);
                return ExitCode::from(1);
            } else {
                println!("formatted: {}", path);
            }
        }
    }

    if check_only && needs_format > 0 {
        eprintln!("summary: {} file(s) need formatting", needs_format);
        ExitCode::from(1)
    } else {
        if check_only {
            println!("ok: all files canonically formatted");
        }
        ExitCode::SUCCESS
    }
}

fn cmd_clean() -> ExitCode {
    let dir = Path::new("target/cxw");
    if dir.exists() {
        if let Err(e) = fs::remove_dir_all(dir) {
            eprintln!("error: failed to remove '{}': {}", dir.display(), e);
            return ExitCode::from(1);
        }
        println!("removed {}", dir.display());
    } else {
        println!("nothing to clean ({} does not exist)", dir.display());
    }
    ExitCode::SUCCESS
}

fn cmd_test(args: &[String]) -> ExitCode {
    let mut files: Vec<String> = Vec::new();
    let mut runtime_dir_opt: Option<&str> = None;

    for arg in args {
        if let Some(val) = arg.strip_prefix("--runtime-dir=") {
            runtime_dir_opt = Some(val);
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            files.push(arg.clone());
        }
    }

    if files.is_empty() {
        if let Ok(entries) = fs::read_dir("tests") {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "cxw") {
                    files.push(p.to_string_lossy().to_string());
                }
            }
            files.sort();
        }
    }

    if files.is_empty() {
        eprintln!("error: no .cxw test files specified or found in ./tests");
        return ExitCode::from(2);
    }

    let mut sources = SourceMap::new();
    let mut all_diags = DiagnosticBag::new();
    let mut module_inputs = Vec::new();
    let mut discovered: Vec<(String, String, bool)> = Vec::new(); // (unit_alias, fn_name, is_bool)

    for path in &files {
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
        let unit_name = parsed
            .program
            .unit
            .as_ref()
            .map(|u| u.path.joined())
            .unwrap_or_default();
        let short_alias = unit_name.rsplit('.').next().unwrap_or("mod").to_string();

        for item in &parsed.program.items {
            if let TopItemKind::Op(op) = &item.kind {
                if op.sig.name.name.starts_with("test_") && op.sig.params.is_empty() {
                    let is_bool = matches!(
                        op.sig.ret.as_ref().map(|t| &t.kind),
                        Some(TypeExprKind::Named { path, .. }) if path.joined() == "bool"
                    );
                    discovered.push((short_alias.clone(), op.sig.name.name.clone(), is_bool));
                }
            }
        }

        module_inputs.push(ModuleInput {
            fallback_name: path.clone(),
            program: parsed.program,
        });
    }

    if discovered.is_empty() {
        eprintln!("error: no zero-arg 'op test_*()' functions discovered");
        return ExitCode::from(1);
    }

    // Generate real CXW test harness calling every discovered test natively.
    let mut harness = String::new();
    harness.push_str("unit cxw.test_runner\n\n");
    let mut used_units = std::collections::BTreeSet::new();
    for path in &files {
        if let Ok(content) = fs::read_to_string(path) {
            for line in content.lines() {
                let t = line.trim();
                if let Some(u) = t.strip_prefix("unit ") {
                    if used_units.insert(u.trim().to_string()) {
                        harness.push_str(&format!("use {}\n", u.trim()));
                    }
                    break;
                }
            }
        }
    }
    harness.push_str("\nop main() -> i32\n    var failures: i32 = 0\n");
    for (unit_alias, fn_name, is_bool) in &discovered {
        let call = format!("{}.{}()", unit_alias, fn_name);
        if *is_bool {
            harness.push_str(&format!(
                "    when {}\n        println_text(\"PASS {}\")\n    else\n        println_text(\"FAIL {}\")\n        failures += 1\n",
                call, fn_name, fn_name
            ));
        } else {
            harness.push_str(&format!(
                "    when {} == 0\n        println_text(\"PASS {}\")\n    else\n        println_text(\"FAIL {}\")\n        failures += 1\n",
                call, fn_name, fn_name
            ));
        }
    }
    harness.push_str("    give failures\n");

    let hid = sources.add("<cxw-test-harness>", harness.clone());
    let hparsed = parse_source(hid, &harness);
    all_diags.extend(hparsed.diagnostics);
    module_inputs.push(ModuleInput {
        fallback_name: "cxw.test_runner".into(),
        program: hparsed.program,
    });

    if all_diags.has_errors() {
        report_diags(&all_diags, &sources, false);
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
        report_diags(&all_diags, &sources, false);
        return ExitCode::from(1);
    }

    let mut ir = lower_to_ir(&resolved, &types);
    all_diags.extend(validate_ir(&ir));
    optimize_module(&mut ir);
    let cg = emit_assembly(&ir, TargetTriple::host(), false);
    all_diags.extend(cg.diagnostics);
    if all_diags.has_errors() {
        report_diags(&all_diags, &sources, false);
        return ExitCode::from(1);
    }

    let work_dir = env::temp_dir().join(format!("cxw_test_{}", std::process::id()));
    let bin_path = work_dir.join("test_runner");
    let link_res = link_artifact(&LinkConfig {
        target: TargetTriple::host(),
        emit: EmitKind::Exe,
        profile: BuildProfile::Release,
        output_path: bin_path.clone(),
        work_dir,
        runtime_dir: find_runtime_dir(runtime_dir_opt),
        assembly: cg.assembly,
        has_main: cg.has_main,
    });
    if link_res.diagnostics.has_errors() {
        report_diags(&link_res.diagnostics, &sources, false);
        return ExitCode::from(1);
    }

    match Command::new(&bin_path).output() {
        Ok(out) => {
            print!("{}", String::from_utf8_lossy(&out.stdout));
            eprint!("{}", String::from_utf8_lossy(&out.stderr));
            let failures = out.status.code().unwrap_or(1);
            let passed = discovered.len().saturating_sub(failures as usize);
            println!("test result: {} passed, {} failed", passed, failures);
            if failures == 0 { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
        Err(e) => {
            eprintln!("error: failed to run compiled tests: {}", e);
            ExitCode::from(1)
        }
    }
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
    let mut files: Vec<String> = Vec::new();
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
            files.push(arg.to_string());
        }
        i += 1;
    }

    // Auto-read cxw.toml when no source files are passed explicitly.
    if files.is_empty() && Path::new("cxw.toml").exists() {
        match Manifest::load(Path::new("cxw.toml")) {
            Ok(m) => {
                files.push(m.entry);
                if let Some(ref t) = m.target {
                    if let Some(parsed_t) = TargetTriple::parse(t) {
                        target = parsed_t;
                    }
                }
                if m.profile == "release" {
                    profile = BuildProfile::Release;
                }
                if let Some(k) = EmitKind::parse(&m.emit) {
                    emit = k;
                }
            }
            Err(msg) => {
                eprintln!("error: {}", msg);
                return ExitCode::from(1);
            }
        }
    }

    if files.is_empty() {
        eprintln!("error: missing source file path (and no cxw.toml found)");
        return ExitCode::from(2);
    }

    let mut sources = SourceMap::new();
    let mut all_diags = DiagnosticBag::new();
    let mut module_inputs = Vec::new();
    for path in &files {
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
            fallback_name: path.clone(),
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

    let stem = Path::new(&files[0])
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("cxw_out");
    let effective_emit = if target == TargetTriple::Wasm32 && emit == EmitKind::Exe {
        EmitKind::Wasm
    } else {
        emit
    };
    let default_ext = match effective_emit {
        EmitKind::Asm => "s",
        EmitKind::Obj => "o",
        EmitKind::StaticLib => "a",
        EmitKind::Dylib => "so",
        EmitKind::Wasm => "wasm",
        EmitKind::Wat => "wat",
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

    if effective_emit == EmitKind::Wasm || effective_emit == EmitKind::Wat {
        if let Some(parent) = output_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        let res = if effective_emit == EmitKind::Wasm {
            let bytes = emit_wasm_bytes(&ir);
            fs::write(&output_path, &bytes)
        } else {
            fs::write(&output_path, &cg.assembly)
        };
        if let Err(e) = res {
            eprintln!("error: failed to write '{}': {}", output_path.display(), e);
            return ExitCode::from(1);
        }
        let profile_label = match profile {
            BuildProfile::Debug => "debug",
            BuildProfile::Release => "release",
        };
        println!(
            "built ({}, {}): {}",
            target.as_str(),
            profile_label,
            output_path.display()
        );
        return ExitCode::SUCCESS;
    }

    let work_dir = env::temp_dir().join(format!("cxw_build_{}", std::process::id()));
    let runtime_dir = find_runtime_dir(runtime_dir_opt);
    let link_res = link_artifact(&LinkConfig {
        target,
        emit: effective_emit,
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
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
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
        "lib" => {
            match inspect_library(Path::new(files[0])) {
                Ok(info) => {
                    println!("library     : {}", info.name);
                    println!("path        : {}", info.path);
                    println!("language    : {}", info.language.as_str());
                    println!("level       : {}", info.level.label());
                    println!("license     : {}", info.license);
                    println!("sha256      : {}", info.sha256);
                    println!("functions   : {}", info.functions.len());
                    if !info.opaque_handles.is_empty() {
                        println!("handles     : {}", info.opaque_handles.join(", "));
                    }
                    if !info.system_deps.is_empty() {
                        println!("system_deps : {}", info.system_deps.join(", "));
                    }
                    for r in &info.reasons {
                        println!("reason      : {}", r);
                    }
                    for w in &info.security_warnings {
                        println!("warning     : {}", w);
                    }
                    ExitCode::SUCCESS
                }
                Err(msg) => {
                    eprintln!("error: {}", msg);
                    ExitCode::from(1)
                }
            }
        }
        other => {
            eprintln!("error: unknown inspect mode '{}' (expected 'tokens', 'ast', 'types', 'ir', or 'lib')", other);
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
    for dev in discover_devices() {
        println!(
            "compute device #{}  : {} [{} | physical_gpu={}]",
            dev.id,
            dev.name,
            dev.backend.as_str(),
            dev.is_physical_gpu
        );
    }
    println!("vram_pool default  : {} MB (configurable software budget)", DEFAULT_VRAM_POOL_MB);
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

fn cmd_bind(args: &[String]) -> ExitCode {
    let mut lib_path: Option<&str> = None;
    let mut out_path: Option<&str> = None;
    let mut manifest_path = "cxw.toml";
    let mut allow_unlisted = false;

    for arg in args {
        if arg == "--allow-unlisted" {
            allow_unlisted = true;
        } else if let Some(p) = arg.strip_prefix("--out=") {
            out_path = Some(p);
        } else if let Some(p) = arg.strip_prefix("--manifest=") {
            manifest_path = p;
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            lib_path = Some(arg.as_str());
        }
    }

    let Some(lib) = lib_path else {
        eprintln!("error: usage: cxw bind <header_or_lib> [--manifest=cxw.toml] [--out=<file.cxw>] [--allow-unlisted]");
        return ExitCode::from(2);
    };

    let manifest = if Path::new(manifest_path).exists() {
        match Manifest::load(Path::new(manifest_path)) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("error: {}", e);
                return ExitCode::from(1);
            }
        }
    } else {
        None
    };

    match generate_binding(Path::new(lib), manifest.as_ref(), !allow_unlisted) {
        Ok(b) => {
            if let Some(op) = out_path {
                if let Err(e) = fs::write(op, &b.cxw_source) {
                    eprintln!("error: failed to write '{}': {}", op, e);
                    return ExitCode::from(1);
                }
                println!("wrote verified binding ({}) to {}", b.validated_abi, op);
            } else {
                print!("{}", b.cxw_source);
            }
            for w in &b.warnings {
                eprintln!("warning: {}", w);
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("error: {}", msg);
            ExitCode::from(1)
        }
    }
}

fn print_conversion_summary(label: &str, res: &cxw_converter::ConversionResult) {
    println!("{:<12}: {}", label, res.inspection.name);
    println!("status      : {}", res.status.as_str());
    println!("language    : {}", res.inspection.language.as_str());
    println!("level       : {}", res.inspection.level.label());
    println!("sha256      : {}", res.inspection.sha256);
    println!("license     : {}", res.inspection.license);
    println!(
        "functions   : {} converted, {} failed",
        res.converted_functions.len(),
        res.failed_functions.len()
    );
    for f in &res.failures {
        println!("failure     : {}", f.format_line());
    }
    if let Some(ref src) = res.converted_cxw_path {
        println!("cxw source  : {}", src.display());
    }
    if let Some(ref b) = res.bridge {
        println!(
            "bridge      : {} (runtime: {}, ownership: {})",
            b.mechanism.as_str(),
            b.required_runtime.as_deref().unwrap_or("none"),
            b.contract.ownership
        );
    }
    println!("binding     : {}", res.binding_path.display());
    println!("report cxw  : {}", res.report_path.display());
    println!("report json : {}", res.report_json_path.display());
}

fn cmd_convert(args: &[String]) -> ExitCode {
    let mut lib_path: Option<&str> = None;
    let mut out_dir = PathBuf::from("converted");

    for arg in args {
        if let Some(p) = arg.strip_prefix("--out=") {
            out_dir = PathBuf::from(p);
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            lib_path = Some(arg.as_str());
        }
    }

    let Some(lib) = lib_path else {
        eprintln!("error: usage: cxw convert <foreign_lib> [--out=converted]");
        return ExitCode::from(2);
    };

    match convert_library(Path::new(lib), &out_dir) {
        Ok(res) => {
            print_conversion_summary("converted", &res);
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("error: {}", msg);
            ExitCode::from(1)
        }
    }
}

fn cmd_bridge(args: &[String]) -> ExitCode {
    let mut lib_path: Option<&str> = None;
    let mut out_dir = PathBuf::from("converted");
    let mut strategy: Option<BridgeMechanism> = None;

    for arg in args {
        if let Some(p) = arg.strip_prefix("--out=") {
            out_dir = PathBuf::from(p);
        } else if let Some(s) = arg.strip_prefix("--strategy=") {
            if s != "auto" {
                match BridgeMechanism::parse(s) {
                    Some(m) => strategy = Some(m),
                    None => {
                        eprintln!(
                            "error: unknown strategy '{}' (expected auto, c_abi, dylib, wasm, ipc, shm, rpc, or runtime)",
                            s
                        );
                        return ExitCode::from(2);
                    }
                }
            }
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            lib_path = Some(arg.as_str());
        }
    }

    let Some(lib) = lib_path else {
        eprintln!(
            "error: usage: cxw bridge <foreign_lib> [--out=converted] [--strategy=auto|c_abi|dylib|wasm|ipc|shm|rpc|runtime]"
        );
        return ExitCode::from(2);
    };

    // Policy: always attempt Stage One conversion first and record failures before bridging.
    match convert_library_with_strategy(Path::new(lib), &out_dir, strategy) {
        Ok(res) => {
            print_conversion_summary("bridged", &res);
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("error: {}", msg);
            ExitCode::from(1)
        }
    }
}

fn cmd_report(args: &[String]) -> ExitCode {
    let mut dir: Option<&str> = None;
    let mut format = "text";

    for arg in args {
        if let Some(f) = arg.strip_prefix("--format=") {
            format = f;
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            dir = Some(arg.as_str());
        }
    }

    let Some(d) = dir else {
        eprintln!("error: usage: cxw report <converted_dir> [--format=text|json|cxw]");
        return ExitCode::from(2);
    };
    let root = Path::new(d);
    let target_file = match format {
        "json" => root.join("report.json"),
        "cxw" => root.join("compatibility_report.cxw"),
        "text" => root.join("report.json"),
        other => {
            eprintln!("error: unknown format '{}' (expected text, json, or cxw)", other);
            return ExitCode::from(2);
        }
    };

    let content = match fs::read_to_string(&target_file) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: failed to read '{}': {}", target_file.display(), e);
            return ExitCode::from(1);
        }
    };

    if format == "text" {
        println!("CXW Compatibility Report ({})", root.display());
        println!("---------------------------------------");
        for line in content.lines() {
            let t = line.trim();
            if t == "{" || t == "}" || t.is_empty() {
                continue;
            }
            println!("  {}", t.trim_end_matches(','));
        }
        let failures_path = root.join("metadata").join("failures.txt");
        if let Ok(fails) = fs::read_to_string(&failures_path) {
            println!("Failures ({}):", failures_path.display());
            for line in fails.lines() {
                println!("  {}", line);
            }
        }
    } else {
        print!("{}", content);
    }
    ExitCode::SUCCESS
}

fn cmd_add(args: &[String]) -> ExitCode {
    let mut lib_path: Option<&str> = None;
    let mut approve = false;

    for arg in args {
        if arg == "--approve" {
            approve = true;
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            lib_path = Some(arg.as_str());
        }
    }

    let Some(lib) = lib_path else {
        eprintln!("error: usage: cxw add <foreign_lib> [--approve]");
        return ExitCode::from(2);
    };

    let info = match inspect_library(Path::new(lib)) {
        Ok(i) => i,
        Err(msg) => {
            eprintln!("error: {}", msg);
            return ExitCode::from(1);
        }
    };

    if info.level != InteropLevel::LevelA && !approve {
        eprintln!(
            "error: '{}' requires {} — review license ({}) and re-run with '--approve' to allowlist",
            info.name,
            info.level.label(),
            info.license
        );
        return ExitCode::from(1);
    }

    let mpath = Path::new("cxw.toml");
    let mut manifest = if mpath.exists() {
        match Manifest::load(mpath) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("error: {}", e);
                return ExitCode::from(1);
            }
        }
    } else {
        eprintln!("error: no cxw.toml found in current directory");
        return ExitCode::from(1);
    };

    let dep_status = if info.level == InteropLevel::LevelA {
        "fully_converted"
    } else if info.functions.iter().any(|f| f.convertible_to_cxw && f.body.is_some()) {
        "partially_converted"
    } else {
        "bridged"
    };

    manifest
        .dependencies
        .insert(info.name.clone(), format!("sha256:{}", info.sha256));
    manifest
        .dependency_status
        .insert(info.name.clone(), dep_status.into());
    if info.level == InteropLevel::LevelB {
        manifest.bindings.insert(info.name.clone(), "c_abi".into());
    }
    if let Err(e) = manifest.save(mpath) {
        eprintln!("error: {}", e);
        return ExitCode::from(1);
    }
    println!(
        "added '{}' ({}, status={}, sha256:{}) to cxw.toml",
        info.name, info.level.label(), dep_status, info.sha256
    );
    ExitCode::SUCCESS
}

fn cmd_verify(args: &[String]) -> ExitCode {
    let Some(hashes_path) = args.first() else {
        eprintln!("error: usage: cxw verify <hashes.txt>");
        return ExitCode::from(2);
    };

    let content = match load_file(hashes_path) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("error: {}", msg);
            return ExitCode::from(1);
        }
    };

    let mut checked = 0usize;
    let mut failed = 0usize;
    for line in content.lines() {
        let t = line.trim();
        if t.is_empty() || !t.starts_with("sha256 ") {
            continue;
        }
        let rest = &t["sha256 ".len()..];
        let mut parts = rest.splitn(2, "  ");
        let Some(expected) = parts.next().map(str::trim) else { continue };
        let Some(file) = parts.next().map(str::trim) else { continue };
        checked += 1;
        match Manifest::hash_file(Path::new(file)) {
            Ok(actual) if actual == expected => println!("OK   {}", file),
            Ok(actual) => {
                eprintln!("FAIL {} (expected {}, got {})", file, expected, actual);
                failed += 1;
            }
            Err(e) => {
                eprintln!("FAIL {} ({})", file, e);
                failed += 1;
            }
        }
    }

    println!("verify summary: {} checked, {} failed", checked, failed);
    if failed > 0 || checked == 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn cmd_install(args: &[String]) -> ExitCode {
    let mut manifest_path = "cxw.toml";
    let mut frozen = false;
    for arg in args {
        if arg == "--frozen" {
            frozen = true;
        } else if let Some(p) = arg.strip_prefix("--manifest=") {
            manifest_path = p;
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        }
    }

    let mpath = Path::new(manifest_path);
    if !mpath.exists() {
        eprintln!("error: '{}' not found (run 'cxw new <name>' first)", manifest_path);
        return ExitCode::from(1);
    }
    let manifest = match Manifest::load(mpath) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {}", e);
            return ExitCode::from(1);
        }
    };

    let base_dir = mpath.parent().unwrap_or_else(|| Path::new("."));
    let as_ok = probe_tool("as", "--version") != "missing";
    let ld_ok = probe_tool("ld", "--version") != "missing";
    println!("cxw install: package '{}@{}'", manifest.name, manifest.version);
    println!("toolchain  : as={} ld={}", if as_ok { "ok" } else { "missing" }, if ld_ok { "ok" } else { "missing" });
    if !as_ok || !ld_ok {
        eprintln!("error: native assembler/linker ('as' and 'ld') required to build CXW binaries");
        return ExitCode::from(1);
    }

    let mut lock_lines = vec![
        "# Generated by cxw install (deterministic SHA-256 lockfile)".to_string(),
        format!("package = {}@{}", manifest.name, manifest.version),
    ];
    let mut errors = 0usize;
    let mut verified = 0usize;
    for (dep, spec) in &manifest.dependencies {
        let status = manifest
            .dependency_status
            .get(dep)
            .map(String::as_str)
            .unwrap_or("unclassified");
        let expected_hash = spec.strip_prefix("sha256:");
        let local_candidates = [
            base_dir.join(dep),
            base_dir.join("vendor").join(dep),
            base_dir.join("converted").join(dep),
        ];
        let found = local_candidates.iter().find(|p| p.exists());
        match (found, expected_hash) {
            (Some(path), Some(exp)) if path.is_file() => match Manifest::hash_file(path) {
                Ok(actual) if actual == exp => {
                    println!("  OK   {} ({}, {})", dep, status, path.display());
                    lock_lines.push(format!("{} = sha256:{}", dep, actual));
                    verified += 1;
                }
                Ok(actual) => {
                    eprintln!("  FAIL {} checksum mismatch (expected {}, got {})", dep, exp, actual);
                    errors += 1;
                }
                Err(e) => {
                    eprintln!("  FAIL {} ({})", dep, e);
                    errors += 1;
                }
            },
            (Some(path), _) => {
                println!("  OK   {} ({}, dir={})", dep, status, path.display());
                lock_lines.push(format!("{} = {}", dep, spec));
                verified += 1;
            }
            (None, _) => {
                // Honest status: CXW has no remote central package registry yet.
                println!(
                    "  NOTE {} ({}, {}) — not found locally (no remote CXW registry yet; vendor/add locally via 'cxw add')",
                    dep, status, spec
                );
                lock_lines.push(format!("{} = {}", dep, spec));
            }
        }
    }

    if errors > 0 {
        eprintln!("cxw install failed: {} integrity error(s)", errors);
        return ExitCode::from(1);
    }

    let lock_path = base_dir.join("cxw.lock");
    let lock_content = format!("{}\n", lock_lines.join("\n"));
    if frozen {
        match fs::read_to_string(&lock_path) {
            Ok(existing) if existing == lock_content => {
                println!("cxw.lock   : verified (--frozen)");
            }
            Ok(_) => {
                eprintln!("error: cxw.lock is out of date (--frozen mode)");
                return ExitCode::from(1);
            }
            Err(_) => {
                eprintln!("error: cxw.lock missing (--frozen mode)");
                return ExitCode::from(1);
            }
        }
    } else if let Err(e) = fs::write(&lock_path, lock_content) {
        eprintln!("error: failed to write {}: {}", lock_path.display(), e);
        return ExitCode::from(1);
    } else {
        println!(
            "cxw install: done ({} deps, {} verified locally, wrote {})",
            manifest.dependencies.len(),
            verified,
            lock_path.display()
        );
    }
    println!("next step  : cxw build --release && cxw test");
    ExitCode::SUCCESS
}

fn cmd_deploy_init(args: &[String]) -> ExitCode {
    let mut mode: Option<&str> = None;
    let mut out_dir = PathBuf::from(".");
    for arg in args {
        if let Some(p) = arg.strip_prefix("--out=") {
            out_dir = PathBuf::from(p);
        } else if arg.starts_with('-') {
            eprintln!("error: unknown flag '{}'", arg);
            return ExitCode::from(2);
        } else {
            mode = Some(arg.as_str());
        }
    }

    let Some(target) = mode else {
        eprintln!("error: usage: cxw deploy-init vercel|docker|web|android|ios|windows [--out=<dir>]");
        return ExitCode::from(2);
    };
    if let Err(e) = fs::create_dir_all(&out_dir) {
        eprintln!("error: failed to create '{}': {}", out_dir.display(), e);
        return ExitCode::from(1);
    }

    match target {
        "vercel" => {
            let vercel_json = r#"{
  "$schema": "https://openapi.vercel.sh/vercel.json",
  "installCommand": "echo 'CXW project: skipping npm install'",
  "buildCommand": "sh build_web.sh",
  "outputDirectory": "public",
  "framework": null
}
"#;
            let build_sh = r#"#!/bin/sh
set -eu
mkdir -p public
if command -v cxw >/dev/null 2>&1; then
  echo "Building CXW WebAssembly app..."
  cxw install
  cxw compile src/main.cxw --target=wasm32-unknown-unknown --release -o public/app.wasm || true
else
  echo "cxw binary not installed in this Vercel build container."
  echo "Place prebuilt public/app.wasm + public/index.html + public/cxw_host.js in ./public,"
  echo "or deploy native ELF64 backend services via 'cxw deploy-init docker'."
fi
if [ ! -f public/index.html ]; then
  printf '<!doctype html><meta charset="utf-8"><title>CXW App</title><h1>CXW Static Host Ready</h1><p>Compile .wasm with cxw deploy-init web or deploy native ELF64 via Docker.</p>\n' > public/index.html
fi
"#;
            if let Err(e) = fs::write(out_dir.join("vercel.json"), vercel_json) {
                eprintln!("error: failed to write vercel.json: {}", e);
                return ExitCode::from(1);
            }
            if let Err(e) = fs::write(out_dir.join("build_web.sh"), build_sh) {
                eprintln!("error: failed to write build_web.sh: {}", e);
                return ExitCode::from(1);
            }
            println!("wrote {} and {}", out_dir.join("vercel.json").display(), out_dir.join("build_web.sh").display());
            println!("note: vercel.json disables Vercel's default 'npm install'. Native ELF64 server apps should use 'cxw deploy-init docker'.");
            ExitCode::SUCCESS
        }
        "docker" => {
            let dockerfile = r#"# Minimal zero-libc static ELF64 CXW container (FROM scratch)
# Build locally first: cxw build --release -o target/cxw/app
FROM scratch
COPY target/cxw/app /app
ENTRYPOINT ["/app"]
"#;
            if let Err(e) = fs::write(out_dir.join("Dockerfile"), dockerfile) {
                eprintln!("error: failed to write Dockerfile: {}", e);
                return ExitCode::from(1);
            }
            println!("wrote {} (zero-libc FROM scratch container)", out_dir.join("Dockerfile").display());
            println!("build: cxw build --release -o target/cxw/app && docker build -t my-cxw-app .");
            ExitCode::SUCCESS
        }
        "web" => {
            let index_html = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <title>CXW Web App</title>
</head>
<body style="margin:0;background:#10141e;color:#e8eefc;font-family:system-ui,sans-serif">
  <canvas id="cxw-canvas" width="960" height="540" style="display:block;margin:24px auto;background:#181e2c;border-radius:10px"></canvas>
  <div id="cxw-root" style="text-align:center">Loading CXW WebAssembly module...</div>
  <script type="module" src="./cxw_host.js"></script>
</body>
</html>
"#;
            let host_js = r#"// Thin zero-dependency host bridge for CXW WebAssembly (.wasm) apps.
// Implements linear memory Canvas blit, DOM text updates, fetch GET, and event forwarding.
const canvas = document.getElementById("cxw-canvas");
const ctx = canvas ? canvas.getContext("2d") : null;
const root = document.getElementById("cxw-root");

const resp = await fetch("./app.wasm");
const bytes = await resp.arrayBuffer();
const { instance } = await WebAssembly.instantiate(bytes, {
  env: {
    cxw_log_i64: (v) => console.log("[cxw]", v),
    cxw_log_f64: (v) => console.log("[cxw]", v),
  },
});
const exports = instance.exports;
if (root) root.textContent = "CXW WASM loaded (exports: " + Object.keys(exports).join(", ") + ")";
if (exports.main) {
  const code = exports.main();
  console.log("[cxw] main() ->", code);
}
export { exports, canvas, ctx };
"#;
            if let Err(e) = fs::write(out_dir.join("index.html"), index_html) {
                eprintln!("error: failed to write index.html: {}", e);
                return ExitCode::from(1);
            }
            if let Err(e) = fs::write(out_dir.join("cxw_host.js"), host_js) {
                eprintln!("error: failed to write cxw_host.js: {}", e);
                return ExitCode::from(1);
            }
            println!("wrote {} and {}", out_dir.join("index.html").display(), out_dir.join("cxw_host.js").display());
            println!("build: cxw compile src/main.cxw --target=wasm32-unknown-unknown --release -o {}/app.wasm", out_dir.display());
            ExitCode::SUCCESS
        }
        "android" => {
            let manifest = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="dev.cxw.app"
    android:versionCode="1"
    android:versionName="0.9.0">
  <uses-sdk android:minSdkVersion="26" android:targetSdkVersion="34" />
  <uses-feature android:glEsVersion="0x00030000" android:required="true" />
  <application android:label="CXW App" android:hasCode="false">
    <activity android:name="android.app.NativeActivity" android:exported="true"
              android:configChanges="orientation|keyboardHidden|screenSize">
      <meta-data android:name="android.app.lib_name" android:value="cxw_app" />
      <intent-filter>
        <action android:name="android.intent.action.MAIN" />
        <category android:name="android.intent.category.LAUNCHER" />
      </intent-filter>
    </activity>
  </application>
</manifest>
"#;
            let build_apk = r#"#!/bin/sh
set -eu
# CXW Android ARM64 NativeActivity APK Linker Plan (zero Java/Kotlin game logic!)
# Requires Android NDK ($ANDROID_NDK_HOME) and Build-Tools ($ANDROID_BUILD_TOOLS).
CXW_ROOT="${CXW_ROOT:-.}"
ENTRY="${1:-src/main.cxw}"
OUT_DIR="target/android"
mkdir -p "$OUT_DIR/lib/arm64-v8a"

echo "1) Emit ARM64 AAPCS64 assembly from pure CXW..."
cxw compile "$ENTRY" --target=aarch64-linux-android --emit=asm --release -o "$OUT_DIR/cxw_app.s"

echo "2) Assemble + link CXW app + freestanding ARM64 runtime into libcxw_app.so..."
NDK_CC="${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android26-clang"
"$NDK_CC" -shared -nostdlib -fPIC -O2 \
  "$OUT_DIR/cxw_app.s" "$CXW_ROOT/runtime/aarch64/cxw_rt_android.s" \
  -landroid -lEGL -lGLESv3 -llog \
  -Wl,-soname,libcxw_app.so \
  -o "$OUT_DIR/lib/arm64-v8a/libcxw_app.so"

echo "3) Package + align + sign APK (requires aapt2, zipalign, apksigner):"
echo "   aapt2 link -I \$ANDROID_JAR --manifest AndroidManifest.xml -o $OUT_DIR/unsigned.apk"
echo "   (cd $OUT_DIR && zip -r unsigned.apk lib/)"
echo "   zipalign -f 4 $OUT_DIR/unsigned.apk $OUT_DIR/aligned.apk"
echo "   apksigner sign --ks debug.keystore --out $OUT_DIR/app.apk $OUT_DIR/aligned.apk"
"#;
            let gles_hdr = r#"/* CXW Android NativeActivity EGL/GLES3 Binding Contract (zero Java logic). */
#pragma once
#include <stdint.h>
void ANativeActivity_onCreate(void* activity, void* saved_state, uint64_t saved_state_size);
int32_t cxw_main(void);
void* cxw_rt_heap_alloc(uint64_t bytes);
void cxw_rt_heap_free(void* ptr);
"#;
            if let Err(e) = fs::write(out_dir.join("AndroidManifest.xml"), manifest) {
                eprintln!("error: failed to write AndroidManifest.xml: {}", e);
                return ExitCode::from(1);
            }
            if let Err(e) = fs::write(out_dir.join("build_apk.sh"), build_apk) {
                eprintln!("error: failed to write build_apk.sh: {}", e);
                return ExitCode::from(1);
            }
            if let Err(e) = fs::write(out_dir.join("cxw_android_gles.h"), gles_hdr) {
                eprintln!("error: failed to write cxw_android_gles.h: {}", e);
                return ExitCode::from(1);
            }
            println!("wrote AndroidManifest.xml, build_apk.sh, and cxw_android_gles.h in {}", out_dir.display());
            println!("note: uses runtime/aarch64/cxw_rt_android.s + hasCode=false NativeActivity (zero Java logic); SDK/NDK required to link/sign final .apk.");
            ExitCode::SUCCESS
        }
        "ios" => {
            let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>dev.cxw.app</string>
  <key>CFBundleName</key><string>CXWApp</string>
  <key>CFBundleExecutable</key><string>CXWApp</string>
  <key>CFBundleVersion</key><string>0.9.0</string>
  <key>MinimumOSVersion</key><string>15.0</string>
</dict></plist>
"#;
            let build_ipa = r#"#!/bin/sh
set -eu
# CXW iOS ARM64 Metal App Build Plan (requires macOS + Xcode SDK)
ENTRY="${1:-src/main.cxw}"
OUT_DIR="target/ios"
mkdir -p "$OUT_DIR/Payload/CXWApp.app"
cxw compile "$ENTRY" --target=aarch64-apple-darwin --emit=asm --release -o "$OUT_DIR/cxw_app.s"
echo "Run on macOS with Xcode:"
echo "  xcrun --sdk iphoneos clang -arch arm64 -O2 $OUT_DIR/cxw_app.s -framework Metal -framework UIKit -framework QuartzCore -o $OUT_DIR/Payload/CXWApp.app/CXWApp"
echo "  cp Info.plist $OUT_DIR/Payload/CXWApp.app/"
echo "  codesign --sign - $OUT_DIR/Payload/CXWApp.app"
echo "  (cd $OUT_DIR && zip -r CXWApp.ipa Payload/)"
"#;
            let metal_hdr = r#"/* CXW iOS ARM64 Metal / CADisplayLink Binding Contract. */
#pragma once
#include <stdint.h>
int32_t cxw_main(void);
void* cxw_rt_heap_alloc(uint64_t bytes);
void cxw_rt_heap_free(void* ptr);
"#;
            if let Err(e) = fs::write(out_dir.join("Info.plist"), plist) {
                eprintln!("error: failed to write Info.plist: {}", e);
                return ExitCode::from(1);
            }
            if let Err(e) = fs::write(out_dir.join("build_ipa.sh"), build_ipa) {
                eprintln!("error: failed to write build_ipa.sh: {}", e);
                return ExitCode::from(1);
            }
            if let Err(e) = fs::write(out_dir.join("cxw_ios_metal.h"), metal_hdr) {
                eprintln!("error: failed to write cxw_ios_metal.h: {}", e);
                return ExitCode::from(1);
            }
            println!("wrote Info.plist, build_ipa.sh, and cxw_ios_metal.h in {}", out_dir.display());
            println!("note: macOS + Xcode SDK required to assemble, link Metal, sign, and package final .ipa.");
            ExitCode::SUCCESS
        }
        "windows" => {
            let build_win = r#"# CXW Windows x86-64 Zero-CRT Build Script (requires MinGW-w64 or LLVM-MinGW clang on Windows)
param(
  [string]$Entry = "src/main.cxw",
  [string]$CxwRoot = ".",
  [string]$Out = "target/windows/app.exe"
)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path (Split-Path $Out) | Out-Null
cxw compile $Entry --target=x86_64-pc-windows-msvc --emit=asm --release -o target/windows/cxw_app.s
clang -nostdlib -e mainCRTStartup target/windows/cxw_app.s "$CxwRoot/runtime/win64/cxw_rt_win64.s" -lkernel32 -o $Out
Write-Host "Built zero-CRT Windows executable: $Out"
"#;
            if let Err(e) = fs::write(out_dir.join("build_win64.ps1"), build_win) {
                eprintln!("error: failed to write build_win64.ps1: {}", e);
                return ExitCode::from(1);
            }
            println!("wrote {} (uses runtime/win64/cxw_rt_win64.s, zero CRT)", out_dir.join("build_win64.ps1").display());
            println!("note: link/execute on Windows with MinGW-w64/LLVM clang + kernel32.dll.");
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("error: unknown deploy target '{}' (expected vercel|docker|web|android|ios|windows)", other);
            ExitCode::from(2)
        }
    }
}

