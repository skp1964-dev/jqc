//! Comprehensive online help for jqc.
//!
//! This module provides the jqc help system:
//!
//!   * `LONG_HELP` — a full manpage / user guide, printed by `jqc help`.
//!   * Topic help — `jqc help <topic>` prints a single section of the
//!     user guide, so the `help` subcommand obviates a stand-alone manual.
//!
//! Short, jq-compatible usage (`jqc -h` / `jqc --help`) lives in
//! `crate::cli::JQ_HELP`.
//!
//! The help system is hierarchical: every command (and, as subcommands are
//! added, every subcommand) exposes `-h`/`--help` for short usage and `help`
//! for the full manual.  Currently jqc is a single command, so `jqc help` is
//! the top-level manual; the topic machinery below is ready for subcommands
//! such as `jqc fmt help` or `jqc lsp help` to each emit their own page.

// ── Long help (manpage / user guide) ────────────────────────────────────────

/// Full manual.  Printed by `jqc help`.  This is the jqc user guide and
/// obviates a stand-alone manual page.
pub const LONG_HELP: &str = concat!(
    "jqc(1) — General Commands Manual\n",
    "\n",
    "NAME\n",
    "\n",
    "    jqc - commandline JSON processor with JSONC and multi-format support\n",
    "\n",
    "SYNOPSIS\n",
    "\n",
    "    jqc [options] <jq filter> [file...]\n",
    "    jqc [options] --args <jq filter> [strings...]\n",
    "    jqc [options] --jsonargs <jq filter> [JSON_TEXTS...]\n",
    "    jqc help [topic]\n",
    "\n",
    "DESCRIPTION\n",
    "\n",
    "    jqc is a tool for processing JSON inputs, applying the given jq filter\n",
    "    to its JSON text inputs and producing the filter's results as JSON on\n",
    "    standard output.  jqc is a drop-in reimplementation of jq(1): given the\n",
    "    same JSON input, jqc produces byte-identical output.  Outputs may differ\n",
    "    only where the names ``jq`` and ``jqc`` are referred to (help text,\n",
    "    error prefixes, version string).\n",
    "\n",
    "    The simplest filter is ``.``, which copies jqc's input to its output\n",
    "    unmodified except for formatting.  For more advanced filters see the\n",
    "    jq(1) manpage (``man jq``) and/or https://jqlang.org/.\n",
    "\n",
    "    Example:\n",
    "\n",
    "        $ echo '{\"foo\": 0}' | jqc .\n",
    "        {\n",
    "          \"foo\": 0\n",
    "        }\n",
    "\n",
    "JSONC (JSON with comments)\n",
    "\n",
    "    jqc safely handles JSONC documents in addition to strict JSON.  Two\n",
    "    comment styles are recognised and stripped before parsing:\n",
    "\n",
    "        //   line comment, runs to end of line\n",
    "        /* */  block comment, runs to the first ``*/``\n",
    "\n",
    "    Comment stripping is string-aware: a ``//`` or ``/*`` that appears\n",
    "    inside a JSON string (for example ``\"http://example.com\"``) is NOT\n",
    "    treated as a comment and is preserved verbatim.\n",
    "\n",
    "    JSONC is opt-in and disabled by default (strict JSON remains the\n",
    "    default).  Enable it with either of:\n",
    "\n",
    "        --jsonc    strip // and /* */ comments\n",
    "        --strip-comments  alias for --jsonc\n",
    "\n",
    "    Two JSONC dialects are provided (comments are stripped in both):\n",
    "\n",
    "        --jsonc           jsonc.default@1  — comments, NO trailing commas\n",
    "        --jsonc-trailing  jsonc.trailing@1 — comments AND trailing commas\n",
    "\n",
    "    Strict JSON (no flag) and the default JSONC dialect reject trailing\n",
    "    commas such as ``[1, 2,]`` or ``{\"a\": 1,}``.  The trailing dialect\n",
    "    accepts them.  A leading comma (``[,]``) is always invalid.\n",
    "\n",
    "    jqc does not support ``#`` line comments (jq upstream decided against\n",
    "    them).\n",
    "\n",
    "MULTI-FORMAT SUPPORT (--from / --to)\n",
    "\n",
    "    jqc can read input in, and write output as, several data formats:\n",
    "\n",
    "        json   JSON (default)\n",
    "        yaml   YAML\n",
    "        toml   TOML\n",
    "        cbor   CBOR (binary)\n",
    "        xml    XML (canonical \"tac\" form, see below)\n",
    "        raw    raw strings\n",
    "        raw0   raw strings, NUL-terminated\n",
    "        csv    comma-separated values (recognised, not yet implemented)\n",
    "        tsv    tab-separated values  (recognised, not yet implemented)\n",
    "\n",
    "    Use ``--from <format>`` to read input in that format and ``--to <format>``\n",
    "    to write output in that format.  The default format for both is ``json``.\n",
    "\n",
    "    XML uses the canonical \"tac\" representation:\n",
    "\n",
    "        element   -> { \"t\": tag, \"a\"?: attributes, \"c\"?: children }\n",
    "        xmldecl   -> { \"xmldecl\": { version, encoding?, standalone? } }\n",
    "        comment   -> { \"comment\": text }\n",
    "        pi        -> { \"pi\": { target, content? } }\n",
    "        doctype   -> { \"doctype\": { name } }\n",
    "        cdata     -> { \"cdata\": text }\n",
    "\n",
    "    Each top-level node of an XML document is emitted as a separate JSON\n",
    "    value (stream semantics).  XML text/attribute output escapes ``& < >``\n",
    "    for well-formedness.\n",
    "\n",
    "COMMAND OPTIONS\n",
    "\n",
    "    -n, --null-input           use ``null`` as the single input value\n",
    "    -R, --raw-input            read each line as a string instead of JSON\n",
    "    -s, --slurp                read all inputs into an array\n",
    "    -c, --compact-output       compact instead of pretty-printed output\n",
    "    -r, --raw-output           output strings without quotes/escapes\n",
    "        --raw-output0          implies -r, NUL after each output\n",
    "    -j, --join-output          implies -r, no newline after each output\n",
    "    -a, --ascii-output         ASCII-only strings with escape sequences\n",
    "    -S, --sort-keys            sort object keys on output\n",
    "    -C, --color-output         colorize JSON output\n",
    "    -M, --monochrome-output    disable colored output\n",
    "        --tab                  tabs for indentation\n",
    "        --indent n             n spaces for indentation (max 7)\n",
    "        --unbuffered           flush after each output\n",
    "        --stream               stream-parse the input\n",
    "        --stream-errors        --stream, report errors as arrays\n",
    "        --seq                  application/json-seq input/output\n",
    "    -f, --from-file            load the filter from a file\n",
    "    -L, --library-path dir     search modules from directory\n",
    "        --arg name value       set $name to string value\n",
    "        --argjson name value   set $name to JSON value\n",
    "        --slurpfile name file  set $name to array of JSON values from file\n",
    "        --rawfile name file    set $name to string contents of file\n",
    "        --args                 remaining args as positional strings\n",
    "        --jsonargs             remaining args as positional JSON\n",
    "    -e, --exit-status          exit status based on output\n",
    "    -V, --version              show version\n",
    "        --build-configuration  show build configuration\n",
    "    -h, --help                 show this short help\n",
    "        --                     terminates argument processing\n",
    "    --jsonc / --strip-comments enable JSONC comment stripping\n",
    "    --jsonc-trailing           enable JSONC comments AND trailing commas\n",
    "    --from <fmt> / --to <fmt>  input/output format (see above)\n",
    "\n",
    "    Named arguments are available as ``$ARGS.named[]``; positional\n",
    "    arguments as ``$ARGS.positional[]``.\n",
    "\n",
    "EXIT STATUS\n",
    "\n",
    "    0   success\n",
    "    2   system error (bad option, read/write failure)\n",
    "    5   processing error (parse error, invalid filter output)\n",
    "\n",
    "EXAMPLES\n",
    "\n",
    "    # Pretty-print JSON (like jq .)\n",
    "    $ echo '{\"foo\": 0}' | jqc .\n",
    "\n",
    "    # Compact output\n",
    "    $ echo '{\"foo\": 0}' | jqc -c .\n",
    "\n",
    "    # JSONC input (comments stripped)\n",
    "    $ echo '{\"a\": 1 // comment\n}' | jqc --jsonc .\n",
    "\n",
    "    # JSONC with trailing commas\n",
    "    $ echo '{\"a\": [1, 2,],}' | jqc --jsonc-trailing .\n",
    "\n",
    "    # YAML -> JSON\n",
    "    $ echo 'foo: bar' | jqc --from yaml .\n",
    "\n",
    "    # JSON -> TOML\n",
    "    $ echo '{\"a\": 1}' | jqc --to toml .\n",
    "\n",
    "    # JSON -> XML (tac form)\n",
    "    $ echo '{\"t\":\"a\",\"c\":[\"hi\"]}' | jqc --to xml .\n",
    "\n",
    "HELP\n",
    "\n",
    "    jqc -h, jqc --help    short usage (jq-compatible)\n",
    "    jqc help              this full manual\n",
    "    jqc help <topic>      one section of the manual\n",
    "    jqc --version         show version\n",
    "\n",
    "SEE ALSO\n",
    "\n",
    "    jq(1), jaq(1), https://jqlang.org/, https://gedenkt.at/jaq/manual/\n",
    "\n",
    "DIVERGENCES FROM jq\n",
    "\n",
    "    jqc output may differ from jq output only where the names ``jq`` and\n",
    "    ``jqc`` are referred to (help text, error prefixes, version string).\n",
    "    For JSON input, jqc is byte-identical to jq.  For non-JSON formats,\n",
    "    output follows the reference implementation jaq, with the documented\n",
    "    crate-specific styling (YAML number normalisation and block-sequence\n",
    "    indentation, XML escaping).\n",
    "\n",
);

