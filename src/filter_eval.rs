//! jq filter evaluator + builtins.
//!
//! Types (`BinOp`, `UnOp`, `Step`, `Expr`) and the lexer/parser
//! (`parse_filter`) live in `crate::filter`.  `JsonValue` comes from
//! `crate::parser`.  This module provides the evaluator and all builtin
//! functions, plus a public `eval_filter` entry point used by `run_jq`.

use std::cell::RefCell;
use std::cmp::Ordering;

use crate::filter::{parse_filter, BinOp, Expr, format_number, InterpPart, Step, UnOp};
use crate::formatter::{format_json_with_options, FormatOptions};
use crate::parser::JsonValue;

/// A user-defined jq function (`def name(params): body;`).
#[derive(Debug, Clone)]
struct FuncDef {
    name: String,
    params: Vec<String>,
    body: Expr,
    /// Variable environment captured when the function was defined (jq
    /// function definitions are lexically scoped).
    vars: Vec<(String, JsonValue)>,
}

thread_local! {
    /// Stack of function definitions currently in scope (innermost last).
    /// Function parameters are pushed as zero-argument functions bound to the
    /// caller's argument expression (jq passes filter arguments by name).
    static FUNCS: RefCell<Vec<FuncDef>> = RefCell::new(Vec::new());
}

fn push_func(f: FuncDef) {
    FUNCS.with(|fns| fns.borrow_mut().push(f));
}

fn pop_func() {
    FUNCS.with(|fns| {
        fns.borrow_mut().pop();
    });
}

fn lookup_func(name: &str, arity: usize) -> Option<FuncDef> {
    FUNCS.with(|fns| {
        let fns = fns.borrow();
        fns.iter()
            .rev()
            .find(|f| f.name == name && f.params.len() == arity)
            .cloned()
    })
}

/// Call a user-defined function.  Its arguments are bound as zero-arity
/// functions whose bodies are the caller's argument expressions: they are
/// evaluated at the point of use inside the body, against the body's current
/// input (jq's filter-argument semantics).
fn call_user_func(
    func: &FuncDef,
    args: &[Expr],
    input: &JsonValue,
    vars: &[(String, JsonValue)],
) -> Result<Vec<JsonValue>, String> {
    let mut pushed = 0usize;
    for (param, arg) in func.params.iter().zip(args.iter()) {
        push_func(FuncDef {
            name: param.clone(),
            params: vec![],
            body: arg.clone(),
            // Argument expressions see the caller's variables.
            vars: vars.to_vec(),
        });
        pushed += 1;
    }
    let result = eval_expr(&func.body, input, &func.vars);
    for _ in 0..pushed {
        pop_func();
    }
    result
}

/// Convert a `JsonValue` to `f64` if it is a number.
fn to_f64(v: &JsonValue) -> Option<f64> {
    match v {
        JsonValue::Number(s) => s.parse::<f64>().ok(),
        _ => None,
    }
}

/// Evaluate a jq filter string against a single input value, returning all
/// produced results.  This is the main entry point used by `run_jq`.
pub fn eval_filter(
    filt: &str,
    input: &JsonValue,
    vars: &[(String, JsonValue)],
) -> Result<Vec<JsonValue>, String> {
    let expr = parse_filter(filt)?;
    eval_expr(&expr, input, vars)
}

/// Names of every builtin function implemented by this evaluator.
const BUILTIN_NAMES: &[&str] = &[
    "length", "type", "keys", "keys_unsorted", "has", "to_entries", "from_entries",
    "with_entries", "tostring", "tonumber", "not", "empty", "values", "first", "last",
    "reverse", "flatten", "abs", "floor", "ceil", "round", "sqrt", "ascii_downcase",
    "ascii_upcase", "explode", "implode", "toarray", "scalars", "numbers", "strings",
    "booleans", "nulls", "arrays", "objects", "iterables", "finites", "normals",
    "error", "map", "map_values", "select", "add", "sort", "sort_by", "unique",
    "join", "split", "startswith", "endswith", "contains", "ltrimstr", "rtrimstr",
    "any", "all", "range", "del", "delpaths", "paths", "path", "getpath", "setpath",
];

/// True if `name` is a builtin function understood by the evaluator.
pub fn is_builtin(name: &str) -> bool {
    BUILTIN_NAMES.contains(&name)
}

/// Statically validate a parsed filter: every `$var` must be defined (via
/// `--arg`/`--argjson`/`--slurpfile`/`--rawfile` or an `as` binding) and every
/// call must name a known builtin or in-scope `def` function.  jq treats these
/// as compile errors (exit code 3) reported before any input is read.
pub fn validate_filter(
    expr: &Expr,
    vars: &[(String, JsonValue)],
) -> Result<(), String> {
    validate_filter_scoped(expr, vars, &[])
}

fn validate_filter_scoped(
    expr: &Expr,
    vars: &[(String, JsonValue)],
    funcs: &[(String, usize)],
) -> Result<(), String> {
    let m = |e: &Expr, f: &[(String, usize)]| validate_filter_scoped(e, vars, f);
    match expr {
        Expr::Var(name) => {
            if vars.iter().any(|(n, _)| n == name) {
                Ok(())
            } else {
                Err(format!("${name} is not defined"))
            }
        }
        Expr::Call(name, args) => {
            for a in args {
                m(a, funcs)?;
            }
            if is_builtin(name)
                || funcs
                    .iter()
                    .any(|(n, arity)| n == name && *arity == args.len())
            {
                Ok(())
            } else {
                Err(format!("{name} is not defined"))
            }
        }
        Expr::Pipe(a, b) | Expr::Comma(a, b) | Expr::Binop(_, a, b) => {
            m(a, funcs)?;
            m(b, funcs)
        }
        Expr::Unop(_, e) | Expr::Try(e) => m(e, funcs),
        Expr::If(c, t, e) => {
            m(c, funcs)?;
            m(t, funcs)?;
            m(e, funcs)
        }
        Expr::Object(fields) => {
            for (_, e) in fields {
                m(e, funcs)?;
            }
            Ok(())
        }
        Expr::Array(items) => {
            for e in items {
                m(e, funcs)?;
            }
            Ok(())
        }
        Expr::As(src, name, body) => {
            m(src, funcs)?;
            if let Some(body) = body {
                let mut scoped = vars.to_vec();
                scoped.push((name.clone(), JsonValue::Null));
                validate_filter_scoped(body, &scoped, funcs)?;
            }
            Ok(())
        }
        Expr::Reduce(src, name, init, update) => {
            m(src, funcs)?;
            m(init, funcs)?;
            let mut scoped = vars.to_vec();
            scoped.push((name.clone(), JsonValue::Null));
            validate_filter_scoped(update, &scoped, funcs)
        }
        Expr::TryCatch(body, handler) => {
            m(body, funcs)?;
            if let Some(h) = handler {
                m(h, funcs)?;
            }
            Ok(())
        }
        Expr::Index(base, key) => {
            m(base, funcs)?;
            m(key, funcs)
        }
        Expr::Slice(base, start, end) => {
            m(base, funcs)?;
            if let Some(s) = start {
                m(s, funcs)?;
            }
            if let Some(e) = end {
                m(e, funcs)?;
            }
            Ok(())
        }
        Expr::Interp(parts) => {
            for part in parts {
                if let InterpPart::Expr(e) = part {
                    m(e, funcs)?;
                }
            }
            Ok(())
        }
        Expr::Def { name, params, body, rest } => {
            let mut scoped = funcs.to_vec();
            scoped.push((name.clone(), params.len()));
            let mut body_funcs = scoped.clone();
            for p in params {
                body_funcs.push((p.clone(), 0));
            }
            validate_filter_scoped(body, vars, &body_funcs)?;
            validate_filter_scoped(rest, vars, &scoped)
        }
        Expr::Identity | Expr::Path(_) | Expr::Literal(_) | Expr::RecursiveDescent => Ok(()),
    }
}

