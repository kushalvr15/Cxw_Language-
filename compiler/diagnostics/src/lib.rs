//! CXW diagnostics engine: source tracking, spans, structured errors/warnings/notes,
//! and human-readable / JSON rendering without external dependencies.

use std::fmt;

/// Unique identifier for a loaded source file inside a [`SourceMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceId(pub u32);

/// Half-open byte span `[start, end)` within a specific source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    pub source: SourceId,
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub const fn new(source: SourceId, start: usize, end: usize) -> Self {
        Self { source, start, end }
    }

    pub const fn point(source: SourceId, offset: usize) -> Self {
        Self {
            source,
            start: offset,
            end: offset,
        }
    }

    /// Combines two spans from the same source file.
    pub fn join(self, other: Span) -> Span {
        debug_assert_eq!(self.source, other.source, "cannot join spans across files");
        Span {
            source: self.source,
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

/// 1-based line and column coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCol {
    pub line: usize,
    pub col: usize,
}

impl fmt::Display for LineCol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line, self.col)
    }
}

/// A loaded CXW source file with precomputed line-start byte offsets.
#[derive(Debug, Clone)]
pub struct SourceFile {
    pub id: SourceId,
    pub name: String,
    pub content: String,
    line_starts: Vec<usize>,
}

impl SourceFile {
    pub fn new(id: SourceId, name: impl Into<String>, content: impl Into<String>) -> Self {
        let name = name.into();
        let content = content.into();
        let mut line_starts = vec![0];
        for (idx, byte) in content.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(idx + 1);
            }
        }
        Self {
            id,
            name,
            content,
            line_starts,
        }
    }

    /// Resolves a byte offset to a 1-based `(line, col)` position (char-count column).
    pub fn line_col(&self, byte_offset: usize) -> LineCol {
        let clamped = byte_offset.min(self.content.len());
        let line_idx = match self.line_starts.binary_search(&clamped) {
            Ok(exact) => exact,
            Err(after) => after.saturating_sub(1),
        };
        let line_start = self.line_starts[line_idx];
        let slice = self.content.get(line_start..clamped).unwrap_or("");
        let col = slice.chars().count() + 1;
        LineCol {
            line: line_idx + 1,
            col,
        }
    }

    /// Returns the text of a 1-based line without trailing `\r` or `\n`.
    pub fn line_text(&self, line: usize) -> &str {
        if line == 0 || line > self.line_starts.len() {
            return "";
        }
        let start = self.line_starts[line - 1];
        let end = if line < self.line_starts.len() {
            self.line_starts[line]
        } else {
            self.content.len()
        };
        self.content[start..end]
            .trim_end_matches('\n')
            .trim_end_matches('\r')
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }
}

/// Registry owning all source files compiled in a session.
#[derive(Debug, Default)]
pub struct SourceMap {
    files: Vec<SourceFile>,
}

impl SourceMap {
    pub fn new() -> Self {
        Self { files: Vec::new() }
    }

    pub fn add(&mut self, name: impl Into<String>, content: impl Into<String>) -> SourceId {
        let id = SourceId(self.files.len() as u32);
        self.files.push(SourceFile::new(id, name, content));
        id
    }

    pub fn get(&self, id: SourceId) -> &SourceFile {
        &self.files[id.0 as usize]
    }
}

/// Diagnostic severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
        }
    }
}

/// A structured compiler diagnostic.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub span: Span,
    pub message: String,
    pub root_cause: Option<String>,
    pub suggestion: Option<String>,
    pub notes: Vec<(Option<Span>, String)>,
}

