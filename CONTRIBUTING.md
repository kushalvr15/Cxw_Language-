# Contributing to CXW

## Engineering Rules
1. **Never introduce Python** anywhere in the repository, build scripts, tests, tooling, or interop.
2. **Keep bootstrap crates minimal**: do not add external crates to `Cargo.toml` without explicit architectural approval documenting purpose, license, size, and independence impact.
3. **No fake implementations**: do not commit stubbed/mocked compiler phases or claim unfinished features are complete.
4. **Test valid and invalid inputs**: every lexer, parser, diagnostic, or language feature requires both positive and negative tests.
5. **Keep CLI and docs PowerShell-compatible** alongside Linux/macOS shells.
6. **Run `cargo test` before every commit** and keep warnings clean.
