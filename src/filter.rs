//! jq filter language: lexer, parser, AST, evaluator.

use crate::parser::JsonValue;

pub fn format_number(f: f64) -> String {
    if f.is_nan() { return "null".into(); }
    if f == 0.0 { return "0".into(); }
    if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
        return format!("{}", f as i64);
    }
    format!("{f}")
}

pub fn to_f64(v: &JsonValue) -> Option<f64> {
    match v { JsonValue::Number(s) => s.parse::<f64>().ok(), _ => None }
}

/// Part of a string literal: either literal text or an interpolated
/// expression's raw source (`"\(...)"`).
#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Lit(String),
    Expr(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String), Dot, DDot, Pipe, Comma, Colon, Semi, LBracket, RBracket,
    LBrace, RBrace, LParen, RParen, Dollar(String), Str(String),
    /// String literal containing at least one `\(...)` interpolation.
    Interp(Vec<StrPart>),
    Num(String), Plus, Minus, Star, Slash, Percent, EqEq, NotEq, Lt,
    Le, Gt, Ge, And, Or, Not, Alt, If, Then, Else, Elif, End, As,
    Question, Eof,
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = src.chars().collect(); let n = chars.len();
    let mut toks: Vec<Tok> = Vec::new(); let mut i = 0;
    while i < n {
        let c = chars[i];
        match c {
            ' '|'\t'|'\r'|'\n' => i += 1,
            '.' if chars.get(i+1)==Some(&'.') => { toks.push(Tok::DDot); i += 2; }
            '.' => { toks.push(Tok::Dot); i += 1; }
            '|' => { toks.push(Tok::Pipe); i += 1; }
            ',' => { toks.push(Tok::Comma); i += 1; }
            ':' => { toks.push(Tok::Colon); i += 1; }
            ';' => { toks.push(Tok::Semi); i += 1; }
            '[' => { toks.push(Tok::LBracket); i += 1; }
            ']' => { toks.push(Tok::RBracket); i += 1; }
            '{' => { toks.push(Tok::LBrace); i += 1; }
            '}' => { toks.push(Tok::RBrace); i += 1; }
            '(' => { toks.push(Tok::LParen); i += 1; }
            ')' => { toks.push(Tok::RParen); i += 1; }
            '?' => { toks.push(Tok::Question); i += 1; }
            '$' => {
                let mut j=i+1; while j<n && (chars[j].is_alphanumeric()||chars[j]=='_'){j+=1;}
                if j==i+1 { return Err("expected var name after `$`".into()); }
                let name: String = chars[i+1..j].iter().collect();
                toks.push(Tok::Dollar(name)); i = j;
            }
            '"' => {
                let (parts, next) = scan_filter_string(&chars, i)?;
                if parts.iter().all(|p| matches!(p, StrPart::Lit(_))) {
                    // Plain string: concatenate the literal parts.
                    let s: String = parts
                        .into_iter()
                        .map(|p| match p { StrPart::Lit(s) => s, StrPart::Expr(_) => unreachable!() })
                        .collect();
                    toks.push(Tok::Str(s));
                } else {
                    toks.push(Tok::Interp(parts));
                }
                i = next;
            }
            '0'..='9' => {
                let mut j=i;
                while j<n {
                    let c = chars[j];
                    if c.is_ascii_digit() { j+=1; continue; }
                    if c=='.' { j+=1; continue; }
                    if c=='e'||c=='E' {
                        j+=1;
                        if j<n && (chars[j]=='+'||chars[j]=='-') { j+=1; }
                        continue;
                    }
                    break;
                }
                let num: String = chars[i..j].iter().collect();
                toks.push(Tok::Num(num)); i = j;
            }
            '=' if chars.get(i+1)==Some(&'=') => { toks.push(Tok::EqEq); i+=2; }
            '!' if chars.get(i+1)==Some(&'=') => { toks.push(Tok::NotEq); i+=2; }
            '<' if chars.get(i+1)==Some(&'=') => { toks.push(Tok::Le); i+=2; }
            '<' => { toks.push(Tok::Lt); i+=1; }
            '>' if chars.get(i+1)==Some(&'=') => { toks.push(Tok::Ge); i+=2; }
            '>' => { toks.push(Tok::Gt); i+=1; }
            '/' if chars.get(i+1)==Some(&'/') => { toks.push(Tok::Alt); i+=2; }
            '+' => { toks.push(Tok::Plus); i+=1; }
            // jq has no negative number literals: `-` is always the (unary or
            // binary) minus operator, so `5-3` is subtraction and `-5` is
            // unary negation.
            '-' => { toks.push(Tok::Minus); i+=1; }
            '*' => { toks.push(Tok::Star); i+=1; }
            '/' => { toks.push(Tok::Slash); i+=1; }
            '%' => { toks.push(Tok::Percent); i+=1; }
            c if c.is_alphabetic()||c=='_' => {
                let mut j=i; while j<n && (chars[j].is_alphanumeric()||chars[j]=='_'){j+=1;}
                let word: String = chars[i..j].iter().collect();
                let tok = match word.as_str() {
                    "and"=>Tok::And,"or"=>Tok::Or,"not"=>Tok::Not,"if"=>Tok::If,
                    "then"=>Tok::Then,"else"=>Tok::Else,"elif"=>Tok::Elif,
                    "end"=>Tok::End,"as"=>Tok::As,"true"=>Tok::Num("true".into()),
                    "false"=>Tok::Num("false".into()),"null"=>Tok::Num("null".into()),
                    _=>Tok::Ident(word),
                };
                toks.push(tok); i=j;
            }
            other => return Err(format!("unexpected character: {other}")),
        }
    }
    toks.push(Tok::Eof); Ok(toks)
}

