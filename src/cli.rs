use std::io::Read;

use crate::parser::{JsonValue, Parser};

// ── CLI ────────────────────────────────────────────────────────────────────

// ── Authoritative jq help text (version 1.8.1) ─────────────────────────────
// This must match `jq -h` output byte-for-byte. Tabs and spacing are significant.

pub const JQ_HELP: &str = concat!(
    "jqc - commandline JSON processor [version 1.8.1]\n",
    "\n",
    "Usage:\tjqc [options] <jq filter> [file...]\n",
    "\tjqc [options] --args <jq filter> [strings...]\n",
    "\tjqc [options] --jsonargs <jq filter> [JSON_TEXTS...]\n",
    "\n",
    "jqc is a tool for processing JSON inputs, applying the given filter to\n",
    "its JSON text inputs and producing the filter's results as JSON on\n",
    "standard output.\n",
    "\n",
    "The simplest filter is ., which copies jqc's input to its output\n",
    "unmodified except for formatting. For more advanced filters see\n",
    "the jqc(1) manpage (",
    "\"man jq\"",
    ") and/or https://jqlang.org/.\n",
    "\n",
    "Example:\n",
    "\n",
    "\t$ echo '{\"foo\": 0}' | jqc .\n",
    "\t{\n",
    "\t  \"foo\": 0\n",
    "\t}\n",
    "\n",
    "Command options:\n",
    "  -n, --null-input          use `null` as the single input value;\n",
    "  -R, --raw-input           read each line as string instead of JSON;\n",
    "  -s, --slurp               read all inputs into an array and use it as\n",
    "                            the single input value;\n",
    "  -c, --compact-output      compact instead of pretty-printed output;\n",
    "  -r, --raw-output          output strings without escapes and quotes;\n",
    "      --raw-output0         implies -r and output NUL after each output;\n",
    "  -j, --join-output         implies -r and output without newline after\n",
    "                            each output;\n",
    "  -a, --ascii-output        output strings by only ASCII characters\n",
    "                            using escape sequences;\n",
    "  -S, --sort-keys           sort keys of each object on output;\n",
    "  -C, --color-output        colorize JSON output;\n",
    "  -M, --monochrome-output   disable colored output;\n",
    "      --tab                 use tabs for indentation;\n",
    "      --indent n            use n spaces for indentation (max 7 spaces);\n",
    "      --unbuffered          flush output stream after each output;\n",
    "      --stream              parse the input value in streaming fashion;\n",
    "      --stream-errors       implies --stream and report parse error as\n",
    "                            an array;\n",
    "      --seq                 parse input/output as application/json-seq;\n",
    "  -f, --from-file           load the filter from a file;\n",
    "  -L, --library-path dir    search modules from the directory;\n",
    "      --arg name value      set $name to the string value;\n",
    "      --argjson name value  set $name to the JSON value;\n",
    "      --slurpfile name file set $name to an array of JSON values read\n",
    "                            from the file;\n",
    "      --rawfile name file   set $name to string contents of file;\n",
    "      --args                consume remaining arguments as positional\n",
    "                            string values;\n",
    "      --jsonargs            consume remaining arguments as positional\n",
    "                            JSON values;\n",
    "  -e, --exit-status         set exit status code based on the output;\n",
    "  -V, --version             show the version;\n",
    "  --build-configuration     show jqc's build configuration;\n",
    "  -h, --help                show the help;\n",
    "  --                        terminates argument processing;\n",
    "\n",
    "Named arguments are also available as $ARGS.named[], while\n",
    "positional arguments are available as $ARGS.positional[].\n",
);