// ── Help topics ─────────────────────────────────────────────────────────────

/// A single help topic: (name, section text).
pub struct HelpTopic {
    pub name: &'static str,
    pub text: &'static str,
}

/// All available help topics, in display order.
pub const HELP_TOPICS: &[HelpTopic] = &[
    HelpTopic {
        name: "synopsis",
        text: concat!(
            "SYNOPSIS\n",
            "\n",
            "    jqc [options] <jq filter> [file...]\n",
            "    jqc [options] --args <jq filter> [strings...]\n",
            "    jqc [options] --jsonargs <jq filter> [JSON_TEXTS...]\n",
            "    jqc help [topic]\n",
        ),
    },
    HelpTopic {
        name: "description",
        text: concat!(
            "DESCRIPTION\n",
            "\n",
            "    jqc is a drop-in reimplementation of jq(1).  Given the same JSON input,\n",
            "    jqc produces byte-identical output.  The simplest filter is ``.``.\n",
        ),
    },
    HelpTopic {
        name: "jsonc",
        text: concat!(
            "JSONC (JSON WITH COMMENTS)\n",
            "\n",
            "    // line comment   /* */ block comment\n",
            "    String-aware: comments inside JSON strings are preserved.\n",
            "    Opt-in via --jsonc / --strip-comments; strict JSON is the default.\n",
            "    Dialects: --jsonc (comments only) and --jsonc-trailing (comments +\n",
            "    trailing commas).  The formatter (jqc-fmt) accepts trailing commas\n",
            "    as well.\n",
        ),
    },
    HelpTopic {
        name: "formats",
        text: concat!(
            "MULTI-FORMAT SUPPORT\n",
            "\n",
            "    --from <fmt> / --to <fmt>: json, yaml, toml, cbor, xml, raw, raw0,\n",
            "    csv, tsv.  XML uses the {\"t\",\"a\",\"c\"} tac form.\n",
        ),
    },
    HelpTopic {
        name: "options",
        text: concat!(
            "COMMAND OPTIONS\n",
            "\n",
            "    Run `jqc -h` for the complete, jq-compatible option list.\n",
        ),
    },
    HelpTopic {
        name: "exit-codes",
        text: concat!(
            "EXIT STATUS\n",
            "\n",
            "    0 success   2 system error   5 processing error\n",
        ),
    },
    HelpTopic {
        name: "examples",
        text: concat!(
            "EXAMPLES\n",
            "\n",
            "    echo '{\"foo\": 0}' | jqc .\n",
            "    echo '{\"a\": 1 // c\n}' | jqc --jsonc .\n",
            "    echo 'foo: bar'   | jqc --from yaml .\n",
            "    echo '{\"a\": 1}'   | jqc --to toml .\n",
        ),
    },
    HelpTopic {
        name: "divergence",
        text: concat!(
            "DIVERGENCES FROM jq\n",
            "\n",
            "    jqc differs from jq only where the names ``jq``/``jqc`` appear.\n",
            "    Non-JSON formats follow jaq with documented crate-specific styling.\n",
        ),
    },
];

/// Print the full manual to stdout.
pub fn print_manual() {
    print!("{}", LONG_HELP);
}

/// Print the help topic named `topic`.  Returns true if a matching topic was
/// found and printed, false otherwise (caller should fall back to the manual).
pub fn print_topic(topic: &str) -> bool {
    let t = topic.trim().to_ascii_lowercase();
    for topic in HELP_TOPICS {
        if topic.name == t {
            print!("{}\n", topic.text);
            return true;
        }
    }
    // Also accept the bare "help" / "all" as the full manual.
    if t == "help" || t == "all" || t == "manual" {
        print_manual();
        return true;
    }
    false
}