/// Scan a string literal starting at the opening quote.
/// Returns the string's parts (literal text and `\(...)` expression sources)
/// and the index just past the closing quote.
fn scan_filter_string(chars: &[char], start: usize) -> Result<(Vec<StrPart>, usize), String> {
    let n = chars.len();
    let mut i = start + 1; // skip opening quote
    let mut parts: Vec<StrPart> = Vec::new();
    let mut lit = String::new();

    while i < n {
        match chars[i] {
            '"' => {
                if !lit.is_empty() || parts.is_empty() {
                    parts.push(StrPart::Lit(lit));
                }
                return Ok((parts, i + 1));
            }
            '\\' => {
                i += 1;
                if i >= n { return Err("unfinished string".into()); }
                match chars[i] {
                    '"' => { lit.push('"'); i += 1; }
                    '\\' => { lit.push('\\'); i += 1; }
                    '/' => { lit.push('/'); i += 1; }
                    'b' => { lit.push('\u{8}'); i += 1; }
                    'f' => { lit.push('\u{c}'); i += 1; }
                    'n' => { lit.push('\n'); i += 1; }
                    'r' => { lit.push('\r'); i += 1; }
                    't' => { lit.push('\t'); i += 1; }
                    'u' => {
                        if i + 4 >= n { return Err("invalid \\u".into()); }
                        let hex: String = chars[i+1..i+5].iter().collect();
                        let cp = u32::from_str_radix(&hex, 16).map_err(|_| "invalid \\u".to_string())?;
                        if let Some(ch) = char::from_u32(cp) { lit.push(ch); }
                        i += 5;
                    }
                    '(' => {
                        // String interpolation: scan a balanced `(...)`,
                        // skipping quoted strings inside the expression.
                        i += 1;
                        let expr_start = i;
                        let mut depth = 1usize;
                        let mut in_str = false;
                        while i < n && depth > 0 {
                            let c = chars[i];
                            if in_str {
                                if c == '\\' { i += 2; continue; }
                                if c == '"' { in_str = false; }
                                i += 1;
                                continue;
                            }
                            match c {
                                '"' => { in_str = true; i += 1; }
                                '(' => { depth += 1; i += 1; }
                                ')' => {
                                    depth -= 1;
                                    if depth == 0 { break; }
                                    i += 1;
                                }
                                _ => i += 1,
                            }
                        }
                        if depth != 0 {
                            return Err("unterminated string interpolation".into());
                        }
                        let raw: String = chars[expr_start..i].iter().collect();
                        if !lit.is_empty() {
                            parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                        }
                        parts.push(StrPart::Expr(raw));
                        i += 1; // skip closing ')'
                    }
                    other => return Err(format!("invalid escape \\{other}")),
                }
            }
            c => { lit.push(c); i += 1; }
        }
    }
    Err("unfinished string".into())
}

