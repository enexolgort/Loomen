//! A small Python-flavoured language used for parameter expressions and scripts.
//! The host (engine) supplies operators and parameters through the `Host` trait.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone)]
pub enum V {
    None, Bool(bool), Int(i64), Num(f64), Str(Rc<str>),
    List(Rc<RefCell<Vec<V>>>), Tuple(Rc<Vec<V>>), Dict(Rc<RefCell<Vec<(V, V)>>>),
    /// A host object: kind tag, numeric handle, and a sub-name ("par", channel name...).
    Obj(&'static str, u32, Rc<str>),
    Func(Rc<Func>), Native(Rc<str>), Bound(Box<V>, Rc<str>), Range(i64, i64, i64),
}
pub struct Func { name: String, params: Vec<(String, Option<V>)>, body: Rc<Vec<Stmt>>, expr: Option<Ex>, env: Vec<Env> }
type Env = Rc<RefCell<HashMap<String, V>>>;
type R<T> = Result<T, String>;

pub trait Host {
    fn global(&mut self, name: &str) -> Option<V>;
    fn call(&mut self, name: &str, args: &[V], kw: &[(String, V)]) -> Option<R<V>>;
    fn attr(&mut self, obj: &V, name: &str) -> R<V>;
    fn set_attr(&mut self, obj: &V, name: &str, v: V) -> R<()>;
    fn index(&mut self, obj: &V, i: &V) -> R<V>;
    fn set_index(&mut self, obj: &V, i: &V, v: V) -> R<()>;
    fn method(&mut self, obj: &V, name: &str, args: &[V], kw: &[(String, V)]) -> R<V>;
    fn number(&mut self, obj: &V) -> Option<f64>;
    fn string(&mut self, obj: &V) -> String;
    fn iter(&mut self, obj: &V) -> R<Vec<V>>;
    fn print(&mut self, s: &str);
}

pub fn s(x: impl AsRef<str>) -> V { V::Str(x.as_ref().into()) }
pub fn list(v: Vec<V>) -> V { V::List(Rc::new(RefCell::new(v))) }

// ---------- lexer ----------
#[derive(Clone, Debug, PartialEq)]
enum T { Num(f64), Int(i64), Str(String), FStr(String), Id(String), Op(&'static str), Nl, In, De, Eof }

const OPS: &[&str] = &["**=", "//=", "<<", ">>", "**", "//", "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "->", "+", "-", "*", "/", "%", "<", ">", "=", "(", ")", "[", "]", "{", "}", ",", ":", ".", ";", "&", "|", "^", "~", "@"];

fn lex(src: &str) -> R<Vec<(T, usize)>> {
    let c: Vec<char> = src.chars().collect();
    let (mut i, mut line, mut depth) = (0, 1, 0i32);
    let mut out: Vec<(T, usize)> = vec![];
    let mut ind = vec![0usize];
    let mut bol = true;
    while i < c.len() {
        if bol && depth == 0 {
            let mut w = 0;
            while i < c.len() && (c[i] == ' ' || c[i] == '\t') { w += if c[i] == '\t' { 8 - w % 8 } else { 1 }; i += 1; }
            if i >= c.len() { break; }
            if c[i] == '\n' || c[i] == '#' || c[i] == '\r' { while i < c.len() && c[i] != '\n' { i += 1; } i += 1; line += 1; continue; }
            if w > *ind.last().unwrap() { ind.push(w); out.push((T::In, line)); }
            while w < *ind.last().unwrap() { ind.pop(); out.push((T::De, line)); }
            if w != *ind.last().unwrap() { return Err(format!("line {line}: inconsistent indentation")); }
            bol = false;
        }
        let ch = c[i];
        if ch == '\n' { if depth == 0 { out.push((T::Nl, line)); bol = true; } i += 1; line += 1; continue; }
        if ch.is_whitespace() { i += 1; continue; }
        if ch == '#' { while i < c.len() && c[i] != '\n' { i += 1; } continue; }
        if ch == '\\' && c.get(i + 1) == Some(&'\n') { i += 2; line += 1; continue; }
        if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            if ch == '0' && matches!(c.get(i + 1), Some('x' | 'X' | 'b' | 'B')) {
                let base = if matches!(c[i + 1], 'x' | 'X') { 16 } else { 2 }; i += 2; while i < c.len() && c[i].is_ascii_hexdigit() { i += 1; }
                let t: String = c[st + 2..i].iter().collect();
                out.push((T::Int(i64::from_str_radix(&t, base).map_err(|_| format!("line {line}: bad number"))?), line)); continue;
            }
            let mut fl = false;
            while i < c.len() {
                match c[i] {
                    '0'..='9' | '_' => i += 1,
                    '.' => { fl = true; i += 1 }
                    'e' | 'E' if c.get(i + 1).is_some_and(|d| d.is_ascii_digit() || ((*d == '-' || *d == '+') && c.get(i + 2).is_some_and(|d| d.is_ascii_digit()))) => { fl = true; i += 2 }
                    _ => break,
                }
            }
            let t: String = c[st..i].iter().filter(|x| **x != '_').collect();
            let bad = || format!("line {line}: bad number '{t}'");
            out.push((if fl { T::Num(t.parse().map_err(|_| bad())?) } else { T::Int(t.parse().map_err(|_| bad())?) }, line)); continue;
        }
        if ch.is_alphabetic() || ch == '_' || ch == '"' || ch == '\'' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') { i += 1; }
            let id: String = c[st..i].iter().collect();
            let quote = c.get(i).copied().filter(|q| *q == '"' || *q == '\'');
            let (raw, f) = match id.to_lowercase().as_str() { "" => (false, false), "r" => (true, false), "f" => (false, true), "rf" | "fr" => (true, true), "b" | "u" => (false, false), _ => { out.push((T::Id(id), line)); continue; } };
            let Some(q) = quote else { out.push((T::Id(id), line)); continue };
            let triple = c.get(i + 1) == Some(&q) && c.get(i + 2) == Some(&q);
            i += if triple { 3 } else { 1 };
            let mut sbuf = String::new();
            loop {
                let Some(&k) = c.get(i) else { return Err(format!("line {line}: unterminated string")) };
                if k == q && (!triple || (c.get(i + 1) == Some(&q) && c.get(i + 2) == Some(&q))) { i += if triple { 3 } else { 1 }; break; }
                if k == '\n' { if !triple { return Err(format!("line {line}: unterminated string")); } line += 1; }
                if k == '\\' && !raw && i + 1 < c.len() {
                    i += 1;
                    let e = match c[i] { 'n' => '\n', 't' => '\t', 'r' => '\r', '0' => '\0', '\n' => { i += 1; continue } o @ ('\\' | '\'' | '"') => o, o => { sbuf.push('\\'); o } }; sbuf.push(e);
                } else { sbuf.push(k); }
                i += 1;
            }
            out.push((if f { T::FStr(sbuf) } else { T::Str(sbuf) }, line)); continue;
        }
        let Some(op) = OPS.iter().find(|o| o.chars().enumerate().all(|(k, x)| c.get(i + k) == Some(&x))) else { return Err(format!("line {line}: unexpected '{ch}'")) };
        match *op { "(" | "[" | "{" => depth += 1, ")" | "]" | "}" => depth -= 1, _ => {} }
        out.push((T::Op(op), line));
        i += op.len();
    }
    if !matches!(out.last(), None | Some((T::Nl | T::De, _))) { out.push((T::Nl, line)); }
    for _ in 1..ind.len() { out.push((T::De, line)); }
    out.push((T::Eof, line));
    Ok(out)
}

// ---------- syntax tree ----------
#[derive(Clone)]
pub enum Ex {
    Lit(V), Name(String), List(Vec<Ex>), Tuple(Vec<Ex>), Dict(Vec<(Ex, Ex)>),
    Un(&'static str, Box<Ex>), Bin(&'static str, Box<Ex>, Box<Ex>), Cmp(Box<Ex>, Vec<(&'static str, Ex)>),
    And(Box<Ex>, Box<Ex>), Or(Box<Ex>, Box<Ex>), If(Box<Ex>, Box<Ex>, Box<Ex>),
    Call(Box<Ex>, Vec<Ex>, Vec<(String, Ex)>), Attr(Box<Ex>, String), Index(Box<Ex>, Box<Ex>), Slice(Box<Ex>, [Option<Box<Ex>>; 3]),
    Lambda(Vec<(String, Option<Ex>)>, Box<Ex>), Comp(Box<Ex>, Ex2, Vec<CompFor>), Star(Box<Ex>), F(Vec<(String, Option<(Ex, String)>)>),
}
type Ex2 = Option<Box<Ex>>;
#[derive(Clone)]
pub struct CompFor { target: Ex, iter: Ex, conds: Vec<Ex> }
pub struct Stmt { line: usize, k: St }
enum St {
    Expr(Ex), Assign(Vec<Ex>, Ex), Aug(&'static str, Ex, Ex), If(Vec<(Ex, Vec<Stmt>)>, Vec<Stmt>), While(Ex, Vec<Stmt>),
    For(Ex, Ex, Vec<Stmt>), Def(String, Vec<(String, Option<Ex>)>, Rc<Vec<Stmt>>), Return(Option<Ex>), Break, Continue, Pass,
    Global(Vec<String>), Nonlocal(Vec<String>), Try(Box<TryParts>), Raise(Ex), Del(Ex), Assert(Ex, Option<Ex>),
    /// Module, its name here, and the names taken from it (name there, name here).
    Import(Vec<(String, String)>), From(String, Vec<(String, String)>),
}

/// Body, name of the error, handler, else and finally.
struct TryParts { body: Vec<Stmt>, name: Option<String>, handler: Option<Vec<Stmt>>, other: Vec<Stmt>, last: Vec<Stmt> }
const MODULES: &[&str] = &["math", "random", "json", "time"];

struct P { t: Vec<(T, usize)>, i: usize, depth: usize }
impl P {
    fn pk(&self) -> &T { &self.t[self.i].0 }
    fn line(&self) -> usize { self.t[self.i].1 }
    fn nx(&mut self) -> T { let t = self.t[self.i].0.clone(); if self.i + 1 < self.t.len() { self.i += 1; } t }
    fn is(&self, o: &str) -> bool { matches!(self.pk(), T::Op(x) if *x == o) }
    fn eat(&mut self, o: &str) -> bool { let y = self.is(o); if y { self.nx(); } y }
    fn kw(&mut self, k: &str) -> bool { let y = self.isk(k); if y { self.nx(); } y }
    fn isk(&self, k: &str) -> bool { matches!(self.pk(), T::Id(x) if x == k) }
    fn err<X>(&self, m: &str) -> R<X> {
        let t = match self.pk() { T::Nl | T::Eof => "end of line".into(), T::Id(x) => format!("'{x}'"), T::Op(x) => format!("'{x}'"), T::Str(x) => format!("'{x}'"), T::Num(n) => n.to_string(), T::Int(n) => n.to_string(), _ => "indentation".into() };
        Err(format!("line {}: {m}, found {t}", self.line()))
    }
    fn need(&mut self, o: &str) -> R<()> { if self.eat(o) { Ok(()) } else { self.err(&format!("expected '{o}'")) } }
    fn id(&mut self) -> R<String> { if let T::Id(x) = self.pk().clone() { self.nx(); Ok(x) } else { self.err("expected a name") } }

    fn block(&mut self) -> R<Vec<Stmt>> {
        self.need(":")?;
        if *self.pk() != T::Nl { let mut v = vec![]; self.simple(&mut v)?; return Ok(v); }
        self.nx();
        if *self.pk() != T::In { return self.err("expected an indented block"); }
        self.nx();
        let mut v = vec![];
        while *self.pk() != T::De && *self.pk() != T::Eof { self.stmt(&mut v)?; }
        self.nx();
        Ok(v)
    }
    fn params(&mut self, end: &str) -> R<Vec<(String, Option<Ex>)>> {
        let mut v = vec![];
        while !self.eat(end) {
            // Names of catch-all parameters keep their stars.
            let star = if self.eat("**") { "**" } else if self.eat("*") { "*" } else { "" };
            let n = format!("{star}{}", self.id()?); if v.iter().any(|(m, _): &(String, _)| m.starts_with("**")) { return self.err("nothing can follow **"); }
            if end == ")" && self.eat(":") { self.expr()?; }
            let d = if self.eat("=") { Some(self.expr()?) } else { None };
            v.push((n, d));
            if !self.eat(",") { self.need(end)?; break; }
        }
        Ok(v)
    }
    fn stmt(&mut self, out: &mut Vec<Stmt>) -> R<()> {
        let line = self.line();
        let k = if self.kw("if") {
            let mut arms = vec![(self.expr()?, self.block()?)];
            let mut els = vec![];
            loop { if self.kw("elif") { arms.push((self.expr()?, self.block()?)); } else { if self.kw("else") { els = self.block()?; } break; } }
            St::If(arms, els)
        } else if self.kw("while") { St::While(self.expr()?, self.block()?) }
        else if self.kw("for") {
            let t = self.targets()?;
            if !self.kw("in") { return self.err("expected 'in'"); }
            St::For(t, self.exprs()?, self.block()?)
        } else if self.kw("def") {
            let n = self.id()?; self.need("(")?; let p = self.params(")")?;
            if self.eat("->") { self.expr()?; }
            St::Def(n, p, Rc::new(self.block()?))
        } else if self.kw("try") {
            let b = self.block()?;
            let (mut name, mut handler, mut other, mut last) = (None, None, vec![], vec![]);
            if self.kw("except") {
                if !self.is(":") { self.expr()?; if self.kw("as") { name = Some(self.id()?); } }
                handler = Some(self.block()?); if self.isk("except") { return self.err("only one 'except' is possible: it catches every error"); }
                if self.kw("else") { other = self.block()?; }
            }
            if self.kw("finally") { last = self.block()?; } else if handler.is_none() { return self.err("expected 'except' or 'finally'"); }
            St::Try(Box::new(TryParts { body: b, name, handler, other, last }))
        } else { return self.simple(out); };
        out.push(Stmt { line, k });
        Ok(())
    }
    fn simple(&mut self, out: &mut Vec<Stmt>) -> R<()> {
        loop {
            let line = self.line();
            let k = if self.kw("pass") { St::Pass } else if self.kw("break") { St::Break } else if self.kw("continue") { St::Continue }
            else if self.kw("return") { St::Return(if matches!(self.pk(), T::Nl | T::Eof) || self.is(";") { None } else { Some(self.exprs()?) }) }
            else if self.isk("global") || self.isk("nonlocal") { let g = self.isk("global"); self.nx(); let mut v = vec![self.id()?]; while self.eat(",") { v.push(self.id()?); } if g { St::Global(v) } else { St::Nonlocal(v) } }
            else if self.isk("assert") && !matches!(&self.t[self.i + 1].0, T::Op("=" | "." | "+=" | "-=")) { self.nx(); let e = self.expr()?; St::Assert(e, if self.eat(",") { Some(self.expr()?) } else { None }) }
            else if self.kw("raise") { St::Raise(self.expr()?) } else if self.kw("del") { St::Del(self.expr()?) }
            else if self.kw("import") {
                let mut v = vec![]; loop { let m = self.module()?; let n = if self.kw("as") { self.id()? } else { m.clone() }; v.push((m, n)); if !self.eat(",") { break; } } St::Import(v)
            } else if self.isk("from") {
                self.nx(); let m = self.module()?; if !self.kw("import") { return self.err("expected 'import'"); } let par = self.eat("("); let mut v = vec![];
                loop { if self.is("*") { return self.err("name what to import"); } let a = self.id()?; let n = if self.kw("as") { self.id()? } else { a.clone() }; v.push((a, n)); if !self.eat(",") || par && self.is(")") { break; } }
                if par { self.need(")")?; } St::From(m, v)
            }
            else {
                let e = self.exprs()?;
                if let T::Op(o) = *self.pk() && o.ends_with('=') && o.len() > 1 && !matches!(o, "==" | "!=" | "<=" | ">=") {
                    self.nx();
                    let base = OPS.iter().find(|x| **x == &o[..o.len() - 1]).unwrap();
                    St::Aug(base, e, self.exprs()?)
                } else if self.is("=") {
                    let mut ts = vec![e];
                    while self.eat("=") { ts.push(self.exprs()?); }
                    let v = ts.pop().unwrap();
                    for t in &ts { check_target(t).map_err(|m| format!("line {line}: {m}"))?; }
                    St::Assign(ts, v)
                } else { St::Expr(e) }
            };
            out.push(Stmt { line, k });
            if self.eat(";") { if *self.pk() == T::Nl { self.nx(); return Ok(()); } continue; }
            if *self.pk() == T::Eof { return Ok(()); }
            if *self.pk() != T::Nl { return self.err("expected end of line"); }
            self.nx();
            return Ok(());
        }
    }
    fn module(&mut self) -> R<String> { let line = self.line(); let m = self.id()?; if MODULES.contains(&m.as_str()) { Ok(m) } else { Err(format!("line {line}: module '{m}' is not available, only {}", MODULES.join(", "))) } }
    fn targets(&mut self) -> R<Ex> {
        let mut v = vec![self.postfix()?];
        let mut tup = false;
        while self.eat(",") { tup = true; if self.isk("in") { break; } v.push(self.postfix()?); }
        Ok(if tup { Ex::Tuple(v) } else { v.pop().unwrap() })
    }
    fn exprs(&mut self) -> R<Ex> {
        let e = self.expr()?;
        if !self.is(",") { return Ok(e); }
        let mut v = vec![e];
        while self.eat(",") { if matches!(self.pk(), T::Nl | T::Eof) || self.is("=") || self.is(")") { break; } v.push(self.expr()?); }
        Ok(Ex::Tuple(v))
    }
    fn expr(&mut self) -> R<Ex> {
        self.depth += 1;
        if self.depth > 60 { return Err("expression is nested too deeply".into()); }
        let r = self.expr_();
        self.depth -= 1;
        r
    }
    fn expr_(&mut self) -> R<Ex> {
        if self.eat("*") { return Ok(Ex::Star(Box::new(self.or()?))); }
        if self.kw("lambda") { let p = self.params(":")?; return Ok(Ex::Lambda(p, Box::new(self.expr()?))); }
        let e = self.or()?;
        if self.kw("if") { let c = self.or()?; if !self.kw("else") { return self.err("expected 'else'"); } let b = self.expr()?; return Ok(Ex::If(Box::new(c), Box::new(e), Box::new(b))); }
        Ok(e)
    }
    fn or(&mut self) -> R<Ex> { let mut a = self.and()?; while self.kw("or") { a = Ex::Or(Box::new(a), Box::new(self.and()?)); } Ok(a) }
    fn and(&mut self) -> R<Ex> { let mut a = self.not()?; while self.kw("and") { a = Ex::And(Box::new(a), Box::new(self.not()?)); } Ok(a) }
    fn not(&mut self) -> R<Ex> {
        let mut n = 0; while self.kw("not") { n += 1; }
        let mut e = self.cmp()?;
        for _ in 0..n { e = Ex::Un("not", Box::new(e)); }
        Ok(e)
    }
    fn cmp(&mut self) -> R<Ex> {
        let a = self.bin(0)?;
        let mut v = vec![];
        loop {
            let o = match self.pk().clone() {
                T::Op(o @ ("==" | "!=" | "<" | ">" | "<=" | ">=")) => { self.nx(); o }
                T::Id(k) if k == "in" => { self.nx(); "in" }
                T::Id(k) if k == "is" => { self.nx(); if self.kw("not") { "!=" } else { "==" } }
                T::Id(k) if k == "not" && matches!(&self.t[self.i + 1].0, T::Id(x) if x == "in") => { self.nx(); self.nx(); "not in" }
                _ => break,
            };
            v.push((o, self.bin(0)?));
        }
        Ok(if v.is_empty() { a } else { Ex::Cmp(Box::new(a), v) })
    }
    fn bin(&mut self, lv: usize) -> R<Ex> {
        const L: [&[&str]; 6] = [&["|"], &["^"], &["&"], &["<<", ">>"], &["+", "-"], &["*", "/", "//", "%"]];
        if lv == L.len() { return self.unary(); }
        let mut a = self.bin(lv + 1)?;
        while let T::Op(o) = *self.pk() { if !L[lv].contains(&o) { break; } self.nx(); a = Ex::Bin(o, Box::new(a), Box::new(self.bin(lv + 1)?)); }
        Ok(a)
    }
    fn unary(&mut self) -> R<Ex> {
        let mut ops = vec![];
        while let T::Op(o @ ("-" | "+" | "~")) = *self.pk() { self.nx(); ops.push(o); }
        let mut e = self.postfix()?;
        if self.eat("**") { e = Ex::Bin("**", Box::new(e), Box::new(self.unary()?)); }
        for o in ops.into_iter().rev() { e = Ex::Un(o, Box::new(e)); }
        Ok(e)
    }
    fn postfix(&mut self) -> R<Ex> {
        let mut e = self.atom()?;
        loop {
            if self.eat(".") { e = Ex::Attr(Box::new(e), self.id()?); }
            else if self.eat("(") {
                let (mut a, mut kw) = (vec![], vec![]);
                while !self.eat(")") {
                    if self.eat("**") { kw.push(("**".into(), self.expr()?)); }
                    else if let (T::Id(n), T::Op("=")) = (self.pk().clone(), &self.t[self.i + 1].0) { self.nx(); self.nx(); kw.push((n, self.expr()?)); }
                    else { let x = self.expr()?; a.push(if self.isk("for") { Ex::Comp(Box::new(x), None, self.comp()?) } else { x }); }
                    if !self.eat(",") { self.need(")")?; break; }
                }
                e = Ex::Call(Box::new(e), a, kw);
            } else if self.eat("[") {
                let mut p: [Option<Box<Ex>>; 3] = [None, None, None];
                let (mut n, mut sl) = (0, false);
                while !self.is("]") { if self.eat(":") { sl = true; n += 1; if n > 2 { return self.err("bad slice"); } } else { p[n] = Some(Box::new(self.exprs()?)); if !self.is(":") && !self.is("]") { return self.err("expected ']'"); } } }
                self.nx();
                e = if sl { Ex::Slice(Box::new(e), p) } else { match p[0].take() { Some(i) => Ex::Index(Box::new(e), i), None => return self.err("empty index") } };
            } else { return Ok(e); }
        }
    }
    fn comp(&mut self) -> R<Vec<CompFor>> {
        let mut v = vec![];
        while self.kw("for") {
            let target = self.targets()?;
            if !self.kw("in") { return self.err("expected 'in'"); }
            let iter = self.or()?;
            let mut conds = vec![];
            while self.kw("if") { conds.push(self.or()?); }
            v.push(CompFor { target, iter, conds });
        }
        Ok(v)
    }
    fn atom(&mut self) -> R<Ex> {
        Ok(match self.pk().clone() {
            T::Num(n) => { self.nx(); Ex::Lit(V::Num(n)) }
            T::Int(n) => { self.nx(); Ex::Lit(V::Int(n)) }
            T::Str(_) | T::FStr(_) => {
                let mut parts = vec![];
                loop { match self.pk().clone() { T::Str(x) => { self.nx(); parts.push((x, None)); } T::FStr(x) => { self.nx(); fparts(&x, &mut parts)?; } _ => break } }
                if parts.iter().all(|p| p.1.is_none()) { Ex::Lit(s(parts.into_iter().map(|p| p.0).collect::<String>())) } else { Ex::F(parts) }
            }
            T::Id(x) => {
                if matches!(x.as_str(), "in" | "if" | "else" | "for" | "and" | "or" | "is" | "def" | "class" | "return" | "while" | "elif" | "import" | "lambda" | "with" | "from" | "yield") { return self.err("expected a value"); }
                self.nx();
                match x.as_str() { "None" => Ex::Lit(V::None), "True" => Ex::Lit(V::Bool(true)), "False" => Ex::Lit(V::Bool(false)), _ => Ex::Name(x) }
            }
            T::Op("(") => {
                self.nx();
                if self.eat(")") { return Ok(Ex::Tuple(vec![])); }
                let e = self.exprs()?;
                let e = if self.isk("for") { Ex::Comp(Box::new(e), None, self.comp()?) } else { e };
                self.need(")")?; e
            }
            T::Op("[") => {
                self.nx();
                let mut v = vec![];
                while !self.eat("]") {
                    v.push(self.expr()?);
                    if v.len() == 1 && self.isk("for") { let c = self.comp()?; self.need("]")?; return Ok(Ex::Comp(Box::new(v.pop().unwrap()), None, c)); }
                    if !self.eat(",") { self.need("]")?; break; }
                }
                Ex::List(v)
            }
            T::Op("{") => {
                self.nx();
                let mut v = vec![];
                while !self.eat("}") {
                    let k = self.expr()?; self.need(":")?; let x = self.expr()?;
                    if v.is_empty() && self.isk("for") { let c = self.comp()?; self.need("}")?; return Ok(Ex::Comp(Box::new(x), Some(Box::new(k)), c)); }
                    v.push((k, x));
                    if !self.eat(",") { self.need("}")?; break; }
                }
                Ex::Dict(v)
            }
            _ => return self.err("expected a value"),
        })
    }
}
fn fparts(x: &str, out: &mut Vec<(String, Option<(Ex, String)>)>) -> R<()> {
    let c: Vec<char> = x.chars().collect();
    let (mut i, mut lit) = (0, String::new());
    while i < c.len() {
        if (c[i] == '{' || c[i] == '}') && c.get(i + 1) == Some(&c[i]) { lit.push(c[i]); i += 2; continue; }
        if c[i] == '{' {
            let (st, mut d, mut fmt) = (i + 1, 0, None);
            i += 1;
            while i < c.len() && !(c[i] == '}' && d == 0) { match c[i] { '(' | '[' | '{' => d += 1, ')' | ']' | '}' => d -= 1, ':' if d == 0 && fmt.is_none() => fmt = Some(i), _ => {} } i += 1; }
            if i >= c.len() { return Err("unterminated { in f-string".into()); }
            let e = parse_expr(&c[st..fmt.unwrap_or(i)].iter().collect::<String>())?;
            out.push((std::mem::take(&mut lit), Some((e, fmt.map_or(String::new(), |f| c[f + 1..i].iter().collect())))));
            i += 1; continue;
        }
        lit.push(c[i]); i += 1;
    }
    out.push((lit, None));
    Ok(())
}
fn check_target(e: &Ex) -> R<()> { match e { Ex::Name(_) | Ex::Attr(..) | Ex::Index(..) => Ok(()), Ex::Tuple(v) | Ex::List(v) => { if v.iter().filter(|x| matches!(x, Ex::Star(_))).count() > 1 { return Err("only one name can have a star".into()); } v.iter().try_for_each(|x| check_target(if let Ex::Star(x) = x { x } else { x })) } _ => Err("cannot assign to this expression".into()) } }

pub fn parse_expr(src: &str) -> R<Ex> {
    let mut p = P { t: lex(src.trim())?, i: 0, depth: 0 };
    let e = p.exprs()?;
    if *p.pk() == T::Nl { p.nx(); }
    if *p.pk() != T::Eof { return p.err("unexpected text"); }
    Ok(e)
}
pub fn parse(src: &str) -> R<Rc<Vec<Stmt>>> {
    let mut p = P { t: lex(src)?, i: 0, depth: 0 };
    let mut v = vec![];
    while *p.pk() != T::Eof { p.stmt(&mut v)?; }
    Ok(Rc::new(v))
}

// ---------- interpreter ----------
enum Flow { Next, Break, Continue, Return(V) }
pub struct Interp<'a> { pub host: &'a mut dyn Host, globals: Env, fuel: u64, depth: usize }
/// `outer` holds the variables of the functions around this one, nearest first.
struct Scope { local: Option<Env>, outer: Vec<Env>, globals: Vec<String>, nonlocals: Vec<String> }
impl Scope { fn top() -> Scope { Scope { local: None, outer: vec![], globals: vec![], nonlocals: vec![] } } fn chain(&self) -> Vec<Env> { self.local.iter().chain(&self.outer).cloned().collect() } }

pub struct Module { env: Env }
impl Module { pub fn has(&self, n: &str) -> bool { matches!(self.env.borrow().get(n), Some(V::Func(_))) } }

pub const NATIVES: &[&str] = &["print", "len", "range", "int", "float", "str", "bool", "abs", "min", "max", "sum", "round", "sorted", "reversed", "enumerate", "zip", "list", "tuple", "dict", "map", "filter", "any", "all", "ord", "chr", "isinstance", "type", "repr", "pow", "divmod", "getattr", "setattr", "hasattr", "callable", "Exception", "ValueError", "TypeError", "KeyError", "IndexError", "RuntimeError", "ZeroDivisionError"];

/// Maths helpers and host functions, so that a misspelt name is an error instead of a silent function value.
pub const CALLABLE: &[&str] = &["sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sqrt", "exp", "log", "log2", "log10", "floor", "ceil", "fmod", "hypot", "degrees", "radians", "fract", "sign", "clamp", "lerp", "mix", "smoothstep", "remap", "rand", "noise", "op", "ops", "parent", "key", "run"];

/// Instruction budget: a runaway loop raises an error instead of freezing the app.
const FUEL: u64 = 3_000_000;

pub fn eval(e: &Ex, host: &mut dyn Host) -> R<V> {
    let mut it = Interp { host, globals: Default::default(), fuel: FUEL, depth: 0 };
    it.ev(e, &mut Scope::top())
}
pub fn exec(p: &Rc<Vec<Stmt>>, host: &mut dyn Host) -> R<Module> {
    let env: Env = Default::default();
    let mut it = Interp { host, globals: env.clone(), fuel: FUEL, depth: 0 };
    it.run(p, &mut Scope::top())?;
    Ok(Module { env })
}
pub fn call(m: &Module, f: &str, args: &[V], host: &mut dyn Host) -> R<V> {
    let Some(f) = m.env.borrow().get(f).cloned() else { return Err(format!("no function '{f}'")) };
    let mut it = Interp { host, globals: m.env.clone(), fuel: FUEL, depth: 0 };
    it.call(&f, args.to_vec(), vec![])
}

/// Gives each parameter its value.
fn bind(f: &Func, args: Vec<V>, mut kw: Vec<(String, V)>, l: &mut HashMap<String, V>) -> R<()> {
    let plain_ = f.params.iter().filter(|p| !p.0.starts_with('*')).count(); let (many, named) = (f.params.iter().any(|p| p.0.starts_with('*') && !p.0.starts_with("**")), f.params.iter().any(|p| p.0.starts_with("**")));
    if args.len() > plain_ && !many { return Err(format!("{}() takes {plain_} arguments, got {}", f.name, args.len())); }
    let mut args = args.into_iter();
    for (n, d) in &f.params {
        if let Some(n) = n.strip_prefix("**") { l.insert(n.into(), V::Dict(Rc::new(RefCell::new(std::mem::take(&mut kw).into_iter().map(|(k, v)| (s(k), v)).collect())))); continue; }
        if let Some(n) = n.strip_prefix('*') { l.insert(n.into(), V::Tuple(Rc::new(args.by_ref().collect()))); continue; }
        let given = kw.iter().position(|k| k.0 == *n).map(|i| kw.remove(i).1);
        let v = match (args.next(), given) { (Some(_), Some(_)) => return Err(format!("{}() got '{n}' twice", f.name)), (a, b) => a.or(b).or_else(|| d.clone()).ok_or_else(|| format!("{}() is missing argument '{n}'", f.name))? }; l.insert(n.clone(), v);
    }
    match kw.first() { Some((k, _)) if !named => Err(format!("{}() has no argument '{k}'", f.name)), _ => Ok(()) }
}
fn module(n: &str) -> V { V::Obj(MODULES.iter().find(|m| **m == n).copied().unwrap_or("math"), 0, "".into()) }
fn from_json(j: &serde_json::Value) -> V {
    use serde_json::Value as J;
    match j { J::Null => V::None, J::Bool(b) => V::Bool(*b), J::Number(n) => n.as_i64().map_or_else(|| V::Num(n.as_f64().unwrap_or(0.0)), V::Int), J::String(x) => s(x), J::Array(a) => list(a.iter().map(from_json).collect()), J::Object(o) => V::Dict(Rc::new(RefCell::new(o.iter().map(|(k, v)| (s(k), from_json(v))).collect()))) }
}

impl Interp<'_> {
    fn to_json(&mut self, v: &V, deep: usize) -> R<serde_json::Value> {
        use serde_json::Value as J; if deep > 60 { return Err("this is nested too deeply for JSON".into()); }
        Ok(match v { V::None => J::Null, V::Bool(b) => J::Bool(*b), V::Int(i) => (*i).into(), V::Num(n) => serde_json::Number::from_f64(*n).map_or(J::Null, J::Number), V::Str(x) => J::String(x.to_string()),
            V::Dict(d) => { let d = d.borrow().clone(); let mut o = serde_json::Map::new(); for (k, v) in &d { o.insert(plain(k), self.to_json(v, deep + 1)?); } J::Object(o) }
            V::List(_) | V::Tuple(_) | V::Range(..) => { let mut o = vec![]; for x in self.iter(v)? { o.push(self.to_json(&x, deep + 1)?); } J::Array(o) }
            V::Obj(..) => match self.host.number(v) { Some(n) => self.to_json(&V::Num(n), deep + 1)?, None => J::String(self.st(v)) }, _ => return Err("this value cannot be written as JSON".into()) })
    }
    fn run(&mut self, b: &[Stmt], sc: &mut Scope) -> R<Flow> {
        for st in b {
            let r = self.step(st, sc).map_err(|e| if e.starts_with("line ") { e } else { format!("line {}: {e}", st.line) })?;
            if !matches!(r, Flow::Next) { return Ok(r); }
        }
        Ok(Flow::Next)
    }
    fn step(&mut self, st: &Stmt, sc: &mut Scope) -> R<Flow> {
        self.burn()?;
        match &st.k {
            St::Expr(e) => { self.ev(e, sc)?; }
            St::Assign(ts, e) => { let v = self.ev(e, sc)?; for t in ts { self.assign(t, v.clone(), sc)?; } }
            St::Aug(o, t, e) => { let a = self.ev(t, sc)?; let b = self.ev(e, sc)?;
                if let ("+", V::List(l), V::List(m)) = (*o, &a, &b) { let m = m.borrow().clone(); l.borrow_mut().extend(m); return Ok(Flow::Next); }
                let v = self.bin(o, &a, &b)?; self.assign(t, v, sc)?; }
            St::If(arms, els) => { for (c, b) in arms { let v = self.ev(c, sc)?; if self.truth(&v) { return self.run(b, sc); } } return self.run(els, sc); }
            St::While(c, b) => loop {
                self.burn()?;
                let v = self.ev(c, sc)?;
                if !self.truth(&v) { break; }
                match self.run(b, sc)? { Flow::Break => break, r @ Flow::Return(_) => return Ok(r), _ => {} }
            },
            St::For(t, e, b) => { let it = self.ev(e, sc)?; for v in self.iter(&it)? { self.burn()?; self.assign(t, v, sc)?; match self.run(b, sc)? { Flow::Break => break, r @ Flow::Return(_) => return Ok(r), _ => {} } } }
            St::Def(n, p, b) => { let mut ps = vec![]; for (n, d) in p { ps.push((n.clone(), match d { Some(d) => Some(self.ev(d, sc)?), None => None })); }
                self.put(n, V::Func(Rc::new(Func { name: n.clone(), params: ps, body: b.clone(), expr: None, env: sc.chain() })), sc); }
            St::Return(e) => return Ok(Flow::Return(match e { Some(e) => self.ev(e, sc)?, None => V::None })),
            St::Break => return Ok(Flow::Break), St::Continue => return Ok(Flow::Continue), St::Pass => {}
            St::Global(v) => sc.globals.extend(v.iter().cloned()),
            St::Nonlocal(v) => { for n in v { if !sc.outer.iter().any(|e| e.borrow().contains_key(n)) { return Err(format!("no '{n}' in the functions around this one")); } sc.nonlocals.push(n.clone()); } }
            St::Assert(e, m) => { let v = self.ev(e, sc)?; if !self.truth(&v) { return Err(match m { Some(m) => { let m = self.ev(m, sc)?; self.st(&m) } None => "assert failed".into() }); } }
            St::Import(v) => for (m, n) in v { if m != n || sc.local.is_some() { self.put(n, module(m), sc); } }
            St::From(m, v) => for (a, n) in v { let f = self.member(&module(m), a)?; self.put(n, f, sc); }
            St::Try(p) => {
                let mut r = self.run(&p.body, sc);
                match (&r, &p.handler) {
                    (Err(e), Some(h)) if self.fuel > 0 => { if let Some(n) = &p.name { let e = s(e); self.put(n, e, sc); } r = self.run(h, sc); }
                    (Ok(Flow::Next), _) => r = self.run(&p.other, sc), _ => {}
                }
                self.burn()?;
                { let l = self.run(&p.last, sc)?; if !matches!(l, Flow::Next) { return Ok(l); } }
                return r;
            }
            St::Raise(e) => { let v = self.ev(e, sc)?; return Err(self.st(&v)); }
            St::Del(Ex::Index(o, i)) => { let (o, i) = (self.ev(o, sc)?, self.ev(i, sc)?); match &o {
                V::Dict(d) => { let k = self.st(&i); let mut d = d.borrow_mut(); d.retain(|(a, _)| plain(a) != k); }
                V::List(l) => { let k = self.ix(&i, l.borrow().len())?; l.borrow_mut().remove(k); } _ => return Err("cannot delete from this".into()) } }
            St::Del(_) => return Err("del needs an item, like del d['key']".into()),
        }
        Ok(Flow::Next)
    }
    fn burn(&mut self) -> R<()> { if self.fuel == 0 { return Err("script ran too long and was stopped".into()); } self.fuel -= 1; Ok(()) }
    fn put(&mut self, n: &str, v: V, sc: &mut Scope) { if sc.nonlocals.iter().any(|x| x == n) && let Some(e) = sc.outer.iter().find(|e| e.borrow().contains_key(n)) { e.borrow_mut().insert(n.into(), v); return; } let e = match &sc.local { Some(l) if !sc.globals.iter().any(|g| g == n) => l, _ => &self.globals }; e.borrow_mut().insert(n.into(), v); }
    fn assign(&mut self, t: &Ex, v: V, sc: &mut Scope) -> R<()> {
        match t {
            Ex::Name(n) => self.put(n, v, sc),
            Ex::Tuple(ts) | Ex::List(ts) if ts.iter().any(|t| matches!(t, Ex::Star(_))) => {
                let mut vs = self.iter(&v)?; let at = ts.iter().position(|t| matches!(t, Ex::Star(_))).unwrap(); let after = ts.len() - at - 1; if vs.len() < at + after { return Err(format!("expected at least {} values, got {}", at + after, vs.len())); }
                let tail = vs.split_off(vs.len() - after); let mid = vs.split_off(at);
                for (t, v) in ts[..at].iter().zip(vs).chain(ts[at + 1..].iter().zip(tail)) { self.assign(t, v, sc)?; } if let Ex::Star(t) = &ts[at] { self.assign(t, list(mid), sc)?; }
            }
            Ex::Tuple(ts) | Ex::List(ts) => { let vs = self.iter(&v)?; if vs.len() != ts.len() { return Err(format!("expected {} values, got {}", ts.len(), vs.len())); } for (t, v) in ts.iter().zip(vs) { self.assign(t, v, sc)?; } }
            Ex::Attr(o, n) => { let o = self.ev(o, sc)?; self.host.set_attr(&o, n, v)?; }
            Ex::Index(o, i) => { let o = self.ev(o, sc)?; let i = self.ev(i, sc)?; match &o {
                V::List(l) => { let k = self.ix(&i, l.borrow().len())?; l.borrow_mut()[k] = v; }
                V::Dict(d) => { let mut d = d.borrow_mut(); let k = plain(&i); match d.iter_mut().find(|(a, _)| plain(a) == k) { Some(e) => e.1 = v, None => d.push((i.clone(), v)) } }
                V::Obj(..) => self.host.set_index(&o, &i, v)?, _ => return Err("this value does not support item assignment".into()) } }
            _ => return Err("cannot assign to this expression".into()),
        }
        Ok(())
    }
    fn ix(&mut self, i: &V, len: usize) -> R<usize> { let k = self.num(i)? as i64; let k = if k < 0 { k + len as i64 } else { k }; if k < 0 || k >= len as i64 { Err("index out of range".into()) } else { Ok(k as usize) } }
    pub fn num(&mut self, v: &V) -> R<f64> {
        Ok(match v { V::Num(n) => *n, V::Int(n) => *n as f64, V::Bool(b) => *b as u8 as f64,
            // Parameters are evaluated once here so that their own error is the one reported.
            V::Obj("par", ..) => match self.host.attr(v, "val")? { V::Str(x) => return x.trim().parse().map_err(|_| format!("expected a number, got the text '{x}'")), x => return self.num(&x) },
            V::Obj(..) => match self.host.number(v) { Some(n) => n, None => return Err(format!("'{}' is not a number", self.host.string(v))) },
            V::Str(x) => return Err(format!("expected a number, got the text '{x}'")), V::None => return Err("expected a number, got None".into()), _ => return Err("expected a number".into()) })
    }
    fn truth(&mut self, v: &V) -> bool { match v { V::None => false, V::Bool(b) => *b, V::Int(i) => *i != 0, V::Num(n) => *n != 0.0, V::Str(x) => !x.is_empty(), V::List(l) => !l.borrow().is_empty(), V::Tuple(t) => !t.is_empty(), V::Dict(d) => !d.borrow().is_empty(), V::Obj(..) => self.host.number(v).is_none_or(|n| n != 0.0), _ => true } }
    pub fn st(&mut self, v: &V) -> String {
        match v {
            V::Obj(..) => self.host.string(v),
            V::List(l) => { let l = l.borrow().clone(); format!("[{}]", l.iter().map(|x| self.repr(x)).collect::<Vec<_>>().join(", ")) }
            V::Tuple(l) => format!("({}{})", l.iter().map(|x| self.repr(x)).collect::<Vec<_>>().join(", "), if l.len() == 1 { "," } else { "" }),
            V::Dict(d) => { let d = d.borrow().clone(); format!("{{{}}}", d.iter().map(|(k, x)| format!("{}: {}", self.repr(k), self.repr(x))).collect::<Vec<_>>().join(", ")) }
            _ => plain(v),
        }
    }
    fn repr(&mut self, v: &V) -> String { if let V::Str(x) = v { format!("'{}'", x.replace('\\', "\\\\").replace('\'', "\\'").replace('\n', "\\n")) } else { self.st(v) } }
    fn iter(&mut self, v: &V) -> R<Vec<V>> {
        Ok(match v {
            V::List(l) => l.borrow().clone(), V::Tuple(t) => t.to_vec(), V::Str(x) => x.chars().map(|c| s(c.to_string())).collect(),
            V::Dict(d) => d.borrow().iter().map(|x| x.0.clone()).collect(),
            V::Range(a, b, st) => { let n = if *st > 0 { (b - a + st - 1) / st } else { (b - a + st + 1) / st }.max(0); if n > FUEL as i64 { return Err("range is too long".into()); } (0..n).map(|k| V::Int(a + k * st)).collect() }
            V::Obj(..) => self.host.iter(v)?, _ => return Err("this value cannot be looped over".into()),
        })
    }
    fn ev(&mut self, e: &Ex, sc: &mut Scope) -> R<V> {
        Ok(match e {
            Ex::Lit(v) => v.clone(),
            Ex::Name(n) => {
                if let Some(v) = sc.local.as_ref().and_then(|l| l.borrow().get(n).cloned()) { return Ok(v); }
                if let Some(v) = sc.outer.iter().find_map(|l| l.borrow().get(n).cloned()) { return Ok(v); }
                if let Some(v) = self.globals.borrow().get(n) { return Ok(v.clone()); }
                if let Some(v) = self.host.global(n) { return Ok(v); }
                match n.as_str() { x if MODULES.contains(&x) => module(x), "pi" => V::Num(std::f64::consts::PI), x if NATIVES.contains(&x) || CALLABLE.contains(&x) => V::Native(x.into()), _ => return Err(format!("'{n}' is not defined")) }
            }
            Ex::List(v) => list(self.all(v, sc)?),
            Ex::Tuple(v) => V::Tuple(Rc::new(self.all(v, sc)?)),
            Ex::Star(_) => return Err("a star only works in a call, a list or an assignment".into()),
            Ex::Dict(v) => { let mut o = vec![]; for (k, x) in v { o.push((self.ev(k, sc)?, self.ev(x, sc)?)); } V::Dict(Rc::new(RefCell::new(o))) }
            Ex::Un(o, x) => { let v = self.ev(x, sc)?; match (*o, &v) { ("not", _) => V::Bool(!self.truth(&v)), ("-", V::Int(i)) => V::Int(i.wrapping_neg()), ("-", _) => V::Num(-self.num(&v)?), ("~", _) => V::Int(!(self.num(&v)? as i64)), (_, V::Int(_)) => v, _ => V::Num(self.num(&v)?) } }
            Ex::Bin(o, a, b) => { let a = self.ev(a, sc)?; let b = self.ev(b, sc)?; self.bin(o, &a, &b)? }
            Ex::And(a, b) => { let a = self.ev(a, sc)?; if self.truth(&a) { self.ev(b, sc)? } else { a } }
            Ex::Or(a, b) => { let a = self.ev(a, sc)?; if self.truth(&a) { a } else { self.ev(b, sc)? } }
            Ex::If(c, a, b) => { let c = self.ev(c, sc)?; if self.truth(&c) { self.ev(a, sc)? } else { self.ev(b, sc)? } }
            Ex::Cmp(a, r) => { let mut a = self.ev(a, sc)?; for (o, b) in r { let b = self.ev(b, sc)?; if !self.cmp(o, &a, &b)? { return Ok(V::Bool(false)); } a = b; } V::Bool(true) }
            Ex::Attr(o, n) => { let o = self.ev(o, sc)?; self.member(&o, n)? }
            Ex::Index(o, i) => { let o = self.ev(o, sc)?; let i = self.ev(i, sc)?; match &o {
                V::List(l) => { let k = self.ix(&i, l.borrow().len())?; let v = l.borrow()[k].clone(); v } V::Tuple(l) => { let k = self.ix(&i, l.len())?; l[k].clone() }
                V::Str(x) => { let c: Vec<char> = x.chars().collect(); let k = self.ix(&i, c.len())?; s(c[k].to_string()) }
                V::Dict(d) => { let k = plain(&i); d.borrow().iter().find(|(a, _)| plain(a) == k).map(|x| x.1.clone()).ok_or(format!("no key '{k}'"))? }
                V::Obj(..) => self.host.index(&o, &i)?, _ => return Err("this value cannot be indexed".into()) } }
            Ex::Slice(o, p) => {
                let o = self.ev(o, sc)?;
                let v = self.iter(&o)?; let n = v.len() as i64;
                let mut g = [None; 3];
                for (g, p) in g.iter_mut().zip(p) { if let Some(p) = p { let x = self.ev(p, sc)?; *g = Some(self.num(&x)? as i64); } }
                let st = g[2].unwrap_or(1); if st == 0 { return Err("slice step cannot be zero".into()); }
                let cl = |x: i64| (if x < 0 { x + n } else { x }).clamp(if st < 0 { -1 } else { 0 }, if st < 0 { n - 1 } else { n });
                let (mut a, b) = if st > 0 { (g[0].map_or(0, cl), g[1].map_or(n, cl)) } else { (g[0].map_or(n - 1, cl), g[1].map_or(-1, cl)) };
                let mut r = vec![]; while if st > 0 { a < b } else { a > b } { r.push(v[a as usize].clone()); a += st; }
                match o { V::Str(_) => s(r.iter().map(plain).collect::<String>()), V::Tuple(_) => V::Tuple(Rc::new(r)), _ => list(r) }
            }
            Ex::Lambda(p, b) => { let mut ps = vec![]; for (n, d) in p { ps.push((n.clone(), match d { Some(d) => Some(self.ev(d, sc)?), None => None })); }
                V::Func(Rc::new(Func { name: "lambda".into(), params: ps, body: Rc::new(vec![]), expr: Some((**b).clone()), env: sc.chain() })) }
            Ex::Comp(x, k, fs) => {
                // Comprehension variables live in their own scope, layered over the current one.
                let env: Env = Rc::new(RefCell::new(sc.local.as_ref().map(|l| l.borrow().clone()).unwrap_or_default()));
                let mut inner = Scope { local: Some(env), outer: sc.outer.clone(), globals: vec![], nonlocals: vec![] };
                let mut out = vec![]; self.comp(x, k, fs, &mut inner, &mut out)?;
                if k.is_some() { V::Dict(Rc::new(RefCell::new(out.into_iter().map(|v| if let V::Tuple(t) = v { (t[0].clone(), t[1].clone()) } else { (V::None, V::None) }).collect()))) } else { list(out) }
            }
            Ex::F(ps) => { let mut o = String::new(); for (l, x) in ps { o.push_str(l); if let Some((x, f)) = x { let v = self.ev(x, sc)?; o.push_str(&self.fmt(&v, f)?); } } s(o) }
            Ex::Call(f, a, kw) => {
                let f = self.ev(f, sc)?;
                let av = self.all(a, sc)?;
                let mut kv = vec![]; for (n, x) in kw { let v = self.ev(x, sc)?; if n != "**" { kv.push((n.clone(), v)); } else if let V::Dict(d) = &v { kv.extend(d.borrow().iter().map(|(k, v)| (plain(k), v.clone()))); } else { return Err("** needs a dict".into()); } }
                self.call(&f, av, kv)?
            }
        })
    }
    /// Values of a list of expressions, with starred ones spread out.
    fn all(&mut self, v: &[Ex], sc: &mut Scope) -> R<Vec<V>> { let mut o = Vec::with_capacity(v.len()); for x in v { if let Ex::Star(x) = x { let l = self.ev(x, sc)?; o.extend(self.iter(&l)?); } else { o.push(self.ev(x, sc)?); } } Ok(o) }
    fn member(&mut self, o: &V, n: &str) -> R<V> {
        Ok(match (o, n) {
            (V::Obj("math", ..), "pi") => V::Num(std::f64::consts::PI), (V::Obj("math", ..), "e") => V::Num(std::f64::consts::E), (V::Obj("math", ..), "tau") => V::Num(std::f64::consts::TAU), (V::Obj("math", ..), "inf") => V::Num(f64::INFINITY),
            (V::Obj(m, ..), _) if !MODULES.contains(m) => self.host.attr(o, n)?, _ => V::Bound(Box::new(o.clone()), n.into()) })
    }
    fn comp(&mut self, x: &Ex, k: &Ex2, fs: &[CompFor], sc: &mut Scope, out: &mut Vec<V>) -> R<()> {
        let Some(f) = fs.first() else { self.burn()?; let v = self.ev(x, sc)?; out.push(match k { Some(k) => V::Tuple(Rc::new(vec![self.ev(k, sc)?, v])), None => v }); return Ok(()) };
        let it = self.ev(&f.iter, sc)?;
        'o: for v in self.iter(&it)? { self.assign(&f.target, v, sc)?; for c in &f.conds { let v = self.ev(c, sc)?; if !self.truth(&v) { continue 'o; } } self.comp(x, k, &fs[1..], sc, out)?; }
        Ok(())
    }
    fn fmt(&mut self, v: &V, f: &str) -> R<String> {
        if f.is_empty() { return Ok(self.st(v)); }
        let (mut rest, mut pad, mut align) = (f, ' ', None);
        let cs: Vec<char> = f.chars().collect();
        if cs.len() > 1 && "<>^".contains(cs[1]) { pad = cs[0]; align = Some(cs[1]); rest = &f[cs[0].len_utf8() + 1..]; } else if "<>^".contains(cs[0]) { align = Some(cs[0]); rest = &f[1..]; }
        let plus = rest.starts_with('+'); if plus { rest = &rest[1..]; }
        if rest.starts_with('0') && align.is_none() { pad = '0'; }
        let ty = rest.chars().last().filter(|c| c.is_alphabetic() || *c == '%'); if ty.is_some() { rest = &rest[..rest.len() - 1]; }
        let (w, p) = rest.split_once('.').map_or((rest, None), |(a, b)| (a, b.parse::<usize>().ok()));
        let w = w.parse::<usize>().unwrap_or(0).min(4096); let p = p.map(|p| p.min(64));
        let numeric = !matches!(v, V::Str(_));
        let mut t = match ty { Some('d') => format!("{}", self.num(v)?.round() as i64), Some('x') => format!("{:x}", self.num(v)? as i64), Some('%') => format!("{:.*}%", p.unwrap_or(6), self.num(v)? * 100.0),
            Some('e') => format!("{:.*e}", p.unwrap_or(6), self.num(v)?), Some('f') => format!("{:.*}", p.unwrap_or(6), self.num(v)?), _ => match (p, numeric) { (Some(p), true) => format!("{:.*}", p, self.num(v)?), (Some(p), false) => self.st(v).chars().take(p).collect(), _ => self.st(v) } };
        if plus && !t.starts_with('-') { t.insert(0, '+'); }
        let n = t.chars().count();
        if n < w { let g = w - n; let rp = |k: usize| std::iter::repeat_n(pad, k).collect::<String>();
            t = match align.unwrap_or(if numeric { '>' } else { '<' }) { '<' => t + &rp(g), '^' => rp(g / 2) + &t + &rp(g - g / 2), _ if pad == '0' && t.starts_with('-') => format!("-{}{}", rp(g), &t[1..]), _ => rp(g) + &t }; }
        Ok(t)
    }
    fn cmp(&mut self, o: &str, a: &V, b: &V) -> R<bool> {
        Ok(match o {
            "in" | "not in" => { let h = match (b, a) { (V::Str(h), V::Str(n)) => h.contains(&**n), _ => { let k = b.clone(); let mut hit = false; for x in self.iter(&k)? { if self.eq(&x, a) { hit = true; break; } } hit } }; h == (o == "in") }
            "==" => self.eq(a, b), "!=" => !self.eq(a, b),
            _ => { let ord = self.ord(a, b)?; match o { "<" => ord.is_lt(), ">" => ord.is_gt(), "<=" => ord.is_le(), _ => ord.is_ge() } }
        })
    }
    fn ord(&mut self, a: &V, b: &V) -> R<std::cmp::Ordering> {
        if let (V::Str(a), V::Str(b)) = (a, b) { return Ok(a.cmp(b)); }
        if let (V::Tuple(_) | V::List(_), V::Tuple(_) | V::List(_)) = (a, b) { let (x, y) = (self.iter(a)?, self.iter(b)?); for (p, q) in x.iter().zip(&y) { let o = self.ord(p, q)?; if o.is_ne() { return Ok(o); } } return Ok(x.len().cmp(&y.len())); }
        Ok(self.num(a)?.partial_cmp(&self.num(b)?).unwrap_or(std::cmp::Ordering::Equal))
    }
    fn eq(&mut self, a: &V, b: &V) -> bool {
        match (a, b) {
            (V::None, V::None) => true, (V::None, _) | (_, V::None) => false,
            (V::Obj(k, i, n), V::Obj(l, j, m)) if k == l && i == j && n == m => true,
            (V::Str(a), V::Str(b)) => a == b,
            (V::Str(a), V::Obj(..)) => **a == *self.host.string(b), (V::Obj(..), V::Str(b)) => **b == *self.host.string(a),
            (V::List(_), V::List(_)) | (V::Tuple(_), V::Tuple(_)) | (V::Dict(_), V::Dict(_)) => self.st(a) == self.st(b),
            _ => match (self.num(a), self.num(b)) { (Ok(a), Ok(b)) => a == b, _ => false },
        }
    }
    fn bin(&mut self, o: &str, a: &V, b: &V) -> R<V> {
        match (o, a, b) {
            ("+", V::Str(_), V::Str(_) | V::Obj(..)) | ("+", V::Obj(..), V::Str(_)) => return Ok(s(self.st(a) + &self.st(b))),
            ("+", V::Str(_), _) | ("+", _, V::Str(_)) => return Err("cannot add text and a number; use str() first".into()),
            ("+", V::List(x), V::List(y)) => { let mut v = x.borrow().clone(); v.extend(y.borrow().iter().cloned()); return Ok(list(v)); }
            ("+", V::Tuple(x), V::Tuple(y)) => return Ok(V::Tuple(Rc::new(x.iter().chain(y.iter()).cloned().collect()))),
            ("*", V::Str(x), V::Int(n)) | ("*", V::Int(n), V::Str(x)) => { let n = (*n).max(0) as usize; if n.saturating_mul(x.len()) > 1 << 24 { return Err("text is too long".into()); } return Ok(s(x.repeat(n))); }
            ("*", V::List(x), V::Int(n)) => { let x = x.borrow(); let n = (*n).max(0) as usize; if n.saturating_mul(x.len()) > 1 << 22 { return Err("list is too long".into()); } return Ok(list(x.iter().cloned().cycle().take(x.len() * n).collect())); }
            ("%", V::Str(f), _) => { let args = if let V::Tuple(t) = b { t.to_vec() } else { vec![b.clone()] }; return self.percent(f, &args); }
            _ => {}
        }
        let int = |v: &V| match v { V::Int(i) => Some(*i), V::Bool(b) => Some(*b as i64), _ => None };
        if let (Some(x), Some(y)) = (int(a), int(b)) {
            let z = || "division by zero".to_string();
            let r = match o { "+" => x.checked_add(y), "-" => x.checked_sub(y), "*" => x.checked_mul(y),
                "//" => { if y == 0 { return Err(z()); } Some((x as f64 / y as f64).floor() as i64) } "%" => { if y == 0 { return Err(z()); } x.checked_rem(y).map(|r| if r != 0 && (r < 0) != (y < 0) { r + y } else { r }) }
                "**" if y >= 0 => x.checked_pow(y.min(u32::MAX as i64) as u32), "&" => Some(x & y), "|" => Some(x | y), "^" => Some(x ^ y), "<<" => x.checked_shl(y.clamp(0, 64) as u32), ">>" => x.checked_shr(y.clamp(0, 63) as u32), _ => None };
            if let Some(r) = r { return Ok(V::Int(r)); }
        }
        let (x, y) = (self.num(a)?, self.num(b)?);
        if y == 0.0 && matches!(o, "/" | "//" | "%") { return Err("division by zero".into()); }
        Ok(V::Num(match o { "+" => x + y, "-" => x - y, "*" => x * y, "/" => x / y, "//" => (x / y).floor(), "%" => x - (x / y).floor() * y, "**" => x.powf(y), _ => return Err(format!("'{o}' needs whole numbers")) }))
    }
    fn percent(&mut self, f: &str, args: &[V]) -> R<V> {
        let (mut o, mut it, mut k) = (String::new(), f.chars().peekable(), 0);
        while let Some(c) = it.next() {
            if c != '%' { o.push(c); continue; }
            let mut spec = String::new();
            loop { match it.next() { Some('%') if spec.is_empty() => { o.push('%'); break; } Some(c) if c.is_alphabetic() => { let v = args.get(k).cloned().ok_or("not enough values for format")?; k += 1; if c == 's' { o.push_str(&self.st(&v)); } else { spec.push(c); o.push_str(&self.fmt(&v, &spec)?); } break; } Some(c) => spec.push(c), None => return Err("incomplete format".into()) } }
        }
        Ok(s(o))
    }
    fn call(&mut self, f: &V, args: Vec<V>, kw: Vec<(String, V)>) -> R<V> {
        self.burn()?;
        match f {
            V::Func(f) => {
                self.depth += 1;
                if self.depth > 80 { self.depth -= 1; return Err("too much recursion".into()); }
                let mut l = HashMap::new();
                let bound = bind(f, args, kw, &mut l); if let Err(e) = bound { self.depth -= 1; return Err(e); }
                let mut sc = Scope { local: Some(Rc::new(RefCell::new(l))), outer: f.env.clone(), globals: vec![], nonlocals: vec![] };
                let r = match &f.expr { Some(e) => self.ev(e, &mut sc), None => self.run(&f.body, &mut sc).map(|r| if let Flow::Return(v) = r { v } else { V::None }) };
                self.depth -= 1;
                r
            }
            V::Native(n) => {
                if let Some(r) = self.host.call(n, &args, &kw) { return r; }
                if NATIVES.contains(&&**n) { self.native(n, args, kw) } else if let Some(r) = math(n, &{ let mut v = vec![]; for a in &args { v.push(self.num(a).map_err(|_| format!("'{n}' is not defined"))?); } v }) { r } else { Err(format!("'{n}' is not defined")) }
            }
            V::Bound(o, m) => self.method(o, m, args, kw),
            _ => Err("this value is not callable".into()),
        }
    }
    fn native(&mut self, n: &str, a: Vec<V>, kw: Vec<(String, V)>) -> R<V> {
        let a0 = a.first().cloned();
        let one = || a0.clone().ok_or(format!("{n}() needs an argument"));
        Ok(match n {
            "print" => { let t = a.iter().map(|x| self.st(x)).collect::<Vec<_>>().join(" "); self.host.print(&t); V::None }
            "len" => { let v = one()?; V::Int(self.iter(&v)?.len() as i64) }
            "range" => { let mut v = vec![]; for x in &a { v.push(self.num(x)? as i64); } match v[..] { [b] => V::Range(0, b, 1), [a, b] => V::Range(a, b, 1), [a, b, c] if c != 0 => V::Range(a, b, c), _ => return Err("range() needs 1 to 3 whole numbers".into()) } }
            "int" => match one()? { V::Str(x) => V::Int(x.trim().parse::<f64>().map_err(|_| format!("'{x}' is not a number"))? as i64), v @ V::Int(_) => v, v => V::Int(match self.num(&v) { Ok(n) => n, Err(e) => self.st(&v).parse().map_err(|_| e)? } as i64) },
            "float" => match one()? { V::Str(x) => V::Num(x.trim().parse().map_err(|_| format!("'{x}' is not a number"))?), v => V::Num(self.num(&v)?) },
            "str" | "Exception" | "ValueError" | "TypeError" | "KeyError" | "IndexError" | "RuntimeError" | "ZeroDivisionError" => { let v = a0.unwrap_or(s("")); s(self.st(&v)) } "repr" => { let v = one()?; s(self.repr(&v)) } "bool" => { let v = one()?; V::Bool(self.truth(&v)) }
            "abs" => match one()? { V::Int(i) => V::Int(i.wrapping_abs()), v => V::Num(self.num(&v)?.abs()) },
            "min" | "max" => { let v = if a.len() == 1 { self.iter(&a[0])? } else { a }; let key = kw.iter().find(|k| k.0 == "key").map(|k| k.1.clone()); let mut b: Option<(V, V)> = None;
                for x in v { let k = match &key { Some(f) => self.call(f, vec![x.clone()], vec![])?, None => x.clone() }; let t = match &b { None => true, Some((bk, _)) => { let bk = bk.clone(); let o = self.ord(&k, &bk)?; if n == "min" { o.is_lt() } else { o.is_gt() } } }; if t { b = Some((k, x)); } } b.map(|x| x.1).ok_or(format!("{n}() of nothing"))? }
            "sum" => { let v = one()?; let mut t = a.get(1).cloned().unwrap_or(V::Int(0)); for x in self.iter(&v)? { t = self.bin("+", &t, &x)?; } t }
            "round" => { let v = one()?; let x = self.num(&v)?; match a.get(1) { Some(d) => { let p = 10f64.powf(self.num(d)?); V::Num((x * p).round_ties_even() / p) } None => V::Int(x.round_ties_even() as i64) } }
            "pow" => { let v = one()?; self.bin("**", &v, a.get(1).unwrap_or(&V::Int(1)))? } "divmod" => { let v = one()?; let b = a.get(1).cloned().unwrap_or(V::Int(1)); V::Tuple(Rc::new(vec![self.bin("//", &v, &b)?, self.bin("%", &v, &b)?])) }
            "sorted" => { let v = one()?; let mut v = self.iter(&v)?; self.sort(&mut v, &kw)?; list(v) }
            "reversed" => { let v = one()?; let mut v = self.iter(&v)?; v.reverse(); list(v) }
            "enumerate" => { let v = one()?; let st = match a.get(1).or(kw.first().map(|k| &k.1)) { Some(x) => self.num(x)? as i64, None => 0 }; list(self.iter(&v)?.into_iter().enumerate().map(|(i, x)| V::Tuple(Rc::new(vec![V::Int(i as i64 + st), x]))).collect()) }
            "zip" => { let mut vs = vec![]; for x in &a { vs.push(self.iter(x)?); } let n = vs.iter().map(|v| v.len()).min().unwrap_or(0); list((0..n).map(|i| V::Tuple(Rc::new(vs.iter().map(|v| v[i].clone()).collect()))).collect()) }
            "list" | "tuple" => { let v = match a0 { Some(v) => self.iter(&v)?, None => vec![] }; if n == "list" { list(v) } else { V::Tuple(Rc::new(v)) } }
            "dict" => { let mut d: Vec<(V, V)> = match a0 { Some(V::Dict(d)) => d.borrow().clone(), Some(v) => { let mut o = vec![]; for p in self.iter(&v)? { let p = self.iter(&p)?; if p.len() != 2 { return Err("dict() needs pairs".into()); } o.push((p[0].clone(), p[1].clone())); } o } None => vec![] }; d.extend(kw.into_iter().map(|(k, v)| (s(k), v))); V::Dict(Rc::new(RefCell::new(d))) }
            "map" | "filter" => { let f = one()?; let mut o = vec![]; let src = a.get(1).cloned().ok_or("missing argument")?; for x in self.iter(&src)? { let r = self.call(&f, vec![x.clone()], vec![])?; if n == "map" { o.push(r); } else if self.truth(&r) { o.push(x); } } list(o) }
            "any" | "all" => { let v = one()?; let mut r = n == "all"; for x in self.iter(&v)? { if self.truth(&x) != (n == "all") { r = n == "any"; break; } } V::Bool(r) }
            "ord" => { let v = one()?; V::Int(self.st(&v).chars().next().map_or(0, |c| c as i64)) } "chr" => { let v = one()?; s(char::from_u32(self.num(&v)? as u32).unwrap_or('?').to_string()) }
            "getattr" | "hasattr" | "setattr" => {
                let o = one()?; let k = a.get(1).cloned().ok_or(format!("{n}() needs a name"))?; let k = self.st(&k);
                let has = |t: &mut Self| match &o { V::Obj(..) => t.member(&o, &k).and_then(|v| if let V::Obj("par", ..) = v { t.host.attr(&v, "val") } else { Ok(v) }), _ => Err(format!("{} has no '{k}'", tyname(&o))) };
                match n { "setattr" => { self.host.set_attr(&o, &k, a.get(2).cloned().ok_or("setattr() needs a value")?)?; V::None } "hasattr" => V::Bool(has(self).is_ok()), _ => match (has(self), a.get(2)) { (Ok(_), _) => self.member(&o, &k)?, (Err(_), Some(d)) => d.clone(), (Err(e), None) => return Err(e) } }
            }
            "callable" => V::Bool(matches!(one()?, V::Func(_) | V::Native(_) | V::Bound(..))),
            "type" => s(tyname(&one()?)),
            "isinstance" => { let v = one()?; let t = match a.get(1) { Some(V::Native(t)) => t.to_string(), Some(V::Tuple(t)) => t.iter().map(|x| if let V::Native(t) = x { t.to_string() } else { String::new() }).collect::<Vec<_>>().join(" "), _ => return Err("isinstance() needs a type".into()) }; V::Bool(t.split(' ').any(|t| t == tyname(&v))) }
            _ => return Err(format!("'{n}' is not defined")),
        })
    }
    fn sort(&mut self, v: &mut Vec<V>, kw: &[(String, V)]) -> R<()> {
        let key = kw.iter().find(|k| k.0 == "key").map(|k| k.1.clone());
        let mut ks = vec![];
        for x in v.drain(..) { ks.push((match &key { Some(f) => self.call(f, vec![x.clone()], vec![])?, None => x.clone() }, x)); }
        let mut e = None;
        ks.sort_by(|a, b| self.ord(&a.0, &b.0).unwrap_or_else(|x| { e = Some(x); std::cmp::Ordering::Equal }));
        if let Some(e) = e { return Err(e); }
        if let Some((_, r)) = kw.iter().find(|k| k.0 == "reverse") && self.truth(r) { ks.reverse(); }
        v.extend(ks.into_iter().map(|k| k.1));
        Ok(())
    }
    fn method(&mut self, o: &V, m: &str, a: Vec<V>, kw: Vec<(String, V)>) -> R<V> {
        let arg = |i: usize| a.get(i).cloned().ok_or(format!("{m}() is missing an argument"));
        let bad = || Err(format!("{} has no method '{m}'", tyname(o)));
        Ok(match o {
            V::Obj("math", ..) => { let mut v = vec![]; for x in &a { v.push(self.num(x)?); } return math(m, &v).unwrap_or_else(|| Err(format!("math has no '{m}'"))); }
            V::Obj("json", ..) => match m {
                "loads" => { let t = arg(0)?; let t = self.st(&t); from_json(&serde_json::from_str(&t).map_err(|e| format!("not valid JSON: {e}"))?) }
                "dumps" => { let j = self.to_json(&arg(0)?, 0)?; let nice = kw.iter().any(|k| k.0 == "indent" && !matches!(k.1, V::None)); s(if nice { serde_json::to_string_pretty(&j) } else { serde_json::to_string(&j) }.map_err(|e| e.to_string())?) }
                _ => return Err(format!("json has no '{m}'")) },
            V::Obj("time", ..) => match m { "time" | "perf_counter" | "monotonic" => V::Num(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())), "sleep" => return Err("sleep() would freeze the picture; use a timer operator instead".into()), _ => return Err(format!("time has no '{m}'")) },
            V::Obj("random", ..) => { let r = rnd(); match m { "random" => V::Num(r), "uniform" => { let (x, y) = (self.num(&arg(0)?)?, self.num(&arg(1)?)?); V::Num(x + (y - x) * r) } "randint" => { let (x, y) = (self.num(&arg(0)?)?, self.num(&arg(1)?)?); V::Int((x + ((y - x + 1.0) * r).floor()) as i64) }
                "choice" => { let v = self.iter(&arg(0)?)?; v.get((r * v.len() as f64) as usize).cloned().ok_or("choice() from nothing")? } "shuffle" => { let V::List(l) = arg(0)? else { return Err("shuffle() needs a list".into()) }; let mut l = l.borrow_mut(); for i in (1..l.len()).rev() { let j = (rnd() * (i + 1) as f64) as usize; l.swap(i, j); } V::None }
                "sample" => { let mut v = self.iter(&arg(0)?)?; let n = self.num(&arg(1)?)? as usize; if n > v.len() { return Err("sample() is larger than the list".into()); } for i in 0..n { let j = i + (rnd() * (v.len() - i) as f64) as usize; v.swap(i, j); } v.truncate(n); list(v) }
                _ => return Err(format!("random has no '{m}'")) } }
            V::Obj(..) => self.host.method(o, m, &a, &kw)?,
            V::Str(x) => { let sa = |t: &mut Self, i: usize| -> R<String> { let v = arg(i)?; Ok(t.st(&v)) }; match m {
                "upper" => s(x.to_uppercase()), "lower" => s(x.to_lowercase()), "strip" => s(match a.first() { Some(c) => { let c = self.st(c); x.trim_matches(|k| c.contains(k)).to_string() } None => x.trim().to_string() }), "lstrip" => s(x.trim_start()), "rstrip" => s(x.trim_end()),
                "title" | "capitalize" => { let mut c = x.chars(); s(c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())) }
                "split" => match a.first() { Some(d) => { let d = self.st(d); if d.is_empty() { return Err("empty separator".into()); } list(x.split(&d).map(s).collect()) } None => list(x.split_whitespace().map(s).collect()) }, "splitlines" => list(x.lines().map(s).collect()),
                "join" => { let v = self.iter(&arg(0)?)?; s(v.iter().map(|k| self.st(k)).collect::<Vec<_>>().join(x)) } "replace" => { let (p, q) = (sa(self, 0)?, sa(self, 1)?); s(x.replace(&p, &q)) }
                "startswith" => V::Bool(x.starts_with(&sa(self, 0)?)), "endswith" => V::Bool(x.ends_with(&sa(self, 0)?)), "find" => { let p = sa(self, 0)?; V::Int(x.find(&p).map_or(-1, |b| x[..b].chars().count() as i64)) } "count" => V::Int(x.matches(&sa(self, 0)?).count() as i64),
                "isdigit" => V::Bool(!x.is_empty() && x.chars().all(|c| c.is_ascii_digit())), "isalpha" => V::Bool(!x.is_empty() && x.chars().all(|c| c.is_alphabetic())), "zfill" => { let w = self.num(&arg(0)?)? as usize; s(format!("{:0>1$}", x, w.min(4096))) }
                "format" => { let mut o = String::new(); let mut k = 0; let mut rest = &**x; while let Some(b) = rest.find('{') { o.push_str(&rest[..b]); let e = rest[b..].find('}').ok_or("unterminated {")? + b; let (n, f) = rest[b + 1..e].split_once(':').unwrap_or((&rest[b + 1..e], "")); let v = if n.is_empty() { k += 1; arg(k - 1)? } else if let Ok(i) = n.parse::<usize>() { arg(i)? } else { kw.iter().find(|q| q.0 == n).map(|q| q.1.clone()).ok_or(format!("no value for '{n}'"))? }; o.push_str(&self.fmt(&v, f)?); rest = &rest[e + 1..]; } s(o + rest) }
                _ => return bad() } }
            V::List(l) => match m {
                "append" => { let v = arg(0)?; l.borrow_mut().push(v); V::None } "extend" => { let v = self.iter(&arg(0)?)?; l.borrow_mut().extend(v); V::None }
                "pop" => { let n = l.borrow().len(); let k = match a.first() { Some(i) => self.ix(i, n)?, None => n.checked_sub(1).ok_or("pop from an empty list")? }; l.borrow_mut().remove(k) }
                "insert" => { let n = l.borrow().len(); let k = (self.num(&arg(0)?)?.max(0.0) as usize).min(n); let v = arg(1)?; l.borrow_mut().insert(k, v); V::None }
                "clear" => { l.borrow_mut().clear(); V::None } "reverse" => { l.borrow_mut().reverse(); V::None } "copy" => list(l.borrow().clone()),
                "sort" => { let mut v = l.borrow().clone(); self.sort(&mut v, &kw)?; *l.borrow_mut() = v; V::None }
                "index" | "remove" | "count" => { let t = arg(0)?; let v = l.borrow().clone(); let hits: Vec<usize> = v.iter().enumerate().filter(|(_, x)| self.eq(x, &t)).map(|x| x.0).collect(); if m == "count" { return Ok(V::Int(hits.len() as i64)); } let k = *hits.first().ok_or("value is not in the list")?; if m == "index" { V::Int(k as i64) } else { l.borrow_mut().remove(k); V::None } }
                _ => return bad() },
            V::Dict(d) => match m {
                "keys" => list(d.borrow().iter().map(|x| x.0.clone()).collect()), "values" => list(d.borrow().iter().map(|x| x.1.clone()).collect()), "items" => list(d.borrow().iter().map(|x| V::Tuple(Rc::new(vec![x.0.clone(), x.1.clone()]))).collect()),
                "get" => { let k = plain(&arg(0)?); d.borrow().iter().find(|x| plain(&x.0) == k).map(|x| x.1.clone()).unwrap_or(a.get(1).cloned().unwrap_or(V::None)) }
                "pop" => { let k = plain(&arg(0)?); let i = d.borrow().iter().position(|x| plain(&x.0) == k); match i { Some(i) => d.borrow_mut().remove(i).1, None => a.get(1).cloned().ok_or("no such key")? } }
                "setdefault" => { let key = arg(0)?; let k = plain(&key); let old = d.borrow().iter().find(|x| plain(&x.0) == k).map(|x| x.1.clone()); old.unwrap_or_else(|| { let v = a.get(1).cloned().unwrap_or(V::None); d.borrow_mut().push((key, v.clone())); v }) } "copy" => V::Dict(Rc::new(RefCell::new(d.borrow().clone()))),
                "update" => { if let V::Dict(o) = arg(0)? { for (k, v) in o.borrow().clone() { let n = plain(&k); let mut d = d.borrow_mut(); match d.iter_mut().find(|x| plain(&x.0) == n) { Some(e) => e.1 = v, None => d.push((k, v)) } } } V::None } "clear" => { d.borrow_mut().clear(); V::None }
                _ => return bad() },
            _ => return bad(),
        })
    }
}
fn tyname(v: &V) -> &'static str { match v { V::None => "NoneType", V::Bool(_) => "bool", V::Int(_) => "int", V::Num(_) => "float", V::Str(_) => "str", V::List(_) => "list", V::Tuple(_) => "tuple", V::Dict(_) => "dict", V::Obj(k, ..) => k, V::Range(..) => "range", _ => "function" } }
pub fn plain(v: &V) -> String {
    match v { V::None => "None".into(), V::Bool(b) => if *b { "True" } else { "False" }.into(), V::Int(i) => i.to_string(),
        V::Num(n) => if n.is_nan() { "nan".into() } else if n.is_infinite() { if *n > 0.0 { "inf".into() } else { "-inf".into() } } else if *n == n.trunc() && n.abs() < 1e16 { format!("{n:.1}") } else { format!("{n}") },
        V::Str(x) => x.to_string(), V::Obj(k, i, n) => format!("<{k} {i} {n}>"), V::Tuple(t) => t.iter().map(plain).collect::<Vec<_>>().join(","), V::Func(f) => format!("<function {}>", f.name), _ => format!("<{}>", tyname(v)) }
}
#[cfg(test)]
mod tests {
    struct Bare;
    impl super::Host for Bare {
        fn global(&mut self, _: &str) -> Option<super::V> { None } fn call(&mut self, _: &str, _: &[super::V], _: &[(String, super::V)]) -> Option<super::R<super::V>> { None } fn attr(&mut self, _: &super::V, n: &str) -> super::R<super::V> { Err(format!("no {n}")) }
        fn set_attr(&mut self, _: &super::V, _: &str, _: super::V) -> super::R<()> { Err("no".into()) } fn index(&mut self, _: &super::V, _: &super::V) -> super::R<super::V> { Err("no".into()) } fn set_index(&mut self, _: &super::V, _: &super::V, _: super::V) -> super::R<()> { Err("no".into()) }
        fn method(&mut self, _: &super::V, _: &str, _: &[super::V], _: &[(String, super::V)]) -> super::R<super::V> { Err("no".into()) } fn number(&mut self, _: &super::V) -> Option<f64> { None } fn string(&mut self, _: &super::V) -> String { String::new() } fn iter(&mut self, _: &super::V) -> super::R<Vec<super::V>> { Err("no".into()) } fn print(&mut self, _: &str) {}
    }
    fn go(src: &str) -> Result<(), String> { super::exec(&super::parse(src)?, &mut Bare).map(|_| ()) }
    #[test] fn everyday_python() {
        for src in ["def f(*a, **k):\n    return k['x'] + len(a)\nassert f(1, 2, x=3) == 5", "def f(a, b=2, *c):\n    return a + b + sum(c)\nassert f(1) == 3 and f(1, 1, 5, 5) == 12\nassert f(*[1, 2], *(3, 4)) == 10",
            "def f(a, b):\n    return a - b\nk = {'b': 1, 'a': 5}\nassert f(**k) == 4", "a, *b = [1, 2, 3]\nassert b == [2, 3]\n*a, b = 'xyz'\nassert a == ['x', 'y'] and b == 'z'\nassert [0, *a] == [0, 'x', 'y']",
            "def f():\n    n = 0\n    def g():\n        nonlocal n\n        n += 1\n        return n\n    g()\n    return g()\nassert f() == 2", "def f(a):\n    def g(b):\n        def h(c):\n            return a + b + c\n        return h\n    return g\nassert f(1)(2)(3) == 6",
            "l = []\ntry:\n    1 / 0\nexcept ZeroDivisionError as e:\n    l.append(e)\nelse:\n    l.append('no')\nfinally:\n    l.append('end')\nassert l == ['line 3: division by zero', 'end']", "def f():\n    try:\n        return 1\n    finally:\n        q.append(2)\nq = []\nassert f() == 1 and q == [2]",
            "import math, random as rr\nfrom math import sin, pi as p\nassert sin(0) == 0 and p > 3 and rr.random() < 1\nl = [1, 2, 3]\nrr.shuffle(l)\nassert sorted(l) == [1, 2, 3] and len(rr.sample(l, 2)) == 2",
            "import json\nd = json.loads('{\"a\": [1, 2.5, null, true]}')\nassert d['a'][1] == 2.5 and d['a'][2] is None\nassert json.loads(json.dumps(d)) == d", "import time\nassert time.time() > 1e9", "assert sum([1, 2], 10) == 13 and 0b101 == 5 and hasattr(1, 'x') == False and getattr(1, 'x', 7) == 7",
            "d = {}\nd.setdefault('a', []).append(1)\nassert d == {'a': [1]}", "assert [1, 2, 3, 4][::-1] == [4, 3, 2, 1]", "assert '{:03d} {}'.format(7, 'x') == '007 x' and f'{3.14159:.2f}' == '3.14'"] { if let Err(e) = go(src) { panic!("{src}\n-> {e}"); } }
        for (src, e) in [("assert 1 == 2", "line 1: assert failed"), ("assert 0, 'why'", "line 1: why"), ("def f(a):\n    pass\nf(b=1, a=2)", "line 3: f() has no argument 'b'"), ("def f(a):\n    pass\nf(1, a=2)", "line 3: f() got 'a' twice"), ("def f(a):\n    pass\nf(1, 2)", "line 3: f() takes 1 arguments, got 2"), ("raise ValueError('boom')", "line 1: boom"),
            ("import os", "line 1: module 'os' is not available, only math, random, json, time"), ("a, b, *c = [1]", "line 1: expected at least 2 values, got 1"), ("try:\n    x = 1", "line 2: expected 'except' or 'finally', found end of line"), ("try:\n    raise 'a'\nfinally:\n    y = 1", "line 2: a"), ("l = []\nl.append(l)\nimport json\njson.dumps(l)", "line 4: this is nested too deeply for JSON"), ("while True:\n    try:\n        1 / 0\n    finally:\n        continue", "script ran too long")] {
            let got = go(src).unwrap_err(); assert!(got == e || got.contains(e), "{src}\n-> {got}"); }
    }
}
fn rnd() -> f64 {
    thread_local!(static S: std::cell::Cell<u64> = std::cell::Cell::new(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1));
    S.with(|c| { let mut x = c.get(); x ^= x << 13; x ^= x >> 7; x ^= x << 17; c.set(x); (x >> 11) as f64 / (1u64 << 53) as f64 })
}
pub fn hash01(x: f64) -> f64 { let mut h = x.to_bits() ^ 0x9E3779B97F4A7C15; h ^= h >> 30; h = h.wrapping_mul(0xBF58476D1CE4E5B9); h ^= h >> 27; h = h.wrapping_mul(0x94D049BB133111EB); h ^= h >> 31; (h >> 11) as f64 / (1u64 << 53) as f64 }