pub struct Options {
    pub help: bool,
    pub version: bool,
    pub null_input: bool,
    pub raw_input: bool,
    pub slurp: bool,
    pub compact_output: bool,
    pub raw_output: bool,
    pub join_output: bool,
    pub raw_output0: bool,
    pub ascii_output: bool,
    pub sort_keys: bool,
    pub jsonc: bool,
    pub jsonc_trailing: bool,
    pub stream: bool,
    pub from: Option<String>,
    pub to: Option<String>,
    pub help_cmd: bool,
    pub help_topic: Option<String>,
    pub filter: Option<String>,
    pub files: Vec<String>,
    /// Variables set by `--arg`/`--argjson`/`--slurpfile`/`--rawfile`.
    /// Not yet referenced by the (identity) filter, but validated and stored
    /// for future filter support.
    pub vars: Vec<(String, JsonValue)>,
    /// `-e` / `--exit-status`
    pub exit_status: bool,
    /// `--indent n` (default 2; unused when `use_tabs` is true)
    pub indent: usize,
    /// `--tab` or `--indent -1`
    pub use_tabs: bool,
    /// `-f` / `--from-file` filter files (read and concatenated)
    pub filter_files: Vec<String>,
    /// `-L` / `--library-path` directories (accepted; modules not loaded)
    pub library_paths: Vec<String>,
    /// `--unbuffered`
    pub unbuffered: bool,
    /// `--args` / `--jsonargs` mode
    pub args_mode: bool,
    /// `--jsonargs` (parse positional args as JSON)
    pub jsonargs: bool,
    /// Positional arguments collected for `$ARGS.positional`
    pub positional: Vec<JsonValue>,
    /// `--build-configuration`
    pub build_configuration: bool,
    /// `--seq` (RFC 7464 JSON text sequences)
    pub seq: bool,
    /// `--stream-errors` (implies `--stream`)
    pub stream_errors: bool,
    /// `-C` / `-M` color output (false by default, like jq when not a TTY)
    pub color: bool,
    /// `-M` (monochrome output; takes precedence over `-C` regardless of order)
    pub monochrome: bool,
}