// AST

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add, Sub, Mul, Div, Mod, Eq, Ne, Lt, Le, Gt, Ge, And, Or, Alt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp { Neg, Not }

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Field(String), Index(JsonValue), Indices(Vec<JsonValue>), Iterate,
    RecursiveDescent,
    /// `[start:end]` slice; either bound may be omitted (null).
    Slice(Option<JsonValue>, Option<JsonValue>),
}

/// Part of a string interpolation expression.
#[derive(Debug, Clone)]
pub enum InterpPart {
    Lit(String),
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub enum Expr {
    Identity, Path(Vec<Step>), Literal(JsonValue), Var(String),
    Pipe(Box<Expr>, Box<Expr>), Comma(Box<Expr>, Box<Expr>),
    Object(Vec<(String, Expr)>), Array(Vec<Expr>),
    Binop(BinOp, Box<Expr>, Box<Expr>), Unop(UnOp, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>), Call(String, Vec<Expr>),
    RecursiveDescent,
    /// `expr?` — evaluate expr, suppress errors.
    Try(Box<Expr>),
    /// `src as $name | body` — bind each result of src to $name and evaluate
    /// body with the ORIGINAL input.  Without a body, outputs src's results.
    As(Box<Expr>, String, Option<Box<Expr>>),
    /// `reduce src as $name (init; update)`.
    Reduce(Box<Expr>, String, Box<Expr>, Box<Expr>),
    /// `try body catch handler` — handler receives the error message as input.
    TryCatch(Box<Expr>, Option<Box<Expr>>),
    /// `base[key]` where `key` is an arbitrary filter expression
    /// (e.g. `.[$k]`, `.a[.i]`).
    Index(Box<Expr>, Box<Expr>),
    /// `base[start:end]` where the bounds are arbitrary filter expressions
    /// (e.g. `.[0:length-1]`).
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>),
    /// String interpolation: `"text \(expr) more"`.
    Interp(Vec<InterpPart>),
    /// `def name(params): body; rest`.
    Def {
        name: String,
        params: Vec<String>,
        body: Box<Expr>,
        rest: Box<Expr>,
    },
}

// Parser

struct Parser { toks: Vec<Tok>, pos: usize }

pub fn parse_filter(src: &str) -> Result<Expr, String> {
    let toks = tokenize(src)?;
    let mut p = Parser { toks, pos: 0 };
    let e = p.parse_comma()?;
    if p.peek() != &Tok::Eof {
        return Err("unexpected trailing input".to_string());
    }
    Ok(e)
}

