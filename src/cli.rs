use std::io::Read;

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
    pub ascii_output: bool,
    pub sort_keys: bool,
    pub jsonc: bool,
    pub from: Option<String>,
    pub to: Option<String>,
    pub help_cmd: bool,
    pub help_topic: Option<String>,
    pub filter: Option<String>,
    pub files: Vec<String>,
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
        ascii_output: false,
        sort_keys: false,
        jsonc: false,
        from: None,
        to: None,
        help_cmd: false,
        help_topic: None,
        filter: None,
        files: Vec::new(),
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
        } else if arg == "-a" || arg == "--ascii-output" {
            opts.ascii_output = true;
            i += 1;
        } else if arg == "-S" || arg == "--sort-keys" {
            opts.sort_keys = true;
            i += 1;
        } else if arg == "--jsonc" || arg == "--strip-comments" {
            opts.jsonc = true;
            i += 1;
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
                opts.files.push(args[i].clone());
                i += 1;
            }
        } else if arg.starts_with('-') && arg.len() > 1 {
            return Err(format!("jqc: error: unknown option {}", arg));
        } else {
            if opts.filter.is_none() && arg == "help" {
                opts.help_cmd = true;
                i += 1;
                if i < args.len() && !args[i].starts_with('-') {
                    opts.help_topic = Some(args[i].clone());
                    i += 1;
                }
            } else {
                if opts.filter.is_none() {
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

pub fn read_stdin_bytes() -> Vec<u8> {
    let mut buf = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut buf);
    buf
}
