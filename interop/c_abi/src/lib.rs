//! CXW Phase 6 Foreign-Library Discovery, C ABI Type-Mapping Engine,
//! Language Classifier (Levels A / B / C), License & Dependency Inspector.
//! Python is explicitly forbidden (`E0901`).

use cxw_pkg::sha256_hex;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Detected source or package language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceLang {
    C,
    Cpp,
    Rust,
    Java,
    Kotlin,
    JavaScript,
    TypeScript,
    CSharp,
    Swift,
    Go,
    Wasm,
    NativeBinary,
    Python,
    Unknown,
}

impl SourceLang {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceLang::C => "C",
            SourceLang::Cpp => "C++",
            SourceLang::Rust => "Rust",
            SourceLang::Java => "Java",
            SourceLang::Kotlin => "Kotlin",
            SourceLang::JavaScript => "JavaScript",
            SourceLang::TypeScript => "TypeScript",
            SourceLang::CSharp => "C#",
            SourceLang::Swift => "Swift",
            SourceLang::Go => "Go",
            SourceLang::Wasm => "WebAssembly",
            SourceLang::NativeBinary => "NativeBinary",
            SourceLang::Python => "Python (FORBIDDEN)",
            SourceLang::Unknown => "Unknown",
        }
    }

    pub fn required_runtime(self) -> Option<&'static str> {
        match self {
            SourceLang::Java | SourceLang::Kotlin => Some("JVM"),
            SourceLang::CSharp => Some(".NET CLR"),
            SourceLang::JavaScript | SourceLang::TypeScript => Some("JS Engine"),
            SourceLang::Swift => Some("Swift runtime"),
            SourceLang::Go => Some("Go runtime"),
            SourceLang::Wasm => Some("WebAssembly host"),
            SourceLang::Python => Some("Python (FORBIDDEN)"),
            _ => None,
        }
    }
}

/// Three honest CXW interoperability classification levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteropLevel {
    /// Source translated cleanly to native `.cxw` with zero foreign runtime.
    LevelA,
    /// Verified C ABI / Wasm compatibility adapter with explicit `lease` ownership.
    LevelB,
    /// Requires an external managed VM/runtime (isolated, never silently introduced).
    LevelC,
    /// Explicitly disallowed (e.g. Python).
    Forbidden,
}

impl InteropLevel {
    pub fn label(self) -> &'static str {
        match self {
            InteropLevel::LevelA => "Level A (Native CXW Conversion)",
            InteropLevel::LevelB => "Level B (Native Compatibility Adapter)",
            InteropLevel::LevelC => "Level C (Runtime-Dependent Compatibility)",
            InteropLevel::Forbidden => "FORBIDDEN (Excluded by CXW Policy)",
        }
    }
}

/// Result of mapping a foreign C type onto CXW with explicit layout metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeMapping {
    pub foreign_type: String,
    pub cxw_type: String,
    pub byte_size: Option<usize>,
    pub alignment: Option<usize>,
    pub needs_lease: bool,
    pub compatible: bool,
    pub note: Option<String>,
}

/// Maps a C type string to a CXW type with explicit LP64/x86-64 ABI size & alignment.
/// Never guesses compatibility by name alone.
pub fn map_c_type(raw: &str) -> TypeMapping {
    let cleaned = raw
        .replace("const ", "")
        .replace("volatile ", "")
        .trim()
        .to_string();

    if cleaned == "void" {
        return TypeMapping {
            foreign_type: raw.into(),
            cxw_type: "()".into(),
            byte_size: Some(0),
            alignment: Some(1),
            needs_lease: false,
            compatible: true,
            note: None,
        };
    }

    if cleaned.ends_with('*') {
        let base = cleaned.trim_end_matches('*').trim();
        if base == "char" {
            return TypeMapping {
                foreign_type: raw.into(),
                cxw_type: "text".into(),
                byte_size: Some(8),
                alignment: Some(8),
                needs_lease: false,
                compatible: true,
                note: Some("NUL-terminated C string pointer; caller must verify UTF-8 & lifetime".into()),
            };
        }
        return TypeMapping {
            foreign_type: raw.into(),
            cxw_type: "usize".into(),
            byte_size: Some(8),
            alignment: Some(8),
            needs_lease: true,
            compatible: true,
            note: Some(format!("opaque/raw pointer to '{}' requires explicit lease contract", base)),
        };
    }

    match cleaned.as_str() {
        "int8_t" | "signed char" => tm(raw, "i8", 1, 1),
        "uint8_t" | "unsigned char" => tm(raw, "u8", 1, 1),
        "int16_t" | "short" | "short int" => tm(raw, "i16", 2, 2),
        "uint16_t" | "unsigned short" => tm(raw, "u16", 2, 2),
        "int32_t" | "int" | "signed int" => tm(raw, "i32", 4, 4),
        "uint32_t" | "unsigned int" | "unsigned" => tm(raw, "u32", 4, 4),
        "int64_t" | "long long" | "long long int" | "long" => tm(raw, "i64", 8, 8),
        "uint64_t" | "unsigned long long" | "unsigned long" => tm(raw, "u64", 8, 8),
        "size_t" => tm(raw, "usize", 8, 8),
        "ssize_t" | "ptrdiff_t" | "intptr_t" => tm(raw, "isize", 8, 8),
        "uintptr_t" => tm(raw, "usize", 8, 8),
        "float" => tm(raw, "f32", 4, 4),
        "double" => tm(raw, "f64", 8, 8),
        "bool" | "_Bool" => tm(raw, "bool", 1, 1),
        "char" => tm(raw, "char", 1, 1),
        other => TypeMapping {
            foreign_type: raw.into(),
            cxw_type: other.into(),
            byte_size: None,
            alignment: None,
            needs_lease: true,
            compatible: false,
            note: Some("unrecognized foreign layout; requires verified adapter or struct definition".into()),
        },
    }
}

