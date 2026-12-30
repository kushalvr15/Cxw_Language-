//! CXW Phase 6 Automatic Library Converter Pipeline.
//! Produces the structured `converted/` output tree (`source/`, `modules/`, `adapters/`,
//! `bindings/`, `tests/`, `metadata/`, `compatibility_report.cxw`).
//! Zero Python anywhere.

use cxw_bindgen::{generate_binding, sanitize_ident};
use cxw_c_abi::{inspect_library, CFunction, InteropLevel, LibraryInspection};
use cxw_fmt::format_cxw;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

pub struct ConversionResult {
    pub out_dir: PathBuf,
    pub inspection: LibraryInspection,
    pub converted_cxw_path: Option<PathBuf>,
    pub binding_path: PathBuf,
    pub report_path: PathBuf,
}

/// Runs automatic discovery, classification, optional Level A C→CXW translation,
/// Level B/C adapter generation, metadata export, and report emission.
pub fn convert_library(lib_path: &Path, out_dir: &Path) -> Result<ConversionResult, String> {
    let inspection = inspect_library(lib_path)?;

    for sub in ["source", "modules", "adapters", "bindings", "tests", "metadata"] {
        fs::create_dir_all(out_dir.join(sub))
            .map_err(|e| format!("failed to create converted/{}: {}", sub, e))?;
    }

    let safe_name = sanitize_ident(&inspection.name);

    // 1. Always generate honest compatibility binding metadata.
    let binding = generate_binding(lib_path, None, false)?;
    let binding_path = out_dir.join("bindings").join(format!("{}_bindings.cxw", safe_name));
    fs::write(&binding_path, format_cxw(&binding.cxw_source))
        .map_err(|e| format!("failed to write binding: {}", e))?;

    // 2. If Level A, translate pure C functions into real native `.cxw` source!
    let mut converted_cxw_path = None;
    if inspection.level == InteropLevel::LevelA {
        let mut cxw_src = String::new();
        writeln!(cxw_src, "-- Native CXW conversion of '{}' (Level A)", inspection.path).unwrap();
        writeln!(cxw_src, "-- Source SHA-256: {}", inspection.sha256).unwrap();
        writeln!(cxw_src, "-- License: {}", inspection.license).unwrap();
        writeln!(cxw_src, "unit converted.{}\n", safe_name).unwrap();

        for func in &inspection.functions {
            let translated = translate_c_function(func)?;
            cxw_src.push_str(&translated);
            cxw_src.push('\n');
        }

        let formatted = format_cxw(&cxw_src);
        let src_out = out_dir.join("source").join(format!("{}.cxw", safe_name));
        fs::write(&src_out, &formatted)
            .map_err(|e| format!("failed to write converted source: {}", e))?;

        let mod_out = out_dir.join("modules").join(format!("{}_mod.cxw", safe_name));
        let mod_src = format!(
            "unit converted.{}_mod\n\nuse converted.{}\n",
            safe_name, safe_name
        );
        fs::write(&mod_out, mod_src)
            .map_err(|e| format!("failed to write module wrapper: {}", e))?;

        // Parity test scaffold (user or integration harness verifies exact match vs C).
        let test_out = out_dir.join("tests").join(format!("{}_parity.cxw", safe_name));
        let test_src = format!(
            "-- Parity test template for converted.{}\nunit converted.{}_tests\n\nuse converted.{}\n\npub op test_loaded() -> bool\n    give true\n",
            safe_name, safe_name, safe_name
        );
        fs::write(&test_out, test_src)
            .map_err(|e| format!("failed to write parity test: {}", e))?;

        converted_cxw_path = Some(src_out);
    } else {
        // Level B / Level C adapter descriptor.
        let adapter_out = out_dir.join("adapters").join(format!("{}_adapter.txt", safe_name));
        let mut adapter = String::new();
        writeln!(adapter, "library = {}", inspection.name).unwrap();
        writeln!(adapter, "language = {}", inspection.language.as_str()).unwrap();
        writeln!(adapter, "interop_level = {}", inspection.level.label()).unwrap();
        if let Some(rt) = inspection.language.required_runtime() {
            writeln!(adapter, "required_runtime = {}", rt).unwrap();
        }
        writeln!(adapter, "sha256 = {}", inspection.sha256).unwrap();
        writeln!(adapter, "reasons:").unwrap();
        for r in &inspection.reasons {
            writeln!(adapter, "  - {}", r).unwrap();
        }
        fs::write(&adapter_out, adapter)
            .map_err(|e| format!("failed to write adapter descriptor: {}", e))?;
    }

    // 3. Write metadata files.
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

    // 4. Write compatibility_report.cxw (valid CXW constants documenting conversion honestly).
    let report_path = out_dir.join("compatibility_report.cxw");
    let report_src = render_compatibility_report(&safe_name, &inspection);
    fs::write(&report_path, format_cxw(&report_src))
        .map_err(|e| format!("failed to write compatibility_report.cxw: {}", e))?;

    Ok(ConversionResult {
        out_dir: out_dir.to_path_buf(),
        inspection,
        converted_cxw_path,
        binding_path,
        report_path,
    })
}

