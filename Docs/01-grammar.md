# 1. JSON and JSONC Grammar Research

## 1.1 JSON (normative)

Two documents define the same language:

- **RFC 8259** — *The JavaScript Object Notation (JSON) Data Interchange Format*, T. Bray (Ed.), December 2017, IETF STD 90. Grammar in §2–§7.
- **ECMA-404** — *The JSON Data Interchange Syntax*, 3rd edition, December 2026. Grammar in §4–§9 (production form + syntax diagrams, no ABNF).

### ABNF grammar (RFC 8259)

```abnf
JSON-text = ws value ws

; Insignificant whitespace
ws = *( %x20 /   ; Space
        %x09 /   ; Horizontal tab
        %x0A /   ; Line feed or New line
        %x0D )   ; Carriage return

; Structural characters
begin-array     = ws %x5B ws   ; [ left square bracket
begin-object    = ws %x7B ws   ; { left curly bracket
end-array       = ws %x5D ws   ; ] right square bracket
end-object      = ws %x7D ws   ; } right curly bracket
name-separator  = ws %x3A ws   ; : colon
value-separator = ws %x2C ws   ; , comma

; Values
value = false / null / true / object / array / number / string

false = %x66.61.6c.73.65   ; false
null  = %x6e.75.6c.6c      ; null
true  = %x74.72.75.65      ; true

; Objects
object = begin-object [ member *( value-separator member ) ] end-object
member = string name-separator value

; Arrays
array = begin-array [ value *( value-separator value ) ] end-array

; Numbers
number = [ minus ] int [ frac ] [ exp ]
decimal-point = %x2E       ; .
digit1-9 = %x31-39         ; 1-9
e = %x65 / %x45            ; e E
exp = e [ minus / plus ] 1*DIGIT
frac = decimal-point 1*DIGIT
int = zero / ( digit1-9 *DIGIT )
minus = %x2D               ; -
plus = %x2B                ; +
zero = %x30                ; 0

; Strings
string = quotation-mark *char quotation-mark

char = unescaped /
    escape (
        %x22 /          ; "    quotation mark  U+0022
        %x5C /          ; \    reverse solidus U+005C
        %x2F /          ; /    solidus         U+002F
        %x62 /          ; b    backspace       U+0008
        %x66 /          ; f    form feed       U+000C
        %x6E /          ; n    line feed       U+000A
        %x72 /          ; r    carriage return U+000D
        %x74 /          ; t    tab             U+0009
        %x75 4HEXDIG )  ; uXXXX                U+XXXX

escape = %x5C              ; \
quotation-mark = %x22      ; "

unescaped = %x20-21 / %x23-5B / %x5D-10FFFF
```

### Key rules and constraints

- **Top-level value**: RFC 8259 allows any JSON value at the top level (RFC 4627 had required object/array).
- **Literals**: lowercase only — `true`, `false`, `null`. No other literal names.
- **Numbers**:
  - No leading `+`.
  - No leading zeros (`01` invalid; `0` valid).
  - No trailing decimal point (`1.` invalid) and no leading decimal point (`.5` invalid).
  - No `NaN`, `Infinity`, `-Infinity`.
  - Integer range `[-(2**53)+1, (2**53)-1]` is interoperable.
- **Strings**:
  - Quotation mark `"` only; no single-quoted strings.
  - Control characters `U+0000`–`U+001F` MUST be escaped.
  - Escapes: `\" \\ \/ \b \f \n \r \t \uXXXX`.
  - Non-BMP characters escaped as UTF-16 surrogate pairs, e.g. `"\uD834\uDD1E"`.
  - `\/` is legal but optional.
- **Objects**: names SHOULD be unique; duplicate-name behaviour is unspecified. Ordering is not semantically meaningful.
- **Whitespace**: only `U+0020`, `U+0009`, `U+000A`, `U+000D`, outside strings.
- **Encoding**: RFC 8259 §8.1 says JSON exchanged between systems MUST be encoded in UTF-8; a BOM MUST NOT be added. (ECMA-404 defines the syntax over Unicode code points.)
- **Depth / limits**: implementations may impose limits (RFC 8259 §9).

### ECMA-404 formalism

ECMA-404 defines the same language using named productions (`JSONText`, `JSONValue`, `JSONObject`, `JSONArray`, `JSONString`, `JSONNumber`, `JSONLiteral`, `JSONMember`, …) plus syntax diagrams. Its explicit arrangement: `JSONWhiteSpace` is implicitly optional inside every production after a non-final structural token and before a non-initial structural token. It does not prescribe semantics or language mappings.

---

## 1.2 JSONC (JSON with Comments)

### Status

JSONC has **no IETF or ECMA standard**. There are two community specifications:

1. **jsonc.org draft** (`JSONC-org/JSONC`) — formalizes what Microsoft's `node-jsonc-parser` accepts with default options. Trailing commas are NOT part of the grammar; parsers MAY add support.
2. **Common JSONC Specification** (`JSONC-Spec/JSONC-Spec`) — attempts to describe the most common variant; includes trailing commas as a common extension (marked draft as of 2025-09-01 while trailing-comma status is discussed).

The format originated informally at Microsoft for VS Code configuration files (`settings.json`, `launch.json`, `tasks.json`).

### Extensions over JSON

- **Single-line comments**: `//` until a line ending (LF, CRLF, CR) or end of document.
- **Multi-line comments**: `/*` … `*/`. **Non-nesting** — the first `*/` closes the comment.
- **Comments may appear anywhere insignificant whitespace is allowed** in JSON.
- Comments MUST NOT affect the data; removing all comments MUST yield the same data representation.
- **Trailing commas** (after the last object member or array element): JSONC parsers **MAY** support them. In `jsonc-parser`, `allowTrailingComma` is **false by default**, so the formal grammar omits them.
- `#` comments are **not** supported (JSONC stays a subset of JavaScript syntax).
- Recommended file extension: `.jsonc`. `.json` is discouraged; if used, a mode line such as `// -*- mode: jsonc -*-` is recommended.
- Media type: `application/jsonc` (not `application/json`).

### JSONC ABNF grammar (from `JSONC-org/JSONC`, `grammar/JSONC.abnf`)

```abnf
; A JSONC-text is a serialized value surrounded by optional whitespace and comments.
JSONC-text = wsc value wsc

; Whitespace with Comments: zero or more whitespace characters or comments
wsc = *(ws-char / comment)

; Single whitespace character (space, tab, line feed, carriage return)
ws-char = %x20 / %x09 / %x0A / %x0D

; Comments
comment = single-line-comment / multi-line-comment

; Single-line comment: // continues until line ending or EOF
single-line-comment-start = %x2F.2F
single-line-comment-end   = %x0D.0A / %x0A / %x0D
single-line-comment       = single-line-comment-start *single-line-comment-char
                             [ single-line-comment-end ]
single-line-comment-char  = %x00-09 / %x0B-0C / %x0E-10FFFF

; Multi-line comment: /* ... */ (non-nesting)
multi-line-comment-start = %x2F.2A
multi-line-comment-end   = %x2A.2F
asterisk = %x2A
multi-line-comment = multi-line-comment-start [ multi-line-comment-chars ]
                      multi-line-comment-end
multi-line-comment-chars = not-asterisk-char [ multi-line-comment-chars ] /
                           asterisk [ post-asterisk-comment-chars ]
post-asterisk-comment-chars =
      not-forward-slash-or-asterisk-char [ multi-line-comment-chars ] /
      asterisk [ post-asterisk-comment-chars ]
not-asterisk-char = %x00-29 / %x2B-10FFFF
not-forward-slash-or-asterisk-char = %x00-29 / %x2B-2E / %x30-10FFFF

; Structural characters with surrounding optional whitespace and comments
begin-array     = wsc %x5B wsc
begin-object    = wsc %x7B wsc
end-array       = wsc %x5D wsc
end-object      = wsc %x7D wsc
name-separator  = wsc %x3A wsc
value-separator = wsc %x2C wsc

; Values
value = object / array / number / string / true / false / null
false = %x66.61.6C.73.65
true  = %x74.72.75.65
null  = %x6E.75.6C.6C

; Objects
object = begin-object [ member *( value-separator member ) ] end-object
member = string name-separator value

; Arrays
array = begin-array [ value *( value-separator value ) ] end-array

; Numbers
number = [ minus ] ( zero / ( digit1-9 *digit ) )
         [ decimal-point 1*digit ]
         [ ( %x65 / %x45 ) [ minus / plus ] 1*digit ]
decimal-point = %x2E
digit = %x30-39
digit1-9 = %x31-39
minus = %x2D
plus = %x2B
zero = %x30
hexdigit = digit / %x41 / %x61 / %x42 / %x62 / %x43 / %x63 /
           %x44 / %x64 / %x45 / %x65 / %x46 / %x66
four-hexdigits = 4hexdigit

; Strings
string = quotation-mark *char quotation-mark
char = unescaped /
       escape (
           %x22 / %x5C / %x2F / %x62 / %x66 /
           %x6E / %x72 / %x74 / %x75 four-hexdigits
       )
escape = %x5C
quotation-mark = %x22
unescaped = %x20-21 / %x23-5B / %x5D-10FFFF
```

Notes from the grammar file:
- Rule names and structure follow RFC 8259 ABNF.
- Trailing commas are **not** in this grammar.
- A single-line comment may end at EOF without a line terminator.