fn tm(foreign: &str, cxw: &str, size: usize, align: usize) -> TypeMapping {
    TypeMapping {
        foreign_type: foreign.into(),
        cxw_type: cxw.into(),
        byte_size: Some(size),
        alignment: Some(align),
        needs_lease: false,
        compatible: true,
        note: None,
    }
}

/// Extracted C function parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CParam {
    pub raw_type: String,
    pub name: String,
    pub mapping: TypeMapping,
}

/// Extracted C function signature and optional pure body.
#[derive(Debug, Clone)]
pub struct CFunction {
    pub name: String,
    pub raw_ret: String,
    pub ret_mapping: TypeMapping,
    pub params: Vec<CParam>,
    pub body: Option<String>,
    pub convertible_to_cxw: bool,
    pub non_convertible_reasons: Vec<String>,
}

/// Complete inspection report for a foreign library file.
#[derive(Debug, Clone)]
pub struct LibraryInspection {
    pub name: String,
    pub path: String,
    pub language: SourceLang,
    pub level: InteropLevel,
    pub sha256: String,
    pub license: String,
    pub includes: Vec<String>,
    pub system_deps: Vec<String>,
    pub opaque_handles: Vec<String>,
    pub functions: Vec<CFunction>,
    pub reasons: Vec<String>,
    pub security_warnings: Vec<String>,
}

/// Detects the programming language / package format of a file path.
pub fn detect_language(path: &Path) -> SourceLang {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("c") | Some("h") => SourceLang::C,
        Some("cc") | Some("cpp") | Some("cxx") | Some("hpp") | Some("hxx") => SourceLang::Cpp,
        Some("rs") => SourceLang::Rust,
        Some("java") => SourceLang::Java,
        Some("kt") | Some("kts") => SourceLang::Kotlin,
        Some("js") | Some("mjs") | Some("cjs") => SourceLang::JavaScript,
        Some("ts") | Some("tsx") => SourceLang::TypeScript,
        Some("cs") => SourceLang::CSharp,
        Some("swift") => SourceLang::Swift,
        Some("go") => SourceLang::Go,
        Some("wasm") | Some("wat") => SourceLang::Wasm,
        Some("so") | Some("a") | Some("dll") | Some("lib") | Some("dylib") => SourceLang::NativeBinary,
        Some("py") | Some("pyw") | Some("pyc") | Some("ipynb") => SourceLang::Python,
        _ => SourceLang::Unknown,
    }
}

