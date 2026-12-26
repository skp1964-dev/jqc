//! Editor integration management: install and cleanly remove jqc as a plugin
//! (language server + formatter) in VS Code, Zed and Helix.
//!
//! Available from every personality binary (`jqc`, `jqc-fmt`, `jqc-lsp`):
//!
//! ```text
//! jqc install-editor   [vscode|zed|helix|all]... [--dry-run]
//!                        [--config-dir <dir>] [--extensions-dir <dir>]
//! jqc uninstall-editor [vscode|zed|helix|all]... [--dry-run]
//!                        [--config-dir <dir>] [--extensions-dir <dir>]
//! jqc editor-status    [vscode|zed|helix|all]...
//! ```
//!
//! Installation is surgically done on existing configuration files:
//!
//! * Helix: a marked block is appended to `<config>/helix/languages.toml`
//!   (`[language-server.jqc-lsp]` plus `[[language]]` entries for `json` and
//!   `jsonc` with `formatter = { command = "jqc-fmt" }`).
//! * Zed: `lsp.jqc-lsp` and `languages.JSON`/`languages.JSONC` entries are
//!   merged into `<config>/zed/settings.json` (JSONC; comments and unrelated
//!   settings are preserved).
//! * VS Code: the dependency-free extension (embedded in this binary) is
//!   written to `<extensions>/jqc.jqc-vscode-<version>/`.
//!
//! Safety: the resulting configuration is validated (TOML syntax for Helix,
//! JSONC structure for Zed) before anything is written, writes are atomic
//! (temp file + rename), and the original file is backed up once to
//! `<file>.jqc-backup`.  If validation fails, the file is left untouched.

use std::path::{Path, PathBuf};

use crate::formatter::{format_json_with_options, write_string, FormatOptions};
use crate::lsp::{parse_structure, Node, NodeKind};
use crate::parser::Parser;

// ── Constants ───────────────────────────────────────────────────────────────

pub const VSCODE_PUBLISHER: &str = "jqc";
pub const VSCODE_EXTENSION_NAME: &str = "jqc-vscode";
pub const VSCODE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The VS Code extension manifest embedded in the binary.
const VSCODE_PACKAGE_JSON: &str = include_str!("../editors/vscode/package.json");
/// The VS Code extension implementation embedded in the binary.
const VSCODE_EXTENSION_JS: &str = include_str!("../editors/vscode/extension.js");

const HELIX_BEGIN: &str = "# >>> jqc: editor integration >>>";
const HELIX_END: &str = "# <<< jqc: editor integration <<<";

const HELIX_BLOCK_BODY: &str = r#"[language-server.jqc-lsp]
command = "jqc-lsp"
args = []

[[language]]
name = "json"
language-servers = ["jqc-lsp"]
formatter = { command = "jqc-fmt" }
auto-format = true

[[language]]
name = "jsonc"
language-servers = ["jqc-lsp"]
formatter = { command = "jqc-fmt" }
auto-format = true"#;

const ZED_LSP_ENTRY: &str = "{\"binary\":{\"path\":\"jqc-lsp\",\"arguments\":[]}}";
const ZED_LSP_OBJECT: &str = "{\"jqc-lsp\":{\"binary\":{\"path\":\"jqc-lsp\",\"arguments\":[]}}}";
const ZED_FORMATTER_OBJECT: &str =
    "{\"external\":{\"command\":\"jqc-fmt\",\"arguments\":[]}}";
const ZED_LANGUAGE_SERVERS: &str = "[\"jqc-lsp\",\"...\"]";
const ZED_LANGUAGE_OBJECT: &str =
    "{\"language_servers\":[\"jqc-lsp\",\"...\"],\"formatter\":{\"external\":{\"command\":\"jqc-fmt\",\"arguments\":[]}}}";

const INSTALL_USAGE: &str = concat!(
    "Usage: jqc install-editor [vscode|zed|helix|all]... [options]\n",
    "\n",
    "Install jqc as a language server (jqc-lsp) and formatter (jqc-fmt) in editors.\n",
    "With no editor arguments, all editors are configured.\n",
    "\n",
    "Options:\n",
    "  --dry-run                 show what would change without writing files\n",
    "  --config-dir <dir>        base config directory (default: $XDG_CONFIG_HOME or ~/.config)\n",
    "  --extensions-dir <dir>    VS Code extensions directory (default: ~/.vscode/extensions)\n",
    "  -h, --help                 show this help\n",
    "\n",
    "Files managed:\n",
    "  helix   <config-dir>/helix/languages.toml   (marked block)\n",
    "  zed     <config-dir>/zed/settings.json      (lsp.jqc-lsp + languages JSON/JSONC)\n",
    "  vscode  <extensions-dir>/jqc.jqc-vscode-<version>/ (extension)\n",
);

const UNINSTALL_USAGE: &str = concat!(
    "Usage: jqc uninstall-editor [vscode|zed|helix|all]... [options]\n",
    "\n",
    "Remove the jqc language server (jqc-lsp) and formatter (jqc-fmt) from editors.\n",
    "With no editor arguments, all editors are cleaned.\n",
    "\n",
    "Options:\n",
    "  --dry-run                 show what would change without writing files\n",
    "  --config-dir <dir>        base config directory (default: $XDG_CONFIG_HOME or ~/.config)\n",
    "  --extensions-dir <dir>    VS Code extensions directory (default: ~/.vscode/extensions)\n",
    "  -h, --help                 show this help\n",
);

const STATUS_USAGE: &str = concat!(
    "Usage: jqc editor-status [vscode|zed|helix|all]... [options]\n",
    "\n",
    "Show whether the jqc language server and formatter are installed in editors.\n",
    "\n",
    "Options:\n",
    "  --config-dir <dir>        base config directory (default: $XDG_CONFIG_HOME or ~/.config)\n",
    "  --extensions-dir <dir>    VS Code extensions directory (default: ~/.vscode/extensions)\n",
    "  -h, --help                 show this help\n",
);

// ── Public types & entry points ────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    Vscode,
    Zed,
    Helix,
}

impl Editor {
    pub fn name(self) -> &'static str {
        match self {
            Editor::Vscode => "vscode",
            Editor::Zed => "zed",
            Editor::Helix => "helix",
        }
    }
}

#[derive(Debug, Clone)]
pub struct EditorOptions {
    /// Base config directory: `<config_dir>/helix/languages.toml` and
    /// `<config_dir>/zed/settings.json`.
    pub config_dir: PathBuf,
    /// VS Code extensions directory (the extension is written to
    /// `<extensions_dir>/jqc.jqc-vscode-<version>/`).
    pub extensions_dir: PathBuf,
    /// When true, compute the changes but do not write anything.
    pub dry_run: bool,
}

/// `jqc install-editor ...` entry point.
pub fn run_install(args: &[String]) -> i32 {
    let parsed = match parse_editor_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("jqc: install-editor: {e}");
            eprint!("{INSTALL_USAGE}");
            return 2;
        }
    };
    if parsed.help {
        print!("{INSTALL_USAGE}");
        return 0;
    }
    run_for_editors(&parsed, install_editor)
}