/// Evaluate an already-parsed filter expression against a single input
/// value.  Used by `run_jq` so the filter is parsed once and then evaluated
/// against every input value.
pub(crate) fn eval_expr(
    expr: &Expr,
    input: &JsonValue,
    vars: &[(String, JsonValue)],
) -> Result<Vec<JsonValue>, String> {
    match expr {
        Expr::Identity => Ok(vec![input.clone()]),
        Expr::Literal(v) => Ok(vec![v.clone()]),
        Expr::Var(name) => vars
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| vec![v.clone()])
            .ok_or_else(|| format!("${name} is not defined")),
        Expr::Path(steps) => eval_path(steps, input),
        Expr::Pipe(a, b) => {
            let mut out = Vec::new();
            for v in eval_expr(a, input, vars)? {
                out.extend(eval_expr(b, &v, vars)?);
            }
            Ok(out)
        }
        Expr::Comma(a, b) => {
            let mut out = eval_expr(a, input, vars)?;
            out.extend(eval_expr(b, input, vars)?);
            Ok(out)
        }
        Expr::Array(items) => {
            let mut vals = Vec::new();
            for item in items {
                vals.extend(eval_expr(item, input, vars)?);
            }
            Ok(vec![JsonValue::Array(vals)])
        }
        Expr::Object(fields) => {
            // jq builds the cartesian product over multi-valued field values:
            // `{a: (1,2)}` produces two objects.  A field producing no output
            // suppresses the whole object.
            let mut partial: Vec<Vec<(String, JsonValue)>> = vec![vec![]];
            for (k, e) in fields {
                let results = eval_expr(e, input, vars)?;
                if results.is_empty() {
                    return Ok(vec![]);
                }
                let mut next = Vec::new();
                for p in &partial {
                    for r in &results {
                        let mut np = p.clone();
                        np.push((k.clone(), r.clone()));
                        next.push(np);
                    }
                }
                partial = next;
            }
            Ok(partial.into_iter().map(JsonValue::Object).collect())
        }
        Expr::Binop(op, a, b) => {
            let a_val = eval_expr(a, input, vars)?.first().cloned().unwrap_or(JsonValue::Null);
            let b_val = eval_expr(b, input, vars)?.first().cloned().unwrap_or(JsonValue::Null);
            eval_binop(*op, &a_val, &b_val, input, vars).map(|v| vec![v])
        }
        Expr::Unop(op, e) => {
            let mut out = Vec::new();
            for v in eval_expr(e, input, vars)? {
                out.push(eval_unop(*op, v)?);
            }
            Ok(out)
        }
        Expr::If(cond, then_e, else_e) => {
            if truthy_all(&eval_expr(cond, input, vars)?) {
                eval_expr(then_e, input, vars)
            } else {
                eval_expr(else_e, input, vars)
            }
        }
        Expr::RecursiveDescent => {
            let mut out = Vec::new();
            collect_descendants(input, &mut out);
            Ok(out)
        }
        Expr::Try(expr) => {
            match eval_expr(expr, input, vars) {
                Ok(v) => Ok(v),
                Err(_) => Ok(vec![]),
            }
        }
        Expr::TryCatch(body, handler) => {
            match eval_expr(body, input, vars) {
                Ok(v) => Ok(v),
                Err(e) => match handler {
                    Some(h) => eval_expr(h, &JsonValue::String(e), vars),
                    None => Ok(vec![]),
                },
            }
        }
        Expr::As(source, name, body) => {
            let results = eval_expr(source, input, vars)?;
            match body {
                Some(body) => {
                    let mut out = Vec::new();
                    for v in results {
                        let mut new_vars: Vec<(String, JsonValue)> = vars.to_vec();
                        new_vars.push((name.clone(), v));
                        out.extend(eval_expr(body, input, &new_vars)?);
                    }
                    Ok(out)
                }
                None => Ok(results),
            }
        }
        Expr::Reduce(source, name, init, update) => {
            let mut results = Vec::new();
            for acc0 in eval_expr(init, input, vars)? {
                let mut acc = acc0;
                let mut produced = true;
                for v in eval_expr(source, input, vars)? {
                    let mut new_vars: Vec<(String, JsonValue)> = vars.to_vec();
                    new_vars.push((name.clone(), v));
                    let mut upd = eval_expr(update, &acc, &new_vars)?;
                    if upd.is_empty() {
                        produced = false;
                        break;
                    }
                    acc = upd.pop().unwrap();
                }
                if produced {
                    results.push(acc);
                }
            }
            Ok(results)
        }
        Expr::Call(name, args) => {
            // User-defined functions shadow builtins (jq's def adds to the
            // function table and shadows earlier definitions).
            if let Some(func) = lookup_func(name, args.len()) {
                call_user_func(&func, args, input, vars)
            } else {
                call_builtin(name, args, input, vars)
            }
        }
        Expr::Index(base, key) => {
            // Key expression is evaluated against the same input as the base.
            let bases = eval_expr(base, input, vars)?;
            let keys = eval_expr(key, input, vars)?;
            let mut out = Vec::new();
            for bv in &bases {
                for kv in &keys {
                    out.push(index(bv, kv)?);
                }
            }
            Ok(out)
        }
        Expr::Slice(base, start, end) => {
            let bases = eval_expr(base, input, vars)?;
            let starts: Vec<Option<JsonValue>> = match start {
                Some(e) => eval_expr(e, input, vars)?.into_iter().map(Some).collect(),
                None => vec![None],
            };
            let ends: Vec<Option<JsonValue>> = match end {
                Some(e) => eval_expr(e, input, vars)?.into_iter().map(Some).collect(),
                None => vec![None],
            };
            let mut out = Vec::new();
            for bv in &bases {
                for s in &starts {
                    for e in &ends {
                        let key = slice_key(s, e);
                        out.push(slice_value(bv, &key)?);
                    }
                }
            }
            Ok(out)
        }
        Expr::Interp(parts) => {
            let mut results: Vec<String> = vec![String::new()];
            for part in parts {
                match part {
                    InterpPart::Lit(s) => {
                        for r in &mut results {
                            r.push_str(s);
                        }
                    }
                    InterpPart::Expr(e) => {
                        let vals = eval_expr(e, input, vars)?;
                        if vals.is_empty() {
                            return Ok(vec![]);
                        }
                        let strs: Vec<String> =
                            vals.iter().map(tostring_value).collect();
                        let mut next = Vec::new();
                        for r in &results {
                            for s in &strs {
                                next.push(format!("{r}{s}"));
                            }
                        }
                        results = next;
                    }
                }
            }
            Ok(results.into_iter().map(JsonValue::String).collect())
        }
        Expr::Def { name, params, body, rest } => {
            push_func(FuncDef {
                name: name.clone(),
                params: params.clone(),
                body: (**body).clone(),
                vars: vars.to_vec(),
            });
            let result = eval_expr(rest, input, vars);
            pop_func();
            result
        }
    }
}

/// jq's `tostring` semantics used by string interpolation: strings are used
/// verbatim, all other values as compact JSON.
fn tostring_value(v: &JsonValue) -> String {
    match v {
        JsonValue::String(s) => s.clone(),
        other => format_json_with_options(
            other,
            &FormatOptions {
                compact: true,
                ..Default::default()
            },
        ),
    }
}

fn truthy(v: &JsonValue) -> bool {
    !matches!(v, JsonValue::Null | JsonValue::Bool(false))
}

fn truthy_all(vals: &[JsonValue]) -> bool {
    if vals.is_empty() {
        return false;
    }
    vals.iter().all(truthy)
}

fn eval_path(
    steps: &[Step],
    input: &JsonValue,
) -> Result<Vec<JsonValue>, String> {
    let mut current = vec![input.clone()];
    for step in steps {
        let mut next = Vec::new();
        for v in &current {
            match step {
                Step::Field(k) => next.push(index_string(&v, k)?),
                Step::Index(k) => next.push(index(&v, k)?),
                Step::Indices(ks) => {
                    for k in ks {
                        next.push(index(&v, k)?);
                    }
                }
                Step::Slice(start, end) => {
                    let key = slice_key(start, end);
                    next.push(index(&v, &key)?);
                }
                Step::RecursiveDescent => {
                    let mut next_level = Vec::new();
                    for v in &current {
                        collect_descendants(v, &mut next_level);
                    }
                    next = next_level;
                }
                Step::Iterate => next.extend(iterate(&v)?),
            }
        }
        current = next;
    }
    Ok(current)
}

                        fn collect_descendants(v: &JsonValue, out: &mut Vec<JsonValue>) {
    out.push(v.clone());
    match v {
        JsonValue::Array(a) => {
            for x in a {
                collect_descendants(x, out);
            }
        }
        JsonValue::Object(pairs) => {
            for (_, x) in pairs {
                collect_descendants(x, out);
            }
        }
        _ => {}
    }
}

fn index_string(v: &JsonValue, key: &str) -> Result<JsonValue, String> {
    match v {
        JsonValue::Object(pairs) => {
            for (k, val) in pairs {
                if k == key {
                    return Ok(val.clone());
                }
            }
            Ok(JsonValue::Null)
        }
        // jq: indexing null returns null (e.g. `null | .a` → null).
        JsonValue::Null => Ok(JsonValue::Null),
        other => Err(format!(
            "Cannot index {} with string \"{key}\"",
            type_name(other)
        )),
    }
}

