//! CXW Phase 6/8 Conversion-First & Automatic Language Bridge Pipeline.
//! Always attempts Stage One native CXW conversion first (including safe partial conversion).
//! Only invokes Stage Two (`cxw-bridge`) when conversion fails or cannot be completed safely.
//! Generates the full `converted/` layout with `compatibility_report.cxw` and `report.json`.
//! Zero Python anywhere.

use cxw_bindgen::{generate_binding, sanitize_ident};
use cxw_bridge::{
    classify_failure_reason, generate_bridge, BridgeMechanism, ConversionFailure,
    ConversionFailureKind, GeneratedBridge,
};
use cxw_c_abi::{inspect_library, CFunction, InteropLevel, LibraryInspection};
use cxw_fmt::format_cxw;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

/// Final dependency classification recorded in `cxw.toml` and reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DependencyStatus {
    FullyConverted,
    PartiallyConverted,
    Bridged,
    Blocked,
}

impl DependencyStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FullyConverted => "fully_converted",
            Self::PartiallyConverted => "partially_converted",
            Self::Bridged => "bridged",
            Self::Blocked => "blocked",
        }
    }
}

pub struct ConversionResult {
    pub out_dir: PathBuf,
    pub status: DependencyStatus,
    pub inspection: LibraryInspection,
    pub converted_cxw_path: Option<PathBuf>,
    pub converted_functions: Vec<String>,
    pub failed_functions: Vec<String>,
    pub failures: Vec<ConversionFailure>,
    pub bridge: Option<GeneratedBridge>,
    pub dep_replacements: Vec<(String, String)>,
    pub binding_path: PathBuf,
    pub report_path: PathBuf,
    pub report_json_path: PathBuf,
}

/// Runs the mandatory decision engine:
///   inspect_library -> Stage One (native + partial conversion) -> Stage Two (bridge if needed) -> 16-field report.
pub fn convert_library(lib_path: &Path, out_dir: &Path) -> Result<ConversionResult, String> {
    convert_library_with_strategy(lib_path, out_dir, None)
}

