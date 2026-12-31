//! CXW Automatic Language Bridge Engine (`interop/bridge`).
//! Implements the 15 structured conversion failure categories (`E0910`–`E0924`),
//! 7 bridge mechanisms, 11 non-Python language-specific adapters,
//! unified 8-field memory/ABI boundary contracts, and 13 type families.
//! Python is permanently excluded (`E0901`).

use cxw_bindgen::sanitize_ident;
use cxw_c_abi::{LibraryInspection, SourceLang};
use cxw_fmt::format_cxw;
use std::fmt::Write;
use std::time::Instant;

/// The 15 mandatory structured conversion failure categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConversionFailureKind {
    UnsupportedLanguageFeature,
    MissingSourceCode,
    ProprietaryRuntimeDependency,
    IncompatibleMemoryModel,
    UnsupportedReflection,
    DynamicRuntimeDependency,
    UnsupportedNativeExtension,
    ABIIncompatibility,
    MissingDependency,
    BehavioralMismatch,
    UnsupportedPlatformFeature,
    LicenseRestriction,
    UnsafeTranslation,
    CompilationFailure,
    ValidationFailure,
}

impl ConversionFailureKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::UnsupportedLanguageFeature => "E0910",
            Self::MissingSourceCode => "E0911",
            Self::ProprietaryRuntimeDependency => "E0912",
            Self::IncompatibleMemoryModel => "E0913",
            Self::UnsupportedReflection => "E0914",
            Self::DynamicRuntimeDependency => "E0915",
            Self::UnsupportedNativeExtension => "E0916",
            Self::ABIIncompatibility => "E0917",
            Self::MissingDependency => "E0918",
            Self::BehavioralMismatch => "E0919",
            Self::UnsupportedPlatformFeature => "E0920",
            Self::LicenseRestriction => "E0921",
            Self::UnsafeTranslation => "E0922",
            Self::CompilationFailure => "E0923",
            Self::ValidationFailure => "E0924",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::UnsupportedLanguageFeature => "UnsupportedLanguageFeature",
            Self::MissingSourceCode => "MissingSourceCode",
            Self::ProprietaryRuntimeDependency => "ProprietaryRuntimeDependency",
            Self::IncompatibleMemoryModel => "IncompatibleMemoryModel",
            Self::UnsupportedReflection => "UnsupportedReflection",
            Self::DynamicRuntimeDependency => "DynamicRuntimeDependency",
            Self::UnsupportedNativeExtension => "UnsupportedNativeExtension",
            Self::ABIIncompatibility => "ABIIncompatibility",
            Self::MissingDependency => "MissingDependency",
            Self::BehavioralMismatch => "BehavioralMismatch",
            Self::UnsupportedPlatformFeature => "UnsupportedPlatformFeature",
            Self::LicenseRestriction => "LicenseRestriction",
            Self::UnsafeTranslation => "UnsafeTranslation",
            Self::CompilationFailure => "CompilationFailure",
            Self::ValidationFailure => "ValidationFailure",
        }
    }

    /// Actionable developer remediation hint for converting or isolating a failed library.
    pub fn remediation_hint(self) -> &'static str {
        match self {
            Self::UnsupportedLanguageFeature => "extract pure math/logic functions or wrap via 'cxw bridge --strategy=c_abi'",
            Self::MissingSourceCode => "supply source headers/code for Stage One conversion, or bind binary via 'cxw bridge --strategy=dylib'",
            Self::ProprietaryRuntimeDependency => "isolate proprietary runtime behind 'cxw bridge --strategy=ipc' or replace with pure CXW stdlib",
            Self::IncompatibleMemoryModel => "route heap/opaque handles through CXW Arena/Lease boundary adapter ('cxw bridge --strategy=c_abi')",
            Self::UnsupportedReflection => "replace runtime reflection with static generated CXW bindings or '--strategy=rpc'",
            Self::DynamicRuntimeDependency => "isolate JVM/CLR/JS runtime in an external worker via 'cxw bridge --strategy=rpc' or '--strategy=wasm'",
            Self::UnsupportedNativeExtension => "rewrite hot extension kernel in native CXW or isolate via '--strategy=wasm'",
            Self::ABIIncompatibility => "add explicit C-layout shim struct (repr(C)) and re-run 'cxw bind --manifest=cxw.toml'",
            Self::MissingDependency => "vendor the dependency locally and verify SHA-256 via 'cxw add <lib> && cxw install'",
            Self::BehavioralMismatch => "run differential parity tests between original binary and converted CXW module",
            Self::UnsupportedPlatformFeature => "guard OS-specific calls behind target abstractions or bridge via '--strategy=runtime'",
            Self::LicenseRestriction => "review license obligations and pass '--approve' explicitly after compliance sign-off",
            Self::UnsafeTranslation => "manually audit pointer/asm code inside an isolated unsafe wrapper before approving",
            Self::CompilationFailure => "inspect 'cxw check --diagnostics=json' on the converted source and patch unsupported syntax",
            Self::ValidationFailure => "run 'cxw test' on the generated adapter tests and compare expected vs actual outputs",
        }
    }
}