/// `jqc uninstall-editor ...` entry point.
pub fn run_uninstall(args: &[String]) -> i32 {
    let parsed = match parse_editor_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("jqc: uninstall-editor: {e}");
            eprint!("{UNINSTALL_USAGE}");
            return 2;
        }
    };
    if parsed.help {
        print!("{UNINSTALL_USAGE}");
        return 0;
    }
    run_for_editors(&parsed, uninstall_editor)
}

/// `jqc editor-status ...` entry point.
pub fn run_status(args: &[String]) -> i32 {
    let parsed = match parse_editor_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("jqc: editor-status: {e}");
            eprint!("{STATUS_USAGE}");
            return 2;
        }
    };
    if parsed.help {
        print!("{STATUS_USAGE}");
        return 0;
    }
    for editor in &parsed.editors {
        match editor_status(*editor, &parsed.options) {
            Ok(msg) => println!("{}: {msg}", editor.name()),
            Err(e) => println!("{}: unknown ({e})", editor.name()),
        }
    }
    0
}

fn run_for_editors(
    parsed: &ParsedArgs,
    f: fn(Editor, &EditorOptions) -> Result<String, String>,
) -> i32 {
    let mut failed = false;
    for editor in &parsed.editors {
        match f(*editor, &parsed.options) {
            Ok(msg) => println!("jqc: {msg}"),
            Err(e) => {
                eprintln!("jqc: {}: {e}", editor.name());
                failed = true;
            }
        }
    }
    if failed {
        1
    } else {
        0
    }
}

fn install_editor(editor: Editor, opts: &EditorOptions) -> Result<String, String> {
    match editor {
        Editor::Vscode => install_vscode(opts),
        Editor::Zed => install_zed(opts),
        Editor::Helix => install_helix(opts),
    }
}

fn uninstall_editor(editor: Editor, opts: &EditorOptions) -> Result<String, String> {
    match editor {
        Editor::Vscode => uninstall_vscode(opts),
        Editor::Zed => uninstall_zed(opts),
        Editor::Helix => uninstall_helix(opts),
    }
}

// ── Argument parsing ───────────────────────────────────────────────────────

struct ParsedArgs {
    editors: Vec<Editor>,
    options: EditorOptions,
    help: bool,
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn default_config_dir() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home_dir().join(".config"),
    }
}

fn default_extensions_dir() -> PathBuf {
    match std::env::var_os("VSCODE_EXTENSIONS") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home_dir().join(".vscode").join("extensions"),
    }
}

fn parse_editor_args(args: &[String]) -> Result<ParsedArgs, String> {
    let mut editors: Vec<Editor> = Vec::new();
    let mut all = false;
    let mut config_dir: Option<PathBuf> = None;
    let mut extensions_dir: Option<PathBuf> = None;
    let mut dry_run = false;
    let mut help = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" | "help" => {
                help = true;
                i += 1;
            }
            "--dry-run" => {
                dry_run = true;
                i += 1;
            }
            "--config-dir" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| "--config-dir requires a directory argument".to_string())?;
                config_dir = Some(PathBuf::from(v));
                i += 2;
            }
            "--extensions-dir" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| "--extensions-dir requires a directory argument".to_string())?;
                extensions_dir = Some(PathBuf::from(v));
                i += 2;
            }
            "vscode" | "code" => {
                editors.push(Editor::Vscode);
                i += 1;
            }
            "zed" => {
                editors.push(Editor::Zed);
                i += 1;
            }
            "helix" | "hx" => {
                editors.push(Editor::Helix);
                i += 1;
            }
            "all" => {
                all = true;
                i += 1;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option `{other}`"));
            }
            other => {
                return Err(format!(
                    "unknown editor `{other}` (expected vscode, zed, helix or all)"
                ));
            }
        }
    }

    let mut targets = if all || editors.is_empty() {
        vec![Editor::Vscode, Editor::Zed, Editor::Helix]
    } else {
        editors
    };
    let mut unique: Vec<Editor> = Vec::new();
    for e in targets.drain(..) {
        if !unique.contains(&e) {
            unique.push(e);
        }
    }

    Ok(ParsedArgs {
        editors: unique,
        options: EditorOptions {
            config_dir: config_dir.unwrap_or_else(default_config_dir),
            extensions_dir: extensions_dir.unwrap_or_else(default_extensions_dir),
            dry_run,
        },
        help,
    })
}

// ── Generic file helpers ──────────────────────────────────────────────────

fn backup_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".jqc-backup");
    PathBuf::from(os)
}

fn read_file(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn read_or_empty(path: &Path) -> Result<String, String> {
    if path.exists() {
        read_file(path)
    } else {
        Ok(String::new())
    }
}

/// Write `content` atomically (temp file + rename).  The original file (if any)
/// is backed up once to `<file>.jqc-backup`.
fn write_file_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create directory {}: {e}", parent.display()))?;
    }
    if path.exists() {
        let backup = backup_path(path);
        if !backup.exists() {
            std::fs::copy(path, &backup)
                .map_err(|e| format!("cannot create backup {}: {e}", backup.display()))?;
        }
    }
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".jqc-tmp");
    let tmp = PathBuf::from(tmp_os);
    {
        use std::io::Write as _;
        let mut f = std::fs::File::create(&tmp)
            .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        f.write_all(content.as_bytes())
            .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        let _ = f.sync_all();
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot replace {}: {e}", path.display())
    })
}

fn write_small_file(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write as _;
    let mut f = std::fs::File::create(path)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    f.write_all(content.as_bytes())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let _ = f.sync_all();
    Ok(())
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::new();
    write_string(&mut out, s);
    out
}

/// Find a member of an object node by key name.
fn find_member<'a>(obj: &'a Node, key: &str) -> Option<&'a Node> {
    obj.children
        .iter()
        .find(|c| c.key.as_ref().is_some_and(|k| k.name == key))
}

// ── Helix ──────────────────────────────────────────────────────────────────

fn helix_config_path(opts: &EditorOptions) -> PathBuf {
    opts.config_dir.join("helix").join("languages.toml")
}

fn helix_block() -> String {
    format!("{HELIX_BEGIN}\n{HELIX_BLOCK_BODY}\n{HELIX_END}")
}

/// Find the byte range (start of the `# >>>` line to end of the `# <<<` line,
/// including its trailing newline) of the managed block, if present.
fn find_helix_block(text: &str) -> Option<(usize, usize)> {
    let begin = text.find(HELIX_BEGIN)?;
    let start = text[..begin].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let after_begin = begin + HELIX_BEGIN.len();
    let end_marker = text[after_begin..].find(HELIX_END)? + after_begin;
    let end = text[end_marker..]
        .find('\n')
        .map(|i| end_marker + i + 1)
        .unwrap_or(text.len());
    Some((start, end))
}

