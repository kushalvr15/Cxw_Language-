//! CXW Phase 4 Native Linker & Artifact Builder.
//! Assembles CXW-generated x86-64 assembly and modular freestanding runtime objects
//! into `.s`, `.o`, `.a`, `.so`, or standalone static ELF64 executables (zero libc / zero Rust runtime).

use cxw_backend::{TargetSupport, TargetTriple};
use cxw_diagnostics::{Diagnostic, DiagnosticBag, SourceId, Span};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmitKind {
    Asm,
    Obj,
    StaticLib,
    Dylib,
    Exe,
    Wasm,
    Wat,
}

impl EmitKind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "asm" | "s" => EmitKind::Asm,
            "obj" | "o" => EmitKind::Obj,
            "staticlib" | "a" | "lib" => EmitKind::StaticLib,
            "dylib" | "so" | "dll" => EmitKind::Dylib,
            "exe" | "bin" => EmitKind::Exe,
            "wasm" => EmitKind::Wasm,
            "wat" => EmitKind::Wat,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildProfile {
    Debug,
    Release,
}

pub struct LinkConfig {
    pub target: TargetTriple,
    pub emit: EmitKind,
    pub profile: BuildProfile,
    pub output_path: PathBuf,
    pub work_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub assembly: String,
    pub has_main: bool,
}

pub struct LinkResult {
    pub artifact: PathBuf,
    pub diagnostics: DiagnosticBag,
}

const RUNTIME_SOURCES: &[&str] = &[
    "core_entry.s",
    "memory/arena.s",
    "allocator/heap.s",
    "filesystem/io.s",
    "foreign/lease.s",
];

fn err(code: &'static str, msg: impl Into<String>, help: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, Span::point(SourceId(0), 0), msg).with_suggestion(help)
}