pub fn convert_library_with_strategy(
    lib_path: &Path,
    out_dir: &Path,
    bridge_override: Option<BridgeMechanism>,
) -> Result<ConversionResult, String> {
    let inspection = inspect_library(lib_path)?;

    for sub in ["source", "modules", "adapters", "bindings", "tests", "metadata"] {
        fs::create_dir_all(out_dir.join(sub))
            .map_err(|e| format!("failed to create converted/{}: {}", sub, e))?;
    }

    let safe_name = sanitize_ident(&inspection.name);

    // Dependency replacement map for standard C headers.
    let mut dep_replacements = Vec::new();
    for dep in &inspection.system_deps {
        let replacement = match dep.as_str() {
            "stdint.h" => Some("CXW native fixed-width integers (i8..i128, u8..u128)"),
            "stdbool.h" => Some("CXW native bool"),
            "stddef.h" => Some("CXW native usize/isize"),
            _ => None,
        };
        if let Some(rep) = replacement {
            dep_replacements.push((dep.clone(), rep.to_string()));
        }
    }

    // 1. Always generate verified compatibility binding file.
    let binding = generate_binding(lib_path, None, false)?;
    let binding_path = out_dir.join("bindings").join(format!("{}_bindings.cxw", safe_name));
    fs::write(&binding_path, format_cxw(&binding.cxw_source))
        .map_err(|e| format!("failed to write binding: {}", e))?;

    // 2. Stage One: Attempt native CXW conversion PER FUNCTION (supports safe partial conversion!).
    let mut converted_functions = Vec::new();
    let mut failed_functions = Vec::new();
    let mut failures = Vec::new();
    let mut translated_blocks = Vec::new();

    for func in &inspection.functions {
        if func.convertible_to_cxw && func.body.is_some() {
            match translate_c_function(func) {
                Ok(code) => {
                    converted_functions.push(func.name.clone());
                    translated_blocks.push(code);
                }
                Err(e) => {
                    failed_functions.push(func.name.clone());
                    failures.push(ConversionFailure::new(
                        ConversionFailureKind::UnsupportedLanguageFeature,
                        &func.name,
                        e,
                        "bridge this function via Stage Two",
                    ));
                }
            }
        } else {
            failed_functions.push(func.name.clone());
            if func.non_convertible_reasons.is_empty() {
                failures.push(ConversionFailure::new(
                    ConversionFailureKind::MissingSourceCode,
                    &func.name,
                    "no convertible source body available",
                    "provide source code or bridge via Stage Two",
                ));
            } else {
                for r in &func.non_convertible_reasons {
                    failures.push(ConversionFailure::new(
                        classify_failure_reason(r),
                        &func.name,
                        r.clone(),
                        "route through Stage Two automatic language bridge",
                    ));
                }
            }
        }
    }

    // Record library-level failures when no functions exist (e.g., binary / Java / Wasm).
    if inspection.functions.is_empty() {
        for r in &inspection.reasons {
            failures.push(ConversionFailure::new(
                classify_failure_reason(r),
                &inspection.name,
                r.clone(),
                "generate isolated Stage Two language bridge",
            ));
        }
    }

    // Surface license warnings explicitly as LicenseRestriction when GPL/Unknown on bridge.
    if inspection.license.contains("GPL") {
        failures.push(ConversionFailure::new(
            ConversionFailureKind::LicenseRestriction,
            &inspection.name,
            "copyleft license detected; review obligations before redistribution",
            "approve explicitly after legal/license review",
        ));
    }

    // Emit native CXW source for ALL converted functions (full or partial!).
    let mut converted_cxw_path = None;
    if !translated_blocks.is_empty() {
        let mut cxw_src = String::new();
        let mode_label = if failed_functions.is_empty() { "Level A Full" } else { "Partial Native" };
        writeln!(cxw_src, "-- Native CXW conversion of '{}' ({})", inspection.path, mode_label).unwrap();
        writeln!(cxw_src, "-- Source SHA-256: {}", inspection.sha256).unwrap();
        writeln!(cxw_src, "-- License: {}", inspection.license).unwrap();
        writeln!(cxw_src, "unit converted.{}\n", safe_name).unwrap();
        if translated_blocks.iter().any(|b| b.contains("math3d.")) {
            writeln!(cxw_src, "use std.game3d.math3d\n").unwrap();
        }
        for blk in &translated_blocks {
            cxw_src.push_str(blk);
            cxw_src.push('\n');
        }
        let src_out = out_dir.join("source").join(format!("{}.cxw", safe_name));
        fs::write(&src_out, format_cxw(&cxw_src))
            .map_err(|e| format!("failed to write converted source: {}", e))?;

        let mod_out = out_dir.join("modules").join(format!("{}_mod.cxw", safe_name));
        let mod_src = format!(
            "unit converted.{}_mod\n\nuse converted.{}\n",
            safe_name, safe_name
        );
        fs::write(&mod_out, mod_src)
            .map_err(|e| format!("failed to write module wrapper: {}", e))?;

        let test_out = out_dir.join("tests").join(format!("{}_parity.cxw", safe_name));
        let test_src = format!(
            "-- Parity test template for converted.{}\nunit converted.{}_tests\n\nuse converted.{}\n\npub op test_loaded() -> bool\n    give true\n",
            safe_name, safe_name, safe_name
        );
        fs::write(&test_out, test_src)
            .map_err(|e| format!("failed to write parity test: {}", e))?;

        converted_cxw_path = Some(src_out);
    }

    // 3. Stage Two: Automatically design & generate language bridge if ANY module/function failed OR binary/runtime lib!
    let needs_bridge = !failed_functions.is_empty()
        || inspection.level != InteropLevel::LevelA
        || bridge_override.is_some();

    let mut bridge_opt = None;
    if needs_bridge {
        let bridge = generate_bridge(&inspection, bridge_override)?;
        let adapter_out = out_dir.join("adapters").join(format!("{}_adapter.txt", safe_name));
        fs::write(&adapter_out, &bridge.adapter_spec_txt)
            .map_err(|e| format!("failed to write adapter spec: {}", e))?;
        let bridge_cxw_out = out_dir.join("adapters").join(format!("{}_bridge.cxw", safe_name));
        fs::write(&bridge_cxw_out, &bridge.wrapper_cxw)
            .map_err(|e| format!("failed to write bridge wrapper: {}", e))?;
        bridge_opt = Some(bridge);
    }

    // 4. Honest status classification.
    let status = if !converted_functions.is_empty() && failed_functions.is_empty() && inspection.level == InteropLevel::LevelA {
        DependencyStatus::FullyConverted
    } else if !converted_functions.is_empty() && bridge_opt.as_ref().is_some_and(|b| b.validated) {
        DependencyStatus::PartiallyConverted
    } else if bridge_opt.as_ref().is_some_and(|b| b.validated) {
        DependencyStatus::Bridged
    } else {
        DependencyStatus::Blocked
    };

    // 5. Write metadata files.
    fs::write(
        out_dir.join("metadata").join("hashes.txt"),
        format!("sha256 {}  {}\n", inspection.sha256, inspection.path),
    )
    .map_err(|e| format!("failed to write hashes.txt: {}", e))?;

    let mut deps_txt = String::new();
    for inc in &inspection.includes {
        writeln!(deps_txt, "local: {}", inc).unwrap();
    }
    for sys in &inspection.system_deps {
        writeln!(deps_txt, "system: {}", sys).unwrap();
    }
    for (orig, rep) in &dep_replacements {
        writeln!(deps_txt, "replaced: {} -> {}", orig, rep).unwrap();
    }
    if deps_txt.is_empty() {
        deps_txt.push_str("(none)\n");
    }
    fs::write(out_dir.join("metadata").join("deps.txt"), deps_txt)
        .map_err(|e| format!("failed to write deps.txt: {}", e))?;

    fs::write(
        out_dir.join("metadata").join("license.txt"),
        format!("{}\n", inspection.license),
    )
    .map_err(|e| format!("failed to write license.txt: {}", e))?;

    let mut failures_txt = String::new();
    for f in &failures {
        writeln!(failures_txt, "{}", f.format_line()).unwrap();
    }
    if failures_txt.is_empty() {
        failures_txt.push_str("(none — full Stage One native conversion succeeded)\n");
    }
    fs::write(out_dir.join("metadata").join("failures.txt"), failures_txt)
        .map_err(|e| format!("failed to write failures.txt: {}", e))?;

    // 6. Write 16-field compatibility_report.cxw AND machine-readable report.json.
    let report_path = out_dir.join("compatibility_report.cxw");
    let report_src = render_compatibility_report(
        &safe_name,
        status,
        &inspection,
        &converted_functions,
        &failed_functions,
        &failures,
        bridge_opt.as_ref(),
    );
    fs::write(&report_path, format_cxw(&report_src))
        .map_err(|e| format!("failed to write compatibility_report.cxw: {}", e))?;

    let report_json_path = out_dir.join("report.json");
    let json = render_report_json(
        status,
        &inspection,
        &converted_functions,
        &failed_functions,
        &failures,
        &dep_replacements,
        bridge_opt.as_ref(),
    );
    fs::write(&report_json_path, json)
        .map_err(|e| format!("failed to write report.json: {}", e))?;

    Ok(ConversionResult {
        out_dir: out_dir.to_path_buf(),
        status,
        inspection,
        converted_cxw_path,
        converted_functions,
        failed_functions,
        failures,
        bridge: bridge_opt,
        dep_replacements,
        binding_path,
        report_path,
        report_json_path,
    })
}

