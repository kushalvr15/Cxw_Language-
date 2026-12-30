# CXW Security & Supply-Chain Model (`v0.1`)

1. **Zero Automatic Execution**: `cxw inspect`, `cxw bind`, `cxw convert`, and `cxw add` never automatically execute imported foreign code or build scripts.
2. **Allowlisted Native Bindings (`E0903`)**: `cxw bind` requires an explicit entry under `[bindings]` in `cxw.toml` unless `--allow-unlisted` is passed deliberately.
3. **Explicit Unsafe Boundaries (`E0501`)**: Calling any `extern "c_abi"` function requires declaring `with unsafe_abi` on the calling CXW operation.
4. **Lease-Scoped Foreign Ownership (`E0605`)**: Opaque foreign handles (`lease shape`) are tracked statically and released deterministically via `LeaseRelease`.
5. **SHA-256 Integrity Verification**: Every imported library's FIPS 180-4 SHA-256 digest is recorded in `metadata/hashes.txt` and `cxw.toml`, verifiable via `cxw verify`.
6. **Path Traversal Protection**: `cxw.toml` manifest entries and `cxw new` project names reject absolute paths and `..` traversal segments.
7. **License Inspection**: Source license headers (`MIT`, `Apache-2.0`, `BSD`, `GPL`, `Unknown`) are inspected and surfaced before approval.
8. **Zero-Python Independence (`E0901`)**: Python sources, bytecode, and packages are rejected at inspection, conversion, add, and CI test gates.
