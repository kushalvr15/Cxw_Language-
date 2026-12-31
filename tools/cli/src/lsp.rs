//! Minimal zero-dependency stdio Language Server Protocol (LSP) server for CXW.
//! Implements `Content-Length` JSON-RPC framing in pure Rust `std` with live diagnostics
//! powered directly by CXW's lexer, parser, resolver, type, effect, and memory pipeline.

use cxw_diagnostics::{DiagnosticBag, Severity, SourceMap};
use cxw_effects::check_effects;
use cxw_memory::analyze_memory;
use cxw_parser::parse_source;
use cxw_resolver::{resolve_modules, ModuleInput};
use cxw_types::check_types;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;

pub fn run_lsp_stdio() -> ExitCode {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    while let Some(body) = read_lsp_message(&mut reader) {
        if let Some(reply) = handle_lsp_message(&body) {
            if write_lsp_message(&mut writer, &reply).is_err() {
                break;
            }
        }
        if body.contains("\"method\":\"exit\"") || body.contains("\"method\": \"exit\"") {
            break;
        }
    }
    ExitCode::SUCCESS
}

fn read_lsp_message<R: BufRead>(r: &mut R) -> Option<String> {
    let mut content_len: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let n = r.read_line(&mut line).ok()?;
        if n == 0 {
            return None;
        }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            break;
        }
        if let Some(val) = trimmed.strip_prefix("Content-Length:").or_else(|| trimmed.strip_prefix("content-length:")) {
            content_len = val.trim().parse::<usize>().ok();
        }
    }
    let len = content_len?;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn write_lsp_message<W: Write>(w: &mut W, json: &str) -> io::Result<()> {
    write!(w, "Content-Length: {}\r\n\r\n{}", json.len(), json)?;
    w.flush()
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn extract_json_string(body: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = body.find(&needle)?;
    let rest = body[idx + needle.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            '"' => return Some(out),
            c => out.push(c),
        }
    }
    None
}

fn extract_json_id(body: &str) -> String {
    let needle = "\"id\"";
    if let Some(idx) = body.find(needle) {
        let rest = body[idx + needle.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            let rest = rest.trim_start();
            let end = rest
                .find(|c: char| matches!(c, ',' | '}' | ' ' | '\n' | '\r'))
                .unwrap_or(rest.len());
            let tok = rest[..end].trim();
            if !tok.is_empty() {
                return tok.to_string();
            }
        }
    }
    "null".to_string()
}

pub fn handle_lsp_message(body: &str) -> Option<String> {
    let method = extract_json_string(body, "method")?;
    match method.as_str() {
        "initialize" => {
            let id = extract_json_id(body);
            Some(format!(
                r#"{{"jsonrpc":"2.0","id":{},"result":{{"capabilities":{{"textDocumentSync":1}},"serverInfo":{{"name":"cxw-lsp","version":"0.9.0"}}}}}}"#,
                id
            ))
        }
        "shutdown" => {
            let id = extract_json_id(body);
            Some(format!(r#"{{"jsonrpc":"2.0","id":{},"result":null}}"#, id))
        }
        "textDocument/didOpen" | "textDocument/didChange" => {
            let uri = extract_json_string(body, "uri").unwrap_or_else(|| "file:///untitled.cxw".into());
            let text = extract_json_string(body, "text").unwrap_or_default();
            Some(build_diagnostics_notification(&uri, &text))
        }
        _ => None,
    }
}

pub fn build_diagnostics_notification(uri: &str, text: &str) -> String {
    let mut sm = SourceMap::new();
    let mut diags = DiagnosticBag::new();
    let file_id = sm.add(uri, text);
    let parsed = parse_source(file_id, text);
    diags.extend(parsed.diagnostics);
    if !diags.has_errors() {
        let resolved = resolve_modules(vec![ModuleInput {
            fallback_name: uri.to_string(),
            program: parsed.program,
        }]);
        diags.extend(resolved.diagnostics.clone());
        let types = check_types(&resolved);
        diags.extend(types.diagnostics.clone());
        let effects = check_effects(&resolved, &types);
        diags.extend(effects.diagnostics);
        let mem = analyze_memory(&resolved, &types);
        diags.extend(mem.diagnostics);
    }

    let mut items = Vec::new();
    for d in diags.items() {
        let lc = sm.get(d.span.source).line_col(d.span.start);
        let (line, col) = (lc.line.saturating_sub(1), lc.col.saturating_sub(1));
        let sev = match d.severity {
            Severity::Error => 1,
            Severity::Warning => 2,
            Severity::Note => 3,
        };
        let msg = json_escape(&format!("[{}] {}", d.code, d.message));
        items.push(format!(
            r#"{{"range":{{"start":{{"line":{},"character":{}}},"end":{{"line":{},"character":{}}}}},"severity":{},"code":"{}","source":"cxw","message":"{}"}}"#,
            line,
            col,
            line,
            col + 1,
            sev,
            d.code,
            msg
        ));
    }

    format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{{"uri":"{}","diagnostics":[{}]}}}}"#,
        json_escape(uri),
        items.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_handles_initialize_and_publishes_diagnostics() {
        let init = handle_lsp_message(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#).unwrap();
        assert!(init.contains("\"cxw-lsp\""), "got: {}", init);

        let clean = handle_lsp_message(
            r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///ok.cxw","text":"unit ok\nop main() -> i32\n    give 0\n"}}}"#,
        )
        .unwrap();
        assert!(clean.contains("\"diagnostics\":[]"), "got: {}", clean);

        let broken = handle_lsp_message(
            r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///bad.cxw","text":"unit bad\nop main() -> i32\n    give missing_var\n"}}}"#,
        )
        .unwrap();
        assert!(broken.contains("E0301"), "got: {}", broken);
    }
}