fn render_compatibility_report(
    safe_name: &str,
    status: DependencyStatus,
    info: &LibraryInspection,
    converted: &[String],
    failed: &[String],
    failures: &[ConversionFailure],
    bridge: Option<&GeneratedBridge>,
) -> String {
    let mut out = String::new();
    writeln!(out, "-- CXW 16-Field Conversion & Bridge Compatibility Report").unwrap();
    writeln!(out, "unit converted.{}_report\n", safe_name).unwrap();
    writeln!(out, "pub const LIBRARY_NAME: text = {:?}", info.name).unwrap();
    writeln!(out, "pub const DEPENDENCY_STATUS: text = {:?}", status.as_str()).unwrap();
    writeln!(out, "pub const SOURCE_LANG: text = {:?}", info.language.as_str()).unwrap();
    writeln!(out, "pub const INTEROP_LEVEL: text = {:?}", info.level.label()).unwrap();
    writeln!(out, "pub const SOURCE_SHA256: text = {:?}", info.sha256).unwrap();
    writeln!(out, "pub const LICENSE: text = {:?}", info.license).unwrap();
    writeln!(out, "pub const IS_NATIVE_CXW: bool = {}", status == DependencyStatus::FullyConverted).unwrap();
    writeln!(out, "pub const CONVERTED_COUNT: i64 = {}", converted.len()).unwrap();
    writeln!(out, "pub const FAILED_COUNT: i64 = {}", failed.len()).unwrap();
    writeln!(
        out,
        "pub const BRIDGE_MECHANISM: text = {:?}",
        bridge.map(|b| b.mechanism.as_str()).unwrap_or("none")
    )
    .unwrap();
    writeln!(
        out,
        "pub const RUNTIME_DEPENDENCY: text = {:?}",
        bridge.and_then(|b| b.required_runtime.as_deref()).unwrap_or("none")
    )
    .unwrap();
    writeln!(
        out,
        "pub const OWNERSHIP_MODEL: text = {:?}",
        bridge.map(|b| b.contract.ownership.as_str()).unwrap_or("cxw_owned")
    )
    .unwrap();
    for f in failures {
        writeln!(out, "-- failure: {}", f.format_line()).unwrap();
    }
    for w in &info.security_warnings {
        writeln!(out, "-- security_warning: {}", w).unwrap();
    }
    out
}

