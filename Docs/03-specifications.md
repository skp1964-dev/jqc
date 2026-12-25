# 3. JSON / JSONC Specification Documents

> Local copies of these documents are downloaded under [`Specifications/`](./Specifications/README.md).

## 3.1 Official JSON specifications

| Document | Version / date | Status | Canonical location |
| --- | --- | --- | --- |
| **RFC 8259** — *The JavaScript Object Notation (JSON) Data Interchange Format* | December 2017 | IETF Internet Standard (STD 90); obsoletes RFC 7159 | Info: <https://www.rfc-editor.org/info/rfc8259/> · Text: <https://www.rfc-editor.org/rfc/rfc8259.txt> · HTML: <https://www.rfc-editor.org/rfc/rfc8259.html> · DOI: `10.17487/RFC8259` |
| **ECMA-404** — *The JSON Data Interchange Syntax* | 3rd edition, December 2026 | Ecma International standard | Landing: <https://ecma-international.org/publications-and-standards/standards/ecma-404/> · PDF: <https://ecma-international.org/wp-content/uploads/ECMA-404_3rd_edition_december_2026.pdf> |
| ECMA-404, 2nd edition | December 2017 | Superseded | <https://ecma-international.org/wp-content/uploads/ECMA-404.pdf> |
| ECMA-404, 1st edition | October 2013 | Superseded | <https://www.ecma-international.org/wp-content/uploads/ECMA-404_1st_edition_october_2013.pdf> |
| **RFC 7159** — *The JavaScript Object Notation (JSON) Data Interchange Format* | March 2014 | Obsoleted by RFC 8259 | <https://www.rfc-editor.org/rfc/rfc7159> |
| **RFC 4627** — *The application/json Media Type for JavaScript Object Notation (JSON)* | July 2006 | Original JSON spec; obsoleted by RFC 7159 | <https://www.rfc-editor.org/rfc/rfc4627> |
| **Introducing JSON** (informal) | — | JSON.org reference/diagrams | <https://www.json.org/json-en> |
| **ECMA-262** (ECMAScript Language Specification) | current edition | Defines `JSON.parse`/`JSON.stringify` and a JSON grammar | <https://tc39.es/ecma262/> |

Notes:
- RFC 8259 and ECMA-404 are normative and intended to define the **same syntactic language**; RFC 8259 is the one with ABNF and interoperability guidance.
- ECMA-404's stated scope is syntax only (no semantics/language mapping).
- RFC 8259 §1.2 documents the relationship: RFC 8259 replaces RFC 7159, which obsoleted RFC 4627; ECMA-404 is normative alongside it.

### Related JSON-family RFCs (not grammar specs)

| RFC | Title | Relevance |
| --- | --- | --- |
| RFC 7493 | Internet JSON (I-JSON) Message Format | Interoperability profile/restrictions on JSON |
| RFC 6901 | JSON Pointer | Path syntax into JSON documents |
| RFC 6902 | JSON Patch | Patch document format |
| RFC 2119 / BCP 14 | Key words for use in RFCs | Requirement keywords used by the JSONC spec |

## 3.2 JSONC specifications

| Document | Status | Location | Notes |
| --- | --- | --- | --- |
| **JSONC Specification** (jsonc.org) | Draft, subject to change | <https://jsonc.org/> | Formalizes what `node-jsonc-parser` accepts with default config. Covers comments, optional trailing commas, `.jsonc` extension, `application/jsonc`, disambiguation (`#` comments not supported). |
| JSONC ABNF grammar | Draft | <https://github.com/JSONC-org/JSONC/blob/main/grammar/JSONC.abnf> | RFC 8259 ABNF extended with `wsc` (whitespace + comments). No trailing commas. |
| JSONC railroad diagram | Draft | <https://jsonc.org/grammar/railroad-diagram.html> | Visual grammar. |
| JSONC tools and libraries | Community list | <https://jsonc.org/tools.html> | Parser catalog by language. |
| `JSONC-org/JSONC` repository | Draft source | <https://github.com/JSONC-org/JSONC> | MIT. `index.md` spec, `tools.md`, `grammar/JSONC.abnf`. Created 2025-03-09. |
| **Common JSONC Specification** (`JSONC-Spec`) | Draft (marked 2025-09-01, trailing commas under discussion) | <https://github.com/JSONC-Spec/JSONC-Spec> · mirror: <https://codeberg.org/JSONC-Spec/JSONC-Spec> | Describes the most common variant: comments + trailing commas. Explicitly documents spin-off differences. |
| VS Code “JSON with Comments” mode | Implementation-defined | <https://code.visualstudio.com/docs/languages/json> | Accepts trailing commas but warns (unless schema allows). Historical origin of JSONC. |
| **node-jsonc-parser** (de-facto reference) | Implementation | <https://github.com/microsoft/node-jsonc-parser> | Defines practical JSONC behaviour; JSONC-org spec is written to match it. |

Key point: **JSONC is not standardized by IETF/ECMA.** For `jq+`, either cite the jsonc.org draft (comments only by default, trailing commas optional) or the Common JSONC variant (comments + trailing commas). Document the choice explicitly.

## 3.3 JSON5 specification

| Document | Version / date | Location |
| --- | --- | --- |
| **The JSON5 Data Interchange Format** | 1.0.0 / March 2018 | <https://spec.json5.org/> |
| JSON5 specification source (Ecmarkup) | 1.0.0 | <https://github.com/json5/json5-spec> |
| JSON5 homepage | — | <https://json5.org/> |
| JSON5 reference implementation | — | <https://github.com/json5/json5> |
| JSON5 official test suite | — | <https://github.com/json5/json5-tests> |
| JSON5 formal grammar reference | — | <https://json5.dev/spec/grammar/> |

JSON5 is a **separate** specification, not a JSONC specification. It is a superset of JSON and a subset of ECMAScript 5.1. Its grammar is split into a lexical grammar (`::`) and syntactic grammar (`:`) in §9.

## 3.4 Conformance and test resources

| Resource | Purpose | Location |
| --- | --- | --- |
| **JSONTestSuite** | YAML/JSON parser conformance corpus for strict JSON | <https://github.com/nst/JSONTestSuite> |
| **json5-tests** | Official JSON5 test suite | <https://github.com/json5/json5-tests> |
| **jsonvet conformance report** | Agreements/disagreements across JSONC/JSON5 parsers | <https://simonvanlierde.com/jsonvet/docs/conformance.html> |
| **JSON5.dev implementations directory** | Verified parser library catalog | <https://json5.dev/implementations/> |
| **jsonc.org tools** | JSONC parser catalog | <https://jsonc.org/tools.html> |

## 3.5 Document relationship summary

```mermaid
graph TD
    A[json.org - Introducing JSON] --> B[ECMA-404]
    A --> C[RFC 8259]
    B -. same syntax .- C
    C --> D[RFC 7159]
    D --> E[RFC 4627]
    C --> F[JSONC jsonc.org draft]
    F --> G[JSONC ABNF]
    C --> H[JSON5 1.0.0]
    F --> I[Common JSONC Spec]
    J[node-jsonc-parser reference] --> F
    J --> I
```