/// Inspects a foreign library source file or binary and produces an honest compatibility report.
pub fn inspect_library(path: &Path) -> Result<LibraryInspection, String> {
    let lang = detect_language(path);
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("foreign_lib")
        .to_string();

    if lang == SourceLang::Python {
        return Err(format!(
            "E0901: Python source/package '{}' is explicitly forbidden by CXW independence policy",
            path.display()
        ));
    }

    let bytes = fs::read(path)
        .map_err(|e| format!("failed to inspect '{}': {}", path.display(), e))?;
    let hash = sha256_hex(&bytes);

    let mut security_warnings = Vec::new();
    let mut reasons = Vec::new();

    if lang == SourceLang::NativeBinary || lang == SourceLang::Wasm {
        security_warnings.push("binary artifact: inspect ABI, license, and provenance before executing".into());
        reasons.push("binary artifact without source code requires a Level B compatibility adapter".into());
        return Ok(LibraryInspection {
            name,
            path: path.display().to_string(),
            language: lang,
            level: InteropLevel::LevelB,
            sha256: hash,
            license: "Unknown (binary)".into(),
            includes: Vec::new(),
            system_deps: Vec::new(),
            opaque_handles: Vec::new(),
            functions: Vec::new(),
            reasons,
            security_warnings,
        });
    }

    let source = String::from_utf8_lossy(&bytes).to_string();
    let license = detect_license(&source);

    if let Some(rt) = lang.required_runtime() {
        reasons.push(format!("{} requires external runtime '{}' (Level C isolation)", lang.as_str(), rt));
        security_warnings.push(format!("external runtime dependency detected: {}", rt));
        return Ok(LibraryInspection {
            name,
            path: path.display().to_string(),
            language: lang,
            level: InteropLevel::LevelC,
            sha256: hash,
            license,
            includes: Vec::new(),
            system_deps: vec![rt.to_string()],
            opaque_handles: Vec::new(),
            functions: Vec::new(),
            reasons,
            security_warnings,
        });
    }

    if lang != SourceLang::C {
        reasons.push(format!(
            "{} source requires a verified Level B compatibility adapter (no automatic Level A translator yet)",
            lang.as_str()
        ));
        security_warnings.push("foreign native code must pass explicit cxw.toml allowlist review".into());
        return Ok(LibraryInspection {
            name,
            path: path.display().to_string(),
            language: lang,
            level: InteropLevel::LevelB,
            sha256: hash,
            license,
            includes: Vec::new(),
            system_deps: Vec::new(),
            opaque_handles: Vec::new(),
            functions: Vec::new(),
            reasons,
            security_warnings,
        });
    }

    // Parse C source/header thoroughly.
    let mut includes = Vec::new();
    let mut system_deps = Vec::new();
    let mut opaque_handles = Vec::new();
    for line in source.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("#include") {
            let arg = rest.trim();
            if let Some(s) = arg.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
                includes.push(s.to_string());
            } else if let Some(s) = arg.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
                system_deps.push(s.to_string());
            }
        }
        if let Some(rest) = t.strip_prefix("typedef struct ") {
            let parts: Vec<&str> = rest.trim_end_matches(';').split_whitespace().collect();
            if parts.len() == 2 && parts[0] == parts[1] {
                opaque_handles.push(parts[1].to_string());
            }
        }
    }

    let functions = parse_c_functions(&source);
    let mut any_non_convertible = !opaque_handles.is_empty();

    let forbidden_sys_headers: BTreeSet<&str> = [
        "stdlib.h", "stdio.h", "pthread.h", "unistd.h", "windows.h", "sys/socket.h",
    ]
    .into_iter()
    .collect();
    for dep in &system_deps {
        if forbidden_sys_headers.contains(dep.as_str()) {
            any_non_convertible = true;
            reasons.push(format!("depends on OS/libc header <{}>", dep));
            security_warnings.push(format!("native library uses system header <{}>", dep));
        }
    }

    if !opaque_handles.is_empty() {
        reasons.push(format!(
            "exposes opaque handle(s) {:?} requiring LeaseAcquire/LeaseRelease adapter",
            opaque_handles
        ));
    }

    for f in &functions {
        if !f.convertible_to_cxw {
            any_non_convertible = true;
            for r in &f.non_convertible_reasons {
                reasons.push(format!("function '{}': {}", f.name, r));
            }
        }
    }

    let level = if !any_non_convertible && !functions.is_empty() && functions.iter().all(|f| f.body.is_some()) {
        InteropLevel::LevelA
    } else {
        security_warnings.push("Level B adapter links native C code — requires explicit cxw.toml allowlist approval".into());
        InteropLevel::LevelB
    };

    Ok(LibraryInspection {
        name,
        path: path.display().to_string(),
        language: lang,
        level,
        sha256: hash,
        license,
        includes,
        system_deps,
        opaque_handles,
        functions,
        reasons,
        security_warnings,
    })
}

fn detect_license(src: &str) -> String {
    let lower = src.to_ascii_lowercase();
    if lower.contains("apache license") || lower.contains("apache-2.0") {
        "Apache-2.0".into()
    } else if lower.contains("mit license") || lower.contains("spdx-license-identifier: mit") {
        "MIT".into()
    } else if lower.contains("bsd") {
        "BSD".into()
    } else if lower.contains("gpl") {
        "GPL (review copyleft obligations)".into()
    } else {
        "Unknown".into()
    }
}