fn helix_upsert(text: &str) -> String {
    let block = helix_block();
    if let Some((start, end)) = find_helix_block(text) {
        let mut out = String::with_capacity(text.len() + block.len());
        out.push_str(&text[..start]);
        out.push_str(&block);
        out.push('\n');
        out.push_str(&text[end..]);
        return out;
    }
    if text.trim().is_empty() {
        return format!("{block}\n");
    }
    let mut out = text.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push('\n');
    out.push_str(&block);
    out.push('\n');
    out
}

fn helix_remove(text: &str) -> (String, bool) {
    let Some((start, end)) = find_helix_block(text) else {
        return (text.to_string(), false);
    };
    let mut before = &text[..start];
    let after = &text[end..];
    // Drop the blank line separator that install added before the block.
    if before.ends_with("\n\n") {
        before = &before[..before.len() - 1];
    }
    let mut out = String::with_capacity(before.len() + after.len());
    out.push_str(before);
    out.push_str(after);
    (out, true)
}

fn validate_toml(text: &str) -> Result<(), String> {
    toml::from_str::<toml::Value>(text)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn install_helix(opts: &EditorOptions) -> Result<String, String> {
    let path = helix_config_path(opts);
    let original = read_or_empty(&path)?;
    let updated = helix_upsert(&original);
    if updated == original {
        return Ok(format!("helix: already installed ({})", path.display()));
    }
    validate_toml(&updated)
        .map_err(|e| format!("refusing to write invalid TOML to {}: {e}", path.display()))?;
    if opts.dry_run {
        return Ok(format!("helix: would update {}", path.display()));
    }
    write_file_atomic(&path, &updated)?;
    Ok(format!(
        "helix: installed language server + formatter config in {}",
        path.display()
    ))
}

fn uninstall_helix(opts: &EditorOptions) -> Result<String, String> {
    let path = helix_config_path(opts);
    if !path.exists() {
        return Ok(format!("helix: not installed ({} does not exist)", path.display()));
    }
    let original = read_file(&path)?;
    let (updated, removed) = helix_remove(&original);
    if !removed {
        return Ok(format!(
            "helix: not installed (no jqc block in {})",
            path.display()
        ));
    }
    validate_toml(&updated)
        .map_err(|e| format!("refusing to write invalid TOML to {}: {e}", path.display()))?;
    if opts.dry_run {
        return Ok(format!("helix: would update {}", path.display()));
    }
    write_file_atomic(&path, &updated)?;
    Ok(format!(
        "helix: removed language server + formatter config from {}",
        path.display()
    ))
}

// ── Zed (JSONC settings surgery) ──────────────────────────────────────────

fn zed_settings_path(opts: &EditorOptions) -> PathBuf {
    opts.config_dir.join("zed").join("settings.json")
}

fn zed_parse(text: &str) -> Result<Node, String> {
    parse_structure(text).map_err(|(offset, e)| format!("invalid settings.json at byte {offset}: {e}"))
}

fn pretty_json(json_text: &str, indent: &str) -> String {
    match Parser::new(json_text).parse() {
        Ok(v) => {
            let formatted = format_json_with_options(&v, &FormatOptions::default());
            formatted
                .lines()
                .enumerate()
                .map(|(i, line)| {
                    if i == 0 || line.is_empty() {
                        line.to_string()
                    } else {
                        format!("{indent}{line}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Err(_) => json_text.to_string(),
    }
}

fn line_indent(text: &str, offset: usize) -> Option<String> {
    let offset = offset.min(text.len());
    let line_start = text[..offset].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let prefix = &text[line_start..offset];
    if prefix.chars().all(|c| c == ' ' || c == '\t') {
        Some(prefix.to_string())
    } else {
        None
    }
}

fn remove_ranges(text: &str, ranges: &[(usize, usize)]) -> String {
    let mut sorted: Vec<(usize, usize)> = ranges.to_vec();
    sorted.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = text.to_string();
    for (start, end) in sorted {
        if start < end && end <= out.len() {
            out.replace_range(start..end, "");
        }
    }
    out
}

/// Insert `key: value_json` as a new member at the end of the object `obj`.
fn insert_member(
    text: &str,
    obj: &Node,
    key: &str,
    value_json: &str,
) -> Result<String, String> {
    if obj.kind != NodeKind::Object {
        return Err("internal error: not an object".to_string());
    }
    let key_json = escape_json_str(key);
    if let Some(last) = obj.children.last() {
        let last_start = last.key.as_ref().map(|k| k.start).unwrap_or(last.start);
        let fallback_indent = format!(
            "{}  ",
            line_indent(text, obj.end.saturating_sub(1)).unwrap_or_default()
        );
        let indent = line_indent(text, last_start).unwrap_or(fallback_indent);
        let value = pretty_json(value_json, &indent);
        let insertion = format!(",\n{indent}{key_json}: {value}");
        let mut out = text.to_string();
        out.insert_str(last.end, &insertion);
        Ok(out)
    } else {
        let close_indent =
            line_indent(text, obj.end.saturating_sub(1)).unwrap_or_default();
        let indent = format!("{close_indent}  ");
        let value = pretty_json(value_json, &indent);
        let new_obj = format!("{{\n{indent}{key_json}: {value}\n{close_indent}}}");
        let mut out = text.to_string();
        out.replace_range(obj.start..obj.end, &new_obj);
        Ok(out)
    }
}

/// Delete child `idx` of `parent` from the JSONC `text`, fixing up commas and
/// removing the whole line(s) when the child is alone on them.
fn delete_child(text: &str, parent: &Node, idx: usize) -> String {
    let child = &parent.children[idx];
    let anchor_start = child.key.as_ref().map(|k| k.start).unwrap_or(child.start);
    let val_end = child.end;

    // Trailing comma after the value (on the same line).
    let mut p = val_end;
    while p < text.len() && matches!(text.as_bytes()[p], b' ' | b'\t') {
        p += 1;
    }
    let has_trailing_comma = p < text.len() && text.as_bytes()[p] == b',';
    let after_value = if has_trailing_comma { p + 1 } else { val_end };

    // Is the rest of the value's line empty?
    let mut q = after_value;
    while q < text.len() && matches!(text.as_bytes()[q], b' ' | b'\t' | b'\r') {
        q += 1;
    }
    let rest_of_line_empty = q >= text.len() || text.as_bytes()[q] == b'\n';
    let line_end = if q < text.len() && text.as_bytes()[q] == b'\n' {
        q + 1
    } else {
        q
    };

    // Does the child start its line?
    let line_start = text[..anchor_start]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let starts_line = text[line_start..anchor_start]
        .chars()
        .all(|c| c == ' ' || c == '\t');

    // Preceding comma, skipping whitespace (including newlines).
    let mut b = anchor_start;
    while b > 0 && text.as_bytes()[b - 1].is_ascii_whitespace() {
        b -= 1;
    }
    let leading_comma = if b > 0 && text.as_bytes()[b - 1] == b',' {
        Some(b - 1)
    } else {
        None
    };

    if starts_line && rest_of_line_empty {
        // Remove the child's whole line(s).
        match (has_trailing_comma, leading_comma) {
            (true, _) => remove_ranges(text, &[(line_start, line_end)]),
            (false, None) => remove_ranges(text, &[(line_start, line_end)]),
            (false, Some(comma)) if comma < line_start => {
                // The preceding comma is on an earlier line: remove it too so
                // the object does not end up with a dangling trailing comma.
                let comma_line_end = text[comma + 1..]
                    .find('\n')
                    .map(|i| comma + 1 + i)
                    .unwrap_or(text.len());
                if text[comma + 1..comma_line_end].trim().is_empty() {
                    // Keep the newline that terminated the removed member's
                    // last line so the following line stays on its own line.
                    let mut del_end = line_end;
                    if text.as_bytes().get(del_end.saturating_sub(1)) == Some(&b'\n') {
                        del_end -= 1;
                    }
                    remove_ranges(text, &[(comma, del_end)])
                } else {
                    remove_ranges(text, &[(comma, comma + 1), (line_start, line_end)])
                }
            }
            (false, Some(comma)) => remove_ranges(text, &[(comma, line_end)]),
        }
    } else {
        // Inline child: delete from the preceding comma (if any) through the
        // value or its trailing comma.
        let start = leading_comma.unwrap_or(anchor_start);
        remove_ranges(text, &[(start, after_value)])
    }
}

fn delete_member(text: &str, obj: &Node, key: &str) -> Option<String> {
    let idx = obj
        .children
        .iter()
        .position(|c| c.key.as_ref().is_some_and(|k| k.name == key))?;
    Some(delete_child(text, obj, idx))
}

fn array_contains_string(text: &str, array: &Node, s: &str) -> bool {
    let target = escape_json_str(s);
    array
        .children
        .iter()
        .any(|c| c.kind == NodeKind::String && text[c.start..c.end] == target)
}

fn zed_ensure_lsp(text: &str) -> Result<String, String> {
    let root = zed_parse(text)?;
    if root.kind != NodeKind::Object {
        return Err("settings.json root is not an object; refusing to modify".to_string());
    }
    match find_member(&root, "lsp") {
        None => insert_member(text, &root, "lsp", ZED_LSP_OBJECT),
        Some(lsp) => {
            if lsp.kind != NodeKind::Object {
                return Err(
                    "existing \"lsp\" setting is not an object; refusing to modify settings.json"
                        .to_string(),
                );
            }
            match find_member(lsp, "jqc-lsp") {
                Some(_) => Ok(text.to_string()),
                None => insert_member(text, lsp, "jqc-lsp", ZED_LSP_ENTRY),
            }
        }
    }
}

fn zed_ensure_language(text: &str, lang: &str) -> Result<String, String> {
    let root = zed_parse(text)?;
    if root.kind != NodeKind::Object {
        return Err("settings.json root is not an object; refusing to modify".to_string());
    }
    match find_member(&root, "languages") {
        None => {
            let obj = format!(
                "{{\"JSON\":{ZED_LANGUAGE_OBJECT},\"JSONC\":{ZED_LANGUAGE_OBJECT}}}"
            );
            insert_member(text, &root, "languages", &obj)
        }
        Some(langs) => {
            if langs.kind != NodeKind::Object {
                return Err(
                    "existing \"languages\" setting is not an object; refusing to modify settings.json"
                        .to_string(),
                );
            }
            match find_member(langs, lang) {
                Some(lang_node) => {
                    if lang_node.kind != NodeKind::Object {
                        return Err(format!(
                            "existing \"languages.{lang}\" setting is not an object; refusing to modify settings.json"
                        ));
                    }
                    zed_ensure_language_fields(text, lang)
                }
                None => insert_member(text, langs, lang, ZED_LANGUAGE_OBJECT),
            }
        }
    }
}

fn zed_ensure_language_fields(text: &str, lang: &str) -> Result<String, String> {
    // 1. language_servers
    let root = zed_parse(text)?;
    let langs = find_member(&root, "languages")
        .ok_or_else(|| "internal error: languages setting missing".to_string())?;
    let lang_node = find_member(langs, lang)
        .ok_or_else(|| format!("internal error: languages.{lang} setting missing"))?;

    let text = match find_member(lang_node, "language_servers") {
        None => insert_member(text, lang_node, "language_servers", ZED_LANGUAGE_SERVERS)?,
        Some(node) => {
            if node.kind != NodeKind::Array {
                return Err(format!(
                    "existing \"languages.{lang}.language_servers\" setting is not an array; refusing to modify settings.json"
                ));
            }
            if array_contains_string(text, node, "jqc-lsp") {
                text.to_string()
            } else if let Some(last) = node.children.last() {
                let mut out = text.to_string();
                out.insert_str(last.end, ",\"jqc-lsp\"");
                out
            } else {
                let mut out = text.to_string();
                out.insert_str(node.start + 1, "\"jqc-lsp\"");
                out
            }
        }
    };

    // 2. formatter
    let root = zed_parse(&text)?;
    let langs = find_member(&root, "languages")
        .ok_or_else(|| "internal error: languages setting missing".to_string())?;
    let lang_node = find_member(langs, lang)
        .ok_or_else(|| format!("internal error: languages.{lang} setting missing"))?;

    match find_member(lang_node, "formatter") {
        None => insert_member(&text, lang_node, "formatter", ZED_FORMATTER_OBJECT),
        Some(node) => {
            if text[node.start..node.end].contains("jqc-fmt") {
                Ok(text)
            } else {
                let indent = line_indent(&text, node.start).unwrap_or_default();
                let replacement = pretty_json(ZED_FORMATTER_OBJECT, &indent);
                let mut out = text.to_string();
                out.replace_range(node.start..node.end, &replacement);
                Ok(out)
            }
        }
    }
}

fn zed_install(text: &str) -> Result<String, String> {
    let mut out = if text.trim().is_empty() {
        "{}\n".to_string()
    } else {
        text.to_string()
    };
    out = zed_ensure_lsp(&out)?;
    for lang in ["JSON", "JSONC"] {
        out = zed_ensure_language(&out, lang)?;
    }
    // Validate the final document and verify our settings are present.
    let root = zed_parse(&out)?;
    let lsp = find_member(&root, "lsp")
        .ok_or_else(|| "internal error: lsp setting missing after install".to_string())?;
    if find_member(lsp, "jqc-lsp").is_none() {
        return Err("internal error: lsp.jqc-lsp setting missing after install".to_string());
    }
    Ok(out)
}

fn zed_remove_language_bits(text: &str, lang: &str) -> Result<String, String> {
    let mut out = text.to_string();

    // 1. Remove "jqc-lsp" from language_servers
    {
        let root = zed_parse(&out)?;
        let Some(langs) = find_member(&root, "languages") else {
            return Ok(out);
        };
        if langs.kind != NodeKind::Object {
            return Ok(out);
        }
        let Some(lang_node) = find_member(langs, lang) else {
            return Ok(out);
        };
        if lang_node.kind != NodeKind::Object {
            return Ok(out);
        }
        if let Some(servers) = find_member(lang_node, "language_servers") {
            if servers.kind == NodeKind::Array {
                let target = escape_json_str("jqc-lsp");
                if let Some(idx) = servers
                    .children
                    .iter()
                    .position(|c| c.kind == NodeKind::String && out[c.start..c.end] == target)
                {
                    out = delete_child(&out, servers, idx);
                }
            }
        }
    }

    // 2. Remove language_servers if it is empty or only contains "..."
    {
        let root = zed_parse(&out)?;
        let Some(langs) = find_member(&root, "languages") else {
            return Ok(out);
        };
        let Some(lang_node) = find_member(langs, lang) else {
            return Ok(out);
        };
        if let Some(servers) = find_member(lang_node, "language_servers") {
            if servers.kind == NodeKind::Array {
                let only_ellipsis = servers
                    .children
                    .iter()
                    .all(|c| c.kind == NodeKind::String && &out[c.start..c.end] == "\"...\"");
                if servers.children.is_empty() || only_ellipsis {
                    if let Some(updated) = delete_member(&out, lang_node, "language_servers") {
                        out = updated;
                    }
                }
            }
        }
    }

    // 3. Remove the formatter if it is jqc-fmt
    {
        let root = zed_parse(&out)?;
        let Some(langs) = find_member(&root, "languages") else {
            return Ok(out);
        };
        let Some(lang_node) = find_member(langs, lang) else {
            return Ok(out);
        };
        if let Some(formatter) = find_member(lang_node, "formatter") {
            if out[formatter.start..formatter.end].contains("jqc-fmt") {
                if let Some(updated) = delete_member(&out, lang_node, "formatter") {
                    out = updated;
                }
            }
        }
    }

    // 4. Remove the language object if it is now empty
    {
        let root = zed_parse(&out)?;
        let Some(langs) = find_member(&root, "languages") else {
            return Ok(out);
        };
        if let Some(lang_node) = find_member(langs, lang) {
            if lang_node.kind == NodeKind::Object && lang_node.children.is_empty() {
                if let Some(updated) = delete_member(&out, langs, lang) {
                    out = updated;
                }
            }
        }
    }

    Ok(out)
}

fn remove_empty_object_member(text: &str, key: &str) -> Result<String, String> {
    let root = zed_parse(text)?;
    let Some(node) = find_member(&root, key) else {
        return Ok(text.to_string());
    };
    if node.kind == NodeKind::Object && node.children.is_empty() {
        if let Some(updated) = delete_member(text, &root, key) {
            return Ok(updated);
        }
    }
    Ok(text.to_string())
}

fn zed_uninstall(text: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(text.to_string());
    }
    let root = zed_parse(text)?;
    if root.kind != NodeKind::Object {
        return Err("settings.json root is not an object; refusing to modify".to_string());
    }

    let mut out = text.to_string();

    for lang in ["JSON", "JSONC"] {
        out = zed_remove_language_bits(&out, lang)?;
    }

    // Remove an empty "languages" object
    out = remove_empty_object_member(&out, "languages")?;

    // Remove lsp.jqc-lsp
    {
        let root = zed_parse(&out)?;
        if let Some(lsp) = find_member(&root, "lsp") {
            if lsp.kind == NodeKind::Object {
                if let Some(updated) = delete_member(&out, lsp, "jqc-lsp") {
                    out = updated;
                }
            }
        }
    }

    // Remove an empty "lsp" object
    out = remove_empty_object_member(&out, "lsp")?;

    Ok(out)
}

fn install_zed(opts: &EditorOptions) -> Result<String, String> {
    let path = zed_settings_path(opts);
    let original = read_or_empty(&path)?;
    let updated = zed_install(&original)?;
    if updated == original {
        return Ok(format!("zed: already installed ({})", path.display()));
    }
    if opts.dry_run {
        return Ok(format!("zed: would update {}", path.display()));
    }
    write_file_atomic(&path, &updated)?;
    Ok(format!(
        "zed: installed language server + formatter config in {}",
        path.display()
    ))
}

fn uninstall_zed(opts: &EditorOptions) -> Result<String, String> {
    let path = zed_settings_path(opts);
    if !path.exists() {
        return Ok(format!("zed: not installed ({} does not exist)", path.display()));
    }
    let original = read_file(&path)?;
    if original.trim().is_empty() {
        return Ok(format!("zed: not installed ({} is empty)", path.display()));
    }
    let updated = zed_uninstall(&original)?;
    zed_parse(&updated)?;
    if updated == original {
        return Ok(format!(
            "zed: not installed (no jqc entries in {})",
            path.display()
        ));
    }
    if opts.dry_run {
        return Ok(format!("zed: would update {}", path.display()));
    }
    write_file_atomic(&path, &updated)?;
    Ok(format!(
        "zed: removed language server + formatter config from {}",
        path.display()
    ))
}

// ── VS Code ────────────────────────────────────────────────────────────────

fn vscode_extension_dir(opts: &EditorOptions) -> PathBuf {
    opts.extensions_dir.join(format!(
        "{VSCODE_PUBLISHER}.{VSCODE_EXTENSION_NAME}-{VSCODE_VERSION}"
    ))
}

fn vscode_extension_dirs(opts: &EditorOptions) -> Vec<PathBuf> {
    let prefix = format!("{VSCODE_PUBLISHER}.{VSCODE_EXTENSION_NAME}-");
    let mut dirs = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&opts.extensions_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if name.starts_with(&prefix) {
                        dirs.push(path);
                    }
                }
            }
        }
    }
    dirs.sort();
    dirs
}

fn install_vscode(opts: &EditorOptions) -> Result<String, String> {
    let dir = vscode_extension_dir(opts);
    if opts.dry_run {
        return Ok(format!(
            "vscode: would install extension into {}",
            dir.display()
        ));
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    write_small_file(&dir.join("package.json"), VSCODE_PACKAGE_JSON)?;
    write_small_file(&dir.join("extension.js"), VSCODE_EXTENSION_JS)?;

    // Remove stale versions of the extension.
    for other in vscode_extension_dirs(opts) {
        if other != dir {
            let _ = std::fs::remove_dir_all(&other);
        }
    }

    Ok(format!(
        "vscode: installed extension into {}",
        dir.display()
    ))
}

fn uninstall_vscode(opts: &EditorOptions) -> Result<String, String> {
    let dirs = vscode_extension_dirs(opts);
    if dirs.is_empty() {
        return Ok(format!(
            "vscode: not installed (no jqc extension in {})",
            opts.extensions_dir.display()
        ));
    }
    if opts.dry_run {
        let list: Vec<String> = dirs
            .iter()
            .map(|d| d.display().to_string())
            .collect();
        return Ok(format!("vscode: would remove {}", list.join(", ")));
    }
    for dir in &dirs {
        std::fs::remove_dir_all(dir)
            .map_err(|e| format!("cannot remove {}: {e}", dir.display()))?;
    }
    Ok(format!(
        "vscode: removed extension from {}",
        opts.extensions_dir.display()
    ))
}

// ── Status ─────────────────────────────────────────────────────────────────

fn editor_status(editor: Editor, opts: &EditorOptions) -> Result<String, String> {
    match editor {
        Editor::Helix => {
            let path = helix_config_path(opts);
            if !path.exists() {
                return Ok(format!("not installed ({} does not exist)", path.display()));
            }
            let text = read_file(&path)?;
            if text.contains(HELIX_BEGIN) {
                Ok(format!(
                    "installed ({} contains the managed jqc block)",
                    path.display()
                ))
            } else if text.contains("jqc-lsp") {
                Ok(format!(
                    "installed ({} contains jqc configuration, not managed)",
                    path.display()
                ))
            } else {
                Ok(format!("not installed ({})", path.display()))
            }
        }
        Editor::Zed => {
            let path = zed_settings_path(opts);
            if !path.exists() {
                return Ok(format!("not installed ({} does not exist)", path.display()));
            }
            let text = read_file(&path)?;
            let root = zed_parse(&text)?;
            let has_lsp = find_member(&root, "lsp")
                .and_then(|l| find_member(l, "jqc-lsp"))
                .is_some();
            let has_fmt = find_member(&root, "languages")
                .and_then(|l| find_member(l, "JSON"))
                .and_then(|j| find_member(j, "formatter"))
                .is_some();
            if has_lsp && has_fmt {
                Ok(format!("installed ({})", path.display()))
            } else if has_lsp || has_fmt {
                Ok(format!("partially installed ({})", path.display()))
            } else {
                Ok(format!("not installed ({})", path.display()))
            }
        }
        Editor::Vscode => {
            let dirs = vscode_extension_dirs(opts);
            if dirs.is_empty() {
                Ok(format!("not installed ({})", opts.extensions_dir.display()))
            } else {
                let list: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
                Ok(format!("installed ({})", list.join(", ")))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "jqc-editor-test-{}-{}-{}",
            std::process::id(),
            name,
            n
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn parse_jsonc(text: &str) -> crate::parser::JsonValue {
        Parser::new(&crate::jsonc::strip_jsonc_comments(text))
            .allow_trailing_commas()
            .parse()
            .expect("parse JSONC")
    }

    fn get<'a>(
        v: &'a crate::parser::JsonValue,
        key: &str,
    ) -> Option<&'a crate::parser::JsonValue> {
        match v {
            crate::parser::JsonValue::Object(pairs) => {
                pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v)
            }
            _ => None,
        }
    }

    // ── Helix ──────────────────────────────────────────────────────────

    #[test]
    fn test_helix_upsert_empty() {
        let out = helix_upsert("");
        assert!(out.starts_with(HELIX_BEGIN));
        assert!(out.contains("[language-server.jqc-lsp]"));
        assert!(out.contains("formatter = { command = \"jqc-fmt\" }"));
        assert!(out.ends_with(&format!("{HELIX_END}\n")));
        assert!(validate_toml(&out).is_ok());
    }

    #[test]
    fn test_helix_upsert_preserves_existing_and_is_idempotent() {
        let original = "[settings]\n# my settings\ntheme = \"base16_default\"\n";
        let once = helix_upsert(original);
        assert!(once.starts_with(original));
        assert!(once.contains(HELIX_BEGIN));
        assert!(validate_toml(&once).is_ok());

        let twice = helix_upsert(&once);
        assert_eq!(once, twice, "helix upsert must be idempotent");
        assert_eq!(once.matches(HELIX_BEGIN).count(), 1);
    }

    #[test]
    fn test_helix_remove_restores_original() {
        let original = "[editor]\nline-number = \"relative\"\n";
        let with_jqc = helix_upsert(original);
        let (removed, did_remove) = helix_remove(&with_jqc);
        assert!(did_remove);
        assert_eq!(removed, original);

        let (again, did_remove) = helix_remove(&removed);
        assert!(!did_remove);
        assert_eq!(again, original);
    }

    #[test]
    fn test_helix_upsert_replaces_existing_block() {
        let original = "[editor]\nx = 1\n";
        let installed = helix_upsert(original);
        let patched = installed.replace("args = []", "args = [\"--stdio\"]");
        assert_ne!(patched, installed);
        let reinstalled = helix_upsert(&patched);
        assert!(reinstalled.contains("args = []"));
        assert_eq!(reinstalled, installed);
    }

    #[test]
    fn test_helix_install_uninstall_on_disk() {
        let dir = temp_dir("helix");
        let opts = EditorOptions {
            config_dir: dir.join("config"),
            extensions_dir: dir.join("extensions"),
            dry_run: false,
        };
        let path = helix_config_path(&opts);
        let original = "[editor]\nline-number = \"relative\"\n";
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, original).unwrap();

        // Dry run does not modify the file.
        let dry = EditorOptions {
            dry_run: true,
            ..opts.clone()
        };
        assert!(install_helix(&dry).is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        // Install, then uninstall.
        assert!(install_helix(&opts).is_ok());
        assert!(std::fs::read_to_string(&path).unwrap().contains(HELIX_BEGIN));
        assert!(uninstall_helix(&opts).is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        // Backup contains the original content.
        let backup = backup_path(&path);
        assert!(backup.exists());
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), original);

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── JSONC insertion helper ────────────────────────────────────────

    #[test]
    fn test_insert_member_empty_object() {
        let text = "{}";
        let root = parse_structure(text).unwrap();
        let out = insert_member(text, &root, "a", "1").unwrap();
        assert_eq!(out, "{\n  \"a\": 1\n}");
        assert!(parse_structure(&out).is_ok());
    }

    #[test]
    fn test_insert_member_existing_members() {
        let text = "{\n  \"a\": 1\n}\n";
        let root = parse_structure(text).unwrap();
        let out = insert_member(text, &root, "b", "2").unwrap();
        assert_eq!(out, "{\n  \"a\": 1,\n  \"b\": 2\n}\n");
        let parsed = parse_jsonc(&out);
        assert_eq!(get(&parsed, "a").unwrap(), &crate::parser::JsonValue::Number("1".into()));
        assert_eq!(get(&parsed, "b").unwrap(), &crate::parser::JsonValue::Number("2".into()));
    }

    #[test]
    fn test_insert_member_single_line_object() {
        let text = "{\"a\": 1}";
        let root = parse_structure(text).unwrap();
        let out = insert_member(text, &root, "b", "2").unwrap();
        assert!(parse_structure(&out).is_ok());
        assert_eq!(get(&parse_jsonc(&out), "b").unwrap(), &crate::parser::JsonValue::Number("2".into()));
    }

    #[test]
    fn test_insert_member_object_with_trailing_comma() {
        let text = "{\n  \"a\": 1,\n}";
        let root = parse_structure(text).unwrap();
        let out = insert_member(text, &root, "b", "2").unwrap();
        assert!(parse_structure(&out).is_ok());
        let parsed = parse_jsonc(&out);
        assert_eq!(get(&parsed, "a").unwrap(), &crate::parser::JsonValue::Number("1".into()));
        assert_eq!(get(&parsed, "b").unwrap(), &crate::parser::JsonValue::Number("2".into()));
    }

    // ── Zed ────────────────────────────────────────────────────────────

    fn assert_zed_installed(out: &str) {
        assert!(parse_structure(out).is_ok(), "invalid JSONC:\n{out}");
        let v = parse_jsonc(out);
        let lsp = get(&v, "lsp").expect("lsp");
        let jqc_lsp = get(lsp, "jqc-lsp").expect("lsp.jqc-lsp");
        let path = get(get(jqc_lsp, "binary").expect("binary"), "path").expect("binary.path");
        assert_eq!(path, &crate::parser::JsonValue::String("jqc-lsp".into()));
        for lang in ["JSON", "JSONC"] {
            let lang_v = get(get(&v, "languages").expect("languages"), lang)
                .unwrap_or_else(|| panic!("languages.{lang}"));
            let servers = get(lang_v, "language_servers").expect("language_servers");
            match servers {
                crate::parser::JsonValue::Array(items) => {
                    assert!(items.contains(&crate::parser::JsonValue::String("jqc-lsp".into())));
                }
                _ => panic!("language_servers should be an array"),
            }
            let formatter = get(lang_v, "formatter").expect("formatter");
            let external = get(formatter, "external").expect("formatter.external");
            assert_eq!(
                get(external, "command").unwrap(),
                &crate::parser::JsonValue::String("jqc-fmt".into())
            );
        }
    }

    #[test]
    fn test_zed_install_fresh() {
        let out = zed_install("").unwrap();
        assert_zed_installed(&out);
        // Idempotent
        let again = zed_install(&out).unwrap();
        assert_eq!(out, again);
    }

    #[test]
    fn test_zed_install_preserves_comment_and_other_settings() {
        let original = "{\n  // Zed settings\n  \"theme\": \"One Dark\",\n  \"ui_font_size\": 16,\n}\n";
        let out = zed_install(original).unwrap();
        assert_zed_installed(&out);
        assert!(out.contains("// Zed settings"), "comment lost");
        let v = parse_jsonc(&out);
        assert_eq!(
            get(&v, "theme"),
            Some(&crate::parser::JsonValue::String("One Dark".into()))
        );
        assert_eq!(
            get(&v, "ui_font_size"),
            Some(&crate::parser::JsonValue::Number("16".into()))
        );

        // Uninstall restores the original data (except our additions).
        let removed = zed_uninstall(&out).unwrap();
        assert!(parse_structure(&removed).is_ok());
        let rv = parse_jsonc(&removed);
        assert_eq!(
            get(&rv, "theme"),
            Some(&crate::parser::JsonValue::String("One Dark".into()))
        );
        assert!(get(&rv, "lsp").is_none(), "lsp not fully removed: {removed}");
        assert!(
            get(&rv, "languages").is_none(),
            "languages not fully removed: {removed}"
        );
        assert!(removed.contains("// Zed settings"), "comment lost on removal");
    }

    #[test]
    fn test_zed_install_merges_existing_lsp_and_languages() {
        let original = "{\n  \"lsp\": {\n    \"other\": {\n      \"binary\": { \"path\": \"other-lsp\" }\n    }\n  },\n  \"languages\": {\n    \"JSON\": {\n      \"language_servers\": [\"other-lsp\"]\n    }\n  }\n}\n";
        let out = zed_install(original).unwrap();
        assert_zed_installed(&out);
        let v = parse_jsonc(&out);
        assert!(get(get(&v, "lsp").unwrap(), "other").is_some());
        let json_lang = get(get(&v, "languages").unwrap(), "JSON").unwrap();
        match get(json_lang, "language_servers").unwrap() {
            crate::parser::JsonValue::Array(items) => {
                assert!(items.contains(&crate::parser::JsonValue::String("other-lsp".into())));
                assert!(items.contains(&crate::parser::JsonValue::String("jqc-lsp".into())));
            }
            _ => panic!("expected array"),
        }

        // Uninstall leaves the pre-existing settings intact.
        let removed = zed_uninstall(&out).unwrap();
        let rv = parse_jsonc(&removed);
        assert!(get(get(&rv, "lsp").unwrap(), "other").is_some());
        assert!(get(get(&rv, "lsp").unwrap(), "jqc-lsp").is_none());
        let json_lang = get(get(&rv, "languages").unwrap(), "JSON").unwrap();
        assert!(get(json_lang, "formatter").is_none());
        match get(json_lang, "language_servers").unwrap() {
            crate::parser::JsonValue::Array(items) => {
                assert_eq!(items, &vec![crate::parser::JsonValue::String("other-lsp".into())]);
            }
            _ => panic!("expected array"),
        }
        // JSONC entry (created by us) is gone.
        assert!(get(get(&rv, "languages").unwrap(), "JSONC").is_none());
    }

    #[test]
    fn test_zed_uninstall_keeps_foreign_formatter() {
        let original = "{\n  \"languages\": {\n    \"JSON\": {\n      \"formatter\": { \"external\": { \"command\": \"prettier\" } }\n    }\n  }\n}\n";
        let out = zed_install(original).unwrap();
        // install replaces formatter with jqc-fmt
        assert_zed_installed(&out);

        // If user switches the formatter to something else after install,
        // uninstall must not remove it.
        let user_changed = out.replace("jqc-fmt", "prettier");
        let removed = zed_uninstall(&user_changed).unwrap();
        let rv = parse_jsonc(&removed);
        let json_lang = get(get(&rv, "languages").unwrap(), "JSON").unwrap();
        assert!(get(json_lang, "formatter").is_some());
    }

    #[test]
    fn test_zed_install_rejects_invalid_json() {
        let original = "{ \"a\": ";
        let err = zed_install(original).unwrap_err();
        assert!(err.contains("invalid settings.json"), "unexpected error: {err}");
    }

    #[test]
    fn test_zed_install_rejects_non_object_lsp() {
        let original = "{\n  \"lsp\": [1, 2]\n}\n";
        let err = zed_install(original).unwrap_err();
        assert!(err.contains("not an object"), "unexpected error: {err}");
    }

    #[test]
    fn test_zed_install_and_uninstall_on_disk() {
        let dir = temp_dir("zed");
        let opts = EditorOptions {
            config_dir: dir.join("config"),
            extensions_dir: dir.join("extensions"),
            dry_run: false,
        };
        let path = zed_settings_path(&opts);
        let original = "{\n  // keep\n  \"a\": 1\n}\n";
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, original).unwrap();

        // Dry run does not modify the file.
        let dry = EditorOptions { dry_run: true, ..opts.clone() };
        assert!(install_zed(&dry).is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        assert!(install_zed(&opts).is_ok());
        let installed = std::fs::read_to_string(&path).unwrap();
        assert!(installed.contains("jqc-lsp"));
        assert!(installed.contains("jqc-fmt"));
        assert!(installed.contains("// keep"));

        // Second install is a no-op.
        assert!(install_zed(&opts).is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), installed);

        assert!(uninstall_zed(&opts).is_ok());
        let removed = std::fs::read_to_string(&path).unwrap();
        assert!(!removed.contains("jqc-lsp"));
        assert!(!removed.contains("jqc-fmt"));
        assert!(removed.contains("// keep"));
        assert_eq!(parse_jsonc(&removed), parse_jsonc(original));
        assert_eq!(removed, original, "uninstall must restore the original file");

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── VS Code ───────────────────────────────────────────────────────

    #[test]
    fn test_embedded_vscode_manifest_matches_version() {
        let v = Parser::new(VSCODE_PACKAGE_JSON).parse().unwrap();
        assert_eq!(
            get(&v, "version"),
            Some(&crate::parser::JsonValue::String(VSCODE_VERSION.into()))
        );
        assert_eq!(
            get(&v, "name"),
            Some(&crate::parser::JsonValue::String(VSCODE_EXTENSION_NAME.into()))
        );
        assert_eq!(
            get(&v, "publisher"),
            Some(&crate::parser::JsonValue::String(VSCODE_PUBLISHER.into()))
        );
        assert!(VSCODE_EXTENSION_JS.contains("jqc-lsp"));
        assert!(VSCODE_EXTENSION_JS.contains("jqc-fmt"));
    }

    #[test]
    fn test_vscode_install_uninstall_on_disk() {
        let dir = temp_dir("vscode");
        let opts = EditorOptions {
            config_dir: dir.join("config"),
            extensions_dir: dir.join("extensions"),
            dry_run: false,
        };

        // Dry run writes nothing.
        let dry = EditorOptions { dry_run: true, ..opts.clone() };
        assert!(install_vscode(&dry).is_ok());
        assert!(!opts.extensions_dir.exists());

        // Install writes the extension files.
        assert!(install_vscode(&opts).is_ok());
        let ext_dir = vscode_extension_dir(&opts);
        assert!(ext_dir.join("package.json").is_file());
        assert!(ext_dir.join("extension.js").is_file());
        assert_eq!(
            std::fs::read_to_string(ext_dir.join("extension.js")).unwrap(),
            VSCODE_EXTENSION_JS
        );

        // Status reports installed.
        let status = editor_status(Editor::Vscode, &opts).unwrap();
        assert!(status.starts_with("installed"), "status: {status}");

        // Second install is a no-op.
        assert!(install_vscode(&opts).is_ok());
        assert!(ext_dir.is_dir());

        // Uninstall removes it.
        assert!(uninstall_vscode(&opts).is_ok());
        assert!(!ext_dir.exists());
        let status = editor_status(Editor::Vscode, &opts).unwrap();
        assert!(status.starts_with("not installed"), "status: {status}");

        // Uninstall again is a no-op.
        assert!(uninstall_vscode(&opts).is_ok());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_vscode_install_removes_stale_version() {
        let dir = temp_dir("vscode_stale");
        let opts = EditorOptions {
            config_dir: dir.join("config"),
            extensions_dir: dir.join("extensions"),
            dry_run: false,
        };
        let stale = opts.extensions_dir.join("jqc.jqc-vscode-0.0.1");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(stale.join("package.json"), "{}").unwrap();

        assert!(install_vscode(&opts).is_ok());
        assert!(!stale.exists(), "stale extension version should be removed");
        assert!(vscode_extension_dir(&opts).is_dir());

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── Argument parsing ──────────────────────────────────────────────

    #[test]
    fn test_parse_editor_args_defaults_to_all() {
        let parsed = parse_editor_args(&[]).unwrap();
        assert_eq!(
            parsed.editors,
            vec![Editor::Vscode, Editor::Zed, Editor::Helix]
        );
        assert!(!parsed.options.dry_run);
    }

    #[test]
    fn test_parse_editor_args_targets_and_options() {
        let args: Vec<String> = vec![
            "helix".into(),
            "zed".into(),
            "--dry-run".into(),
            "--config-dir".into(),
            "/tmp/cfg".into(),
            "--extensions-dir".into(),
            "/tmp/ext".into(),
        ];
        let parsed = parse_editor_args(&args).unwrap();
        assert_eq!(parsed.editors, vec![Editor::Helix, Editor::Zed]);
        assert!(parsed.options.dry_run);
        assert_eq!(parsed.options.config_dir, PathBuf::from("/tmp/cfg"));
        assert_eq!(parsed.options.extensions_dir, PathBuf::from("/tmp/ext"));
    }

    #[test]
    fn test_parse_editor_args_duplicates_and_all() {
        let args: Vec<String> = vec!["helix".into(), "helix".into(), "all".into()];
        let parsed = parse_editor_args(&args).unwrap();
        assert_eq!(
            parsed.editors,
            vec![Editor::Vscode, Editor::Zed, Editor::Helix]
        );
    }

    #[test]
    fn test_parse_editor_args_errors() {
        assert!(parse_editor_args(&["firefox".to_string()]).is_err());
        assert!(parse_editor_args(&["--nope".to_string()]).is_err());
        assert!(parse_editor_args(&["--config-dir".to_string()]).is_err());
        assert!(parse_editor_args(&["--extensions-dir".to_string()]).is_err());
    }

    #[test]
    fn test_editor_status_reports_after_install() {
        let dir = temp_dir("status");
        let opts = EditorOptions {
            config_dir: dir.join("config"),
            extensions_dir: dir.join("extensions"),
            dry_run: false,
        };
        // Nothing installed yet.
        for editor in [Editor::Helix, Editor::Zed, Editor::Vscode] {
            let s = editor_status(editor, &opts).unwrap();
            assert!(s.starts_with("not installed"), "{editor:?}: {s}");
        }
        // Install all and re-check.
        for editor in [Editor::Helix, Editor::Zed, Editor::Vscode] {
            install_editor(editor, &opts).unwrap();
        }
        for editor in [Editor::Helix, Editor::Zed, Editor::Vscode] {
            let s = editor_status(editor, &opts).unwrap();
            assert!(s.starts_with("installed"), "{editor:?}: {s}");
        }
        // Uninstall all and re-check.
        for editor in [Editor::Helix, Editor::Zed, Editor::Vscode] {
            uninstall_editor(editor, &opts).unwrap();
        }
        for editor in [Editor::Helix, Editor::Zed, Editor::Vscode] {
            let s = editor_status(editor, &opts).unwrap();
            assert!(s.starts_with("not installed"), "{editor:?}: {s}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