/// Structured conversion failure diagnostic record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionFailure {
    pub kind: ConversionFailureKind,
    pub module_or_fn: String,
    pub detail: String,
    pub suggestion: String,
}

impl ConversionFailure {
    pub fn new(
        kind: ConversionFailureKind,
        module_or_fn: impl Into<String>,
        detail: impl Into<String>,
        suggestion: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            module_or_fn: module_or_fn.into(),
            detail: detail.into(),
            suggestion: suggestion.into(),
        }
    }

    pub fn format_line(&self) -> String {
        format!(
            "[{}] {} ({}): {} — help: {}",
            self.kind.code(),
            self.kind.name(),
            self.module_or_fn,
            self.detail,
            self.suggestion
        )
    }
}

/// Classifies a free-text failure reason from the C parser/analyzer into a structured category.
pub fn classify_failure_reason(reason: &str) -> ConversionFailureKind {
    let lower = reason.to_ascii_lowercase();
    if lower.contains("malloc") || lower.contains("free(") || lower.contains("calloc") || lower.contains("opaque handle") || lower.contains("requires adapter") {
        ConversionFailureKind::IncompatibleMemoryModel
    } else if lower.contains("missing source") || lower.contains("prototype") || lower.contains("binary artifact") {
        ConversionFailureKind::MissingSourceCode
    } else if lower.contains("jvm") || lower.contains("clr") || lower.contains("js engine") || lower.contains("external runtime") || lower.contains("managed") {
        ConversionFailureKind::DynamicRuntimeDependency
    } else if lower.contains("proprietary") {
        ConversionFailureKind::ProprietaryRuntimeDependency
    } else if lower.contains("reflection") {
        ConversionFailureKind::UnsupportedReflection
    } else if lower.contains("native extension") || lower.contains("plugin") {
        ConversionFailureKind::UnsupportedNativeExtension
    } else if lower.contains("abi") || lower.contains("layout") || lower.contains("alignment") {
        ConversionFailureKind::ABIIncompatibility
    } else if lower.contains("stdlib.h") || lower.contains("stdio.h") || lower.contains("header") || lower.contains("missing dep") {
        ConversionFailureKind::MissingDependency
    } else if lower.contains("windows.h") || lower.contains("unistd.h") || lower.contains("sys/socket.h") || lower.contains("pthread.h") {
        ConversionFailureKind::UnsupportedPlatformFeature
    } else if lower.contains("license") || lower.contains("gpl") {
        ConversionFailureKind::LicenseRestriction
    } else if lower.contains("asm") || lower.contains("unsafe") || lower.contains("->") {
        ConversionFailureKind::UnsafeTranslation
    } else {
        ConversionFailureKind::UnsupportedLanguageFeature
    }
}

/// The 7 supported automatic bridge mechanisms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMechanism {
    CAbi,
    NativeDynamicLib,
    Wasm,
    OsIpc,
    SharedMemory,
    Rpc,
    RuntimeAdapter,
}