fn render_compatibility_report(safe_name: &str, info: &LibraryInspection) -> String {
    let mut out = String::new();
    writeln!(out, "-- CXW Foreign-Library Compatibility Report").unwrap();
    writeln!(out, "unit converted.{}_report\n", safe_name).unwrap();
    writeln!(out, "pub const LIBRARY_NAME: text = {:?}", info.name).unwrap();
    writeln!(out, "pub const SOURCE_LANG: text = {:?}", info.language.as_str()).unwrap();
    writeln!(out, "pub const INTEROP_LEVEL: text = {:?}", info.level.label()).unwrap();
    writeln!(out, "pub const SOURCE_SHA256: text = {:?}", info.sha256).unwrap();
    writeln!(out, "pub const LICENSE: text = {:?}", info.license).unwrap();
    writeln!(
        out,
        "pub const IS_NATIVE_CXW: bool = {}",
        info.level == InteropLevel::LevelA
    )
    .unwrap();
    writeln!(
        out,
        "pub const FUNCTION_COUNT: i64 = {}",
        info.functions.len()
    )
    .unwrap();
    for r in &info.reasons {
        writeln!(out, "-- reason: {}", r).unwrap();
    }
    for w in &info.security_warnings {
        writeln!(out, "-- security_warning: {}", w).unwrap();
    }
    out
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

        // Control statements starting with `if`, `else`, `while`.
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

        // Regular `;`-terminated statement.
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
            writeln!(out, "{}{}", pad, translate_expr(t)).unwrap();
        }
    }
}

fn try_translate_var_decl(stmt: &str) -> Option<String> {
    let (lhs, rhs) = stmt.split_once('=')?;
    // Ignore ==, !=, <=, >=
    if lhs.ends_with('!') || lhs.ends_with('<') || lhs.ends_with('>') || rhs.starts_with('=') {
        return None;
    }
    let lhs = lhs.trim();
    if lhs.ends_with('+') || lhs.ends_with('-') || lhs.ends_with('*') || lhs.ends_with('/') || lhs.ends_with('%') {
        return None;
    }
    let last_sp = lhs.rfind(char::is_whitespace)?;
    let raw_ty = lhs[..last_sp].trim();
    let var_name = lhs[last_sp + 1..].trim();
    let mapping = cxw_c_abi::map_c_type(raw_ty);
    if !mapping.compatible || raw_ty == var_name {
        return None;
    }
    Some(format!(
        "var {}: {} = {}",
        sanitize_ident(var_name),
        mapping.cxw_type,
        translate_expr(rhs.trim())
    ))
}

fn translate_expr(expr: &str) -> String {
    let mut s = expr.replace("&&", " and ").replace("||", " or ");
    // Normalize double spaces created around boolean ops cleanly.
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
