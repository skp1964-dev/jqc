// ── Multi-format support (YAML, TOML, CBOR, XML) ────────────────────────────
//
// jqc extends jq with `--from <format>` and `--to <format>` flags, mirroring
// the design of `jaq` (https://github.com/01mf02/jaq). Each format is mapped
// to and from the crate's native `JsonValue`.
//
// Reference semantics (verified against `jaq 3.2.0`):
//   * XML uses the canonical "tac" representation:
//       element -> {"t": tag, "a"?: attributes, "c"?: children}
//     with `xmldecl`, `comment`, `pi`, `doctype`, and `cdata` emitted as
//     stream items / children of the same shape.
//   * TOML uses the `toml` crate (same as jaq), so numbers normalise
//     identically and table/array-of-table layout matches.
//   * YAML uses `serde_yaml`; structure, types, and key order are preserved.
//     Non-canonical number spellings (e.g. `1.50` -> `1.5`) and the exact
//     block-sequence indentation may differ from jaq's `saphyr`-based emitter.
//   * CBOR uses `ciborium`; byte strings map to arrays of integers and tags
//     are unwrapped, which is a deliberate, sensible extension over jaq.

use crate::parser::JsonValue;

// ── Format enumeration ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Raw,
    Raw0,
    Json,
    Cbor,
    Yaml,
    Toml,
    Xml,
    Csv,
    Tsv,
}

impl Format {
    /// Parse a `--from` / `--to` CLI argument into a `Format`.
    pub fn parse(s: &str) -> Result<Format, String> {
        match s {
            "raw" => Ok(Format::Raw),
            "raw0" => Ok(Format::Raw0),
            "json" => Ok(Format::Json),
            "cbor" => Ok(Format::Cbor),
            "yaml" | "yml" => Ok(Format::Yaml),
            "toml" => Ok(Format::Toml),
            "xml" => Ok(Format::Xml),
            "csv" => Ok(Format::Csv),
            "tsv" => Ok(Format::Tsv),
            other => Err(format!(
                "unknown format `{other}` (possible values: raw, raw0, json, cbor, yaml, toml, xml, csv, tsv)"
            )),
        }
    }

    /// Determine a format from a file extension (used for `--from`/`--to` auto-detection).
    #[allow(dead_code)]
    pub fn determine(path: &std::path::Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "json" => Some(Format::Json),
            "cbor" => Some(Format::Cbor),
            "yaml" | "yml" => Some(Format::Yaml),
            "toml" => Some(Format::Toml),
            "xml" => Some(Format::Xml),
            "csv" => Some(Format::Csv),
            "tsv" => Some(Format::Tsv),
            _ => None,
        }
    }
}

// ── Float formatting (matches jaq's f64 -> string rendering) ────────────────
//
// jaq renders an f64 by expanding it to its shortest decimal form and, when
// that form contains no decimal point or exponent, appending `.0`. This makes
// TOML/CBOR `1.0` stay `1.0` while `1e10` becomes `10000000000.0`.

pub fn format_f64(f: f64) -> String {
    if f.is_nan() {
        return "null".to_string();
    }
    if f.is_infinite() {
        return if f.is_sign_negative() {
            "null".to_string()
        } else {
            "null".to_string()
        };
    }
    let s = format!("{}", f);
    if !s.contains('.') && !s.contains('e') && !s.contains('E') {
        format!("{s}.0")
    } else {
        s
    }
}

// ── YAML ────────────────────────────────────────────────────────────────────

fn yaml_key_to_string(k: &serde_yaml::Value) -> Result<String, String> {
    match k {
        serde_yaml::Value::String(s) => Ok(s.clone()),
        serde_yaml::Value::Number(n) => Ok(n.to_string()),
        serde_yaml::Value::Bool(b) => Ok(b.to_string()),
        serde_yaml::Value::Null => Ok("null".to_string()),
        other => Err(format!("unsupported YAML mapping key: {other:?}")),
    }
}