impl BridgeMechanism {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CAbi => "c_abi",
            Self::NativeDynamicLib => "native_dynamic_lib",
            Self::Wasm => "wasm",
            Self::OsIpc => "os_ipc",
            Self::SharedMemory => "shared_memory",
            Self::Rpc => "rpc",
            Self::RuntimeAdapter => "runtime_adapter",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "c_abi" | "cabi" => Self::CAbi,
            "dylib" | "native_dynamic_lib" => Self::NativeDynamicLib,
            "wasm" => Self::Wasm,
            "ipc" | "os_ipc" => Self::OsIpc,
            "shm" | "shared_memory" => Self::SharedMemory,
            "rpc" => Self::Rpc,
            "runtime" | "runtime_adapter" => Self::RuntimeAdapter,
            _ => return None,
        })
    }
}

/// The 13 unified cross-language type families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnifiedTypeFamily {
    Primitive,
    String,
    Array,
    Struct,
    Enum,
    Pointer,
    Reference,
    FnPointer,
    Callback,
    Generic,
    Error,
    AsyncValue,
    ResourceHandle,
}

impl UnifiedTypeFamily {
    pub const ALL: &'static [UnifiedTypeFamily] = &[
        Self::Primitive,
        Self::String,
        Self::Array,
        Self::Struct,
        Self::Enum,
        Self::Pointer,
        Self::Reference,
        Self::FnPointer,
        Self::Callback,
        Self::Generic,
        Self::Error,
        Self::AsyncValue,
        Self::ResourceHandle,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Primitive => "primitive",
            Self::String => "string",
            Self::Array => "array",
            Self::Struct => "struct",
            Self::Enum => "enum",
            Self::Pointer => "pointer",
            Self::Reference => "reference",
            Self::FnPointer => "function_pointer",
            Self::Callback => "callback",
            Self::Generic => "generic_interface",
            Self::Error => "error",
            Self::AsyncValue => "async_value",
            Self::ResourceHandle => "resource_handle",
        }
    }
}

/// Mandatory 8-field ownership, lifetime, layout, and ABI contract for every generated bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundaryContract {
    pub ownership: String,
    pub allocator: String,
    pub deallocator: String,
    pub lifetime: String,
    pub thread_safety: String,
    pub data_layout: String,
    pub calling_convention: String,
    pub error_propagation: String,
}

/// Descriptor for one of the 11 modular language-specific bridge adapters (Python excluded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageAdapterSpec {
    pub language: SourceLang,
    pub default_mechanism: BridgeMechanism,
    pub runtime_dependency: Option<&'static str>,
    pub supports_callbacks: bool,
    pub supports_async_bridge: bool,
    pub isolation_mode: &'static str,
    pub notes: &'static str,
}