fn index(v: &JsonValue, key: &JsonValue) -> Result<JsonValue, String> {
    match key {
        JsonValue::String(k) => index_string(v, k),
        JsonValue::Number(n) => match v {
            // jq: indexing null returns null (e.g. `null | .[0]` → null).
            JsonValue::Null => Ok(JsonValue::Null),
            JsonValue::Array(arr) => {
                // jq casts the index to int (truncating toward zero) and treats
                // negative indices as offsets from the end.
                let idx = n
                    .parse::<f64>()
                    .map(|f| f.trunc() as i64)
                    .map_err(|_| "Cannot index array with number".to_string())?;
                let len = arr.len() as i64;
                let actual = if idx < 0 { len + idx } else { idx };
                if actual < 0 || actual >= len {
                    Ok(JsonValue::Null)
                } else {
                    Ok(arr[actual as usize].clone())
                }
            }
            other => Err(format!("Cannot index {} with number", type_name(other))),
        },
        // jq: an object key with `start`/`end` denotes a slice.
        JsonValue::Object(_) => slice_value(v, key),
        other_key => Err(format!(
            "Cannot index {} with {}",
            type_name(v),
            type_name(other_key)
        )),
    }
}

/// Build the object key that jq uses to denote a slice: `{"start": a, "end": b}`
/// (omitted bounds are `null`).
fn slice_key(start: &Option<JsonValue>, end: &Option<JsonValue>) -> JsonValue {
    JsonValue::Object(vec![
        (
            "start".to_string(),
            start.clone().unwrap_or(JsonValue::Null),
        ),
        ("end".to_string(), end.clone().unwrap_or(JsonValue::Null)),
    ])
}

/// Resolve a slice description object into clamped `(start, end)` indices for
/// a container of length `len`.  jq floors the start bound and ceils the end
/// bound; negative indices are relative to the end.
fn slice_indices(len: usize, key: &JsonValue) -> Result<(usize, usize), String> {
    let err = || "Array/string slice indices must be integers".to_string();
    let pairs = match key {
        JsonValue::Object(pairs) => pairs,
        _ => return Err(err()),
    };
    let bound = |name: &str| -> Result<Option<f64>, String> {
        match pairs.iter().find(|(k, _)| k == name) {
            None => Err(err()),
            Some((_, JsonValue::Null)) => Ok(None),
            Some((_, JsonValue::Number(n))) => n.parse::<f64>().map(Some).map_err(|_| err()),
            Some(_) => Err(err()),
        }
    };
    let len_i = len as i64;
    let mut start = match bound("start")? {
        None => 0,
        Some(f) => f.floor() as i64,
    };
    let mut end = match bound("end")? {
        None => len_i,
        Some(f) => f.ceil() as i64,
    };
    if start < 0 {
        start += len_i;
    }
    if end < 0 {
        end += len_i;
    }
    let start = start.clamp(0, len_i);
    let end = end.clamp(0, len_i);
    if end < start {
        Ok((start as usize, start as usize))
    } else {
        Ok((start as usize, end as usize))
    }
}

/// Apply a slice key to an array or string (or null).
fn slice_value(v: &JsonValue, key: &JsonValue) -> Result<JsonValue, String> {
    match v {
        JsonValue::Null => Ok(JsonValue::Null),
        JsonValue::Array(arr) => {
            let (s, e) = slice_indices(arr.len(), key)?;
            Ok(JsonValue::Array(arr[s..e].to_vec()))
        }
        JsonValue::String(st) => {
            let chars: Vec<char> = st.chars().collect();
            let (s, e) = slice_indices(chars.len(), key)?;
            Ok(JsonValue::String(chars[s..e].iter().collect()))
        }
        other => Err(format!("Cannot index {} with object", type_name(other))),
    }
}

fn iterate(v: &JsonValue) -> Result<Vec<JsonValue>, String> {
    match v {
        JsonValue::Array(a) => Ok(a.clone()),
        JsonValue::Object(pairs) => {
            Ok(pairs.iter().map(|(_, v)| v.clone()).collect())
        }
        other => Err(format!(
            "Cannot iterate over {} ({})",
            type_name(other),
            to_string_brief(other)
        )),
    }
}

fn to_string_brief(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => "null".into(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => n.clone(),
        JsonValue::String(s) => json_string_literal(s),
        JsonValue::Array(_) | JsonValue::Object(_) => format_json_with_options(
            v,
            &FormatOptions {
                compact: true,
                ..Default::default()
            },
        ),
    }
}

/// jq-style type error for binary operators, e.g.
/// `string ("a") and number (1) cannot be added`.
fn binop_type_error(a: &JsonValue, b: &JsonValue, verb: &str) -> String {
    format!(
        "{} ({}) and {} ({}) cannot be {verb}",
        type_name(a),
        to_string_brief(a),
        type_name(b),
        to_string_brief(b)
    )
}

/// Convert a JsonValue to its raw string representation (strings are not quoted).
fn value_to_string_raw(v: &JsonValue) -> String {
    match v {
        JsonValue::String(s) => s.clone(),
        JsonValue::Null => "null".into(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => n.clone(),
        JsonValue::Array(_) => "array".into(),
        JsonValue::Object(_) => "object".into(),
    }
}

fn type_name(v: &JsonValue) -> &'static str {
    match v {
        JsonValue::Null => "null",
        JsonValue::Bool(_) => "boolean",
        JsonValue::Number(_) => "number",
        JsonValue::String(_) => "string",
        JsonValue::Array(_) => "array",
        JsonValue::Object(_) => "object",
    }
}

/// jq's type-selection builtins (`numbers`, `strings`, ...): pass the input
/// through when its type matches, otherwise produce no output.
fn select_type(input: &JsonValue, t: &str) -> Result<Vec<JsonValue>, String> {
    if type_name(input) == t {
        Ok(vec![input.clone()])
    } else {
        Ok(vec![])
    }
}

fn eval_unop(op: UnOp, v: JsonValue) -> Result<JsonValue, String> {
    match op {
        UnOp::Neg => match to_f64(&v) {
            Some(f) => Ok(JsonValue::Number(format_number(-f))),
            None => Err(format!(
                "{} ({}) cannot be negated",
                type_name(&v),
                to_string_brief(&v)
            )),
        },
        UnOp::Not => Ok(JsonValue::Bool(!truthy(&v))),
    }
}

fn eval_binop(
    op: BinOp,
    a: &JsonValue,
    b: &JsonValue,
    _input: &JsonValue,
    _vars: &[(String, JsonValue)],
) -> Result<JsonValue, String> {
    match op {
        BinOp::Add => add_values(a, b),
        BinOp::Sub => match (to_f64(a), to_f64(b)) {
            (Some(x), Some(y)) => Ok(JsonValue::Number(format_number(x - y))),
            _ => Err(binop_type_error(a, b, "subtracted")),
        },
        BinOp::Mul => match (a, b) {
            // jq: string * number repeats the string (number is truncated to
            // an integer; a negative count yields null).
            (JsonValue::String(s), JsonValue::Number(n)) => {
                let count = n.parse::<f64>().map(|f| f.trunc() as i64).unwrap_or(0);
                if count < 0 {
                    Ok(JsonValue::Null)
                } else {
                    Ok(JsonValue::String(s.repeat(count as usize)))
                }
            }
            _ => match (to_f64(a), to_f64(b)) {
                (Some(x), Some(y)) => Ok(JsonValue::Number(format_number(x * y))),
                _ => Err(binop_type_error(a, b, "multiplied")),
            },
        },
        BinOp::Div => match (a, b) {
            // jq: string / string splits on the separator.
            (JsonValue::String(s), JsonValue::String(sep)) => {
                Ok(JsonValue::Array(split_string(s, sep)))
            }
            _ => match (to_f64(a), to_f64(b)) {
                (Some(x), Some(y)) => {
                    if y == 0.0 {
                        return Err(format!(
                            "{} ({}) and {} ({}) cannot be divided because the divisor is zero",
                            type_name(a),
                            to_string_brief(a),
                            type_name(b),
                            to_string_brief(b)
                        ));
                    }
                    Ok(JsonValue::Number(format_number(x / y)))
                }
                _ => Err(binop_type_error(a, b, "divided")),
            },
        },
        BinOp::Mod => match (to_f64(a), to_f64(b)) {
            (Some(x), Some(y)) => {
                if y == 0.0 {
                    return Err(format!(
                        "{} ({}) and {} ({}) cannot be divided (remainder) because the divisor is zero",
                        type_name(a),
                        to_string_brief(a),
                        type_name(b),
                        to_string_brief(b)
                    ));
                }
                Ok(JsonValue::Number(format_number(x % y)))
            }
            _ => Err(binop_type_error(a, b, "divided (remainder)")),
        },
        BinOp::Eq => Ok(JsonValue::Bool(a == b)),
        BinOp::Ne => Ok(JsonValue::Bool(a != b)),
        BinOp::Lt => Ok(JsonValue::Bool(cmp(a, b) == Ordering::Less)),
        BinOp::Le => Ok(JsonValue::Bool(cmp(a, b) != Ordering::Greater)),
        BinOp::Gt => Ok(JsonValue::Bool(cmp(a, b) == Ordering::Greater)),
        BinOp::Ge => Ok(JsonValue::Bool(cmp(a, b) != Ordering::Less)),
        BinOp::And => Ok(JsonValue::Bool(truthy(a) && truthy(b))),
        BinOp::Or => Ok(JsonValue::Bool(truthy(a) || truthy(b))),
        BinOp::Alt => Ok(if truthy(a) { a.clone() } else { b.clone() }),
    }
}