fn yaml_to_json(v: serde_yaml::Value) -> Result<JsonValue, String> {
    Ok(match v {
        serde_yaml::Value::Null => JsonValue::Null,
        serde_yaml::Value::Bool(b) => JsonValue::Bool(b),
        serde_yaml::Value::Number(n) => JsonValue::Number(n.to_string()),
        serde_yaml::Value::String(s) => JsonValue::String(s),
        serde_yaml::Value::Sequence(seq) => JsonValue::Array(
            seq.into_iter()
                .map(yaml_to_json)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        serde_yaml::Value::Mapping(map) => {
            let mut pairs = Vec::with_capacity(map.len());
            for (k, val) in map {
                pairs.push((yaml_key_to_string(&k)?, yaml_to_json(val)?));
            }
            JsonValue::Object(pairs)
        }
        serde_yaml::Value::Tagged(t) => yaml_to_json((*t).value)?,
    })
}

fn json_to_yaml(v: &JsonValue) -> Result<serde_yaml::Value, String> {
    Ok(match v {
        JsonValue::Null => serde_yaml::Value::Null,
        JsonValue::Bool(b) => serde_yaml::Value::Bool(*b),
        JsonValue::Number(s) => {
            if let Ok(i) = s.parse::<i64>() {
                serde_yaml::Value::Number(serde_yaml::Number::from(i))
            } else if let Ok(u) = s.parse::<u64>() {
                serde_yaml::Value::Number(serde_yaml::Number::from(u))
            } else if let Ok(f) = s.parse::<f64>() {
                serde_yaml::Value::Number(serde_yaml::Number::from(f))
            } else {
                return Err(format!("invalid number literal: {s}"));
            }
        }
        JsonValue::String(s) => serde_yaml::Value::String(s.clone()),
        JsonValue::Array(items) => serde_yaml::Value::Sequence(
            items
                .iter()
                .map(json_to_yaml)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        JsonValue::Object(pairs) => {
            let mut map = serde_yaml::Mapping::new();
            for (k, val) in pairs {
                map.insert(serde_yaml::Value::String(k.clone()), json_to_yaml(val)?);
            }
            serde_yaml::Value::Mapping(map)
        }
    })
}

pub fn from_yaml(input: &str) -> Result<JsonValue, String> {
    let v: serde_yaml::Value = serde_yaml::from_str(input).map_err(|e| e.to_string())?;
    yaml_to_json(v)
}

pub fn to_yaml(value: &JsonValue) -> Result<String, String> {
    let v = json_to_yaml(value)?;
    let body = serde_yaml::to_string(&v).map_err(|e| e.to_string())?;
    Ok(format!("---\n{body}...\n"))
}

// ── TOML ────────────────────────────────────────────────────────────────────

fn toml_to_json(v: toml::Value) -> Result<JsonValue, String> {
    Ok(match v {
        toml::Value::String(s) => JsonValue::String(s),
        toml::Value::Integer(i) => JsonValue::Number(i.to_string()),
        toml::Value::Float(f) => JsonValue::Number(format_f64(f)),
        toml::Value::Boolean(b) => JsonValue::Bool(b),
        toml::Value::Datetime(d) => JsonValue::String(d.to_string()),
        toml::Value::Array(arr) => JsonValue::Array(
            arr.into_iter()
                .map(toml_to_json)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        toml::Value::Table(table) => {
            let mut pairs = Vec::with_capacity(table.len());
            for (k, val) in table {
                pairs.push((k, toml_to_json(val)?));
            }
            JsonValue::Object(pairs)
        }
    })
}

fn json_to_toml(v: &JsonValue) -> Result<toml::Value, String> {
    Ok(match v {
        JsonValue::Null => {
            return Err("could not encode null as TOML value".to_string());
        }
        JsonValue::Bool(b) => toml::Value::Boolean(*b),
        JsonValue::Number(s) => {
            if let Ok(i) = s.parse::<i64>() {
                toml::Value::Integer(i)
            } else if let Ok(f) = s.parse::<f64>() {
                toml::Value::Float(f)
            } else {
                return Err(format!("invalid number literal: {s}"));
            }
        }
        JsonValue::String(s) => toml::Value::String(s.clone()),
        JsonValue::Array(items) => toml::Value::Array(
            items
                .iter()
                .map(json_to_toml)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        JsonValue::Object(pairs) => {
            let mut table = toml::map::Map::new();
            for (k, val) in pairs {
                table.insert(k.clone(), json_to_toml(val)?);
            }
            toml::Value::Table(table)
        }
    })
}

pub fn from_toml(input: &str) -> Result<JsonValue, String> {
    let v: toml::Value = toml::from_str(input).map_err(|e| e.to_string())?;
    toml_to_json(v)
}

pub fn to_toml(value: &JsonValue) -> Result<String, String> {
    let v = json_to_toml(value)?;
    toml::to_string(&v).map_err(|e| e.to_string())
}

// ── CBOR ────────────────────────────────────────────────────────────────────

fn cbor_key_to_string(k: &ciborium::value::Value) -> Result<String, String> {
    match k {
        ciborium::value::Value::Text(s) => Ok(s.clone()),
        ciborium::value::Value::Integer(i) => {
            let n: i128 = (*i).into();
            Ok(n.to_string())
        }
        ciborium::value::Value::Bool(b) => Ok(b.to_string()),
        ciborium::value::Value::Null => Ok("null".to_string()),
        other => Err(format!("unsupported CBOR mapping key: {other:?}")),
    }
}

fn cbor_to_json(v: ciborium::value::Value) -> Result<JsonValue, String> {
    Ok(match v {
        ciborium::value::Value::Integer(i) => {
            let n: i128 = i.into();
            JsonValue::Number(n.to_string())
        }
        ciborium::value::Value::Float(f) => JsonValue::Number(format_f64(f)),
        ciborium::value::Value::Bytes(bytes) => JsonValue::Array(
            bytes
                .into_iter()
                .map(|b| JsonValue::Number(b.to_string()))
                .collect(),
        ),
        ciborium::value::Value::Text(s) => JsonValue::String(s),
        ciborium::value::Value::Bool(b) => JsonValue::Bool(b),
        ciborium::value::Value::Null => JsonValue::Null,
        ciborium::value::Value::Tag(_, inner) => cbor_to_json(*inner)?,
        ciborium::value::Value::Array(items) => JsonValue::Array(
            items
                .into_iter()
                .map(cbor_to_json)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        ciborium::value::Value::Map(pairs) => {
            let mut out = Vec::with_capacity(pairs.len());
            for (k, val) in pairs {
                out.push((cbor_key_to_string(&k)?, cbor_to_json(val)?));
            }
            JsonValue::Object(out)
        }
        other => return Err(format!("unsupported CBOR value: {other:?}")),
    })
}

fn json_to_cbor(v: &JsonValue) -> Result<ciborium::value::Value, String> {
    Ok(match v {
        JsonValue::Null => ciborium::value::Value::Null,
        JsonValue::Bool(b) => ciborium::value::Value::Bool(*b),
        JsonValue::Number(s) => {
            if let Ok(i) = s.parse::<i128>() {
                ciborium::value::Value::from(i)
            } else if let Ok(u) = s.parse::<u128>() {
                ciborium::value::Value::from(u)
            } else if let Ok(f) = s.parse::<f64>() {
                ciborium::value::Value::from(f)
            } else {
                return Err(format!("invalid number literal: {s}"));
            }
        }
        JsonValue::String(s) => ciborium::value::Value::Text(s.clone()),
        JsonValue::Array(items) => ciborium::value::Value::Array(
            items
                .iter()
                .map(json_to_cbor)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        JsonValue::Object(pairs) => ciborium::value::Value::Map(
            pairs
                .iter()
                .map(|(k, val)| {
                    Ok((
                        ciborium::value::Value::Text(k.clone()),
                        json_to_cbor(val)?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?,
        ),
    })
}

pub fn from_cbor(input: &[u8]) -> Result<JsonValue, String> {
    let v: ciborium::value::Value =
        ciborium::from_reader(input).map_err(|e| format!("failed to parse: {e}"))?;
    cbor_to_json(v)
}

pub fn to_cbor(value: &JsonValue) -> Result<Vec<u8>, String> {
    let v = json_to_cbor(value)?;
    let mut buf = Vec::new();
    ciborium::into_writer(&v, &mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

// ── XML ─────────────────────────────────────────────────────────────────────

/// An in-progress XML element during parsing.
struct XmlNode {
    tag: String,
    attrs: Vec<(String, String)>,
    children: Vec<JsonValue>,
}

fn span_to_string(span: xmlparser::StrSpan<'_>) -> String {
    span.as_str().to_string()
}

/// Combine an optional prefix and local name into a qualified name.
fn qualified_name(prefix: xmlparser::StrSpan<'_>, local: xmlparser::StrSpan<'_>) -> String {
    let p = prefix.as_str();
    let l = local.as_str();
    if p.is_empty() {
        l.to_string()
    } else {
        format!("{p}:{l}")
    }
}

fn set_attr(attrs: &mut Vec<(String, String)>, key: String, value: String) {
    for entry in attrs.iter_mut() {
        if entry.0 == key {
            entry.1 = value;
            return;
        }
    }
    attrs.push((key, value));
}

/// Build the canonical `{t, a?, c?}` object for a completed XML element.
fn element_to_json(node: XmlNode, self_closing: bool) -> JsonValue {
    let mut pairs: Vec<(String, JsonValue)> = Vec::with_capacity(3);
    pairs.push(("t".to_string(), JsonValue::String(node.tag)));
    if !node.attrs.is_empty() {
        let attrs = JsonValue::Object(
            node.attrs
                .into_iter()
                .map(|(k, v)| (k, JsonValue::String(v)))
                .collect(),
        );
        pairs.push(("a".to_string(), attrs));
    }
    // An open/close element always carries a `c` key (even when empty);
    // a self-closing element omits it entirely.
    if !self_closing {
        pairs.push(("c".to_string(), JsonValue::Array(node.children)));
    }
    JsonValue::Object(pairs)
}

/// Parse an XML document into a stream of top-level values.
///
/// The declaration, comments, processing instructions and doctype (when
/// present) are emitted as separate values preceding the single root element,
/// matching `jaq --from xml`.
pub fn from_xml(input: &str) -> Result<Vec<JsonValue>, String> {
    let mut out: Vec<JsonValue> = Vec::new();
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root_done = false;

    let tokenizer = xmlparser::Tokenizer::from(input);

    for token in tokenizer {
        let token = token.map_err(|e| format!("failed to parse: {e}"))?;

        let top_level = stack.is_empty();

        match token {
            xmlparser::Token::Declaration {
                version,
                encoding,
                standalone,
                ..
            } => {
                let mut fields: Vec<(String, JsonValue)> = Vec::new();
                fields.push((
                    "version".to_string(),
                    JsonValue::String(span_to_string(version)),
                ));
                if let Some(enc) = encoding {
                    fields.push(("encoding".to_string(), JsonValue::String(span_to_string(enc))));
                }
                if let Some(sa) = standalone {
                    fields.push(("standalone".to_string(), JsonValue::Bool(sa)));
                }
                if top_level && !root_done {
                    out.push(JsonValue::Object(vec![(
                        "xmldecl".to_string(),
                        JsonValue::Object(fields),
                    )]));
                }
            }
            xmlparser::Token::ProcessingInstruction {
                target, content, ..
            } => {
                let mut fields: Vec<(String, JsonValue)> = Vec::new();
                fields.push((
                    "target".to_string(),
                    JsonValue::String(span_to_string(target)),
                ));
                if let Some(c) = content {
                    fields.push(("content".to_string(), JsonValue::String(span_to_string(c))));
                }
                let item = JsonValue::Object(vec![(
                    "pi".to_string(),
                    JsonValue::Object(fields),
                )]);
                push_item(&mut stack, &mut out, &mut root_done, item)?;
            }
            xmlparser::Token::Comment { text, .. } => {
                let item = JsonValue::Object(vec![(
                    "comment".to_string(),
                    JsonValue::String(span_to_string(text)),
                )]);
                push_item(&mut stack, &mut out, &mut root_done, item)?;
            }
            xmlparser::Token::DtdStart { name, .. } | xmlparser::Token::EmptyDtd { name, .. } => {
                let item = JsonValue::Object(vec![(
                    "doctype".to_string(),
                    JsonValue::Object(vec![(
                        "name".to_string(),
                        JsonValue::String(span_to_string(name)),
                    )]),
                )]);
                push_item(&mut stack, &mut out, &mut root_done, item)?;
            }
            xmlparser::Token::DtdEnd { .. } | xmlparser::Token::EntityDeclaration { .. } => {
                // DTD internals are ignored.
            }
            xmlparser::Token::ElementStart { prefix, local, .. } => {
                if root_done {
                    return Err("failed to parse: multiple root elements".to_string());
                }
                stack.push(XmlNode {
                    tag: qualified_name(prefix, local),
                    attrs: Vec::new(),
                    children: Vec::new(),
                });
            }
            xmlparser::Token::Attribute {
                prefix, local, value, ..
            } => {
                if let Some(node) = stack.last_mut() {
                    set_attr(
                        &mut node.attrs,
                        qualified_name(prefix, local),
                        span_to_string(value),
                    );
                }
            }
            xmlparser::Token::ElementEnd { end, .. } => match end {
                xmlparser::ElementEnd::Open => {}
                xmlparser::ElementEnd::Empty => {
                    let node = stack.pop().ok_or("failed to parse: unexpected `/>`")?;
                    let value = element_to_json(node, true);
                    finish_element(&mut stack, &mut out, &mut root_done, value)?;
                }
                xmlparser::ElementEnd::Close(prefix, local) => {
                    let node = stack.pop().ok_or("failed to parse: unexpected closing tag")?;
                    let closing = qualified_name(prefix, local);
                    if closing != node.tag {
                        return Err(format!(
                            "failed to parse: expected closing tag for {}",
                            node.tag
                        ));
                    }
                    let value = element_to_json(node, false);
                    finish_element(&mut stack, &mut out, &mut root_done, value)?;
                }
            },
            xmlparser::Token::Text { text } => {
                let s = span_to_string(text);
                if let Some(node) = stack.last_mut() {
                    node.children.push(JsonValue::String(s));
                } else {
                    return Err("failed to parse: unexpected text outside root element".to_string());
                }
            }
            xmlparser::Token::Cdata { text, .. } => {
                let item = JsonValue::Object(vec![(
                    "cdata".to_string(),
                    JsonValue::String(span_to_string(text)),
                )]);
                push_item(&mut stack, &mut out, &mut root_done, item)?;
            }
        }
    }

    if let Some(node) = stack.last() {
        return Err(format!(
            "failed to parse: expected closing tag for {}",
            node.tag
        ));
    }

    Ok(out)
}

fn push_item(
    stack: &mut Vec<XmlNode>,
    out: &mut Vec<JsonValue>,
    root_done: &mut bool,
    item: JsonValue,
) -> Result<(), String> {
    if let Some(node) = stack.last_mut() {
        node.children.push(item);
    } else if *root_done {
        return Err("failed to parse: unexpected token after root element".to_string());
    } else {
        out.push(item);
    }
    Ok(())
}

fn finish_element(
    stack: &mut Vec<XmlNode>,
    out: &mut Vec<JsonValue>,
    root_done: &mut bool,
    value: JsonValue,
) -> Result<(), String> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(value);
    } else {
        if *root_done {
            return Err("failed to parse: multiple root elements".to_string());
        }
        out.push(value);
        *root_done = true;
    }
    Ok(())
}

// ── XML serialisation ───────────────────────────────────────────────────────

fn xml_escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

fn xml_escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn xml_write_element(out: &mut String, value: &JsonValue) -> Result<(), String> {
    let pairs = match value {
        JsonValue::Object(pairs) => pairs,
        _ => return Err("invalid tac object: expected an object".to_string()),
    };

    let mut tag: Option<&str> = None;
    let mut attrs: Option<&Vec<(String, JsonValue)>> = None;
    let mut children: Option<&Vec<JsonValue>> = None;

    for (k, v) in pairs {
        match k.as_str() {
            "t" => {
                tag = match v {
                    JsonValue::String(s) => Some(s),
                    _ => return Err("invalid tac object: `t` must be a string".to_string()),
                }
            }
            "a" => {
                attrs = match v {
                    JsonValue::Object(p) => Some(p),
                    _ => return Err("invalid tac object: `a` must be an object".to_string()),
                }
            }
            "c" => {
                children = match v {
                    JsonValue::Array(c) => Some(c),
                    _ => return Err("invalid tac object: `c` must be an array".to_string()),
                }
            }
            other => return Err(format!("invalid entry in tac object: {{{other}: ...}}")),
        }
    }

    let tag = tag.ok_or("invalid tac object: missing `t` (tag name)")?;

    out.push('<');
    out.push_str(tag);
    if let Some(attrs) = attrs {
        for (k, v) in attrs {
            let s = match v {
                JsonValue::String(s) => s,
                _ => return Err(format!("attribute `{k}` must be a string")),
            };
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            out.push_str(&xml_escape_attr(s));
            out.push('"');
        }
    }

    match children {
        None => {
            out.push_str("/>");
        }
        Some(children) => {
            out.push('>');
            for child in children {
                xml_write_child(out, child)?;
            }
            out.push_str("</");
            out.push_str(tag);
            out.push('>');
        }
    }
    Ok(())
}

fn xml_write_child(out: &mut String, child: &JsonValue) -> Result<(), String> {
    match child {
        JsonValue::String(s) => out.push_str(&xml_escape_text(s)),
        JsonValue::Object(pairs) => {
            // Distinguish nested elements ({t, ...}) from special children
            // ({cdata}, {comment}, {pi}, {doctype}).
            let special = pairs.first().map(|(k, _)| k.as_str());
            match special {
                Some("cdata") => {
                    if let Some((_, JsonValue::String(s))) = pairs.first() {
                        out.push_str("<![CDATA[");
                        out.push_str(s);
                        out.push_str("]]>");
                    }
                }
                Some("comment") => {
                    if let Some((_, JsonValue::String(s))) = pairs.first() {
                        out.push_str("<!--");
                        out.push_str(s);
                        out.push_str("-->");
                    }
                }
                Some("pi") => {
                    if let Some((_, JsonValue::Object(fields))) = pairs.first() {
                        let target = fields
                            .iter()
                            .find(|(k, _)| k == "target")
                            .and_then(|(_, v)| match v {
                                JsonValue::String(s) => Some(s.as_str()),
                                _ => None,
                            })
                            .unwrap_or("");
                        let content = fields
                            .iter()
                            .find(|(k, _)| k == "content")
                            .and_then(|(_, v)| match v {
                                JsonValue::String(s) => Some(s.as_str()),
                                _ => None,
                            })
                            .unwrap_or("");
                        out.push_str("<?");
                        out.push_str(target);
                        if !content.is_empty() {
                            out.push(' ');
                            out.push_str(content);
                        }
                        out.push_str("?>");
                    }
                }
                Some("doctype") => {
                    if let Some((_, JsonValue::Object(fields))) = pairs.first() {
                        let name = fields
                            .iter()
                            .find(|(k, _)| k == "name")
                            .and_then(|(_, v)| match v {
                                JsonValue::String(s) => Some(s.as_str()),
                                _ => None,
                            })
                            .unwrap_or("");
                        out.push_str("<!DOCTYPE ");
                        out.push_str(name);
                        out.push('>');
                    }
                }
                _ => xml_write_element(out, child)?,
            }
        }
        _ => return Err("invalid tac child: expected string or object".to_string()),
    }
    Ok(())
}

pub fn to_xml(value: &JsonValue) -> Result<String, String> {
    let mut out = String::new();
    xml_write_element(&mut out, value)?;
    Ok(out)
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
        JsonValue::Object(
            pairs
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    #[test]
    fn test_format_parse() {
        assert_eq!(Format::parse("yaml").unwrap(), Format::Yaml);
        assert_eq!(Format::parse("yml").unwrap(), Format::Yaml);
        assert_eq!(Format::parse("toml").unwrap(), Format::Toml);
        assert_eq!(Format::parse("cbor").unwrap(), Format::Cbor);
        assert_eq!(Format::parse("xml").unwrap(), Format::Xml);
        assert_eq!(Format::parse("json").unwrap(), Format::Json);
        assert!(Format::parse("bogus").is_err());
    }

    #[test]
    fn test_yaml_roundtrip() {
        let v = obj(vec![
            ("a", JsonValue::Number("1".into())),
            ("b", JsonValue::Array(vec![
                JsonValue::Number("1".into()),
                JsonValue::Number("2".into()),
            ])),
        ]);
        let yaml = to_yaml(&v).unwrap();
        let parsed = from_yaml(&yaml).unwrap();
        assert_eq!(parsed, v);
    }

    #[test]
    fn test_yaml_scalar_types() {
        let v = from_yaml("a: 1\nb: true\nc: null\nd: hello\ne: [1, 2]").unwrap();
        assert_eq!(
            v,
            obj(vec![
                ("a", JsonValue::Number("1".into())),
                ("b", JsonValue::Bool(true)),
                ("c", JsonValue::Null),
                ("d", JsonValue::String("hello".into())),
                ("e", JsonValue::Array(vec![
                    JsonValue::Number("1".into()),
                    JsonValue::Number("2".into()),
                ])),
            ])
        );
    }

    #[test]
    fn test_toml_roundtrip() {
        let v = obj(vec![
            ("a", JsonValue::Number("1".into())),
            ("b", JsonValue::Array(vec![
                JsonValue::Number("1".into()),
                JsonValue::Number("2".into()),
            ])),
        ]);
        let toml_str = to_toml(&v).unwrap();
        assert_eq!(toml_str, "a = 1\nb = [1, 2]\n");
        let parsed = from_toml(&toml_str).unwrap();
        assert_eq!(parsed, v);
    }

    #[test]
    fn test_toml_null_rejected() {
        let v = obj(vec![("a", JsonValue::Null)]);
        assert!(to_toml(&v).is_err());
    }

    #[test]
    fn test_cbor_roundtrip() {
        let v = obj(vec![
            ("a", JsonValue::Number("1".into())),
            ("b", JsonValue::Array(vec![
                JsonValue::Number("1.5".into()),
                JsonValue::Bool(true),
                JsonValue::Null,
            ])),
        ]);
        let bytes = to_cbor(&v).unwrap();
        let parsed = from_cbor(&bytes).unwrap();
        assert_eq!(parsed, v);
    }

    #[test]
    fn test_xml_parse_element() {
        let v = from_xml("<a><b>1</b></a>").unwrap();
        assert_eq!(
            v,
            vec![obj(vec![
                ("t", JsonValue::String("a".into())),
                ("c", JsonValue::Array(vec![obj(vec![
                    ("t", JsonValue::String("b".into())),
                    ("c", JsonValue::Array(vec![JsonValue::String("1".into())])),
                ])])),
            ])]
        );
    }

    #[test]
    fn test_xml_self_closing_vs_open() {
        // Self-closing: no `c` key.
        assert_eq!(
            from_xml("<a/>").unwrap(),
            vec![obj(vec![("t", JsonValue::String("a".into()))])]
        );
        // Open/close: empty `c` array.
        assert_eq!(
            from_xml("<a></a>").unwrap(),
            vec![obj(vec![
                ("t", JsonValue::String("a".into())),
                ("c", JsonValue::Array(vec![])),
            ])]
        );
    }

    #[test]
    fn test_xml_attributes() {
        let v = from_xml(r#"<a id="1" class="x">hi</a>"#).unwrap();
        assert_eq!(
            v,
            vec![obj(vec![
                ("t", JsonValue::String("a".into())),
                (
                    "a",
                    obj(vec![
                        ("id", JsonValue::String("1".into())),
                        ("class", JsonValue::String("x".into())),
                    ])
                ),
                ("c", JsonValue::Array(vec![JsonValue::String("hi".into())])),
            ])]
        );
    }

    #[test]
    fn test_xml_decl_comment_pi() {
        let v = from_xml(r#"<?xml version="1.0"?><!-- c --><a>x</a>"#).unwrap();
        assert_eq!(v.len(), 3);
        assert_eq!(
            v[0],
            obj(vec![(
                "xmldecl",
                obj(vec![("version", JsonValue::String("1.0".into()))])
            )])
        );
        assert_eq!(
            v[1],
            obj(vec![("comment", JsonValue::String(" c ".into()))])
        );
        assert_eq!(
            v[2],
            obj(vec![
                ("t", JsonValue::String("a".into())),
                ("c", JsonValue::Array(vec![JsonValue::String("x".into())])),
            ])
        );
    }

    #[test]
    fn test_xml_cdata() {
        let v = from_xml("<a><![CDATA[x<y]]></a>").unwrap();
        assert_eq!(
            v,
            vec![obj(vec![
                ("t", JsonValue::String("a".into())),
                (
                    "c",
                    JsonValue::Array(vec![obj(vec![(
                        "cdata",
                        JsonValue::String("x<y".into())
                    )])])
                ),
            ])]
        );
    }

    #[test]
    fn test_xml_write() {
        let v = obj(vec![
            ("t", JsonValue::String("a".into())),
            ("a", obj(vec![("id", JsonValue::String("1".into()))])),
            ("c", JsonValue::Array(vec![JsonValue::String("hi".into())])),
        ]);
        assert_eq!(to_xml(&v).unwrap(), r#"<a id="1">hi</a>"#);
    }

    #[test]
    fn test_xml_write_self_closing() {
        assert_eq!(
            to_xml(&obj(vec![("t", JsonValue::String("a".into()))])).unwrap(),
            "<a/>"
        );
    }

    #[test]
    fn test_xml_escape() {
        let v = obj(vec![
            ("t", JsonValue::String("a".into())),
            ("c", JsonValue::Array(vec![JsonValue::String("<&>".into())])),
        ]);
        assert_eq!(to_xml(&v).unwrap(), "<a>&lt;&amp;&gt;</a>");
    }

    #[test]
    fn test_format_f64() {
        // Matches Rust's `{}` formatting plus a trailing `.0` for whole numbers.
        // This agrees with jaq for exponents in [-5, 15]; at extreme exponents
        // (e.g. `1e-6`, `1e16`) jaq uses scientific notation while Rust uses
        // decimal. Both representations round-trip correctly.
        assert_eq!(format_f64(1.0), "1.0");
        assert_eq!(format_f64(1.5), "1.5");
        assert_eq!(format_f64(0.5), "0.5");
        assert_eq!(format_f64(1e10), "10000000000.0");
        assert_eq!(format_f64(1e-10), "0.0000000001");
        assert_eq!(format_f64(0.0), "0.0");
    }
}