impl Parser {
    fn peek(&self) -> &Tok { &self.toks[self.pos] }
    fn advance(&mut self) -> Tok {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 { self.pos += 1; }
        t
    }
    fn at_ident(&self, word: &str) -> bool {
        matches!(self.peek(), Tok::Ident(w) if w == word)
    }
    fn expect(&mut self, t: Tok) -> Result<(), String> {
        if self.peek() == &t { self.advance(); Ok(()) }
        else { Err(format!("expected {:?} but found {:?}", t, self.peek())) }
    }
    fn parse_comma(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_pipe()?;
        while self.peek() == &Tok::Comma {
            self.advance(); e = Expr::Comma(Box::new(e), Box::new(self.parse_pipe()?));
        }
        Ok(e)
    }
    fn parse_pipe(&mut self) -> Result<Expr, String> {
        // `def name[(params)]: body; rest` (allowed at the start of any pipe
        // stage, e.g. `. as $x | def f: $x; f`).
        if self.at_ident("def") {
            self.advance();
            let name = match self.advance() {
                Tok::Ident(name) => name,
                _ => return Err("expected function name after `def`".into()),
            };
            let mut params = Vec::new();
            if self.peek() == &Tok::LParen {
                self.advance();
                loop {
                    match self.advance() {
                        Tok::Ident(p) => params.push(p),
                        _ => return Err("expected parameter name in `def`".into()),
                    }
                    match self.peek() {
                        Tok::Semi => { self.advance(); }
                        Tok::RParen => { self.advance(); break; }
                        _ => return Err("expected `;` or `)` in parameter list".into()),
                    }
                }
            }
            self.expect(Tok::Colon)?;
            let body = self.parse_comma()?;
            self.expect(Tok::Semi)?;
            let rest = self.parse_comma()?;
            return Ok(Expr::Def {
                name,
                params,
                body: Box::new(body),
                rest: Box::new(rest),
            });
        }
        let mut segments: Vec<Expr> = vec![self.parse_alt()?];
        loop {
            if self.peek() == &Tok::As {
                self.advance();
                let name = match self.peek().clone() {
                    Tok::Dollar(n) => { self.advance(); n }
                    _ => return Err("expected variable name after `as`".into()),
                };
                // The `as` source is the immediately preceding segment, not the
                // whole pipe chain (jq: `a | b as $x | c` == `a | (b as $x | c)`).
                let src = segments.pop().unwrap_or(Expr::Identity);
                let body = if self.peek() == &Tok::Pipe {
                    self.advance();
                    Some(Box::new(self.parse_pipe()?))
                } else {
                    None
                };
                let as_expr = Expr::As(Box::new(src), name, body);
                let mut e = segments.into_iter()
                    .reduce(|a, b| Expr::Pipe(Box::new(a), Box::new(b)))
                    .unwrap_or(Expr::Identity);
                e = Expr::Pipe(Box::new(e), Box::new(as_expr));
                return Ok(e);
            }
            if self.peek() == &Tok::Pipe {
                self.advance();
                segments.push(self.parse_alt()?);
                continue;
            }
            break;
        }
        Ok(segments.into_iter()
            .reduce(|a, b| Expr::Pipe(Box::new(a), Box::new(b)))
            .unwrap_or(Expr::Identity))
    }
    fn parse_alt(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_or()?;
        while self.peek() == &Tok::Alt {
            self.advance(); e = Expr::Binop(BinOp::Alt, Box::new(e), Box::new(self.parse_or()?));
        }
        Ok(e)
    }
    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_and()?;
        while self.peek() == &Tok::Or {
            self.advance(); e = Expr::Binop(BinOp::Or, Box::new(e), Box::new(self.parse_and()?));
        }
        Ok(e)
    }
    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_comparison()?;
        while self.peek() == &Tok::And {
            self.advance(); e = Expr::Binop(BinOp::And, Box::new(e), Box::new(self.parse_comparison()?));
        }
        Ok(e)
    }
    fn parse_comparison(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Tok::EqEq=>Some(BinOp::Eq),Tok::NotEq=>Some(BinOp::Ne),
                Tok::Lt=>Some(BinOp::Lt),Tok::Le=>Some(BinOp::Le),
                Tok::Gt=>Some(BinOp::Gt),Tok::Ge=>Some(BinOp::Ge),_=>None};
            match op { Some(op)=>{self.advance(); let rhs=self.parse_add()?;
                e=Expr::Binop(op,Box::new(e),Box::new(rhs));} None=>break}
        }
        Ok(e)
    }
    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_mul()?;
        loop {
            let op = match self.peek() { Tok::Plus=>Some(BinOp::Add),
                Tok::Minus=>Some(BinOp::Sub),_=>None};
            match op { Some(op)=>{self.advance(); let rhs=self.parse_mul()?;
                e=Expr::Binop(op,Box::new(e),Box::new(rhs));} None=>break}
        }
        Ok(e)
    }
    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star=>Some(BinOp::Mul),Tok::Slash=>Some(BinOp::Div),
                Tok::Percent=>Some(BinOp::Mod),_=>None};
            match op { Some(op)=>{self.advance(); let rhs=self.parse_unary()?;
                e=Expr::Binop(op,Box::new(e),Box::new(rhs));} None=>break}
        }
        Ok(e)
    }
    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Tok::Minus => { self.advance();
                Ok(Expr::Unop(UnOp::Neg, Box::new(self.parse_unary()?))) }
            _ => self.parse_postfix(),
        }
    }
    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_primary()?;
        loop {
            match self.peek() {
                Tok::Dot => {
                    self.advance();
                    if let Tok::Ident(name) = self.peek().clone() {
                        self.advance(); e=append_step(e, Step::Field(name));
                    } else if self.peek()==&Tok::LBracket {
                        self.advance(); e=self.parse_bracket_access(e)?;
                    } else { return Err("expected field/index after `.`".into()); }
                }
                Tok::DDot => {
                    self.advance();
                    if let Tok::Ident(name) = self.peek().clone() {
                        self.advance(); e=append_step(e, Step::Field(name));
                    } else if self.peek()==&Tok::LBracket {
                        self.advance(); e=self.parse_bracket_access(Expr::RecursiveDescent)?;
                    } else { return Err("expected field/index after `..`".into()); }
                }
                Tok::LBracket => {
                    self.advance();
                    e = self.parse_bracket_access(e)?;
                }
                Tok::Question => {
                    self.advance();
                    e = Expr::Try(Box::new(e));
                }
                _ => break,
            }
        }
        Ok(e)
    }
    /// Parse the content of a `[...]` access, which may be:
    /// `[]` (iterate), `[k]`, `[k1, k2]`, `[a:b]`, `[:b]`, `[a:]`, where the
    /// keys and slice bounds are arbitrary filter expressions.
    fn parse_bracket_access(&mut self, base: Expr) -> Result<Expr, String> {
        if self.peek()==&Tok::RBracket { self.advance();
            return Ok(append_step(base, Step::Iterate)); }
        // Slice with omitted start: [:end]
        if self.peek()==&Tok::Colon {
            self.advance();
            if self.peek()==&Tok::RBracket {
                return Err("syntax error".to_string());
            }
            let end = self.parse_pipe()?;
            if self.peek()==&Tok::RBracket { self.advance(); } else { return Err("expected `]`".to_string()); }
            return Ok(self.make_slice_access(base, None, Some(end)));
        }
        let first = self.parse_pipe()?;
        if self.peek()==&Tok::Colon {
            self.advance();
            let end = if self.peek()==&Tok::RBracket { None } else { Some(self.parse_pipe()?) };
            if self.peek()==&Tok::RBracket { self.advance(); } else { return Err("expected `]`".to_string()); }
            return Ok(self.make_slice_access(base, Some(first), end));
        }
        let mut exprs = vec![first];
        while self.peek()==&Tok::Comma {
            self.advance();
            exprs.push(self.parse_pipe()?);
        }
        if self.peek()!=&Tok::RBracket { return Err("expected `]`".to_string()); }
        self.advance();
        self.make_index_access(base, exprs)
    }

    /// Build `base[k]` (or `base[k1, k2]`): literal keys stay as `Step`s so
    /// `path()`/`del()` keep working; dynamic keys become `Expr::Index`.
    fn make_index_access(&self, base: Expr, exprs: Vec<Expr>) -> Result<Expr, String> {
        let literal: Option<Vec<JsonValue>> = exprs.iter().map(literal_expr_value).collect();
        if let Some(values) = literal {
            return Ok(if values.len() == 1 {
                append_step(base, Step::Index(values.into_iter().next().unwrap()))
            } else {
                append_step(base, Step::Indices(values))
            });
        }
        let mut combined: Option<Expr> = None;
        for key in exprs {
            let access = Expr::Index(Box::new(base.clone()), Box::new(key));
            combined = Some(match combined {
                None => access,
                Some(prev) => Expr::Comma(Box::new(prev), Box::new(access)),
            });
        }
        Ok(combined.unwrap_or(Expr::Identity))
    }

    /// Build `base[a:b]`: literal bounds stay as `Step::Slice`; dynamic bounds
    /// become `Expr::Slice`.
    fn make_slice_access(
        &self,
        base: Expr,
        start: Option<Expr>,
        end: Option<Expr>,
    ) -> Expr {
        let lit_start = match &start {
            None => Some(None),
            Some(e) => literal_expr_value(e).map(Some),
        };
        let lit_end = match &end {
            None => Some(None),
            Some(e) => literal_expr_value(e).map(Some),
        };
        if let (Some(s), Some(t)) = (lit_start, lit_end) {
            return append_step(base, Step::Slice(s, t));
        }
        Expr::Slice(
            Box::new(base),
            start.map(Box::new),
            end.map(Box::new),
        )
    }
    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.peek().clone() {
            Tok::Dot => {
                                self.advance();
                                match self.peek().clone() {
                                    Tok::Ident(name) => {
                                        self.advance();
                                        Ok(Expr::Path(vec![Step::Field(name)]))
                                    }
                                    Tok::LBracket => {
                                        self.advance();
                                        self.parse_bracket_access(Expr::Identity)
                                    }
                                    _ => Ok(Expr::Identity),
                                }
                            }
            Tok::DDot => {
                self.advance();
                match self.peek().clone() {
                    Tok::Ident(name) => {
                        self.advance();
                        Ok(Expr::Path(vec![Step::RecursiveDescent, Step::Field(name)]))
                    }
                    Tok::LBracket => {
                        self.advance();
                        self.parse_bracket_access(Expr::RecursiveDescent)
                    }
                    _ => Ok(Expr::Path(vec![Step::RecursiveDescent])),
                }
            }
            Tok::Dollar(name) => { self.advance(); Ok(Expr::Var(name)) }
            Tok::Num(s) => { self.advance();
                Ok(Expr::Literal(literal_from_num(&s)?)) }
            Tok::Str(s) => { self.advance();
                Ok(Expr::Literal(JsonValue::String(s))) }
            Tok::Interp(parts) => {
                self.advance();
                let mut out = Vec::with_capacity(parts.len());
                for part in parts {
                    match part {
                        StrPart::Lit(s) => out.push(InterpPart::Lit(s)),
                        StrPart::Expr(src) => {
                            let e = parse_filter(&src)?;
                            out.push(InterpPart::Expr(e));
                        }
                    }
                }
                Ok(Expr::Interp(out))
            }
            Tok::LParen => { self.advance(); let e=self.parse_comma()?;
                self.expect(Tok::RParen)?; Ok(e) }
            Tok::LBracket => { self.advance(); let mut items=Vec::new();
                if self.peek()==&Tok::RBracket { self.advance();
                    return Ok(Expr::Array(items)); }
                loop { items.push(self.parse_pipe()?);
                    match self.peek() { Tok::Comma=>{self.advance();}
                        Tok::RBracket=>{self.advance(); break;}
                        _=>return Err("expected `,` or `]`".into()), }
                    }
                Ok(Expr::Array(items)) }
            Tok::LBrace => self.parse_object(),
            Tok::If => self.parse_if(),
            Tok::Ident(name) => {
                self.advance();
                if name == "reduce" {
                    // reduce SRC as $var (INIT; UPDATE)
                    let src = self.parse_alt()?;
                    if self.peek() != &Tok::As {
                        return Err("expected `as` in reduce".into());
                    }
                    self.advance();
                    let var = match self.peek().clone() {
                        Tok::Dollar(v) => { self.advance(); v }
                        _ => return Err("expected variable after `as` in reduce".into()),
                    };
                    self.expect(Tok::LParen)?;
                    let init = self.parse_pipe()?;
                    self.expect(Tok::Semi)?;
                    let update = self.parse_pipe()?;
                    self.expect(Tok::RParen)?;
                    return Ok(Expr::Reduce(Box::new(src), var, Box::new(init), Box::new(update)));
                }
                if name == "try" {
                    let body = self.parse_postfix()?;
                    let handler = if self.at_ident("catch") {
                        self.advance();
                        Some(Box::new(self.parse_postfix()?))
                    } else {
                        None
                    };
                    return Ok(Expr::TryCatch(Box::new(body), handler));
                }
                let mut args=Vec::new();
                if self.peek()==&Tok::LParen {
                    self.advance();
                    if self.peek()!=&Tok::RParen {
                        loop { args.push(self.parse_comma()?);
                            match self.peek() { Tok::Comma|Tok::Semi=>{self.advance();}
                                Tok::RParen=>{self.advance();break;}
                                _=>return Err("expected `,`,`;` or `)`".into()), }
                            }
                        } else { self.advance(); }
                    }
                    Ok(Expr::Call(name, args))
            }
            Tok::Not => {
                self.advance();
                let mut args = Vec::new();
                if self.peek() == &Tok::LParen {
                    self.advance();
                    if self.peek() != &Tok::RParen {
                        loop { args.push(self.parse_comma()?);
                            match self.peek() { Tok::Comma|Tok::Semi=>{self.advance();}
                                Tok::RParen=>{self.advance();break;}
                                _=>return Err("expected `,`,`;` or `)`".into()), }
                            }
                        } else { self.advance(); }
                    }
                    Ok(Expr::Call("not".to_string(), args))
            }
            _ => Err("unexpected token".to_string()),
        }
    }
    fn parse_object(&mut self) -> Result<Expr, String> {
        self.advance(); let mut fields=Vec::new();
        if self.peek()==&Tok::RBrace { self.advance();
            return Ok(Expr::Object(fields)); }
        loop { let key=match self.advance() {
            Tok::Ident(k)=>k, Tok::Str(k)=>k, _=>return Err("expected object key".into()),
        }; match self.peek() {
            Tok::Colon=>{ self.advance(); let val=self.parse_pipe()?;
                fields.push((key,val)); }
            _=>{ fields.push((key.clone(), Expr::Path(vec![Step::Field(key)]))); }
        }
            match self.peek() { Tok::Comma=>{self.advance();}
                Tok::RBrace=>{self.advance();break;}
                _=>return Err("expected `,` or `}`".to_string()), }
        }
        Ok(Expr::Object(fields))
    }
    fn parse_if(&mut self) -> Result<Expr, String> {
        self.advance(); let cond=self.parse_comma()?;
        self.expect(Tok::Then)?;
        let then_e=self.parse_comma()?;
        let else_e=self.parse_if_tail()?;
        Ok(Expr::If(Box::new(cond),Box::new(then_e),Box::new(else_e)))
    }
    fn parse_if_tail(&mut self) -> Result<Expr, String> {
        match self.peek().clone() {
            Tok::Elif => { self.advance(); let cond=self.parse_comma()?;
                self.expect(Tok::Then)?; let then_e=self.parse_comma()?;
                let else_e=self.parse_if_tail()?;
                Ok(Expr::If(Box::new(cond),Box::new(then_e),Box::new(else_e))) }
            Tok::Else => { self.advance(); let e=self.parse_comma()?;
                self.expect(Tok::End)?; Ok(e) }
            Tok::End => { self.advance(); Ok(Expr::Literal(JsonValue::Null)) }
            _ => Err("expected `elif`, `else`, or `end`".to_string()),
        }
    }
}

/// If `e` is a literal (including negative numbers like `-1`), return its value.
fn literal_expr_value(e: &Expr) -> Option<JsonValue> {
    match e {
        Expr::Literal(v) => Some(v.clone()),
        Expr::Unop(UnOp::Neg, inner) => match literal_expr_value(inner) {
            Some(JsonValue::Number(n)) => {
                let neg = match n.strip_prefix('-') {
                    Some(rest) => rest.to_string(),
                    None => format!("-{n}"),
                };
                Some(JsonValue::Number(neg))
            }
            _ => None,
        },
        _ => None,
    }
}

fn append_step(e: Expr, step: Step) -> Expr {
    match e { Expr::Identity=>Expr::Path(vec![step]),
        Expr::Path(mut steps)=>{steps.push(step);Expr::Path(steps)}
        other=>Expr::Pipe(Box::new(other),Box::new(Expr::Path(vec![step]))), }
}

fn literal_from_num(s:&str)->Result<JsonValue,String> {
    match s { "true"=>Ok(JsonValue::Bool(true)),"false"=>Ok(JsonValue::Bool(false)),
        "null"=>Ok(JsonValue::Null),_=>Ok(JsonValue::Number(s.to_string())), }
}