fn num_op(
    a: &JsonValue,
    b: &JsonValue,
    f: impl Fn(f64, f64) -> f64,
) -> Result<JsonValue, String> {
    let x = to_f64(a).ok_or("non-number operand")?;
    let y = to_f64(b).ok_or("non-number operand")?;
    Ok(JsonValue::Number(format_number(f(x, y))))
}

fn add_values(a: &JsonValue, b: &JsonValue) -> Result<JsonValue, String> {
    match (a, b) {
        (JsonValue::Null, _) => Ok(b.clone()),
        (_, JsonValue::Null) => Ok(a.clone()),
        (JsonValue::Number(_), JsonValue::Number(_)) => num_op(a, b, |x, y| x + y),
        (JsonValue::String(x), JsonValue::String(y)) => {
            Ok(JsonValue::String(format!("{x}{y}")))
        }
        (JsonValue::Array(x), JsonValue::Array(y)) => {
            let mut vv = x.clone();
            vv.extend(y.clone());
            Ok(JsonValue::Array(vv))
        }
        (JsonValue::Object(x), JsonValue::Object(y)) => {
            let mut pairs = x.clone();
            for (k, v) in y {
                if let Some(existing) = pairs.iter_mut().find(|(ek, _)| ek == k) {
                    existing.1 = v.clone();
                } else {
                    pairs.push((k.clone(), v.clone()));
                }
            }
            Ok(JsonValue::Object(pairs))
        }
        _ => Err(binop_type_error(a, b, "added")),
    }
}

fn cmp(a: &JsonValue, b: &JsonValue) -> Ordering {
    let rank = |v: &JsonValue| match v {
        JsonValue::Null => 0,
        JsonValue::Bool(false) => 1,
        JsonValue::Bool(true) => 2,
        JsonValue::Number(_) => 3,
        JsonValue::String(_) => 4,
        JsonValue::Array(_) => 5,
        JsonValue::Object(_) => 6,
    };
    let ra = rank(a);
    let rb = rank(b);
    if ra != rb {
        return ra.cmp(&rb);
    }
    match (a, b) {
        (JsonValue::Number(_x), JsonValue::Number(_y)) => {
            let fx = to_f64(a).unwrap_or(0.0);
            let fy = to_f64(b).unwrap_or(0.0);
            fx.partial_cmp(&fy).unwrap_or(Ordering::Equal)
        }
        (JsonValue::String(x), JsonValue::String(y)) => x.cmp(y),
        (JsonValue::Array(x), JsonValue::Array(y)) => {
            for (xv, yv) in x.iter().zip(y.iter()) {
                let c = cmp(xv, yv);
                if c != Ordering::Equal {
                    return c;
                }
            }
            x.len().cmp(&y.len())
        }
        (JsonValue::Object(x), JsonValue::Object(y)) => {
            let mut xk: Vec<&String> = x.iter().map(|(k, _)| k).collect();
            let mut yk: Vec<&String> = y.iter().map(|(k, _)| k).collect();
            xk.sort();
            yk.sort();
            for (kx, ky) in xk.iter().zip(yk.iter()) {
                let c = kx.cmp(ky);
                if c != Ordering::Equal {
                    return c;
                }
            }
            x.len().cmp(&y.len())
        }
        _ => Ordering::Equal,
    }
}

fn call_builtin(
    name: &str,
    args: &[Expr],
    input: &JsonValue,
    vars: &[(String, JsonValue)],
) -> Result<Vec<JsonValue>, String> {
    let value_arg = |i: usize| -> Result<JsonValue, String> {
        args.get(i)
            .ok_or_else(|| format!("{name} requires an argument"))
            .and_then(|e| eval_expr(e, input, vars))
            .and_then(|v| Ok(v.first().cloned().unwrap_or(JsonValue::Null)))
    };
    match name {
        "length" => length(input).map(|v| vec![v]),
        "type" => Ok(vec![JsonValue::String(type_name(input).to_string())]),
        "keys" | "keys_unsorted" => keys(input, name == "keys"),
        "has" => Ok(vec![JsonValue::Bool(has_key(input, &value_arg(0)?))]),
        "to_entries" => to_entries(input),
        "from_entries" => from_entries(input),
        "with_entries" => with_entries(input, filter_arg(args, 0)?, vars),
        "tostring" => Ok(vec![JsonValue::String(tostring_value(input))]),
        "tonumber" => tonumber(input),
        "not" => Ok(vec![JsonValue::Bool(!truthy(input))]),
        "empty" => Ok(vec![]),
        "values" => {
            if matches!(input, JsonValue::Null) {
                Ok(vec![])
            } else {
                Ok(vec![input.clone()])
            }
        }
        "first" | "last" => {
            if args.is_empty() {
                // jq defines `first` as `.[0]` and `last` as `.[-1]`.
                let idx = if name == "first" { "0" } else { "-1" };
                Ok(vec![index(input, &JsonValue::Number(idx.to_string()))?])
            } else {
                // `first(f)` / `last(f)`: first/last output of filter f.
                let vals = eval_expr(&args[0], input, vars)?;
                if vals.is_empty() {
                    Ok(vec![])
                } else if name == "first" {
                    Ok(vec![vals[0].clone()])
                } else {
                    Ok(vec![vals.last().unwrap().clone()])
                }
            }
        }
        "reverse" => reverse(input),
        "flatten" => {
            if let Some(arg) = args.get(0) {
                let depth_val = eval_expr(arg, input, vars)?
                    .into_iter()
                    .next()
                    .unwrap_or(JsonValue::Null);
                let depth = match &depth_val {
                    JsonValue::Number(n) => n.parse::<f64>().unwrap_or(0.0).max(0.0) as usize,
                    _ => 0,
                };
                Ok(vec![flatten_to_depth(input, depth)])
            } else {
                Ok(vec![flatten(input)])
            }
        }
        "abs" => {
            // jq: `abs` is `if . < 0 then - . else . end`, using jq's total
            // order (null/false/true compare less than numbers).
            if cmp(input, &JsonValue::Number("0".to_string())) == Ordering::Less {
                Ok(vec![eval_unop(UnOp::Neg, input.clone())?])
            } else {
                Ok(vec![input.clone()])
            }
        }
        "floor" => num1(input, f64::floor),
        "ceil" => num1(input, f64::ceil),
        "round" => num1(input, f64::round),
        "sqrt" => num1(input, f64::sqrt),
        "ascii_downcase" => string1(input, |s| s.to_ascii_lowercase()),
        "ascii_upcase" => string1(input, |s| s.to_ascii_uppercase()),
        "explode" => explode(input),
        "implode" => implode(input),
        "toarray" => Ok(vec![toarray(input)]),
        "scalars" => {
            if matches!(
                input,
                JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_)
            ) {
                Ok(vec![input.clone()])
            } else {
                Ok(vec![])
            }
        }
        "numbers" => select_type(input, "number"),
        "strings" => select_type(input, "string"),
        "booleans" => select_type(input, "boolean"),
        "nulls" => select_type(input, "null"),
        "arrays" => select_type(input, "array"),
        "objects" => select_type(input, "object"),
        "iterables" => {
            if matches!(input, JsonValue::Array(_) | JsonValue::Object(_)) {
                Ok(vec![input.clone()])
            } else {
                Ok(vec![])
            }
        }
        "finites" => {
            if to_f64(input).map_or(false, |f| f.is_finite()) {
                Ok(vec![input.clone()])
            } else {
                Ok(vec![])
            }
        }
        "normals" => {
            if to_f64(input).map_or(false, |f| f.is_normal()) {
                Ok(vec![input.clone()])
            } else {
                Ok(vec![])
            }
        }
        "error" => {
            if args.is_empty() {
                Err(match input {
                    JsonValue::String(s) => s.clone(),
                    other => to_string_brief(other),
                })
            } else {
                let msg = value_arg(0)?;
                Err(match msg {
                    JsonValue::String(s) => s,
                    other => to_string_brief(&other),
                })
            }
        }
        _ => eval_arg_builtin(name, args, input, vars),
    }
}