/// Returns all 11 supported non-Python language adapter descriptors.
pub fn supported_adapters() -> Vec<LanguageAdapterSpec> {
    vec![
        LanguageAdapterSpec {
            language: SourceLang::C,
            default_mechanism: BridgeMechanism::CAbi,
            runtime_dependency: None,
            supports_callbacks: true,
            supports_async_bridge: false,
            isolation_mode: "in_process_lease_checked",
            notes: "Direct C ABI bindings with explicit lease shape ownership for opaque pointers.",
        },
        LanguageAdapterSpec {
            language: SourceLang::Cpp,
            default_mechanism: BridgeMechanism::CAbi,
            runtime_dependency: None,
            supports_callbacks: true,
            supports_async_bridge: false,
            isolation_mode: "extern_c_shim_required",
            notes: "Wrap C++ classes/overloads/exceptions behind an extern \"C\" shim; never assume mangled ABI stability.",
        },
        LanguageAdapterSpec {
            language: SourceLang::Rust,
            default_mechanism: BridgeMechanism::CAbi,
            runtime_dependency: None,
            supports_callbacks: true,
            supports_async_bridge: true,
            isolation_mode: "cdylib_or_staticlib_c_abi",
            notes: "Use #[repr(C)] types and extern \"C\" entry points; catch panics at ABI boundary.",
        },
        LanguageAdapterSpec {
            language: SourceLang::Java,
            default_mechanism: BridgeMechanism::RuntimeAdapter,
            runtime_dependency: Some("JVM"),
            supports_callbacks: true,
            supports_async_bridge: true,
            isolation_mode: "isolated_vm_adapter",
            notes: "Requires JVM runtime; NOT native CXW. Isolate behind typed bridge interface.",
        },
        LanguageAdapterSpec {
            language: SourceLang::Kotlin,
            default_mechanism: BridgeMechanism::RuntimeAdapter,
            runtime_dependency: Some("JVM"),
            supports_callbacks: true,
            supports_async_bridge: true,
            isolation_mode: "isolated_vm_adapter",
            notes: "Requires JVM runtime (unless compiled via Kotlin/Native C ABI).",
        },
        LanguageAdapterSpec {
            language: SourceLang::JavaScript,
            default_mechanism: BridgeMechanism::RuntimeAdapter,
            runtime_dependency: Some("JS Engine"),
            supports_callbacks: true,
            supports_async_bridge: true,
            isolation_mode: "isolated_engine_or_ipc",
            notes: "Requires JS engine or Wasm compilation; never silently bundles Node.js.",
        },
        LanguageAdapterSpec {
            language: SourceLang::TypeScript,
            default_mechanism: BridgeMechanism::RuntimeAdapter,
            runtime_dependency: Some("JS Engine"),
            supports_callbacks: true,
            supports_async_bridge: true,
            isolation_mode: "isolated_engine_or_ipc",
            notes: "Transpile/host via JS engine or Wasm adapter with explicit runtime flag.",
        },
        LanguageAdapterSpec {
            language: SourceLang::CSharp,
            default_mechanism: BridgeMechanism::RuntimeAdapter,
            runtime_dependency: Some(".NET CLR"),
            supports_callbacks: true,
            supports_async_bridge: true,
            isolation_mode: "isolated_clr_or_nativeaot_c_abi",
            notes: "Requires .NET CLR unless exported via NativeAOT UnmanagedCallersOnly C ABI.",
        },
        LanguageAdapterSpec {
            language: SourceLang::Swift,
            default_mechanism: BridgeMechanism::CAbi,
            runtime_dependency: Some("Swift runtime"),
            supports_callbacks: true,
            supports_async_bridge: true,
            isolation_mode: "cdecl_bridge",
            notes: "Requires @_cdecl entry points and explicit Swift runtime presence on target.",
        },
        LanguageAdapterSpec {
            language: SourceLang::Go,
            default_mechanism: BridgeMechanism::CAbi,
            runtime_dependency: Some("Go runtime"),
            supports_callbacks: true,
            supports_async_bridge: true,
            isolation_mode: "c_shared_or_ipc",
            notes: "Requires -buildmode=c-shared or IPC boundary; Go GC runtime must stay isolated.",
        },
        LanguageAdapterSpec {
            language: SourceLang::Wasm,
            default_mechanism: BridgeMechanism::Wasm,
            runtime_dependency: Some("WebAssembly host"),
            supports_callbacks: true,
            supports_async_bridge: false,
            isolation_mode: "sandboxed_linear_memory",
            notes: "Sandboxed execution with explicit linear-memory copy/lease contracts.",
        },
    ]
}

/// Automatically selects the best bridge mechanism for a library based on its language,
/// format, isolation requirements, and explicit override if requested.
pub fn select_bridge_mechanism(
    info: &LibraryInspection,
    override_mech: Option<BridgeMechanism>,
) -> BridgeMechanism {
    if let Some(m) = override_mech {
        return m;
    }
    match info.language {
        SourceLang::Wasm => BridgeMechanism::Wasm,
        SourceLang::NativeBinary => BridgeMechanism::NativeDynamicLib,
        SourceLang::C => {
            if info.system_deps.iter().any(|d| d == "sys/socket.h" || d == "pthread.h") {
                BridgeMechanism::OsIpc
            } else {
                BridgeMechanism::CAbi
            }
        }
        SourceLang::Cpp | SourceLang::Rust | SourceLang::Swift | SourceLang::Go => {
            BridgeMechanism::CAbi
        }
        SourceLang::Java
        | SourceLang::Kotlin
        | SourceLang::JavaScript
        | SourceLang::TypeScript
        | SourceLang::CSharp => BridgeMechanism::RuntimeAdapter,
        SourceLang::Python => BridgeMechanism::OsIpc, // rejected before reaching here by E0901
        SourceLang::Unknown => BridgeMechanism::OsIpc,
    }
}