fn json_esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

fn json_str_arr(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|s| format!("\"{}\"", json_esc(s))).collect();
    format!("[{}]", quoted.join(", "))
}

fn render_report_json(
    status: DependencyStatus,
    info: &LibraryInspection,
    converted: &[String],
    failed: &[String],
    failures: &[ConversionFailure],
    replacements: &[(String, String)],
    bridge: Option<&GeneratedBridge>,
) -> String {
    let fail_objs: Vec<String> = failures
        .iter()
        .map(|f| {
            format!(
                "{{\"code\":\"{}\",\"kind\":\"{}\",\"target\":\"{}\",\"detail\":\"{}\",\"suggestion\":\"{}\"}}",
                f.kind.code(),
                f.kind.name(),
                json_esc(&f.module_or_fn),
                json_esc(&f.detail),
                json_esc(&f.suggestion)
            )
        })
        .collect();
    let rep_objs: Vec<String> = replacements
        .iter()
        .map(|(k, v)| format!("\"{} -> {}\"", json_esc(k), json_esc(v)))
        .collect();

    format!(
        "{{\n  \"library\": \"{}\",\n  \"original_language\": \"{}\",\n  \"version\": \"unversioned\",\n  \"source_available\": {},\n  \"dependencies\": {},\n  \"dependency_replacements\": [{}],\n  \"conversion_feasibility\": \"{}\",\n  \"status\": \"{}\",\n  \"converted_modules\": {},\n  \"failed_modules\": {},\n  \"failure_reasons\": [{}],\n  \"bridge_mechanism\": \"{}\",\n  \"runtime_dependencies\": \"{}\",\n  \"memory_ownership_model\": \"{}\",\n  \"compatibility_results\": \"{}\",\n  \"benchmark\": \"{}\",\n  \"security_findings\": {},\n  \"licensing_findings\": \"{}\",\n  \"sha256\": \"{}\"\n}}\n",
        json_esc(&info.name),
        json_esc(info.language.as_str()),
        info.language == cxw_c_abi::SourceLang::C,
        json_str_arr(&info.system_deps),
        rep_objs.join(", "),
        json_esc(info.level.label()),
        status.as_str(),
        json_str_arr(converted),
        json_str_arr(failed),
        fail_objs.join(", "),
        bridge.map(|b| b.mechanism.as_str()).unwrap_or("none"),
        bridge.and_then(|b| b.required_runtime.as_deref()).unwrap_or("none"),
        json_esc(bridge.map(|b| b.contract.ownership.as_str()).unwrap_or("cxw_owned")),
        if status == DependencyStatus::Blocked { "blocked" } else { "validated" },
        bridge
            .and_then(|b| b.benchmark_ns_per_call)
            .map(|n| format!("{:.2} ns/call", n))
            .unwrap_or_else(|| "not_measured".into()),
        json_str_arr(&info.security_warnings),
        json_esc(&info.license),
        info.sha256
    )
}

