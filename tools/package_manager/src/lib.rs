//! First-party CXW project manifest (`cxw.toml`) parser, validator, serializer,
//! lockfile hashing, and project scaffolding (zero external dependencies).

pub mod sha256;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

pub use sha256::{sha256, sha256_hex};

pub const DEFAULT_VRAM_POOL_MB: u64 = 6144;

/// Parsed representation of `cxw.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub edition: String,
    pub entry: String,
    pub target: Option<String>,
    pub profile: String,
    pub emit: String,
    pub vram_pool_mb: u64,
    pub dependencies: BTreeMap<String, String>,
    pub dependency_status: BTreeMap<String, String>,
    pub bindings: BTreeMap<String, String>,
    pub permissions: BTreeMap<String, bool>,
}

impl Manifest {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: "0.1.0".into(),
            edition: "2026".into(),
            entry: "src/main.cxw".into(),
            target: None,
            profile: "debug".into(),
            emit: "exe".into(),
            vram_pool_mb: DEFAULT_VRAM_POOL_MB,
            dependencies: BTreeMap::new(),
            dependency_status: BTreeMap::new(),
            bindings: BTreeMap::new(),
            permissions: BTreeMap::new(),
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read '{}': {}", path.display(), e))?;
        Self::parse(&text)
    }

    pub fn parse(input: &str) -> Result<Self, String> {
        let mut m = Manifest {
            name: String::new(),
            version: "0.1.0".into(),
            edition: "2026".into(),
            entry: "src/main.cxw".into(),
            target: None,
            profile: "debug".into(),
            emit: "exe".into(),
            vram_pool_mb: DEFAULT_VRAM_POOL_MB,
            dependencies: BTreeMap::new(),
            dependency_status: BTreeMap::new(),
            bindings: BTreeMap::new(),
            permissions: BTreeMap::new(),
        };

        let mut section = String::new();
        let mut seen_keys = BTreeSet::new();

        for (line_idx, raw) in input.lines().enumerate() {
            let line_no = line_idx + 1;
            let trimmed = strip_comment(raw).trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                section = trimmed[1..trimmed.len() - 1].trim().to_string();
                continue;
            }
            let Some((k, v)) = trimmed.split_once('=') else {
                return Err(format!("cxw.toml:{}: expected 'key = value'", line_no));
            };
            let key = k.trim();
            let val = v.trim();
            let fq = format!("{}.{}", section, key);
            if !seen_keys.insert(fq.clone()) {
                return Err(format!("cxw.toml:{}: duplicate key '{}'", line_no, fq));
            }

            match section.as_str() {
                "package" => match key {
                    "name" => m.name = unquote(val, line_no)?,
                    "version" => m.version = unquote(val, line_no)?,
                    "edition" => m.edition = unquote(val, line_no)?,
                    "entry" => {
                        let e = unquote(val, line_no)?;
                        validate_safe_rel_path(&e, line_no)?;
                        m.entry = e;
                    }
                    other => return Err(format!("cxw.toml:{}: unknown [package] key '{}'", line_no, other)),
                },
                "build" => match key {
                    "target" => m.target = Some(unquote(val, line_no)?),
                    "profile" => m.profile = unquote(val, line_no)?,
                    "emit" => m.emit = unquote(val, line_no)?,
                    other => return Err(format!("cxw.toml:{}: unknown [build] key '{}'", line_no, other)),
                },
                "gpu" => match key {
                    "vram_pool_mb" => {
                        m.vram_pool_mb = val.parse::<u64>().map_err(|_| {
                            format!("cxw.toml:{}: invalid integer for vram_pool_mb: '{}'", line_no, val)
                        })?;
                    }
                    other => return Err(format!("cxw.toml:{}: unknown [gpu] key '{}'", line_no, other)),
                },
                "dependencies" => {
                    m.dependencies.insert(key.to_string(), unquote(val, line_no)?);
                }
                "dependency_status" => {
                    let s = unquote(val, line_no)?;
                    match s.as_str() {
                        "fully_converted" | "partially_converted" | "bridged" | "blocked" => {
                            m.dependency_status.insert(key.to_string(), s);
                        }
                        other => {
                            return Err(format!(
                                "cxw.toml:{}: invalid dependency_status '{}' (expected fully_converted, partially_converted, bridged, or blocked)",
                                line_no, other
                            ));
                        }
                    }
                }
                "bindings" => {
                    m.bindings.insert(key.to_string(), unquote(val, line_no)?);
                }
                "permissions" => {
                    let b = match val {
                        "true" => true,
                        "false" => false,
                        _ => return Err(format!("cxw.toml:{}: expected boolean for permission '{}'", line_no, key)),
                    };
                    m.permissions.insert(key.to_string(), b);
                }
                "" => return Err(format!("cxw.toml:{}: key '{}' appears before any [section]", line_no, key)),
                other => return Err(format!("cxw.toml:{}: unknown section '[{}]'", line_no, other)),
            }
        }

        if m.name.is_empty() {
            return Err("cxw.toml: missing required key [package].name".into());
        }
        Ok(m)
    }

    pub fn to_toml(&self) -> String {
        let mut out = String::new();
        writeln!(out, "[package]").unwrap();
        writeln!(out, "name = {:?}", self.name).unwrap();
        writeln!(out, "version = {:?}", self.version).unwrap();
        writeln!(out, "edition = {:?}", self.edition).unwrap();
        writeln!(out, "entry = {:?}", self.entry).unwrap();
        writeln!(out, "\n[build]").unwrap();
        if let Some(ref t) = self.target {
            writeln!(out, "target = {:?}", t).unwrap();
        }
        writeln!(out, "profile = {:?}", self.profile).unwrap();
        writeln!(out, "emit = {:?}", self.emit).unwrap();
        writeln!(out, "\n[gpu]").unwrap();
        writeln!(out, "vram_pool_mb = {}", self.vram_pool_mb).unwrap();
        if !self.dependencies.is_empty() {
            writeln!(out, "\n[dependencies]").unwrap();
            for (k, v) in &self.dependencies {
                writeln!(out, "{} = {:?}", k, v).unwrap();
            }
        }
        if !self.dependency_status.is_empty() {
            writeln!(out, "\n[dependency_status]").unwrap();
            for (k, v) in &self.dependency_status {
                writeln!(out, "{} = {:?}", k, v).unwrap();
            }
        }
        if !self.bindings.is_empty() {
            writeln!(out, "\n[bindings]").unwrap();
            for (k, v) in &self.bindings {
                writeln!(out, "{} = {:?}", k, v).unwrap();
            }
        }
        if !self.permissions.is_empty() {
            writeln!(out, "\n[permissions]").unwrap();
            for (k, v) in &self.permissions {
                writeln!(out, "{} = {}", k, v).unwrap();
            }
        }
        out
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        fs::write(path, self.to_toml())
            .map_err(|e| format!("failed to write '{}': {}", path.display(), e))
    }

    /// Computes a deterministic SHA-256 hash of a file for lockfile integrity checks.
    pub fn hash_file(path: &Path) -> Result<String, String> {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read '{}' for hashing: {}", path.display(), e))?;
        Ok(sha256_hex(&bytes))
    }
}