fn math(n: &str, a: &[f64]) -> Option<R<V>> {
    let x = a.first().copied();
    let y = a.get(1).copied();
    let z = a.get(2).copied();
    Some(Ok(V::Num(match (n, x, y, z) {
        ("sin", Some(x), ..) => x.sin(), ("cos", Some(x), ..) => x.cos(), ("tan", Some(x), ..) => x.tan(), ("asin", Some(x), ..) => x.asin(), ("acos", Some(x), ..) => x.acos(), ("atan", Some(x), ..) => x.atan(),
        ("atan2", Some(x), Some(y), _) => x.atan2(y), ("sqrt", Some(x), ..) => x.sqrt(), ("exp", Some(x), ..) => x.exp(), ("log", Some(x), Some(b), _) => x.log(b), ("log", Some(x), ..) => x.ln(), ("log2", Some(x), ..) => x.log2(), ("log10", Some(x), ..) => x.log10(),
        ("floor", Some(x), ..) => return Some(Ok(V::Int(x.floor() as i64))), ("ceil", Some(x), ..) => return Some(Ok(V::Int(x.ceil() as i64))), ("fmod", Some(x), Some(y), _) => x % y, ("hypot", Some(x), Some(y), _) => x.hypot(y), ("pow", Some(x), Some(y), _) => x.powf(y),
        ("degrees", Some(x), ..) => x.to_degrees(), ("radians", Some(x), ..) => x.to_radians(), ("fract", Some(x), ..) => x - x.floor(), ("sign", Some(x), ..) => if x == 0.0 { 0.0 } else { x.signum() },
        ("clamp", Some(x), Some(a), Some(b)) => x.max(a).min(b.max(a)), ("lerp" | "mix", Some(a), Some(b), Some(t)) => a + (b - a) * t, ("smoothstep", Some(a), Some(b), Some(x)) => { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
        ("remap", Some(x), Some(lo), Some(hi)) => { let (p, q) = (a.get(3).copied().unwrap_or(0.0), a.get(4).copied().unwrap_or(1.0)); p + (q - p) * if hi == lo { 0.0 } else { (x - lo) / (hi - lo) } }
        ("rand", Some(x), ..) => hash01(x), ("noise", Some(x), ..) => crate::noise::noise3(x as f32, y.unwrap_or(0.0) as f32, z.unwrap_or(0.0) as f32) as f64,
        _ => return None,
    })))
}