fn eval_arg_builtin(
    name: &str,
    args: &[Expr],
    input: &JsonValue,
    vars: &[(String, JsonValue)],
) -> Result<Vec<JsonValue>, String> {
    match name {
        "map" | "map_values" => {
            let f = filter_arg(args, 0)?;
            map(input, f, vars, name == "map_values")
        }
        "select" => {
            let f = filter_arg(args, 0)?;
            let vals = eval_expr(f, input, vars)?;
            if truthy_all(&vals) && vals.iter().all(truthy) {
                Ok(vec![input.clone()])
            } else {
                Ok(vec![])
            }
        }
        "add" => {
            let arr = as_array(input)?;
            let mut acc = JsonValue::Null;
            for v in arr {
                acc = add_values(&acc, v)?;
            }
            Ok(vec![acc])
        }
        "sort" => {
            let mut arr = as_array(input)?.to_vec();
            arr.sort_by(cmp);
            Ok(vec![JsonValue::Array(arr)])
        }
        "sort_by" => {
            let f = filter_arg(args, 0)?;
            let arr = as_array(input)?.to_vec();
            let mut keyed: Vec<(JsonValue, JsonValue)> = Vec::new();
            for v in arr {
                let key = eval_expr(f, &v, vars)?
                    .first()
                    .cloned()
                    .unwrap_or(JsonValue::Null);
                keyed.push((key, v));
            }
            keyed.sort_by(|a, b| cmp(&a.0, &b.0));
            Ok(vec![JsonValue::Array(
                keyed.into_iter().map(|(_, v)| v).collect(),
            )])
        }
        "unique" => {
            let mut arr = as_array(input)?.to_vec();
            arr.sort_by(cmp);
            arr.dedup();
            Ok(vec![JsonValue::Array(arr)])
        }
        "join" => {
            let sep = arg0(args, input, vars)?;
            let arr = as_array(input)?;
            let mut parts = Vec::new();
            for v in arr {
                parts.push(value_to_string_raw(v));
            }
            let sep_s = match &sep {
                JsonValue::String(s) => s.clone(),
                JsonValue::Null => String::new(),
                _ => return Err("join separator must be a string".to_string()),
            };
            Ok(vec![JsonValue::String(parts.join(&sep_s))])
        }
        "split" => {
            let sep = as_string(&arg0(args, input, vars)?)?;
            let s = as_string(input)?;
            Ok(vec![JsonValue::Array(split_string(&s, &sep))])
        }
        "startswith" | "endswith" => {
            let pat = as_string(&arg0(args, input, vars)?)?;
            let s = as_string(input)?;
            let ok = if name == "startswith" {
                s.starts_with(&pat)
            } else {
                s.ends_with(&pat)
            };
            Ok(vec![JsonValue::Bool(ok)])
        }
        "contains" => {
            let pat = arg0(args, input, vars)?;
            let ok = match (input, &pat) {
                (JsonValue::String(s), JsonValue::String(p)) => s.contains(p),
                (JsonValue::Array(a), JsonValue::Array(p)) => {
                    a.windows(p.len()).any(|w| w == p.as_slice())
                }
                (JsonValue::Object(_), JsonValue::Object(_)) => obj_contains(input, &pat),
                _ => return Err("contains type mismatch".to_string()),
            };
            Ok(vec![JsonValue::Bool(ok)])
        }
        "ltrimstr" | "rtrimstr" => {
            let pat = as_string(&arg0(args, input, vars)?)?;
            let s = as_string(input)?;
            let out = if name == "ltrimstr" {
                s.strip_prefix(&pat).unwrap_or(&s).to_string()
            } else {
                s.strip_suffix(&pat).unwrap_or(&s).to_string()
            };
            Ok(vec![JsonValue::String(out)])
        }
        "any" | "all" => {
            if args.is_empty() {
                // jq: `any` / `all` over an array of booleans
                let arr = as_array(input)?;
                let out = if name == "any" {
                    arr.iter().any(truthy)
                } else {
                    arr.iter().all(truthy)
                };
                return Ok(vec![JsonValue::Bool(out)]);
            }
            if args.len() >= 2 {
                // jq: `any(generator; condition)` / `all(generator; condition)`
                let vals = eval_expr(&args[0], input, vars)?;
                let f = &args[1];
                let mut results = Vec::new();
                for v in &vals {
                    results.push(truthy_all(&eval_expr(f, v, vars)?));
                }
                let out = if name == "any" {
                    results.iter().any(|b| *b)
                } else {
                    results.iter().all(|b| *b)
                };
                return Ok(vec![JsonValue::Bool(out)]);
            }
            let f = filter_arg(args, 0)?;
            let arr = as_array(input)?;
            let mut results = Vec::new();
            for v in arr {
                results.push(truthy_all(&eval_expr(f, v, vars)?));
            }
            let out = if name == "any" {
                results.iter().any(|b| *b)
            } else {
                results.iter().all(|b| *b)
            };
            Ok(vec![JsonValue::Bool(out)])
        }
        "range" => {
            let mut nums: Vec<f64> = Vec::new();
            for a in args {
                let v = eval_expr(a, input, vars)?
                    .into_iter()
                    .next()
                    .unwrap_or(JsonValue::Null);
                let n = to_f64(&v)
                    .ok_or_else(|| "Range bounds must be numeric".to_string())?;
                nums.push(n);
            }
            let (start, end, step) = match nums.len() {
                1 => (0.0, nums[0], 1.0),
                2 => (nums[0], nums[1], 1.0),
                3 => (nums[0], nums[1], nums[2]),
                _ => return Err("range takes 1 to 3 arguments".to_string()),
            };
            let mut out = Vec::new();
            if step > 0.0 {
                let mut x = start;
                while x < end {
                    out.push(JsonValue::Number(format_number(x)));
                    x += step;
                }
            } else if step < 0.0 {
                let mut x = start;
                while x > end {
                    out.push(JsonValue::Number(format_number(x)));
                    x += step;
                }
            }
            Ok(out)
        }
        "del" => {
            // jq: del(f) == delpaths([path(f)])
            let f = filter_arg(args, 0)?;
            let paths: Vec<Vec<JsonValue>> = eval_paths(f, input, vars)?
                .into_iter()
                .map(|(p, _)| p)
                .collect();
            delete_paths(input, &paths)
        }
        "delpaths" => {
            let p = arg0(args, input, vars)?;
            let paths = path_list(&p)?;
            delete_paths(input, &paths)
        }
        "paths" => {
            let mut out: Vec<Vec<JsonValue>> = Vec::new();
            let mut path: Vec<JsonValue> = Vec::new();
            collect_all_paths(input, &mut path, &mut out);
            if args.is_empty() {
                Ok(out.into_iter().map(JsonValue::Array).collect())
            } else {
                let f = filter_arg(args, 0)?;
                let mut res = Vec::new();
                for p in out {
                    let v = get_at_path(input, &p)?;
                    for r in eval_expr(f, &v, vars)? {
                        if truthy(&r) {
                            res.push(JsonValue::Array(p.clone()));
                        }
                    }
                }
                Ok(res)
            }
        }
        "path" => {
            let f = filter_arg(args, 0)?;
            let paths = eval_paths(f, input, vars)?;
            Ok(paths.into_iter().map(|(p, _)| JsonValue::Array(p)).collect())
        }
        "getpath" => {
            let p = arg0(args, input, vars)?;
            let parts = match &p {
                JsonValue::Array(a) => a.clone(),
                _ => return Err("Path must be specified as an array".to_string()),
            };
            let cur = get_at_path(input, &parts)?;
            Ok(vec![cur])
        }
        "setpath" => {
            if args.len() < 2 {
                return Err("setpath requires 2 arguments".to_string());
            }
            let p = arg0(args, input, vars)?;
            let parts = match &p {
                JsonValue::Array(a) => a.clone(),
                _ => return Err("Path must be specified as an array".to_string()),
            };
            let mut out = Vec::new();
            for v in eval_expr(&args[1], input, vars)? {
                out.push(set_at_path(input, &parts, v)?);
            }
            Ok(out)
        }
        _ => Err(format!("{name} is not defined")),
    }
}

fn filter_arg<'a>(args: &'a [Expr], i: usize) -> Result<&'a Expr, String> {
    args.get(i)
        .ok_or_else(|| "requires a filter argument".to_string())
}

fn arg0(
    args: &[Expr],
    input: &JsonValue,
    vars: &[(String, JsonValue)],
) -> Result<JsonValue, String> {
    args.get(0)
        .ok_or_else(|| "argument required".to_string())
        .and_then(|e| {
            eval_expr(e, input, vars)
                .map(|v| v.first().cloned().unwrap_or(JsonValue::Null))
        })
}

fn as_array(v: &JsonValue) -> Result<&Vec<JsonValue>, String> {
    match v {
        JsonValue::Array(a) => Ok(a),
        other => Err(format!("{} cannot be iterated", type_name(other))),
    }
}