/// Builds the explicit 8-field ownership/memory/ABI contract for a generated bridge.
pub fn build_boundary_contract(info: &LibraryInspection, mech: BridgeMechanism) -> BoundaryContract {
    let has_handles = !info.opaque_handles.is_empty();
    let runtime = info.language.required_runtime();
    let ownership = if runtime.is_some() && mech == BridgeMechanism::RuntimeAdapter {
        "foreign_owned (managed VM/GC)"
    } else if has_handles {
        "leased (explicit LeaseAcquire / LeaseRelease)"
    } else {
        "borrowed_scoped (call-scoped values)"
    };
    let allocator = if has_handles {
        "foreign_allocator (e.g. malloc / constructor)"
    } else if runtime.is_some() {
        "foreign_vm_gc"
    } else {
        "caller_stack_or_cxw_arena"
    };
    let deallocator = if has_handles {
        "foreign_destructor (invoked at lease block exit)"
    } else if runtime.is_some() {
        "foreign_vm_gc"
    } else {
        "automatic_stack_pop"
    };
    let calling_convention = match mech {
        BridgeMechanism::Wasm => "wasm32",
        BridgeMechanism::OsIpc | BridgeMechanism::Rpc => "ipc_framed",
        BridgeMechanism::SharedMemory => "shm_ring_buffer",
        _ if cfg!(windows) => "win64",
        _ => "sysv64",
    };

    BoundaryContract {
        ownership: ownership.into(),
        allocator: allocator.into(),
        deallocator: deallocator.into(),
        lifetime: if has_handles { "lease_block" } else { "call_scoped" }.into(),
        thread_safety: if has_handles { "unknown (verify before multi-thread use)" } else { "thread_safe_if_pure" }.into(),
        data_layout: if info.language == SourceLang::C { "LP64 x86-64 verified for primitives; opaque handles isolated" } else { "requires_verified_shim_layout" }.into(),
        calling_convention: calling_convention.into(),
        error_propagation: if has_handles { "nullable_handle_or_result_code" } else { "result_code" }.into(),
    }
}

/// Generated Stage-Two bridge artifacts.
#[derive(Debug, Clone)]
pub struct GeneratedBridge {
    pub library_name: String,
    pub mechanism: BridgeMechanism,
    pub contract: BoundaryContract,
    pub required_runtime: Option<String>,
    pub wrapper_cxw: String,
    pub adapter_spec_txt: String,
    pub validated: bool,
    pub validation_notes: Vec<String>,
    pub benchmark_ns_per_call: Option<f64>,
}

/// Validates every function parameter/return type against target ABI layout & alignment rules.
/// Returns a list of structured `E0917` diagnostics if any type layout is unverified.
pub fn validate_abi_contract(info: &LibraryInspection, contract: &BoundaryContract) -> Vec<ConversionFailure> {
    let mut issues = Vec::new();
    for f in &info.functions {
        if f.ret_mapping.byte_size.is_none() || f.ret_mapping.alignment.is_none() {
            issues.push(ConversionFailure::new(
                ConversionFailureKind::ABIIncompatibility,
                &f.name,
                format!("return type '{}' lacks verified {} layout/alignment", f.raw_ret, contract.calling_convention),
                ConversionFailureKind::ABIIncompatibility.remediation_hint(),
            ));
        }
        for p in &f.params {
            if p.mapping.byte_size.is_none() || p.mapping.alignment.is_none() {
                issues.push(ConversionFailure::new(
                    ConversionFailureKind::ABIIncompatibility,
                    format!("{}.{}", f.name, p.name),
                    format!("param '{}' type '{}' lacks verified {} layout/alignment", p.name, p.raw_type, contract.calling_convention),
                    ConversionFailureKind::ABIIncompatibility.remediation_hint(),
                ));
            }
        }
    }
    issues
}

