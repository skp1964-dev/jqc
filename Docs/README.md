# JSON / JSONC Research

Research compiled for the `jq+` project on 2026-12-26.

| Document | Contents |
| --- | --- |
| [01-grammar.md](./01-grammar.md) | JSON grammar (RFC 8259 / ECMA-404), JSONC grammar (jsonc.org), JSON5 comparison, dialect matrix, parser gotchas |
| [02-parsers.md](./02-parsers.md) | Located JSON / JSONC / JSON5 parser implementations by language, with repository links |
| [03-specifications.md](./03-specifications.md) | Located JSON and JSONC specification documents, canonical URLs, versions and status |
| [Specifications/](./Specifications/README.md) | Downloaded specification files (RFCs, ECMA-404 PDFs, JSONC specs, JSON5 spec) with `SHA256SUMS` |

## Quick orientation

- **JSON** has two aligned normative specifications: **RFC 8259** (IETF, STD 90, December 2017) and **ECMA-404** (3rd edition, December 2026). They define the same language using different formalisms (ABNF vs. productions).
- **JSONC** ("JSON with Comments") has **no IETF/ECMA standard**. The closest thing to one is the community **jsonc.org** draft, which formalizes Microsoft `jsonc-parser`'s default behaviour. A second community effort, **JSONC-Spec** ("Common JSONC"), documents the most widely implemented variant and treats trailing commas as common.
- **JSON5** is a separate, formally specified superset of JSON (spec 1.0.0, March 2018) that goes much further than JSONC: unquoted keys, single quotes, hex numbers, `Infinity`/`NaN`, etc.
- The reference JSONC implementation is Microsoft's **`node-jsonc-parser`** (TypeScript/JavaScript). It is important for `jq+` because it defines de-facto JSONC behaviour.
- `jq`'s own strict JSON parser is in **`jqlang/jq` → `src/jv_parse.c`** (separate from the jq-language parser in `src/lexer.l` / `src/parser.y`). A pure-jq JSON5 implementation exists at **`wader/json5.jq`**.
