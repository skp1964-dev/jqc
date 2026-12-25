# 2. JSON / JSONC Parser Implementations

Located implementations, grouped by dialect and language. Links point to the upstream repositories.

## 2.1 Strict JSON parsers (reference)

| Language | Implementation | Repository | Notes |
| --- | --- | --- | --- |
| C | **jq** JSON parser | <https://github.com/jqlang/jq> → `src/jv_parse.c` | Streaming event-style parser; strict JSON. jq's own filter language parser is separate: `src/lexer.l`, `src/parser.y`. Flags include `JV_PARSE_STREAMING`, `JV_PARSE_SEQ`; depth limit `MAX_PARSING_DEPTH` = 10000. |
| Python | `json` (stdlib) | CPython `Lib/json` | Strict JSON; `json.loads`. |
| Go | `encoding/json` (stdlib) | Go standard library | Strict JSON; `Unmarshal`/`Decoder`. |
| Rust | `serde_json` | <https://github.com/serde-rs/json> | Strict JSON, widely used. |
| JavaScript | `JSON.parse` / `JSON.stringify` | ECMAScript `ECMA-262` | Strict JSON. |
| C | `yyjson` | <https://github.com/ibireme/yyjson> | Fast strict JSON; has `YYJSON_READ_JSON5` flag (0.12.0+) for JSON5. |
| C++ | `simdjson` | <https://github.com/simdjson/simdjson> | High-performance strict JSON. |
| C++ | `nlohmann/json` | <https://github.com/nlohmann/json> | Supports comments and trailing commas via options (`ignore_comments`, `ignore_trailing_commas`). |
| C++ | `RapidJSON` | <https://github.com/Tencent/rapidjson> | Flags `kParseCommentsFlag`, `kParseTrailingCommasFlag`. |
| C++ | `glaze` | <https://github.com/stephenberry/glaze> | `glz::read_jsonc`, `glz::opts{.comments = true}`. |

## 2.2 JSONC parsers

Reference implementation and the main ports/libraries:

| Language | Implementation | Repository | Comments | Trailing commas | Notes |
| --- | --- | --- | --- | --- | --- |
| TypeScript/JS | **microsoft/node-jsonc-parser** (reference) | <https://github.com/microsoft/node-jsonc-parser> | Yes | Optional (`allowTrailingComma`, default `false`) | Scanner + fault-tolerant parser; `parse`, `parseTree`, `visit`, `stripComments`, `format`, `modify`, `applyEdits`; options also include `disallowComments`, `allowEmptyContent`. ESM-only. MIT. |
| Rust | **dprint/jsonc-parser** | <https://github.com/dprint/jsonc-parser> | Yes | Yes | Crate `jsonc-parser` (`crates.io/crates/jsonc-parser`). AST + CST manipulation. MIT. |
| Go | **tidwall/jsonc** | <https://github.com/tidwall/jsonc> | Yes | Yes | Converts JSONC → standard JSON (`jsonc.ToJSON`), preserving input length and newline offsets so downstream error positions match. |
| Go | **HuJSON** (tailscale) | <https://github.com/tailscale/hujson> | Yes | Yes | JSON with comments and trailing commas (tailscale config format). |
| Go | **lonhutt/jsonc** | <https://github.com/lonhutt/jsonc> | Yes | Optional | Port of `node-jsonc-parser`: fault-tolerant parsing, byte offsets, comment-preserving edits. |
| Go | **tabnas/jsonc** | <https://github.com/tabnas/jsonc> | Yes | Optional | Grammar plugin for `jsonic`, available in TS/Go/Rust. |
| C | **caj** | <https://github.com/jmtilli/caj> | Optional | Optional | `caj_allow_comments(ctx)`, `caj_allow_trailing_comma(ctx)`. |
| C++ | **nlohmann/json** | <https://github.com/nlohmann/json> | Optional | Optional | `ignore_comments`, `ignore_trailing_commas`. |
| C++ | **RapidJSON** | <https://github.com/Tencent/rapidjson> | Optional | Optional | `kParseCommentsFlag`, `kParseTrailingCommasFlag`. |
| C++ | **stephenberry/glaze** | <https://github.com/stephenberry/glaze> | Yes | No | `glz::read_jsonc`. |
| Java | **Jackson** | <https://github.com/FasterXML/jackson-core> | Optional | Optional | `JsonReadFeature.ALLOW_JAVA_COMMENTS`, `ALLOW_TRAILING_COMMA`. |
| Kotlin | **kotlinx.serialization.json** | <https://github.com/Kotlin/kotlinx.serialization> | Optional | Optional | `allowComments`, `allowTrailingComma`. |
| PHP | **otar/jsonc** | <https://github.com/otar/jsonc> | Yes | Yes | |
| Python | **n-takumasa/json-with-comments** | <https://github.com/n-takumasa/json-with-comments> | Yes | Yes | |
| Rust | **tabnas-jsonc** | <https://github.com/tabnas/jsonc> | Yes | Optional | Crate `tabnas-jsonc`. |
| Swift | **steelbrain/JSONCKit** | <https://github.com/steelbrain/JSONCKit> | Yes | Yes | |
| Elixir | **massivefermion/jsonc** | <https://github.com/massivefermion/jsonc> | Yes | Yes | Includes additional extensions. |
| C/Go/JS/Rust | **tabnas/jsonc** | <https://github.com/tabnas/jsonc> | Yes | Optional | Multi-language grammar plugin. |