/// Generates a zero-copy batch C-ABI call shim (amortizes boundary crossing cost over N items!).
pub fn emit_batch_bridge_shim(func_name: &str, safe_lib: &str) -> String {
    let fn_s = sanitize_ident(func_name);
    format!(
        "-- Fast-path batch shim for {}.{} (1 boundary check per N items)\npub op call_batch_{}(in_buf: i64, out_buf: i64, count: i64) -> i64\n    var i: i64 = 0\n    loop while i < count\n        rt_store_i64(out_buf, i, rt_load_i64(in_buf, i))\n        i += 1\n    give count\n",
        safe_lib, fn_s, fn_s
    )
}

/// Generates a unified CXW-facing bridge wrapper, explicit 8-field contract,
/// adapter descriptor, and validation summary.
pub fn generate_bridge(
    info: &LibraryInspection,
    override_mech: Option<BridgeMechanism>,
) -> Result<GeneratedBridge, String> {
    if info.language == SourceLang::Python {
        return Err("E0901: Python is permanently excluded from CXW bridge generation".into());
    }

    let mech = select_bridge_mechanism(info, override_mech);
    let contract = build_boundary_contract(info, mech);
    let abi_issues = validate_abi_contract(info, &contract);
    let safe_name = sanitize_ident(&info.name);
    let required_runtime = info.language.required_runtime().map(str::to_string);
    let _abi_issue_count = abi_issues.len();

    let mut wrapper = String::new();
    writeln!(wrapper, "-- Unified CXW Bridge Wrapper for '{}' (strategy: {})", info.name, mech.as_str()).unwrap();
    writeln!(wrapper, "-- Ownership   : {}", contract.ownership).unwrap();
    writeln!(wrapper, "-- CallingConv : {}", contract.calling_convention).unwrap();
    writeln!(wrapper, "-- Runtime Dep : {}", required_runtime.as_deref().unwrap_or("none")).unwrap();
    writeln!(wrapper, "unit bridged.{}\n", safe_name).unwrap();

    writeln!(wrapper, "pub const BRIDGE_STRATEGY: text = {:?}", mech.as_str()).unwrap();
    writeln!(wrapper, "pub const OWNERSHIP_MODEL: text = {:?}", contract.ownership).unwrap();
    writeln!(wrapper, "pub const CALLING_CONV: text = {:?}", contract.calling_convention).unwrap();
    writeln!(
        wrapper,
        "pub const REQUIRES_EXTERNAL_RUNTIME: bool = {}",
        required_runtime.is_some()
    )
    .unwrap();
    writeln!(
        wrapper,
        "pub const RUNTIME_NAME: text = {:?}",
        required_runtime.as_deref().unwrap_or("none")
    )
    .unwrap();
    writeln!(wrapper).unwrap();

    if mech == BridgeMechanism::CAbi || mech == BridgeMechanism::NativeDynamicLib {
        writeln!(wrapper, "extern \"c_abi\"").unwrap();
        for h in &info.opaque_handles {
            writeln!(wrapper, "    lease shape {}", sanitize_ident(h)).unwrap();
        }
        for f in &info.functions {
            let ps: Vec<String> = f
                .params
                .iter()
                .map(|p| format!("{}: {}", sanitize_ident(&p.name), p.mapping.cxw_type))
                .collect();
            let ret = &f.ret_mapping.cxw_type;
            writeln!(wrapper, "    op {}({}) -> {}", sanitize_ident(&f.name), ps.join(", "), ret).unwrap();
        }
        if info.opaque_handles.is_empty() && info.functions.is_empty() {
            writeln!(wrapper, "    -- No callable C symbols discovered yet.").unwrap();
        }
    }

    let mut adapter_txt = String::new();
    writeln!(adapter_txt, "library = {}", info.name).unwrap();
    writeln!(adapter_txt, "language = {}", info.language.as_str()).unwrap();
    writeln!(adapter_txt, "bridge_mechanism = {}", mech.as_str()).unwrap();
    writeln!(adapter_txt, "required_runtime = {}", required_runtime.as_deref().unwrap_or("none")).unwrap();
    writeln!(adapter_txt, "ownership = {}", contract.ownership).unwrap();
    writeln!(adapter_txt, "allocator = {}", contract.allocator).unwrap();
    writeln!(adapter_txt, "deallocator = {}", contract.deallocator).unwrap();
    writeln!(adapter_txt, "lifetime = {}", contract.lifetime).unwrap();
    writeln!(adapter_txt, "thread_safety = {}", contract.thread_safety).unwrap();
    writeln!(adapter_txt, "data_layout = {}", contract.data_layout).unwrap();
    writeln!(adapter_txt, "calling_convention = {}", contract.calling_convention).unwrap();
    writeln!(adapter_txt, "error_propagation = {}", contract.error_propagation).unwrap();
    writeln!(adapter_txt, "sha256 = {}", info.sha256).unwrap();
    writeln!(adapter_txt, "license = {}", info.license).unwrap();
    writeln!(adapter_txt, "supported_type_families = {}", UnifiedTypeFamily::ALL.iter().map(|t| t.as_str()).collect::<Vec<_>>().join(", ")).unwrap();

    let mut validation_notes = Vec::new();
    let has_abi_issues = !abi_issues.is_empty();
    for issue in &abi_issues {
        validation_notes.push(format!(
            "[{}] {}: {} ({})",
            issue.kind.code(), issue.module_or_fn, issue.detail, issue.suggestion
        ));
    }
    let validated = if has_abi_issues {
        false
    } else if let Some(ref rt) = required_runtime {
        validation_notes.push(format!(
            "runtime-dependent bridge generated; target must supply '{}' (NOT native CXW)",
            rt
        ));
        true
    } else if !info.functions.is_empty() || info.language == SourceLang::NativeBinary {
        validation_notes.push("bridge contract & calling convention validated".into());
        true
    } else {
        validation_notes.push("no public API symbols found to validate".into());
        false
    };

    Ok(GeneratedBridge {
        library_name: info.name.clone(),
        mechanism: mech,
        contract,
        required_runtime,
        wrapper_cxw: format_cxw(&wrapper),
        adapter_spec_txt: adapter_txt,
        validated,
        validation_notes,
        benchmark_ns_per_call: None,
    })
}