/// Parses top-level C function definitions and prototypes cleanly (zero external crates).
pub fn parse_c_functions(src: &str) -> Vec<CFunction> {
    let stripped = strip_c_comments_and_pp(src);
    let mut funcs = Vec::new();
    let bytes = stripped.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }

        // Scan up to next `{` or `;`.
        let start = i;
        while i < bytes.len() && bytes[i] != b'{' && bytes[i] != b';' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }

        let header = stripped[start..i].trim();
        let delim = bytes[i];
        i += 1;

        let body = if delim == b'{' {
            let b_start = i;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'{' {
                    depth += 1;
                } else if bytes[i] == b'}' {
                    depth -= 1;
                }
                i += 1;
            }
            Some(stripped[b_start..i.saturating_sub(1)].trim().to_string())
        } else {
            None
        };

        if let Some(cf) = parse_c_header(header, body) {
            funcs.push(cf);
        }
    }

    funcs
}

fn parse_c_header(header: &str, body: Option<String>) -> Option<CFunction> {
    if header.starts_with("typedef ") || header.starts_with("struct ") && !header.contains('(') {
        return None;
    }
    let open = header.find('(')?;
    let close = header.rfind(')')?;
    if close < open {
        return None;
    }

    let before = header[..open].trim();
    let param_str = header[open + 1..close].trim();

    // Split return type + function name (handling pointer stars attached to name).
    let (raw_ret, name) = split_type_and_name(before)?;
    if matches!(name.as_str(), "if" | "while" | "for" | "switch" | "return") {
        return None;
    }

    let mut params = Vec::new();
    let mut non_conv = Vec::new();
    if !param_str.is_empty() && param_str != "void" {
        for part in param_str.split(',') {
            let p = part.trim();
            if p == "..." {
                non_conv.push("variadic parameters not directly convertible".into());
                continue;
            }
            let Some((pty, pname)) = split_type_and_name(p) else {
                non_conv.push(format!("unparsed parameter '{}'", p));
                continue;
            };
            let mapping = map_c_type(&pty);
            if !mapping.compatible || mapping.needs_lease {
                non_conv.push(format!("parameter '{}' ({}) requires adapter", pname, pty));
            }
            params.push(CParam {
                raw_type: pty,
                name: pname,
                mapping,
            });
        }
    }

    let ret_mapping = map_c_type(&raw_ret);
    if !ret_mapping.compatible || ret_mapping.needs_lease {
        non_conv.push(format!("return type '{}' requires adapter", raw_ret));
    }

    if let Some(ref b) = body {
        for forbidden in ["malloc(", "free(", "calloc(", "asm(", "__asm", "goto ", "printf(", "->"] {
            if b.contains(forbidden) {
                non_conv.push(format!("body uses non-convertible construct '{}'", forbidden.trim()));
            }
        }
    } else {
        non_conv.push("declaration-only prototype (no source body available)".into());
    }

    Some(CFunction {
        name,
        raw_ret,
        ret_mapping,
        params,
        body,
        convertible_to_cxw: non_conv.is_empty(),
        non_convertible_reasons: non_conv,
    })
}

fn split_type_and_name(decl: &str) -> Option<(String, String)> {
    let trimmed = decl.trim();
    if trimmed.is_empty() {
        return None;
    }
    let last_space_or_star = trimmed.rfind(|c: char| c.is_whitespace() || c == '*')?;
    let name = trimmed[last_space_or_star + 1..].trim().to_string();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let ty = trimmed[..=last_space_or_star].trim().to_string();
    if ty.is_empty() {
        return None;
    }
    Some((ty, name))
}

fn strip_c_comments_and_pp(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut lines = src.lines();
    let mut in_block = false;
    while let Some(line) = lines.next() {
        if !in_block && line.trim_start().starts_with('#') {
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if in_block {
                if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    in_block = false;
                    i += 2;
                } else {
                    i += 1;
                }
            } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                break;
            } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                in_block = true;
                i += 2;
            } else {
                out.push(bytes[i] as char);
                i += 1;
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_c_types_with_explicit_layouts() {
        let i = map_c_type("int32_t");
        assert_eq!(i.cxw_type, "i32");
        assert_eq!(i.byte_size, Some(4));
        assert!(i.compatible && !i.needs_lease);

        let p = map_c_type("Vault *");
        assert!(p.needs_lease);

        let u = map_c_type("CustomOpaqueStruct");
        assert!(!u.compatible);
    }

    #[test]
    fn detects_python_as_forbidden_and_jvm_as_level_c() {
        assert_eq!(detect_language(Path::new("foo.py")), SourceLang::Python);
        assert_eq!(detect_language(Path::new("Bar.java")), SourceLang::Java);
        assert_eq!(SourceLang::Java.required_runtime(), Some("JVM"));
        assert_eq!(detect_language(Path::new("mod.wasm")), SourceLang::Wasm);
    }
}