Community-maintained list: <https://jsonc.org/tools.html>.

## 2.3 JSON5 parsers

| Language | Implementation | Repository | Notes |
| --- | --- | --- | --- |
| JavaScript | **json5/json5** (reference) | <https://github.com/json5/json5> | Reference parser/serializer; npm `json5` 2.2.3. |
| Go | **json5/json5-go** | <https://github.com/json5/json5-go> | Official port (archived). |
| .NET | **json5/json5-dotnet** | <https://github.com/json5/json5-dotnet> | Official port for .NET. |
| Python | **dpranke/pyjson5** | <https://github.com/dpranke/pyjson5> | PyPI package name `json5`. |
| Python | **pyjson5** | <https://github.com/Kijewski/pyjson5> | Cython; PyPI `pyjson5`. |
| Rust | **json5** crate | <https://crates.io/crates/json5> | Serde reader/writer; strict adherence goal. |
| Rust | **json-five** crate | <https://crates.io/crates/json-five> | Round-trip comment/whitespace editing. |
| Java | **json5-java** | <https://github.com/marhali/json5-java> | Maven `de.marhali:json5-java`. |
| Java | **at.syntaxerror:json5** | <https://github.com/Synt4xErr0r4/json5> | Maven `at.syntaxerror:json5`. |
| Kotlin | **li.songe:json5** | <https://github.com/lisonge/kotlin-json5> | Kotlin Multiplatform for `kotlinx.serialization` (`lisonge/kotlin-json5`). |
| C | **yyjson** (`YYJSON_READ_JSON5`) | <https://github.com/ibireme/yyjson> | JSON5 flag since 0.12.0. |
| C++ | **json5cpp** (mortie) | <https://github.com/mortie/json5cpp> | Built on JsonCpp; claims to pass official tests. |
| Rust (Bun) | **bun JSON5 parser** | <https://github.com/oven-sh/bun> → `src/parsers/json5.rs` | Token-based scanner/parser with `Dialect::Json5` and `Dialect::Jsonc`. Useful as a compact reference. |
| jq | **wader/json5.jq** | <https://github.com/wader/json5.jq> | Pure-jq JSON5 implementation (`fromjson5`); compatible with jq/gojq/jaq. Relevant to `jq+`. |

Implementations directory (community-verified): <https://json5.dev/implementations/>.

## 2.4 jq ecosystem notes (relevant to `jq+`)

- **jq's JSON parser**: `jqlang/jq`, `src/jv_parse.c`. It is a hand-written streaming character scanner (`scan`, `parse_token`, `classify`, `check_literal`) over a state machine (`JV_PARSER_NORMAL`, `JV_PARSER_STRING`, `JV_PARSER_STRING_ESCAPE`, `JV_PARSER_WAITING_FOR_RS`). It parses strict JSON only and reports `line`, `column` in errors.
- **jq's filter-language parser**: `src/lexer.l` (Flex), `src/parser.y` (Bison). Not the JSON data parser.
- **JSON5 for jq**: `wader/json5.jq` provides `fromjson5` as a jq function (uses `-Rs` to read raw text). Warns that performance and error handling are not production-grade.
- **Related jq implementations**: `gojq` (Go), `jaq` (Rust). The `json5.jq` README claims compatibility with all three.

## 2.5 Parser architecture patterns observed

1. **Scanner + recursive-descent parser** — `node-jsonc-parser`, Bun's `json5.rs`, `dprint/jsonc-parser`.
   - Scanner emits tokens with offsets; parser consumes tokens.
   - Can support fault tolerance and exact source offsets.
2. **Character-level state machine** — jq `jv_parse.c`.
   - Fast, streaming, low allocation; less friendly to CST/comment retention.
3. **Preprocessor / comment stripper** — `tidwall/jsonc`, `stripComments` utilities.
   - Converts JSONC to strict JSON for an existing strict parser; can preserve offsets/line numbers by replacing comment characters with spaces.
4. **CST / format-preserving trees** — `dprint/jsonc-parser` (cst feature), `json-five`, `@croct/json5-parser`.
   - Retains comments and whitespace for edits; heavier than a value parser.