impl Diagnostic {
    pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Error,
            span,
            message: message.into(),
            root_cause: None,
            suggestion: None,
            notes: Vec::new(),
        }
    }

    pub fn warning(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Warning,
            span,
            message: message.into(),
            root_cause: None,
            suggestion: None,
            notes: Vec::new(),
        }
    }

    pub fn note(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Note,
            span,
            message: message.into(),
            root_cause: None,
            suggestion: None,
            notes: Vec::new(),
        }
    }

    pub fn with_root_cause(mut self, cause: impl Into<String>) -> Self {
        self.root_cause = Some(cause.into());
        self
    }

    pub fn with_suggestion(mut self, suggestion: impl Into<String>) -> Self {
        self.suggestion = Some(suggestion.into());
        self
    }

    pub fn with_note(mut self, span: Option<Span>, note: impl Into<String>) -> Self {
        self.notes.push((span, note.into()));
        self
    }

    /// Renders a multi-line human-readable diagnostic with source context.
    pub fn render_human(&self, sources: &SourceMap) -> String {
        let file = sources.get(self.span.source);
        let start_lc = file.line_col(self.span.start);
        let end_lc = file.line_col(self.span.end.max(self.span.start));
        let line_num_str = start_lc.line.to_string();
        let gutter = " ".repeat(line_num_str.len());

        let mut out = String::new();
        out.push_str(&format!(
            "{}[{}]: {}\n",
            self.severity.as_str(),
            self.code,
            self.message
        ));
        out.push_str(&format!(
            " {}--> {}:{}:{}\n",
            gutter, file.name, start_lc.line, start_lc.col
        ));

        let line_text = file.line_text(start_lc.line);
        out.push_str(&format!(" {} |\n", gutter));
        out.push_str(&format!(" {} | {}\n", line_num_str, line_text));

        let caret_offset = start_lc.col.saturating_sub(1);
        let underline_len = if end_lc.line == start_lc.line && end_lc.col > start_lc.col {
            end_lc.col - start_lc.col
        } else {
            1
        };
        out.push_str(&format!(
            " {} | {}{}\n",
            gutter,
            " ".repeat(caret_offset),
            "^".repeat(underline_len)
        ));

        if let Some(ref cause) = self.root_cause {
            out.push_str(&format!(" {} = cause: {}\n", gutter, cause));
        }
        if let Some(ref suggestion) = self.suggestion {
            out.push_str(&format!(" {} = help: {}\n", gutter, suggestion));
        }
        for (note_span, note_msg) in &self.notes {
            if let Some(ns) = note_span {
                let nfile = sources.get(ns.source);
                let nlc = nfile.line_col(ns.start);
                out.push_str(&format!(
                    " {} = note ({}:{}:{}): {}\n",
                    gutter, nfile.name, nlc.line, nlc.col, note_msg
                ));
            } else {
                out.push_str(&format!(" {} = note: {}\n", gutter, note_msg));
            }
        }
        out
    }

    /// Renders a single JSON object (no external serde dependency).
    pub fn render_json(&self, sources: &SourceMap) -> String {
        let file = sources.get(self.span.source);
        let start_lc = file.line_col(self.span.start);
        let end_lc = file.line_col(self.span.end.max(self.span.start));

        let cause_json = match &self.root_cause {
            Some(c) => format!("\"{}\"", json_escape(c)),
            None => "null".to_string(),
        };
        let suggestion_json = match &self.suggestion {
            Some(s) => format!("\"{}\"", json_escape(s)),
            None => "null".to_string(),
        };
        let notes_json: Vec<String> = self
            .notes
            .iter()
            .map(|(ns, msg)| match ns {
                Some(s) => {
                    let nf = sources.get(s.source);
                    let nlc = nf.line_col(s.start);
                    format!(
                        "{{\"file\":\"{}\",\"line\":{},\"column\":{},\"message\":\"{}\"}}",
                        json_escape(&nf.name),
                        nlc.line,
                        nlc.col,
                        json_escape(msg)
                    )
                }
                None => format!(
                    "{{\"file\":null,\"line\":null,\"column\":null,\"message\":\"{}\"}}",
                    json_escape(msg)
                ),
            })
            .collect();

        format!(
            "{{\"code\":\"{}\",\"severity\":\"{}\",\"file\":\"{}\",\"line\":{},\"column\":{},\"end_line\":{},\"end_column\":{},\"message\":\"{}\",\"root_cause\":{},\"suggestion\":{},\"notes\":[{}]}}",
            json_escape(self.code),
            self.severity.as_str(),
            json_escape(&file.name),
            start_lc.line,
            start_lc.col,
            end_lc.line,
            end_lc.col,
            json_escape(&self.message),
            cause_json,
            suggestion_json,
            notes_json.join(",")
        )
    }
}