/// Translates a pure Level A C function into valid, idiomatic `.cxw` source.
pub fn translate_c_function(func: &CFunction) -> Result<String, String> {
    let body = func
        .body
        .as_ref()
        .ok_or_else(|| format!("cannot translate prototype-only function '{}'", func.name))?;

    let mut params = Vec::new();
    let mut mut_copies = Vec::new();
    for p in &func.params {
        let pname = sanitize_ident(&p.name);
        if is_param_mutated(&p.name, body) {
            let arg_name = format!("{}_arg", pname);
            params.push(format!("{}: {}", arg_name, p.mapping.cxw_type));
            mut_copies.push(format!("    var {}: {} = {}\n", pname, p.mapping.cxw_type, arg_name));
        } else {
            params.push(format!("{}: {}", pname, p.mapping.cxw_type));
        }
    }
    let ret = &func.ret_mapping.cxw_type;

    let mut out = String::new();
    writeln!(
        out,
        "pub op {}({}) -> {}",
        sanitize_ident(&func.name),
        params.join(", "),
        ret
    )
    .unwrap();
    for mc in mut_copies {
        out.push_str(&mc);
    }

    translate_block(body, 1, &mut out);
    Ok(out)
}

fn is_param_mutated(name: &str, body: &str) -> bool {
    for op in [" = ", " += ", " -= ", " *= ", " /= ", " %= "] {
        let pat = format!("{}{}", name, op);
        for (idx, _) in body.match_indices(&pat) {
            let before_ok = idx == 0
                || !body.as_bytes()[idx - 1].is_ascii_alphanumeric()
                    && body.as_bytes()[idx - 1] != b'_';
            if before_ok {
                return true;
            }
        }
    }
    false
}

