// ── Output formatting (jq-compatible pretty printing) ──────────────────────

use super::parser::JsonValue;

pub fn format_json(value: &JsonValue, indent: usize) -> String {
    let mut out = String::new();
    write_value(&mut out, value, indent, false);
    out
}

pub fn write_value(out: &mut String, value: &JsonValue, indent: usize, compact: bool) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => {
            if *b { out.push_str("true"); } else { out.push_str("false"); }
        }
        JsonValue::Number(s) => out.push_str(s),
        JsonValue::String(s) => write_string(out, s),
        JsonValue::Array(arr) => {
            if arr.is_empty() {
                out.push_str("[]");
                return;
            }
            if compact {
                out.push('[');
                for (i, v) in arr.iter().enumerate() {
                    if i > 0 { out.push(','); }
                    write_value(out, v, 0, true);
                }
                out.push(']');
            } else {
                out.push_str("[\n");
                let inner = indent + 2;
                for (i, v) in arr.iter().enumerate() {
                    for _ in 0..inner { out.push(' '); }
                    write_value(out, v, inner, false);
                    if i < arr.len() - 1 { out.push(','); }
                    out.push('\n');
                }
                for _ in 0..indent { out.push(' '); }
                out.push(']');
            }
        }
        JsonValue::Object(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return;
            }
            if compact {
                out.push('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 { out.push(','); }
                    write_string(out, k);
                    out.push(':');
                    write_value(out, v, 0, true);
                }
                out.push('}');
            } else {
                out.push_str("{\n");
                let inner = indent + 2;
                for (i, (k, v)) in pairs.iter().enumerate() {
                    for _ in 0..inner { out.push(' '); }
                    write_string(out, k);
                    out.push_str(": ");
                    write_value(out, v, inner, false);
                    if i < pairs.len() - 1 { out.push(','); }
                    out.push('\n');
                }
                for _ in 0..indent { out.push(' '); }
                out.push('}');
            }
        }
    }
}

pub fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            '\u{0009}' => out.push_str("\\t"),
            '\u{000a}' => out.push_str("\\n"),
            '\u{000d}' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