fn as_string(v: &JsonValue) -> Result<String, String> {
    match v {
        JsonValue::String(s) => Ok(s.clone()),
        _ => Err("expected string".to_string()),
    }
}

fn length(v: &JsonValue) -> Result<JsonValue, String> {
    match v {
        JsonValue::Null => Ok(JsonValue::Number("0".to_string())),
        JsonValue::String(s) => Ok(JsonValue::Number(s.chars().count().to_string())),
        JsonValue::Array(a) => Ok(JsonValue::Number(a.len().to_string())),
        JsonValue::Object(o) => Ok(JsonValue::Number(o.len().to_string())),
        // jq returns the absolute value of a number
        JsonValue::Number(n) => {
            let f = n.parse::<f64>().unwrap_or(0.0).abs();
            Ok(JsonValue::Number(format_number(f)))
        }
        other => Err(format!(
            "{} ({}) has no length",
            type_name(other),
            to_string_brief(other)
        )),
    }
}

fn keys(v: &JsonValue, sorted: bool) -> Result<Vec<JsonValue>, String> {
    match v {
        JsonValue::Object(pairs) => {
            let mut ks: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
            if sorted {
                ks.sort();
            }
            Ok(vec![JsonValue::Array(
                ks.into_iter().map(JsonValue::String).collect(),
            )])
        }
        JsonValue::Array(a) => Ok(vec![JsonValue::Array(
            (0..a.len()).map(|i| JsonValue::Number(i.to_string())).collect(),
        )]),
        other => Err(format!(
            "{} ({}) has no keys",
            type_name(other),
            to_string_brief(other)
        )),
    }
}

fn has_key(v: &JsonValue, key: &JsonValue) -> bool {
    match (v, key) {
        (JsonValue::Object(pairs), JsonValue::String(k)) => {
            pairs.iter().any(|(ek, _)| ek == k)
        }
        (JsonValue::Array(a), JsonValue::Number(n)) => {
            n.parse::<usize>().map_or(false, |i| i < a.len())
        }
        _ => false,
    }
}

fn to_entries(v: &JsonValue) -> Result<Vec<JsonValue>, String> {
    match v {
        JsonValue::Object(pairs) => {
            let mut out = Vec::new();
            for (k, val) in pairs {
                out.push(JsonValue::Object(vec![
                    ("key".to_string(), JsonValue::String(k.clone())),
                    ("value".to_string(), val.clone()),
                ]));
            }
            Ok(vec![JsonValue::Array(out)])
        }
        // jq: `to_entries` also works on arrays (key = index as a number)
        JsonValue::Array(arr) => {
            let mut out = Vec::new();
            for (i, val) in arr.iter().enumerate() {
                out.push(JsonValue::Object(vec![
                    ("key".to_string(), JsonValue::Number(i.to_string())),
                    ("value".to_string(), val.clone()),
                ]));
            }
            Ok(vec![JsonValue::Array(out)])
        }
        other => Err(format!(
            "{} ({}) has no keys",
            type_name(other),
            to_string_brief(other)
        )),
    }
}

/// jq's `from_entries`: for each object item, the key is the first truthy value
/// among `key`, `Key`, `name`, `Name`, and the value is `value` if present
/// (even if null/false), otherwise `Value` (or null).
fn from_entries(v: &JsonValue) -> Result<Vec<JsonValue>, String> {
    let arr = match v {
        JsonValue::Array(a) => a,
        other => {
            return Err(format!(
                "Cannot iterate over {} ({})",
                type_name(other),
                to_string_brief(other)
            ))
        }
    };
    let mut pairs: Vec<(String, JsonValue)> = Vec::new();
    for item in arr {
        let fields = match item {
            JsonValue::Object(fields) => fields,
            other => {
                return Err(format!(
                    "Cannot index {} with string \"key\"",
                    type_name(other)
                ))
            }
        };
        let get = |name: &str| -> Option<&JsonValue> {
            fields.iter().find(|(k, _)| k == name).map(|(_, v)| v)
        };
        // key: first non-false, non-null among key, Key, name, Name
        let key = ["key", "Key", "name", "Name"]
            .iter()
            .filter_map(|name| get(name))
            .find(|v| truthy(v));
        let key_str = match key {
            Some(JsonValue::String(s)) => s.clone(),
            Some(other) => {
                return Err(format!(
                    "Cannot use {} ({}) as object key",
                    type_name(other),
                    to_string_brief(other)
                ))
            }
            None => {
                return Err("Cannot use null (null) as object key".to_string());
            }
        };
        let value = match get("value") {
            Some(v) => v.clone(),
            None => get("Value").cloned().unwrap_or(JsonValue::Null),
        };
        // Later entries override earlier ones with the same key.
        if let Some(existing) = pairs.iter_mut().find(|(k, _)| k == &key_str) {
            existing.1 = value;
        } else {
            pairs.push((key_str, value));
        }
    }
    Ok(vec![JsonValue::Object(pairs)])
}

fn with_entries(
    v: &JsonValue,
    f: &Expr,
    vars: &[(String, JsonValue)],
) -> Result<Vec<JsonValue>, String> {
    // jq: with_entries(f) == to_entries | map(f) | from_entries
    let entries = to_entries(v)?;
    let entries_arr = match &entries[0] {
        JsonValue::Array(a) => a,
        _ => unreachable!(),
    };
    let mut transformed: Vec<JsonValue> = Vec::new();
    for entry in entries_arr {
        transformed.extend(eval_expr(f, entry, vars)?);
    }
    from_entries(&JsonValue::Array(transformed))
}

/// Collect all paths in a document (pre-order, excluding the root path),
/// mirroring jq's `paths/0`: every child of an object/array is a path, and
/// empty containers have a path but no children.
fn collect_all_paths(
    v: &JsonValue,
    path: &mut Vec<JsonValue>,
    out: &mut Vec<Vec<JsonValue>>,
) {
    match v {
        JsonValue::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                path.push(JsonValue::Number(i.to_string()));
                out.push(path.clone());
                collect_all_paths(x, path, out);
                path.pop();
            }
        }
        JsonValue::Object(pairs) => {
            for (k, x) in pairs {
                path.push(JsonValue::String(k.clone()));
                out.push(path.clone());
                collect_all_paths(x, path, out);
                path.pop();
            }
        }
        _ => {}
    }
}

/// Get the value at `path` within `root` (missing keys → null).
fn get_at_path(root: &JsonValue, path: &[JsonValue]) -> Result<JsonValue, String> {
    let mut cur = root.clone();
    for part in path {
        cur = index(&cur, part)?;
    }
    Ok(cur)
}

/// Convert an array-of-paths JSON value into `Vec<Vec<JsonValue>>`.
fn path_list(v: &JsonValue) -> Result<Vec<Vec<JsonValue>>, String> {
    match v {
        JsonValue::Array(paths) => {
            let mut out = Vec::new();
            for p in paths {
                match p {
                    JsonValue::Array(parts) => out.push(parts.clone()),
                    _ => return Err("Path must be specified as an array".to_string()),
                }
            }
            Ok(out)
        }
        _ => Err("Path must be specified as an array".to_string()),
    }
}

/// Evaluate a filter in path-tracking mode, returning `(path, value)` pairs.
/// Used by `path(f)`, `del(f)` and (via `paths`) diagnostics.
fn eval_paths(
    expr: &Expr,
    input: &JsonValue,
    vars: &[(String, JsonValue)],
) -> Result<Vec<(Vec<JsonValue>, JsonValue)>, String> {
    match expr {
        Expr::Identity => Ok(vec![(vec![], input.clone())]),
        Expr::Path(steps) => eval_path_steps(steps, input),
        Expr::Pipe(a, b) => {
            let mut out = Vec::new();
            for (pa, va) in eval_paths(a, input, vars)? {
                for (pb, vb) in eval_paths(b, &va, vars)? {
                    let mut p = pa.clone();
                    p.extend(pb);
                    out.push((p, vb));
                }
            }
            Ok(out)
        }
        Expr::Comma(a, b) => {
            let mut out = eval_paths(a, input, vars)?;
            out.extend(eval_paths(b, input, vars)?);
            Ok(out)
        }
        Expr::Try(inner) => Ok(eval_paths(inner, input, vars).unwrap_or_default()),
        Expr::Call(name, args) if name == "select" => {
            let f = filter_arg(args, 0)?;
            let vals = eval_expr(f, input, vars)?;
            let mut out = Vec::new();
            for v in vals {
                if truthy(&v) {
                    out.push((vec![], input.clone()));
                }
            }
            Ok(out)
        }
        Expr::Call(name, _) if name == "empty" => Ok(vec![]),
        Expr::Index(base, key) => {
            let bases = eval_paths(base, input, vars)?;
            let keys = eval_expr(key, input, vars)?;
            let mut out = Vec::new();
            for (bp, bv) in &bases {
                for kv in &keys {
                    let val = index(bv, kv)?;
                    let mut p = bp.clone();
                    p.push(kv.clone());
                    out.push((p, val));
                }
            }
            Ok(out)
        }
        Expr::Slice(base, start, end) => {
            let bases = eval_paths(base, input, vars)?;
            let starts: Vec<Option<JsonValue>> = match start {
                Some(e) => eval_expr(e, input, vars)?.into_iter().map(Some).collect(),
                None => vec![None],
            };
            let ends: Vec<Option<JsonValue>> = match end {
                Some(e) => eval_expr(e, input, vars)?.into_iter().map(Some).collect(),
                None => vec![None],
            };
            let mut out = Vec::new();
            for (bp, bv) in &bases {
                for s in &starts {
                    for e in &ends {
                        let key = slice_key(s, e);
                        let val = slice_value(bv, &key)?;
                        let mut p = bp.clone();
                        p.push(key);
                        out.push((p, val));
                    }
                }
            }
            Ok(out)
        }
        Expr::Def { name, params, body, rest } => {
            push_func(FuncDef {
                name: name.clone(),
                params: params.clone(),
                body: (**body).clone(),
                vars: vars.to_vec(),
            });
            let result = eval_paths(rest, input, vars);
            pop_func();
            result
        }
        _ => Err("Invalid path expression".to_string()),
    }
}