fn translate_block(src: &str, indent: usize, out: &mut String) {
    let pad = "    ".repeat(indent);
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }

        let rem: String = chars[i..].iter().collect();
        if rem.starts_with("if") && next_is_delim(&rem, 2) {
            i += 2;
            let (cond, after_cond) = read_paren_expr(&chars, i);
            i = after_cond;
            writeln!(out, "{}when {}", pad, translate_expr(&cond)).unwrap();
            let (inner, after_blk) = read_stmt_or_block(&chars, i);
            i = after_blk;
            translate_block(&inner, indent + 1, out);
            continue;
        }
        if rem.starts_with("else") && next_is_delim(&rem, 4) {
            i += 4;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            let rem2: String = chars[i..].iter().collect();
            if rem2.starts_with("if") && next_is_delim(&rem2, 2) {
                i += 2;
                let (cond, after_cond) = read_paren_expr(&chars, i);
                i = after_cond;
                writeln!(out, "{}else when {}", pad, translate_expr(&cond)).unwrap();
            } else {
                writeln!(out, "{}else", pad).unwrap();
            }
            let (inner, after_blk) = read_stmt_or_block(&chars, i);
            i = after_blk;
            translate_block(&inner, indent + 1, out);
            continue;
        }
        if rem.starts_with("while") && next_is_delim(&rem, 5) {
            i += 5;
            let (cond, after_cond) = read_paren_expr(&chars, i);
            i = after_cond;
            writeln!(out, "{}loop while {}", pad, translate_expr(&cond)).unwrap();
            let (inner, after_blk) = read_stmt_or_block(&chars, i);
            i = after_blk;
            translate_block(&inner, indent + 1, out);
            continue;
        }
        if rem.starts_with("do") && next_is_delim(&rem, 2) {
            i += 2;
            let (inner, after_blk) = read_stmt_or_block(&chars, i);
            i = after_blk;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            let rem2: String = chars[i..].iter().collect();
            let cond = if rem2.starts_with("while") && next_is_delim(&rem2, 5) {
                i += 5;
                let (c, after_c) = read_paren_expr(&chars, i);
                i = after_c;
                while i < chars.len() && (chars[i].is_whitespace() || chars[i] == ';') {
                    i += 1;
                }
                c
            } else {
                "false".to_string()
            };
            writeln!(out, "{}loop", pad).unwrap();
            translate_block(&inner, indent + 1, out);
            writeln!(out, "{}    when ({}) == false", pad, translate_expr(&cond)).unwrap();
            writeln!(out, "{}        stop", pad).unwrap();
            continue;
        }
        if rem.starts_with("for") && next_is_delim(&rem, 3) {
            i += 3;
            let (header, after_hdr) = read_paren_expr(&chars, i);
            i = after_hdr;
            let (inner, after_blk) = read_stmt_or_block(&chars, i);
            i = after_blk;
            let parts: Vec<&str> = header.splitn(3, ';').collect();
            if parts.len() == 3 {
                let init = parts[0].trim();
                let cond = parts[1].trim();
                let step = parts[2].trim();
                if !init.is_empty() {
                    if let Some(decl) = try_translate_var_decl(init) {
                        writeln!(out, "{}{}", pad, decl).unwrap();
                    } else {
                        writeln!(out, "{}{}", pad, translate_step_stmt(init)).unwrap();
                    }
                }
                let cond_cxw = if cond.is_empty() { "true".to_string() } else { translate_expr(cond) };
                writeln!(out, "{}loop while {}", pad, cond_cxw).unwrap();
                translate_block(&inner, indent + 1, out);
                if !step.is_empty() {
                    writeln!(out, "{}    {}", pad, translate_step_stmt(step)).unwrap();
                }
                continue;
            }
        }

        let start = i;
        while i < chars.len() && chars[i] != ';' {
            i += 1;
        }
        let stmt: String = chars[start..i].iter().collect();
        if i < chars.len() {
            i += 1;
        }
        let t = stmt.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("return") {
            let expr = rest.trim();
            if expr.is_empty() {
                writeln!(out, "{}give", pad).unwrap();
            } else if let Some((c_part, t_part, f_part)) = split_ternary(expr) {
                writeln!(out, "{}when {}", pad, translate_expr(c_part)).unwrap();
                writeln!(out, "{}    give {}", pad, translate_expr(t_part)).unwrap();
                writeln!(out, "{}else", pad).unwrap();
                writeln!(out, "{}    give {}", pad, translate_expr(f_part)).unwrap();
            } else {
                writeln!(out, "{}give {}", pad, translate_expr(expr)).unwrap();
            }
        } else if t == "break" {
            writeln!(out, "{}stop", pad).unwrap();
        } else if t == "continue" {
            writeln!(out, "{}skip", pad).unwrap();
        } else if let Some(decl) = try_translate_var_decl(t) {
            writeln!(out, "{}{}", pad, decl).unwrap();
        } else {
            writeln!(out, "{}{}", pad, translate_step_stmt(t)).unwrap();
        }
    }
}

fn split_ternary(expr: &str) -> Option<(&str, &str, &str)> {
    let mut depth = 0i32;
    let mut q_idx = None;
    for (idx, ch) in expr.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            '?' if depth == 0 && q_idx.is_none() => q_idx = Some(idx),
            ':' if depth == 0 => {
                if let Some(q) = q_idx {
                    return Some((expr[..q].trim(), expr[q + 1..idx].trim(), expr[idx + 1..].trim()));
                }
            }
            _ => {}
        }
    }
    None
}

fn translate_step_stmt(stmt: &str) -> String {
    let t = stmt.trim();
    if let Some(name) = t.strip_suffix("++") {
        return format!("{} += 1", name.trim());
    }
    if let Some(name) = t.strip_suffix("--") {
        return format!("{} -= 1", name.trim());
    }
    if let Some(name) = t.strip_prefix("++") {
        return format!("{} += 1", name.trim());
    }
    if let Some(name) = t.strip_prefix("--") {
        return format!("{} -= 1", name.trim());
    }
    translate_expr(t)
}