---

## 1.3 JSON5 (for comparison)

- **Specification**: *The JSON5 Data Interchange Format*, version **1.0.0 / March 2018**, <https://spec.json5.org/>. Source: `json5/json5-spec`.
- **Position**: a superset of JSON and a subset of ECMAScript 5.1; intended for hand-written config, not machine-to-machine interchange.
- **Grammar structure**: §9 splits into a **lexical grammar** (`::`, characters → tokens) and a **syntactic grammar** (`:`, tokens → values). Terminal productions not prefixed `JSON5` come from the ECMAScript 5.1 lexical grammar.

### Features beyond JSON

| Category | JSON5 feature |
| --- | --- |
| Objects | Keys may be ECMAScript 5.1 `IdentifierName` (unquoted) |
| Objects/arrays | Single trailing comma allowed |
| Strings | Single- or double-quoted |
| Strings | Line continuation with `\` + line terminator |
| Strings | `\xHH`, `\v`, `\0`, `\'`, and non-reserved escapes |
| Numbers | Hexadecimal (`0x`/`0X`) |
| Numbers | Leading or trailing decimal point (`.5`, `5.`) |
| Numbers | Explicit leading `+` |
| Numbers | `Infinity`, `-Infinity`, `NaN` |
| Comments | `//` and `/* */` (multi-line cannot nest) |
| Whitespace | Adds `U+000B`, `U+000C`, `U+00A0`, `U+2028`, `U+2029`, `U+FEFF`, Unicode `Zs` |

---

## 1.4 Dialect comparison matrix

Legend: **Yes** = in spec; **Opt** = optional / parser-dependent; **No** = not part of the dialect.

| Feature | JSON (RFC 8259) | JSONC (jsonc.org draft) | Common JSONC (JSONC-Spec) | JSON5 (1.0.0) |
| --- | --- | --- | --- | --- |
| `//` line comments | No | Yes | Yes | Yes |
| `/* */` block comments | No | Yes | Yes | Yes |
| Nested block comments | No | No | No | No |
| Trailing commas | No | Opt (MAY; `jsonc-parser` default off) | Yes (common variant) | Yes |
| Unquoted object keys | No | No | No | Yes |
| Single-quoted strings | No | No | No (spin-offs only) | Yes |
| Hex numbers | No | No | No | Yes |
| Leading `+` on numbers | No | No | No | Yes |
| `Infinity` / `NaN` | No | No | No | Yes |
| Leading/trailing decimal point | No | No | No | Yes |
| `\xHH` escapes | No | No | No | Yes |
| Line continuation in strings | No | No | No | Yes |
| Extra whitespace (U+00A0, Zs, …) | No | No | No | Yes |
| `#` comments | No | Explicitly No | No | No |

---

## 1.5 Parser implementation gotchas

- **Comment placement**: comments are allowed wherever insignificant whitespace is allowed, including between a key and `:`, between `:` and value, before/after commas, and inside empty objects/arrays.
- **Line terminators in JSONC**: LF (`U+000A`), CRLF (`U+000D U+000A`), and lone CR (`U+000D`) all end a `//` comment. `U+2028`/`U+2029` do *not* terminate a JSONC comment in the jsonc.org grammar (they are not `ws-char` either).
- **Block comment text**: may contain any code point (including control characters) except the first `*/`. A single `/` inside does not terminate it; `*` not followed by `/` does not terminate it.
- **Comments are ignored**: stripping comments must preserve the data and (for tooling) ideally preserve offsets/line numbers.
- **Strings win over comments**: `//` and `/*` inside a string are ordinary characters. Conversely, quote characters inside comments must not start strings.
- **BOM**: RFC 8259 says a BOM MUST NOT be added; parsers in practice sometimes strip a leading `U+FEFF`. JSON5 treats `U+FEFF` as whitespace.
- **Duplicate keys**: unspecified in JSON/JSONC; many implementations keep the last, some error, some preserve all.
- **Number precision**: beyond IEEE-754 binary64, implementations may reject/approximate; interoperable integers are bounded by 2^53.
- **String escapes**: surrogate pairs may need validation; unpaired surrogates are a common interop edge case.
- **Depth limits**: RFC 8259 explicitly permits implementation limits (jq defaults to `MAX_PARSING_DEPTH` 10000 in `jv_parse.c`).
- **Trailing commas**: must not be accepted by strict JSON. For JSONC, acceptance is a configuration switch in the main implementations (`allowTrailingComma` in `jsonc-parser`, `AllowTrailingComma()` in Go ports, etc.).
- **Fault tolerance**: the reference `jsonc-parser` is a *fault-tolerant* parser: it returns a best-effort value and a separate errors list. Strict parsers should reject on the first error.