/// Builds the requested native artifact from generated assembly + modular runtime.
pub fn link_artifact(cfg: &LinkConfig) -> LinkResult {
    let mut diags = DiagnosticBag::new();

    if let Err(e) = fs::create_dir_all(&cfg.work_dir) {
        diags.push(err(
            "E0803",
            format!("failed to create build work dir '{}': {}", cfg.work_dir.display(), e),
            "check filesystem permissions",
        ));
        return LinkResult { artifact: cfg.output_path.clone(), diagnostics: diags };
    }

    if let Some(parent) = cfg.output_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }

    let asm_path = if cfg.emit == EmitKind::Asm {
        cfg.output_path.clone()
    } else {
        cfg.work_dir.join("module.s")
    };

    if let Err(e) = fs::write(&asm_path, &cfg.assembly) {
        diags.push(err(
            "E0803",
            format!("failed to write assembly '{}': {}", asm_path.display(), e),
            "check disk space and output path",
        ));
        return LinkResult { artifact: cfg.output_path.clone(), diagnostics: diags };
    }

    if cfg.emit == EmitKind::Asm {
        return LinkResult { artifact: asm_path, diagnostics: diags };
    }

    // Cross-target linking guard.
    if cfg.target.support() != TargetSupport::NativeEmitter {
        diags.push(err(
            "E0802",
            format!(
                "linking '{}' binaries is not supported on this host environment",
                cfg.target.as_str()
            ),
            "use '--emit=asm' to inspect generated Win64 assembly or link on a matching Windows host",
        ));
        return LinkResult { artifact: cfg.output_path.clone(), diagnostics: diags };
    }

    // Step 1: assemble user module object.
    let obj_path = if cfg.emit == EmitKind::Obj {
        cfg.output_path.clone()
    } else {
        cfg.work_dir.join("module.o")
    };
    if let Err(d) = run_assembler(&asm_path, &obj_path, cfg.profile) {
        diags.push(d);
        return LinkResult { artifact: cfg.output_path.clone(), diagnostics: diags };
    }
    if cfg.emit == EmitKind::Obj {
        return LinkResult { artifact: obj_path, diagnostics: diags };
    }

    // Step 2: build modular runtime archive (`libcxw_rt.a`).
    let mut rt_objs = Vec::new();
    for (idx, rel) in RUNTIME_SOURCES.iter().enumerate() {
        let src = cfg.runtime_dir.join(rel);
        if !src.exists() {
            diags.push(err(
                "E0804",
                format!("missing CXW runtime source '{}'", src.display()),
                "run cxw from the CXW repository root or pass --runtime-dir=<path>",
            ));
            return LinkResult { artifact: cfg.output_path.clone(), diagnostics: diags };
        }
        let rt_obj = cfg.work_dir.join(format!("rt_{}.o", idx));
        if let Err(d) = run_assembler(&src, &rt_obj, cfg.profile) {
            diags.push(d);
            return LinkResult { artifact: cfg.output_path.clone(), diagnostics: diags };
        }
        rt_objs.push(rt_obj);
    }

    match cfg.emit {
        EmitKind::StaticLib => {
            if let Err(d) = run_archiver(&obj_path, &rt_objs, &cfg.output_path) {
                diags.push(d);
            }
        }
        EmitKind::Dylib => {
            let mut cmd = Command::new("ld");
            cmd.arg("-shared").arg("-o").arg(&cfg.output_path).arg(&obj_path);
            for o in &rt_objs {
                // Omit _start from shared libraries.
                if !o.ends_with("rt_0.o") {
                    cmd.arg(o);
                }
            }
            if let Err(d) = run_cmd(cmd, "ld") {
                diags.push(d);
            }
        }
        EmitKind::Exe => {
            if !cfg.has_main {
                diags.push(err(
                    "E0805",
                    "cannot link executable: no 'op main()' entry point found",
                    "define 'op main() -> i32' or compile as '--emit=obj' / '--emit=staticlib'",
                ));
                return LinkResult { artifact: cfg.output_path.clone(), diagnostics: diags };
            }
            let rt_archive = cfg.work_dir.join("libcxw_rt.a");
            if let Err(d) = run_archiver_only(&rt_objs, &rt_archive) {
                diags.push(d);
                return LinkResult { artifact: cfg.output_path.clone(), diagnostics: diags };
            }
            let mut cmd = Command::new("ld");
            cmd.arg("-static")
                .arg("-nostdlib")
                .arg("-z")
                .arg("noexecstack")
                .arg("-o")
                .arg(&cfg.output_path)
                .arg(&obj_path)
                .arg(&rt_archive);
            if cfg.profile == BuildProfile::Release {
                cmd.arg("-s"); // strip symbols in release builds
            }
            if let Err(d) = run_cmd(cmd, "ld") {
                diags.push(d);
            }
        }
        EmitKind::Asm | EmitKind::Obj | EmitKind::Wasm | EmitKind::Wat => unreachable!(),
    }

    LinkResult {
        artifact: cfg.output_path.clone(),
        diagnostics: diags,
    }
}

fn run_assembler(src: &Path, obj: &Path, profile: BuildProfile) -> Result<(), Diagnostic> {
    let mut cmd = Command::new("as");
    if profile == BuildProfile::Debug {
        cmd.arg("--gdwarf-5");
    }
    cmd.arg("-o").arg(obj).arg(src);
    run_cmd(cmd, "as")
}

fn run_archiver(user_obj: &Path, rt_objs: &[PathBuf], out: &Path) -> Result<(), Diagnostic> {
    let _ = fs::remove_file(out);
    let mut cmd = Command::new("ar");
    cmd.arg("rcs").arg(out).arg(user_obj);
    for o in rt_objs {
        if !o.ends_with("rt_0.o") {
            cmd.arg(o);
        }
    }
    run_cmd(cmd, "ar")
}

fn run_archiver_only(rt_objs: &[PathBuf], out: &Path) -> Result<(), Diagnostic> {
    let _ = fs::remove_file(out);
    let mut cmd = Command::new("ar");
    cmd.arg("rcs").arg(out);
    for o in rt_objs {
        cmd.arg(o);
    }
    run_cmd(cmd, "ar")
}

fn run_cmd(mut cmd: Command, tool: &str) -> Result<(), Diagnostic> {
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            Err(err(
                "E0806",
                format!("{} failed: {}", tool, stderr.trim()),
                format!("verify the generated assembly and host {} installation", tool),
            ))
        }
        Err(e) => Err(err(
            "E0806",
            format!("failed to invoke '{}': {}", tool, e),
            format!("ensure '{}' is installed and available on PATH", tool),
        )),
    }
}