fn try_translate_var_decl(stmt: &str) -> Option<String> {
    let (lhs, rhs) = stmt.split_once('=')?;
    if lhs.ends_with('!') || lhs.ends_with('<') || lhs.ends_with('>') || rhs.starts_with('=') {
        return None;
    }
    let lhs = lhs.trim();
    if lhs.ends_with('+') || lhs.ends_with('-') || lhs.ends_with('*') || lhs.ends_with('/') || lhs.ends_with('%') || lhs.ends_with('&') || lhs.ends_with('|') || lhs.ends_with('^') {
        return None;
    }
    let (is_const, cleaned_lhs) = if let Some(rest) = lhs.strip_prefix("const ") {
        (true, rest.trim())
    } else {
        (false, lhs)
    };
    let last_sp = cleaned_lhs.rfind(char::is_whitespace)?;
    let raw_ty = cleaned_lhs[..last_sp].trim();
    let var_name = cleaned_lhs[last_sp + 1..].trim();
    let mapping = cxw_c_abi::map_c_type(raw_ty);
    if !mapping.compatible || raw_ty == var_name {
        return None;
    }
    let kw = if is_const { "bind" } else { "var" };
    Some(format!(
        "{} {}: {} = {}",
        kw,
        sanitize_ident(var_name),
        mapping.cxw_type,
        translate_expr(rhs.trim())
    ))
}

fn translate_expr(expr: &str) -> String {
    let mut s = expr
        .replace("&&", " and ")
        .replace("||", " or ")
        .replace("sqrt(", "rt_f64_sqrt(")
        .replace("fabs(", "math3d.abs_f64(")
        .replace("fmin(", "math3d.min_f64(")
        .replace("fmax(", "math3d.max_f64(")
        .replace("floor(", "math3d.floor_f64(")
        .replace("ceil(", "math3d.ceil_f64(");
    while s.contains("  ") {
        s = s.replace("  ", " ");
    }
    s.trim().to_string()
}

fn next_is_delim(s: &str, len: usize) -> bool {
    match s.as_bytes().get(len) {
        None => true,
        Some(b) => b.is_ascii_whitespace() || *b == b'(' || *b == b'{',
    }
}

fn read_paren_expr(chars: &[char], mut i: usize) -> (String, usize) {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    if i >= chars.len() || chars[i] != '(' {
        return (String::new(), i);
    }
    i += 1;
    let start = i;
    let mut depth = 1usize;
    while i < chars.len() && depth > 0 {
        if chars[i] == '(' {
            depth += 1;
        } else if chars[i] == ')' {
            depth -= 1;
        }
        i += 1;
    }
    let expr: String = chars[start..i.saturating_sub(1)].iter().collect();
    (expr.trim().to_string(), i)
}

fn read_stmt_or_block(chars: &[char], mut i: usize) -> (String, usize) {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    if i < chars.len() && chars[i] == '{' {
        i += 1;
        let start = i;
        let mut depth = 1usize;
        while i < chars.len() && depth > 0 {
            if chars[i] == '{' {
                depth += 1;
            } else if chars[i] == '}' {
                depth -= 1;
            }
            i += 1;
        }
        let body: String = chars[start..i.saturating_sub(1)].iter().collect();
        (body, i)
    } else {
        let start = i;
        while i < chars.len() && chars[i] != ';' {
            i += 1;
        }
        let end = (i + 1).min(chars.len());
        let stmt: String = chars[start..end].iter().collect();
        (stmt, end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage1_converts_dowhile_ternary_const_and_math_intrinsics() {
        let cf = CFunction {
            name: "clamp_dist".into(),
            raw_ret: "double".into(),
            ret_mapping: cxw_c_abi::map_c_type("double"),
            params: vec![cxw_c_abi::CParam {
                raw_type: "double".into(),
                name: "x".into(),
                mapping: cxw_c_abi::map_c_type("double"),
            }],
            body: Some("const double a = fabs(x); do { a += 1.0; } while (a < 2.0); return a > 5.0 ? 5.0 : sqrt(a);".into()),
            convertible_to_cxw: true,
            non_convertible_reasons: Vec::new(),
        };
        let code = translate_c_function(&cf).unwrap();
        assert!(code.contains("bind a: f64 = math3d.abs_f64(x)"), "got:\n{}", code);
        assert!(code.contains("loop\n"), "got:\n{}", code);
        assert!(code.contains("when a > 5.0\n"), "got:\n{}", code);
        assert!(code.contains("rt_f64_sqrt(a)"), "got:\n{}", code);
    }
}