/// Walk a `Step` list in path-tracking mode, returning `(path, value)` pairs.
fn eval_path_steps(
    steps: &[Step],
    input: &JsonValue,
) -> Result<Vec<(Vec<JsonValue>, JsonValue)>, String> {
    if steps.is_empty() {
        return Ok(vec![(vec![], input.clone())]);
    }
    let first = &steps[0];
    let rest = &steps[1..];
    let mut branches: Vec<(Vec<JsonValue>, JsonValue)> = Vec::new();
    match first {
        Step::Field(k) => {
            let v = index_string(input, k)?;
            branches.push((vec![JsonValue::String(k.clone())], v));
        }
        Step::Index(k) => {
            let v = index(input, k)?;
            branches.push((vec![k.clone()], v));
        }
        Step::Indices(ks) => {
            for k in ks {
                let v = index(input, k)?;
                branches.push((vec![k.clone()], v));
            }
        }
        Step::Slice(start, end) => {
            let key = slice_key(start, end);
            let v = index(input, &key)?;
            branches.push((vec![key], v));
        }
        Step::Iterate => match input {
            JsonValue::Array(a) => {
                for (i, v) in a.iter().enumerate() {
                    branches.push((vec![JsonValue::Number(i.to_string())], v.clone()));
                }
            }
            JsonValue::Object(pairs) => {
                for (k, v) in pairs {
                    branches.push((vec![JsonValue::String(k.clone())], v.clone()));
                }
            }
            other => {
                return Err(format!(
                    "Cannot iterate over {} ({})",
                    type_name(other),
                    to_string_brief(other)
                ))
            }
        },
        Step::RecursiveDescent => {
            let mut desc = Vec::new();
            collect_descendant_entries(input, &mut Vec::new(), &mut desc);
            branches = desc;
        }
    }
    let mut out = Vec::new();
    for (prefix, value) in branches {
        for (rest_path, rest_val) in eval_path_steps(rest, &value)? {
            let mut p = prefix.clone();
            p.extend(rest_path);
            out.push((p, rest_val));
        }
    }
    Ok(out)
}

/// `(path, value)` for `v` and all its descendants (pre-order, including the
/// empty path for `v` itself).
fn collect_descendant_entries(
    v: &JsonValue,
    path: &mut Vec<JsonValue>,
    out: &mut Vec<(Vec<JsonValue>, JsonValue)>,
) {
    out.push((path.clone(), v.clone()));
    match v {
        JsonValue::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                path.push(JsonValue::Number(i.to_string()));
                collect_descendant_entries(x, path, out);
                path.pop();
            }
        }
        JsonValue::Object(pairs) => {
            for (k, x) in pairs {
                path.push(JsonValue::String(k.clone()));
                collect_descendant_entries(x, path, out);
                path.pop();
            }
        }
        _ => {}
    }
}

/// Delete all `paths` from `input`, mirroring jq's `delpaths`: the root path
/// yields `null`, and paths are deleted from last to first so array indices
/// stay valid.
fn delete_paths(
    input: &JsonValue,
    paths: &[Vec<JsonValue>],
) -> Result<Vec<JsonValue>, String> {
    if paths.iter().any(|p| p.is_empty()) {
        return Ok(vec![JsonValue::Null]);
    }
    let mut sorted: Vec<Vec<JsonValue>> = paths.to_vec();
    sorted.sort_by(|a, b| compare_paths(a, b));
    let mut root = input.clone();
    for p in sorted.iter().rev() {
        delete_one(&mut root, p)?;
    }
    Ok(vec![root])
}

fn compare_paths(a: &[JsonValue], b: &[JsonValue]) -> Ordering {
    for (x, y) in a.iter().zip(b.iter()) {
        let c = cmp(x, y);
        if c != Ordering::Equal {
            return c;
        }
    }
    a.len().cmp(&b.len())
}

fn delete_one(v: &mut JsonValue, path: &[JsonValue]) -> Result<(), String> {
    if path.is_empty() {
        *v = JsonValue::Null;
        return Ok(());
    }
    let (last, parent) = path.split_last().unwrap();
    delete_child(v, parent, last)?;
    Ok(())
}

/// Delete `last` under the container reached by `parent`, without creating
/// any missing intermediate containers.  Returns whether something was deleted.
fn delete_child(
    v: &mut JsonValue,
    parent: &[JsonValue],
    last: &JsonValue,
) -> Result<bool, String> {
    if parent.is_empty() {
        match v {
            JsonValue::Object(pairs) => {
                if let JsonValue::String(k) = last {
                    let before = pairs.len();
                    pairs.retain(|(pk, _)| pk != k);
                    return Ok(pairs.len() != before);
                }
            }
            JsonValue::Array(arr) => {
                match last {
                    JsonValue::Number(n) => {
                        if let Ok(idx) = n.parse::<i64>() {
                            let len = arr.len() as i64;
                            let actual = if idx < 0 { len + idx } else { idx };
                            if actual >= 0 && actual < len {
                                arr.remove(actual as usize);
                                return Ok(true);
                            }
                        }
                    }
                    // Slice deletion: `del(.[a:b])`
                    JsonValue::Object(_) => {
                        let (s, e) = slice_indices(arr.len(), last)?;
                        arr.drain(s..e);
                        return Ok(true);
                    }
                    _ => {}
                }
            }
            JsonValue::String(_) => {
                return Err("Cannot delete fields from string".to_string());
            }
            _ => {}
        }
        return Ok(false);
    }
    let first = &parent[0];
    match v {
        JsonValue::Object(pairs) => {
            if let JsonValue::String(k) = first {
                if let Some(entry) = pairs.iter_mut().find(|(pk, _)| pk == k) {
                    return delete_child(&mut entry.1, &parent[1..], last);
                }
            }
        }
        JsonValue::Array(arr) => {
            if let JsonValue::Number(n) = first {
                if let Ok(idx) = n.parse::<i64>() {
                    let len = arr.len() as i64;
                    let actual = if idx < 0 { len + idx } else { idx };
                    if actual >= 0 && actual < len {
                        return delete_child(&mut arr[actual as usize], &parent[1..], last);
                    }
                }
            }
        }
        _ => {}
    }
    Ok(false)
}

/// Set `value` at `path` inside a copy of `root`, creating intermediate
/// objects/arrays and padding arrays with nulls as jq's `setpath` does.
fn set_at_path(
    root: &JsonValue,
    path: &[JsonValue],
    value: JsonValue,
) -> Result<JsonValue, String> {
    if path.is_empty() {
        return Ok(value);
    }
    let mut cur = root.clone();
    set_at_path_mut(&mut cur, path, value)?;
    Ok(cur)
}