/// Scaffolds a new runnable CXW project directory (`cxw.toml`, `src/main.cxw`, `tests/basic.cxw`, `.gitignore`).
pub fn scaffold_project(root: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty()
        || name.contains("..")
        || name.contains('/')
        || name.contains('\\')
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!("invalid CXW project name '{}'", name));
    }

    let proj_dir = root.join(name);
    fs::create_dir_all(proj_dir.join("src"))
        .map_err(|e| format!("failed to create project src dir: {}", e))?;
    fs::create_dir_all(proj_dir.join("tests"))
        .map_err(|e| format!("failed to create project tests dir: {}", e))?;

    let manifest = Manifest::new(name);
    manifest.save(&proj_dir.join("cxw.toml"))?;

    let unit_name = name.replace('-', "_");
    let main_src = format!(
        "unit {}.main\n\nop main() -> i32\n    println_text(\"Hello from CXW project '{}'!\")\n    give 0\n",
        unit_name, name
    );
    fs::write(proj_dir.join("src/main.cxw"), main_src)
        .map_err(|e| format!("failed to write src/main.cxw: {}", e))?;

    let test_src = format!(
        "unit {}.tests\n\npub op test_basic_math() -> bool\n    bind sum: i64 = 2 + 2\n    give sum == 4\n",
        unit_name
    );
    fs::write(proj_dir.join("tests/basic.cxw"), test_src)
        .map_err(|e| format!("failed to write tests/basic.cxw: {}", e))?;

    fs::write(proj_dir.join(".gitignore"), "/target/\n*.cxw.ir\n.env\n")
        .map_err(|e| format!("failed to write .gitignore: {}", e))?;

    Ok(proj_dir)
}

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_str {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_str = !in_str;
            continue;
        }
        if ch == '#' && !in_str {
            return &line[..idx];
        }
    }
    line
}

fn unquote(val: &str, line_no: usize) -> Result<String, String> {
    if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
        Ok(val[1..val.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\"))
    } else {
        Err(format!("cxw.toml:{}: expected quoted string, found '{}'", line_no, val))
    }
}

fn validate_safe_rel_path(path: &str, line_no: usize) -> Result<(), String> {
    if path.starts_with('/') || path.starts_with('\\') || path.contains("..") {
        return Err(format!(
            "cxw.toml:{}: unsafe path '{}' (absolute or parent traversal disallowed)",
            line_no, path
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_manifest_and_defaults_vram_pool() {
        let toml = r#"
# CXW project config
[package]
name = "demo_app"
version = "0.2.0"
entry = "src/main.cxw"

[build]
profile = "release"
emit = "exe"

[gpu]
vram_pool_mb = 6144

[dependencies]
pure_math = "sha256:deadbeef"

[dependency_status]
pure_math = "fully_converted"
vault = "partially_converted"

[bindings]
mathlib = "c_abi"

[permissions]
filesystem = true
network = false
"#;
        let m = Manifest::parse(toml).unwrap();
        assert_eq!(m.name, "demo_app");
        assert_eq!(m.vram_pool_mb, 6144);
        assert_eq!(m.dependency_status.get("pure_math").map(String::as_str), Some("fully_converted"));
        assert_eq!(m.dependency_status.get("vault").map(String::as_str), Some("partially_converted"));
        assert_eq!(m.bindings.get("mathlib").map(String::as_str), Some("c_abi"));
        assert_eq!(m.permissions.get("filesystem"), Some(&true));
        let re = Manifest::parse(&m.to_toml()).unwrap();
        assert_eq!(m, re);
    }

    #[test]
    fn rejects_traversal_and_duplicate_keys() {
        assert!(Manifest::parse("[package]\nname = \"x\"\nentry = \"../evil.cxw\"\n").is_err());
        assert!(Manifest::parse("[package]\nname = \"a\"\nname = \"b\"\n").is_err());
        assert!(Manifest::parse("[gpu]\nvram_pool_mb = nope\n[package]\nname = \"a\"\n").is_err());
        assert!(Manifest::parse("[package]\nname = \"a\"\n[dependency_status]\nfoo = \"magic\"\n").is_err());
    }
}
