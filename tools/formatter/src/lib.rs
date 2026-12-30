//! Canonical CXW source formatter (zero external dependencies).
//! Enforces LF line endings, 4-space indentation, stripped trailing whitespace,
//! collapsed excessive blank lines, and a single trailing newline.

/// Formats CXW source text into canonical layout.
pub fn format_cxw(source: &str) -> String {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    let mut blank_run = 0usize;
    let mut in_triple_quote = false;

    for raw_line in normalized.split('\n') {
        if in_triple_quote {
            out.push_str(raw_line);
            out.push('\n');
            let count = raw_line.matches("\"\"\"").count();
            if count % 2 == 1 {
                in_triple_quote = false;
            }
            blank_run = 0;
            continue;
        }

        let trimmed_end = raw_line.trim_end_matches([' ', '\t']);
        if trimmed_end.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() {
                out.push('\n');
            }
            continue;
        }
        blank_run = 0;

        // Expand any leading tabs to 4 spaces while preserving body content exactly.
        let mut idx = 0usize;
        let mut spaces = 0usize;
        let bytes = trimmed_end.as_bytes();
        while idx < bytes.len() {
            match bytes[idx] {
                b' ' => {
                    spaces += 1;
                    idx += 1;
                }
                b'\t' => {
                    spaces += 4;
                    idx += 1;
                }
                _ => break,
            }
        }
        let body = &trimmed_end[idx..];
        for _ in 0..spaces {
            out.push(' ');
        }
        out.push_str(body);
        out.push('\n');

        let triple_count = body.matches("\"\"\"").count();
        if triple_count % 2 == 1 {
            in_triple_quote = true;
        }
    }

    // Ensure exactly one trailing newline for non-empty files.
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_crlf_tabs_trailing_ws_and_blanks() {
        let messy = "unit demo\r\n\r\n\r\nop main() -> i32   \r\n\tgive 0  \r\n\r\n\r\n";
        let expected = "unit demo\n\nop main() -> i32\n    give 0\n";
        assert_eq!(format_cxw(messy), expected);
        // Idempotent: formatting twice produces identical output.
        assert_eq!(format_cxw(&expected), expected);
    }

    #[test]
    fn preserves_triple_quoted_strings_verbatim() {
        let src = "bind s = \"\"\"\n  keep   spaces  \n\"\"\"\n";
        assert_eq!(format_cxw(src), src);
    }
}