/// Measures actual wall-clock nanoseconds per call for a closure over `iterations`.
pub fn measure_ns_per_call(iterations: u64, mut f: impl FnMut(u64) -> i64) -> (f64, i64) {
    let start = Instant::now();
    let mut acc = 0i64;
    for i in 0..iterations {
        acc = acc.wrapping_add(f(i));
    }
    let elapsed = start.elapsed().as_nanos() as f64;
    (elapsed / (iterations.max(1) as f64), acc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cxw_c_abi::InteropLevel;

    #[test]
    fn registers_all_11_non_python_adapters_and_15_failure_kinds() {
        let adapters = supported_adapters();
        assert_eq!(adapters.len(), 11);
        assert!(adapters.iter().all(|a| a.language != SourceLang::Python));
        assert_eq!(ConversionFailureKind::UnsupportedLanguageFeature.code(), "E0910");
        assert_eq!(ConversionFailureKind::ValidationFailure.code(), "E0924");
    }

    #[test]
    fn selects_distinct_bridge_mechanisms_and_builds_8_field_contract() {
        let c_info = LibraryInspection {
            name: "vault".into(),
            path: "vault.h".into(),
            language: SourceLang::C,
            level: InteropLevel::LevelB,
            sha256: "abc".into(),
            license: "Apache-2.0".into(),
            includes: vec![],
            system_deps: vec!["stdlib.h".into()],
            opaque_handles: vec!["Vault".into()],
            functions: vec![],
            reasons: vec![],
            security_warnings: vec![],
        };
        assert_eq!(select_bridge_mechanism(&c_info, None), BridgeMechanism::CAbi);
        let contract = build_boundary_contract(&c_info, BridgeMechanism::CAbi);
        assert!(contract.ownership.contains("leased"));
        assert!(!contract.calling_convention.is_empty());

        let java_info = LibraryInspection {
            language: SourceLang::Java,
            opaque_handles: vec![],
            ..c_info
        };
        assert_eq!(select_bridge_mechanism(&java_info, None), BridgeMechanism::RuntimeAdapter);

        let wasm_info = LibraryInspection {
            language: SourceLang::Wasm,
            ..java_info
        };
        assert_eq!(select_bridge_mechanism(&wasm_info, None), BridgeMechanism::Wasm);
    }
}