fn set_at_path_mut(
    cur: &mut JsonValue,
    path: &[JsonValue],
    value: JsonValue,
) -> Result<(), String> {
    let key = &path[0];
    let rest = &path[1..];
    let is_leaf = rest.is_empty();

    match key {
        JsonValue::String(k) => {
            if !matches!(cur, JsonValue::Object(_) | JsonValue::Null) {
                return Err(format!(
                    "Cannot index {} with string \"{}\"",
                    type_name(cur),
                    k
                ));
            }
            if matches!(cur, JsonValue::Null) {
                *cur = JsonValue::Object(vec![]);
            }
            let pairs = match cur {
                JsonValue::Object(p) => p,
                _ => unreachable!(),
            };
            let pos = match pairs.iter().position(|(pk, _)| pk == k) {
                Some(pos) => pos,
                None => {
                    pairs.push((k.clone(), JsonValue::Null));
                    pairs.len() - 1
                }
            };
            if is_leaf {
                pairs[pos].1 = value;
                Ok(())
            } else {
                set_at_path_mut(&mut pairs[pos].1, rest, value)
            }
        }
        JsonValue::Number(n) => {
            let idx = n
                .parse::<f64>()
                .map(|f| f.trunc() as i64)
                .map_err(|_| "invalid index".to_string())?;
            if !matches!(cur, JsonValue::Array(_) | JsonValue::Null) {
                return Err(format!("Cannot index {} with number", type_name(cur)));
            }
            if matches!(cur, JsonValue::Null) {
                *cur = JsonValue::Array(vec![]);
            }
            let arr = match cur {
                JsonValue::Array(a) => a,
                _ => unreachable!(),
            };
            let len = arr.len() as i64;
            let actual = if idx < 0 { len + idx } else { idx };
            if actual < 0 {
                return Err("Out of bounds negative array index".to_string());
            }
            while (arr.len() as i64) <= actual {
                arr.push(JsonValue::Null);
            }
            if is_leaf {
                arr[actual as usize] = value;
                Ok(())
            } else {
                set_at_path_mut(&mut arr[actual as usize], rest, value)
            }
        }
        other => Err(format!(
            "Cannot index {} with {}",
            type_name(cur),
            type_name(other)
        )),
    }
}

fn map(
    input: &JsonValue,
    f: &Expr,
    vars: &[(String, JsonValue)],
    map_values: bool,
) -> Result<Vec<JsonValue>, String> {
    match input {
        JsonValue::Array(a) => {
            let mut out = Vec::new();
            for v in a {
                out.extend(eval_expr(f, v, vars)?);
            }
            Ok(vec![JsonValue::Array(out)])
        }
        JsonValue::Object(pairs) if map_values => {
            let mut out = Vec::new();
            for (k, v) in pairs {
                let vals = eval_expr(f, v, vars)?;
                out.push((k.clone(), vals.first().cloned().unwrap_or(JsonValue::Null)));
            }
            Ok(vec![JsonValue::Object(out)])
        }
        _ => Err("map requires an array".to_string()),
    }
}

fn reverse(input: &JsonValue) -> Result<Vec<JsonValue>, String> {
    match input {
        JsonValue::Array(a) => {
            let mut out = a.clone();
            out.reverse();
            Ok(vec![JsonValue::Array(out)])
        }
        JsonValue::Null => Ok(vec![JsonValue::Array(vec![])]),
        other => Err(format!("{} cannot be iterated", type_name(other))),
    }
}

fn flatten(input: &JsonValue) -> JsonValue {
    fn flat(v: &JsonValue, out: &mut Vec<JsonValue>) {
        match v {
            JsonValue::Array(a) => {
                for x in a {
                    flat(x, out);
                }
            }
            other => out.push(other.clone()),
        }
    }
    let mut out = Vec::new();
    flat(input, &mut out);
    JsonValue::Array(out)
}

/// `flatten(depth)`: flatten up to `depth` levels of nested arrays (the
/// top-level array itself is not counted as a level).
fn flatten_to_depth(input: &JsonValue, depth: usize) -> JsonValue {
    fn flat(v: &JsonValue, depth: usize, out: &mut Vec<JsonValue>) {
        match v {
            JsonValue::Array(a) if depth > 0 => {
                for x in a {
                    flat(x, depth - 1, out);
                }
            }
            other => out.push(other.clone()),
        }
    }
    match input {
        JsonValue::Array(a) => {
            let mut out = Vec::new();
            for x in a {
                flat(x, depth, &mut out);
            }
            JsonValue::Array(out)
        }
        other => JsonValue::Array(vec![other.clone()]),
    }
}

fn num1<F>(input: &JsonValue, f: F) -> Result<Vec<JsonValue>, String>
where
    F: Fn(f64) -> f64,
{
    match to_f64(input) {
        Some(x) => Ok(vec![JsonValue::Number(format_number(f(x)))]),
        None => Err(format!(
            "{} ({}) number required",
            type_name(input),
            to_string_brief(input)
        )),
    }
}

fn string1<F>(input: &JsonValue, f: F) -> Result<Vec<JsonValue>, String>
where
    F: Fn(String) -> String,
{
    match input {
        JsonValue::String(s) => Ok(vec![JsonValue::String(f(s.clone()))]),
        _ => Err("expected string".to_string()),
    }
}

fn tonumber(input: &JsonValue) -> Result<Vec<JsonValue>, String> {
    match input {
        // A number is returned unchanged (jq preserves the literal form).
        JsonValue::Number(n) => Ok(vec![JsonValue::Number(n.clone())]),
        JsonValue::String(s) => match s.parse::<f64>() {
            Ok(f) if !s.is_empty() && s.trim() == s => {
                Ok(vec![JsonValue::Number(format_number(f))])
            }
            _ => Err(format!(
                "string ({}) cannot be parsed as a number",
                json_string_literal(s)
            )),
        },
        other => Err(format!(
            "{} ({}) cannot be parsed as a number",
            type_name(other),
            to_string_brief(other)
        )),
    }
}

/// Render a string as a JSON string literal (with quotes and escapes).
fn json_string_literal(s: &str) -> String {
    let mut out = String::new();
    crate::formatter::write_string(&mut out, s);
    out
}

/// jq's string split semantics (used by `split(s)` and `s / sep`):
/// splitting an empty string yields `[]`, and an empty separator splits into
/// individual characters.
fn split_string(s: &str, sep: &str) -> Vec<JsonValue> {
    if s.is_empty() {
        return vec![];
    }
    if sep.is_empty() {
        return s
            .chars()
            .map(|c| JsonValue::String(c.to_string()))
            .collect();
    }
    s.split(sep)
        .map(|part| JsonValue::String(part.to_string()))
        .collect()
}

fn explode(input: &JsonValue) -> Result<Vec<JsonValue>, String> {
    match input {
        JsonValue::String(s) => {
            // jq: explode returns the Unicode code points of the string.
            let codepoints: Vec<JsonValue> = s
                .chars()
                .map(|c| JsonValue::Number((c as u32).to_string()))
                .collect();
            Ok(vec![JsonValue::Array(codepoints)])
        }
        _ => Err("explode input must be a string".to_string()),
    }
}

fn implode(input: &JsonValue) -> Result<Vec<JsonValue>, String> {
    match input {
        JsonValue::Array(a) => {
            let mut s = String::new();
            for v in a {
                match v {
                    JsonValue::Number(n) => {
                        let cp = n.parse::<f64>().unwrap_or(-1.0);
                        // jq replaces invalid code points with U+FFFD.
                        let ch = if cp >= 0.0 {
                            char::from_u32(cp as u32)
                        } else {
                            None
                        };
                        s.push(ch.unwrap_or('\u{FFFD}'));
                    }
                    other => {
                        return Err(format!(
                            "{} ({}) can't be imploded, unicode codepoint needs to be numeric",
                            type_name(other),
                            to_string_brief(other)
                        ))
                    }
                }
            }
            Ok(vec![JsonValue::String(s)])
        }
        _ => Err("implode input must be an array".to_string()),
    }
}

fn toarray(input: &JsonValue) -> JsonValue {
    match input {
        JsonValue::Array(_) => input.clone(),
        JsonValue::Null => JsonValue::Array(vec![]),
        other => JsonValue::Array(vec![other.clone()]),
    }
}

fn obj_contains(input: &JsonValue, pat: &JsonValue) -> bool {
    match (input, pat) {
        (JsonValue::Object(ipairs), JsonValue::Object(ppairs)) => {
            for (pk, pv) in ppairs {
                let found = ipairs.iter().find(|(ik, _)| ik == pk);
                match found {
                    Some((_, iv)) => {
                        if !value_equals(iv, pv) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            true
        }
        _ => false,
    }
}

fn value_equals(a: &JsonValue, b: &JsonValue) -> bool {
    match (a, b) {
        (JsonValue::Null, JsonValue::Null) => true,
        (JsonValue::Bool(x), JsonValue::Bool(y)) => x == y,
        (JsonValue::Number(x), JsonValue::Number(y)) => x == y,
        (JsonValue::String(x), JsonValue::String(y)) => x == y,
        (JsonValue::Array(x), JsonValue::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(a, b)| value_equals(a, b))
        }
        (JsonValue::Object(x), JsonValue::Object(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| {
                    y.iter().find(|(kk, _)| kk == k)
                        .map_or(false, |(_, v2)| value_equals(v, v2))
                })
        }
        _ => false,
    }
}