pub fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options {
        help: false,
        version: false,
        null_input: false,
        raw_input: false,
        slurp: false,
        compact_output: false,
        raw_output: false,
        join_output: false,
        raw_output0: false,
        ascii_output: false,
        sort_keys: false,
        jsonc: false,
        jsonc_trailing: false,
        stream: false,
        from: None,
        to: None,
        help_cmd: false,
        help_topic: None,
        filter: None,
        files: Vec::new(),
        vars: Vec::new(),
        exit_status: false,
        indent: 2,
        use_tabs: false,
        filter_files: Vec::new(),
        library_paths: Vec::new(),
        unbuffered: false,
        args_mode: false,
        jsonargs: false,
        positional: Vec::new(),
        build_configuration: false,
        seq: false,
        stream_errors: false,
        color: false,
        monochrome: false,
    };

    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        if arg == "-h" || arg == "--help" {
            opts.help = true;
            i += 1;
        } else if arg == "-V" || arg == "--version" {
            opts.version = true;
            i += 1;
        } else if arg == "-n" || arg == "--null-input" {
            opts.null_input = true;
            i += 1;
        } else if arg == "-R" || arg == "--raw-input" {
            opts.raw_input = true;
            i += 1;
        } else if arg == "-s" || arg == "--slurp" {
            opts.slurp = true;
            i += 1;
        } else if arg == "-c" || arg == "--compact-output" {
            opts.compact_output = true;
            i += 1;
        } else if arg == "-r" || arg == "--raw-output" {
            opts.raw_output = true;
            i += 1;
        } else if arg == "-j" || arg == "--join-output" {
            opts.raw_output = true;
            opts.join_output = true;
            i += 1;
        } else if arg == "--raw-output0" {
            opts.raw_output = true;
            opts.raw_output0 = true;
            i += 1;
        } else if arg == "-a" || arg == "--ascii-output" {
            opts.ascii_output = true;
            i += 1;
        } else if arg == "-S" || arg == "--sort-keys" {
            opts.sort_keys = true;
            i += 1;
        } else if arg == "--jsonc" || arg == "--strip-comments" {
            opts.jsonc = true;
            i += 1;
        } else if arg == "--jsonc-trailing" {
            opts.jsonc = true;
            opts.jsonc_trailing = true;
            i += 1;
        } else if arg == "--stream" {
            opts.stream = true;
            i += 1;
        } else if arg == "-e" || arg == "--exit-status" {
            opts.exit_status = true;
            i += 1;
        } else if arg == "--tab" {
            opts.use_tabs = true;
            opts.indent = 1;
            i += 1;
        } else if arg == "--indent" {
            if i + 1 >= args.len() {
                return Err("jqc: --indent takes one parameter\nUse jqc --help for help with command-line options,\nor see the jqc manpage, or online docs  at https://jqlang.org".to_string());
            }
            match args[i + 1].parse::<i32>() {
                Ok(-1) => {
                    opts.use_tabs = true;
                    opts.indent = 1;
                }
                Ok(n) if (0..=7).contains(&n) => {
                    opts.indent = n as usize;
                    opts.use_tabs = false;
                }
                _ => {
                    return Err("jqc: --indent takes a number between -1 and 7\nUse jqc --help for help with command-line options,\nor see the jqc manpage, or online docs  at https://jqlang.org".to_string());
                }
            }
            i += 2;
        } else if arg == "-f" || arg == "--from-file" {
            if i + 1 >= args.len() {
                return Err(JQ_HELP.to_string());
            }
            opts.filter_files.push(args[i + 1].clone());
            i += 2;
        } else if arg == "-L" || arg == "--library-path" {
            if i + 1 >= args.len() {
                return Err("-L takes a parameter: (e.g. -L /search/path or -L/search/path)\nUse jqc --help for help with command-line options,\nor see the jqc manpage, or online docs  at https://jqlang.org".to_string());
            }
            opts.library_paths.push(args[i + 1].clone());
            i += 2;
        } else if arg == "--unbuffered" {
            opts.unbuffered = true;
            i += 1;
        } else if arg == "--args" {
            opts.args_mode = true;
            opts.jsonargs = false;
            i += 1;
        } else if arg == "--jsonargs" {
            opts.args_mode = true;
            opts.jsonargs = true;
            i += 1;
        } else if arg == "--build-configuration" {
            opts.build_configuration = true;
            i += 1;
        } else if arg == "--seq" {
            opts.seq = true;
            i += 1;
        } else if arg == "--stream-errors" {
            opts.stream_errors = true;
            opts.stream = true;
            i += 1;
        } else if arg == "-C" || arg == "--color-output" {
            opts.color = true;
            i += 1;
        } else if arg == "-M" || arg == "--monochrome-output" {
            opts.monochrome = true;
            i += 1;
        } else if arg == "--arg" {
            if i + 2 >= args.len() {
                return Err("jqc: --arg takes two parameters (e.g. --arg varname value)".to_string());
            }
            let name = args[i + 1].clone();
            let value = args[i + 2].clone();
            opts.vars.push((name, JsonValue::String(value)));
            i += 3;
        } else if arg == "--argjson" {
            if i + 2 >= args.len() {
                return Err("jqc: --argjson takes two parameters (e.g. --argjson varname value)".to_string());
            }
            let name = args[i + 1].clone();
            let value = args[i + 2].clone();
            let parsed = Parser::new(&value)
                .parse()
                .map_err(|_| "jqc: invalid JSON text passed to --argjson".to_string())?;
            opts.vars.push((name, parsed));
            i += 3;
        } else if arg == "--slurpfile" {
            if i + 2 >= args.len() {
                return Err("jqc: --slurpfile takes two parameters (e.g. --slurpfile varname file)".to_string());
            }
            let name = args[i + 1].clone();
            let file = args[i + 2].clone();
            let content = std::fs::read_to_string(&file)
                .map_err(|e| format!("jqc: Bad JSON in --slurpfile {name} {file}: {e}"))?;
            let parsed = Parser::new(&content)
                .parse_sequence()
                .map_err(|e| format!("jqc: parse error: {e}"))?;
            opts.vars.push((name, JsonValue::Array(parsed)));
            i += 3;
        } else if arg == "--rawfile" {
            if i + 2 >= args.len() {
                return Err("jqc: --rawfile takes two parameters (e.g. --rawfile varname file)".to_string());
            }
            let name = args[i + 1].clone();
            let file = args[i + 2].clone();
            let content = std::fs::read_to_string(&file)
                .map_err(|e| format!("jqc: Bad JSON in --rawfile {name} {file}: {e}"))?;
            opts.vars.push((name, JsonValue::String(content)));
            i += 3;
        } else if arg == "--from" {
            if i + 1 >= args.len() {
                return Err("jqc: error: --from requires a format".to_string());
            }
            opts.from = Some(args[i + 1].clone());
            i += 2;
        } else if arg == "--to" {
            if i + 1 >= args.len() {
                return Err("jqc: error: --to requires a format".to_string());
            }
            opts.to = Some(args[i + 1].clone());
            i += 2;
        } else if arg == "--" {
            i += 1;
            while i < args.len() {
                if opts.args_mode && (opts.filter.is_some() || !opts.filter_files.is_empty()) {
                    if opts.jsonargs {
                        let parsed = Parser::new(&args[i])
                            .parse()
                            .map_err(|_| "jqc: invalid JSON text passed to --jsonargs".to_string())?;
                        opts.positional.push(parsed);
                    } else {
                        opts.positional.push(JsonValue::String(args[i].clone()));
                    }
                } else {
                    opts.files.push(args[i].clone());
                }
                i += 1;
            }
        } else if arg.len() > 1
            && arg.starts_with('-')
            && !arg.starts_with("--")
            && arg
                .chars()
                .nth(1)
                .is_some_and(|c| c.is_ascii_alphabetic())
        {
            // Short option cluster (`-nc`, `-rS`, ...): process each character
            // in turn, like jq does.  Unknown characters are reported
            // individually (`Unknown option -x`).
            let cluster: Vec<char> = arg.chars().skip(1).collect();
            let mut ci = 0;
            while ci < cluster.len() {
                match cluster[ci] {
                    'h' => opts.help = true,
                    'V' => opts.version = true,
                    'n' => opts.null_input = true,
                    'R' => opts.raw_input = true,
                    's' => opts.slurp = true,
                    'c' => opts.compact_output = true,
                    'r' => opts.raw_output = true,
                    'j' => {
                        opts.raw_output = true;
                        opts.join_output = true;
                    }
                    'a' => opts.ascii_output = true,
                    'S' => opts.sort_keys = true,
                    'e' => opts.exit_status = true,
                    'C' => opts.color = true,
                    'M' => opts.monochrome = true,
                    'f' => {
                        if i + 1 >= args.len() {
                            return Err(JQ_HELP.to_string());
                        }
                        opts.filter_files.push(args[i + 1].clone());
                        i += 1;
                    }
                    'L' => {
                        if i + 1 >= args.len() {
                            return Err("-L takes a parameter: (e.g. -L /search/path or -L/search/path)\nUse jqc --help for help with command-line options,\nor see the jqc manpage, or online docs  at https://jqlang.org".to_string());
                        }
                        opts.library_paths.push(args[i + 1].clone());
                        i += 1;
                    }
                    other => {
                        return Err(format!(
                            "jqc: Unknown option -{other}\nUse jqc --help for help with command-line options,\nor see the jqc manpage, or online docs  at https://jqlang.org"
                        ));
                    }
                }
                ci += 1;
            }
            i += 1;
        } else if is_option(arg) {
            return Err(format!(
                "jqc: Unknown option {arg}\nUse jqc --help for help with command-line options,\nor see the jqc manpage, or online docs  at https://jqlang.org"
            ));
        } else {
            if opts.filter.is_none() && opts.filter_files.is_empty() && arg == "help" {
                opts.help_cmd = true;
                i += 1;
                if i < args.len() && !args[i].starts_with('-') {
                    opts.help_topic = Some(args[i].clone());
                    i += 1;
                }
            } else if opts.args_mode
                && (opts.filter.is_some() || !opts.filter_files.is_empty())
            {
                // `--args`/`--jsonargs`: remaining arguments are positional
                // values for `$ARGS.positional`.
                if opts.jsonargs {
                    let parsed = Parser::new(arg)
                        .parse()
                        .map_err(|_| "jqc: invalid JSON text passed to --jsonargs".to_string())?;
                    opts.positional.push(parsed);
                } else {
                    opts.positional.push(JsonValue::String(arg.clone()));
                }
                i += 1;
            } else {
                if opts.filter.is_none() && opts.filter_files.is_empty() {
                    opts.filter = Some(arg.clone());
                } else {
                    opts.files.push(arg.clone());
                }
                i += 1;
            }
        }
    }

    Ok(opts)
}

/// True if `arg` looks like an option rather than a jq filter.
///
/// Matches jq's rule: `-` followed by an ASCII letter (or a second `-` for
/// long options) is an option.  Anything else (e.g. `-5`, `-.foo`, `-$x`, `-`)
/// is treated as the filter so negative numbers and expressions starting with
/// `-` work without escaping.
fn is_option(arg: &str) -> bool {
    arg.len() > 1
        && arg.starts_with('-')
        && arg
            .chars()
            .nth(1)
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '-')
}

pub fn read_stdin_bytes() -> Vec<u8> {
    let mut buf = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut buf);
    buf
}
