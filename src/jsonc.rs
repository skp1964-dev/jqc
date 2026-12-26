// ── JSONC comment pre-processing (string-aware) ─────────────────────────────

/// Strip `//` line comments and `/* */` block comments from JSON input.
/// Comments inside strings are NOT stripped.
pub fn strip_jsonc_comments(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut i = 0;
    let n = chars.len();

    while i < n {
        // If we're inside a string, copy until the closing quote (handling escapes)
        if chars[i] == '"' {
            out.push('"');
            i += 1;
            while i < n {
                if chars[i] == '\\' && i + 1 < n {
                    out.push(chars[i]);
                    out.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    out.push('"');
                    i += 1;
                    break;
                }
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }

        // Check for comment start (outside strings)
        if i + 1 < n && chars[i] == '/' && chars[i + 1] == '/' {
            // Line comment: skip to end of line
            i += 2;
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < n && chars[i] == '/' && chars[i + 1] == '*' {
            // Block comment: skip to */
            i += 2;
            while i + 1 < n && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            if i + 1 < n {
                i += 2; // skip */
            } else {
                i = n; // unterminated block comment: consume to EOF
            }
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}
