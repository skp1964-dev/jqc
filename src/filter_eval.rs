//! jq filter evaluator + builtins.
//!
//! Types (`BinOp`, `UnOp`, `Step`, `Expr`) and the lexer/parser
//! (`parse_filter`) live in `crate::filter`.  `JsonValue` comes from
//! `crate::parser`.  This module provides the evaluator and all builtin
//! functions, plus a public `eval_filter` entry point used by `run_jq`.

use std::cmp::Ordering;

use crate::filter::{parse_filter, BinOp, Expr, format_number, Step, UnOp};
use crate::parser::JsonValue;

/// Convert a `JsonValue` to `f64` if it is a number.
fn to_f64(v: &JsonValue) -> Option<f64> {
    match v {
        JsonValue::Number(s) => s.parse::<f64>().ok(),
        JsonValue::String(s) => s.parse::<f64>().ok(),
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
/// call must name a known builtin.  jq treats these as compile errors (exit
/// code 3) reported before any input is read.
pub fn validate_filter(
    expr: &Expr,
    vars: &[(String, JsonValue)],
) -> Result<(), String> {
    match expr {
        Expr::Var(name) => {
            if vars.iter().any(|(n, _)| n == name) {
                Ok(())
            } else {
                Err(format!("${name} is not defined"))
            }
        }
        Expr::Call(name, args) => {
            if !is_builtin(name) {
                return Err(format!("{name} is not defined"));
            }
            for a in args {
                validate_filter(a, vars)?;
            }
            Ok(())
        }
        Expr::Pipe(a, b) | Expr::Comma(a, b) | Expr::Binop(_, a, b) => {
            validate_filter(a, vars)?;
            validate_filter(b, vars)
        }
        Expr::Unop(_, e) | Expr::Try(e) => validate_filter(e, vars),
        Expr::If(c, t, e) => {
            validate_filter(c, vars)?;
            validate_filter(t, vars)?;
            validate_filter(e, vars)
        }
        Expr::Object(fields) => {
            for (_, e) in fields {
                validate_filter(e, vars)?;
            }
            Ok(())
        }
        Expr::Array(items) => {
            for e in items {
                validate_filter(e, vars)?;
            }
            Ok(())
        }
        Expr::As(src, name, body) => {
            validate_filter(src, vars)?;
            if let Some(body) = body {
                let mut scoped = vars.to_vec();
                scoped.push((name.clone(), JsonValue::Null));
                validate_filter(body, &scoped)?;
            }
            Ok(())
        }
        Expr::Reduce(src, name, init, update) => {
            validate_filter(src, vars)?;
            validate_filter(init, vars)?;
            let mut scoped = vars.to_vec();
            scoped.push((name.clone(), JsonValue::Null));
            validate_filter(update, &scoped)
        }
        Expr::TryCatch(body, handler) => {
            validate_filter(body, vars)?;
            if let Some(h) = handler {
                validate_filter(h, vars)?;
            }
            Ok(())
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
        Expr::Call(name, args) => call_builtin(name, args, input, vars),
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
        JsonValue::String(s) => format!("\"{s}\""),
        JsonValue::Array(_) => "array".into(),
        JsonValue::Object(_) => "object".into(),
    }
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
            None => Err("cannot negate non-number".to_string()),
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
        BinOp::Sub => num_op(a, b, |x, y| x - y),
        BinOp::Mul => num_op(a, b, |x, y| x * y),
        BinOp::Div => {
            let x = to_f64(a).ok_or("cannot divide non-numbers")?;
            let y = to_f64(b).ok_or("cannot divide non-numbers")?;
            if y == 0.0 {
                return Err("division by zero".to_string());
            }
            Ok(JsonValue::Number(format_number(x / y)))
        }
        BinOp::Mod => {
            let x = to_f64(a).ok_or("cannot mod non-numbers")?;
            let y = to_f64(b).ok_or("cannot mod non-numbers")?;
            if y == 0.0 {
                return Err("division by zero".to_string());
            }
            Ok(JsonValue::Number(format_number(x % y)))
        }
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
        _ => Err(format!("{a:?} and {b:?} cannot be added")),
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
        "length" => Ok(vec![length(input)]),
        "type" => Ok(vec![JsonValue::String(type_name(input).to_string())]),
        "keys" | "keys_unsorted" => keys(input, name == "keys"),
        "has" => Ok(vec![JsonValue::Bool(has_key(input, &value_arg(0)?))]),
        "to_entries" => to_entries(input),
        "from_entries" => from_entries(input),
        "with_entries" => with_entries(input, filter_arg(args, 0)?, vars),
        "tostring" => Ok(vec![JsonValue::String(to_string_brief(input))]),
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
        "first" | "last" => first_last(input, name == "first"),
        "reverse" => reverse(input),
        "flatten" => Ok(vec![flatten(input)]),
        "abs" => num1(input, |x| x.abs()),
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
            let parts: Vec<JsonValue> = s
                .split(&sep)
                .map(|p| JsonValue::String(p.to_string()))
                .collect();
            Ok(vec![JsonValue::Array(parts)])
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
            let arg = arg0(args, input, vars)?;
            let args_arr = args_vec(arg, vars)?;
            let (start, end) = match args_arr.len() {
                1 => (0.0, to_f64(&args_arr[0]).unwrap_or(0.0)),
                2 => (
                    to_f64(&args_arr[0]).unwrap_or(0.0),
                    to_f64(&args_arr[1]).unwrap_or(0.0),
                ),
                _ => return Err("range takes 1 or 2 arguments".to_string()),
            };
            let mut out = Vec::new();
            let mut x = start;
            while x < end {
                out.push(JsonValue::Number(format_number(x)));
                x += 1.0;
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

fn args_vec(arg: JsonValue, _vars: &[(String, JsonValue)]) -> Result<Vec<JsonValue>, String> {
    match arg {
        JsonValue::Array(a) => Ok(a),
        v => Ok(vec![v]),
    }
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

fn length(v: &JsonValue) -> JsonValue {
    match v {
        JsonValue::Null => JsonValue::Number("0".to_string()),
        JsonValue::String(s) => JsonValue::Number(s.chars().count().to_string()),
        JsonValue::Array(a) => JsonValue::Number(a.len().to_string()),
        JsonValue::Object(o) => JsonValue::Number(o.len().to_string()),
        JsonValue::Number(_) => v.clone(),
        JsonValue::Bool(_) => JsonValue::Null,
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
        _ => Err("to_entries requires an object".to_string()),
    }
}

fn from_entries(v: &JsonValue) -> Result<Vec<JsonValue>, String> {
    let arr = as_array(v)?;
    let mut pairs = Vec::new();
    for item in arr {
        if let JsonValue::Object(fields) = item {
            let mut key = None;
            let mut value = JsonValue::Null;
            for (k, val) in fields {
                if k == "key" || k == "Key" {
                    key = to_key(val);
                } else if k == "value" || k == "Value" {
                    value = val.clone();
                }
            }
            if let Some(k) = key {
                pairs.push((k, value));
            }
        }
    }
    Ok(vec![JsonValue::Object(pairs)])
}

fn to_key(v: &JsonValue) -> Option<String> {
    match v {
        JsonValue::String(s) => Some(s.clone()),
        JsonValue::Number(n) => Some(n.clone()),
        _ => None,
    }
}

fn with_entries(
    v: &JsonValue,
    f: &Expr,
    vars: &[(String, JsonValue)],
) -> Result<Vec<JsonValue>, String> {
    let entries = to_entries(v)?;
    let entry = &entries[0];
    let transformed = eval_expr(f, entry, vars)?;
    let transformed = transformed.first().cloned().unwrap_or(JsonValue::Null);
    from_entries(&transformed)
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

fn first_last(input: &JsonValue, first: bool) -> Result<Vec<JsonValue>, String> {
    match input {
        JsonValue::Array(a) => {
            if a.is_empty() {
                Ok(vec![JsonValue::Null])
            } else if first {
                Ok(vec![a[0].clone()])
            } else {
                Ok(vec![a[a.len() - 1].clone()])
            }
        }
        JsonValue::Null => Ok(vec![JsonValue::Null]),
        other => Err(format!("{} cannot be iterated", type_name(other))),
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

fn num1<F>(input: &JsonValue, f: F) -> Result<Vec<JsonValue>, String>
where
    F: Fn(f64) -> f64,
{
    match to_f64(input) {
        Some(x) => Ok(vec![JsonValue::Number(format_number(f(x)))]),
        None => Err("non-number operand".to_string()),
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
    match to_f64(input) {
        Some(f) => Ok(vec![JsonValue::Number(format_number(f))]),
        None => Ok(vec![JsonValue::Null]),
    }
}

fn explode(input: &JsonValue) -> Result<Vec<JsonValue>, String> {
    match input {
        JsonValue::String(s) => {
            let chars: Vec<JsonValue> = s
                .chars()
                .map(|c| JsonValue::String(c.to_string()))
                .collect();
            Ok(vec![JsonValue::Array(chars)])
        }
        _ => Err("expected string".to_string()),
    }
}

fn implode(input: &JsonValue) -> Result<Vec<JsonValue>, String> {
    match input {
        JsonValue::Array(a) => {
            let s: String = a
                .iter()
                .filter_map(|v| match v {
                    JsonValue::String(s) => Some(s.as_str()),
                    _ => None,
                })
                .collect();
            Ok(vec![JsonValue::String(s)])
        }
        _ => Err("expected array".to_string()),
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