/// Collection of diagnostics emitted during compilation.
#[derive(Debug, Default, Clone)]
pub struct DiagnosticBag {
    items: Vec<Diagnostic>,
}

impl DiagnosticBag {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.items.push(diagnostic);
    }

    pub fn extend(&mut self, other: DiagnosticBag) {
        self.items.extend(other.items);
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn items(&self) -> &[Diagnostic] {
        &self.items
    }

    pub fn error_count(&self) -> usize {
        self.items
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.items
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }

    pub fn has_errors(&self) -> bool {
        self.error_count() > 0
    }

    pub fn render_all_human(&self, sources: &SourceMap) -> String {
        self.items
            .iter()
            .map(|d| d.render_human(sources))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn render_all_json(&self, sources: &SourceMap) -> String {
        let entries: Vec<String> = self.items.iter().map(|d| d.render_json(sources)).collect();
        format!("[{}]", entries.join(","))
    }
}

/// Computes Levenshtein edit distance between two ASCII/UTF-8 strings (zero external deps).
pub fn levenshtein_distance(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    if av.is_empty() {
        return bv.len();
    }
    if bv.is_empty() {
        return av.len();
    }
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    let mut curr = vec![0usize; bv.len() + 1];
    for (i, &ac) in av.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in bv.iter().enumerate() {
            let cost = if ac == bc { 0 } else { 1 };
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[bv.len()]
}

/// Finds the closest candidate matching `query` within a conservative typo threshold.
pub fn suggest_similar<'a>(query: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    if query.is_empty() {
        return None;
    }
    let max_dist = match query.len() {
        1..=3 => 1,
        4..=7 => 2,
        _ => (query.len() / 3).min(4),
    };
    let q_low = query.to_ascii_lowercase();
    let mut best: Option<(usize, &'a str)> = None;
    for cand in candidates {
        if cand == query {
            continue;
        }
        let d = levenshtein_distance(&q_low, &cand.to_ascii_lowercase());
        if d > 0 && d <= max_dist {
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, cand));
            }
        }
    }
    best.map(|(_, s)| s)
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_col_resolves_lf_and_crlf() {
        let mut sm = SourceMap::new();
        let id = sm.add("test.cxw", "unit a\r\nbind x = 1\nbind y = 2");
        let file = sm.get(id);
        assert_eq!(file.line_col(0), LineCol { line: 1, col: 1 });
        assert_eq!(file.line_col(8), LineCol { line: 2, col: 1 });
        assert_eq!(file.line_col(13), LineCol { line: 2, col: 6 });
        assert_eq!(file.line_text(1), "unit a");
        assert_eq!(file.line_text(2), "bind x = 1");
        assert_eq!(file.line_text(3), "bind y = 2");
    }

    #[test]
    fn human_and_json_render_contain_context() {
        let mut sm = SourceMap::new();
        let id = sm.add("sample.cxw", "bind x = @\n");
        let diag = Diagnostic::error("E0102", Span::new(id, 9, 10), "unexpected symbol")
            .with_root_cause("symbol has no standalone meaning")
            .with_suggestion("remove the symbol or attach it to an attribute")
            .with_note(None, "attributes must precede a declaration");
        let human = diag.render_human(&sm);
        assert!(human.contains("error[E0102]"));
        assert!(human.contains("sample.cxw:1:10"));
        assert!(human.contains("cause:"));
        assert!(human.contains("help:"));
        assert!(human.contains("note:"));

        let json = diag.render_json(&sm);
        assert!(json.contains("\"code\":\"E0102\""));
        assert!(json.contains("\"line\":1"));
        assert!(json.contains("\"column\":10"));
    }
}
