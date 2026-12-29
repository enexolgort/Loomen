//! A formula in one line. It is read once into a list of small steps, which then run on a stack for every sample.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)] enum Do { Num(f64), Var(usize), Neg, Add, Sub, Mul, Div, Rem, Pow, Lt, Gt, Le, Ge, Eq, Ne, Sin, Cos, Tan, Abs, Min, Max, Floor, Fract, Sqrt, Exp, Log, Tanh, Clamp, Mix }
const VARS: [&str; 8] = ["a", "b", "c", "d", "e", "f", "pitch", "time"];
const FUNCS: [(&str, Do, usize); 14] = [("sin", Do::Sin, 1), ("cos", Do::Cos, 1), ("tan", Do::Tan, 1), ("abs", Do::Abs, 1), ("min", Do::Min, 2), ("max", Do::Max, 2), ("floor", Do::Floor, 1), ("fract", Do::Fract, 1), ("sqrt", Do::Sqrt, 1), ("exp", Do::Exp, 1), ("log", Do::Log, 1), ("tanh", Do::Tanh, 1), ("clamp", Do::Clamp, 3), ("mix", Do::Mix, 3)];
const STACK: usize = 32;

/// Reads a formula from left to right. Each level handles operators that bind equally strongly.
struct Reader<'a> { s: &'a str, code: Vec<Do>, deep: usize }
impl Reader<'_> {
    fn eat(&mut self, t: &str) -> bool { self.s = self.s.trim_start(); if let Some(r) = self.s.strip_prefix(t) { self.s = r; true } else { false } }
    fn compare(&mut self) -> Result<(), String> {
        self.deep += 1; if self.deep > 40 { return Err("the formula is nested too deeply".into()); } self.sum()?;
        while let Some(d) = [("<=", Do::Le), (">=", Do::Ge), ("==", Do::Eq), ("!=", Do::Ne), ("<", Do::Lt), (">", Do::Gt)].into_iter().find(|x| self.eat(x.0)) { self.sum()?; self.code.push(d.1); } self.deep -= 1; Ok(())
    }
    fn sum(&mut self) -> Result<(), String> { self.product()?; loop { let d = if self.eat("+") { Do::Add } else if self.eat("-") { Do::Sub } else { return Ok(()) }; self.product()?; self.code.push(d); } }
    fn product(&mut self) -> Result<(), String> { self.sign()?; loop { let d = if self.eat("*") { Do::Mul } else if self.eat("/") { Do::Div } else if self.eat("%") { Do::Rem } else { return Ok(()) }; self.sign()?; self.code.push(d); } }
    /// A minus sign binds less than a power: -a^2 is -(a^2).
    fn sign(&mut self) -> Result<(), String> { let mut minus = false; loop { if self.eat("-") { minus = !minus; } else if !self.eat("+") { break; } } self.value()?; if self.eat("^") { self.deep += 1; if self.deep > 40 { return Err("the formula is nested too deeply".into()); } self.sign()?; self.deep -= 1; self.code.push(Do::Pow); } if minus { self.code.push(Do::Neg); } Ok(()) }
    fn value(&mut self) -> Result<(), String> {
        if self.eat("(") { self.compare()?; return if self.eat(")") { Ok(()) } else { Err("a ) is missing".into()) }; }
        let Some(c) = self.s.chars().next() else { return Err("the formula stops too early".into()) };
        let len = |f: fn(char) -> bool| self.s.find(|c: char| !f(c)).unwrap_or(self.s.len());
        if c.is_ascii_digit() || c == '.' { let (t, r) = self.s.split_at(len(|c| c.is_ascii_digit() || c == '.')); let v = t.parse().map_err(|_| format!("\"{t}\" is not a number"))?; self.s = r; self.code.push(Do::Num(v)); return Ok(()); }
        if !c.is_alphabetic() { return Err(format!("a value is missing before \"{c}\"")); }
        let (t, r) = self.s.split_at(len(|c| c.is_alphanumeric() || c == '_')); self.s = r;
        if t == "pi" { self.code.push(Do::Num(std::f64::consts::PI)); return Ok(()); } if let Some(k) = VARS.iter().position(|v| *v == t) { self.code.push(Do::Var(k)); return Ok(()); }
        let Some(f) = FUNCS.iter().find(|f| f.0 == t) else { return Err(format!("\"{t}\" is unknown; use a to f, pitch, time, pi or a function such as sin")) };
        if !self.eat("(") { return Err(format!("{t} needs its values in parentheses")); } let mut n = 0; if !self.eat(")") { loop { self.compare()?; n += 1; if self.eat(")") { break; } if !self.eat(",") { return Err(format!("a ) is missing after {t}")); } } }
        if n != f.2 { return Err(format!("{t} needs {} value{}, not {n}", f.2, if f.2 == 1 { "" } else { "s" })); } self.code.push(f.1); Ok(())
    }
}
fn takes(d: Do) -> usize { match d { Do::Num(_) | Do::Var(_) => 0, Do::Neg => 1, d => FUNCS.iter().find(|f| f.1 == d).map_or(2, |f| f.2) } }
fn compile(s: &str) -> Result<Vec<Do>, String> {
    if s.trim().is_empty() { return Err("write a formula, such as a * 0.5".into()); } let mut r = Reader { s, code: vec![], deep: 0 }; r.compare()?;
    let rest = r.s.trim(); if rest.starts_with(')') { return Err("there is a ) too many".into()); } if let Some(c) = rest.chars().next() { return Err(format!("\"{c}\" does not fit here; is an operator missing?")); }
    if r.code.len() > 256 { return Err("the formula is too long".into()); } let (mut now, mut most) = (0, 0); for d in &r.code { now = now + 1 - takes(*d); most = most.max(now); } if most > STACK { return Err("the formula is nested too deeply".into()); } Ok(r.code)
}
fn work(code: &[Do], vars: &[f64; 8]) -> f64 {
    let mut st = [0.0f64; STACK]; let mut n = 0; let bit = |b: bool| b as u8 as f64;
    for d in code {
        n -= takes(*d); let (a, b, c) = (st[n.min(STACK - 1)], st[(n + 1).min(STACK - 1)], st[(n + 2).min(STACK - 1)]);
        st[n] = match *d {
            Do::Num(v) => v, Do::Var(k) => vars[k], Do::Neg => -a, Do::Add => a + b, Do::Sub => a - b, Do::Mul => a * b, Do::Div => if b == 0.0 { 0.0 } else { a / b }, Do::Rem => if b == 0.0 { 0.0 } else { a.rem_euclid(b) }, Do::Pow => a.powf(b),
            Do::Lt => bit(a < b), Do::Gt => bit(a > b), Do::Le => bit(a <= b), Do::Ge => bit(a >= b), Do::Eq => bit(a == b), Do::Ne => bit(a != b),
            Do::Sin => a.sin(), Do::Cos => a.cos(), Do::Tan => a.tan(), Do::Abs => a.abs(), Do::Min => a.min(b), Do::Max => a.max(b), Do::Floor => a.floor(), Do::Fract => a - a.floor(), Do::Sqrt => a.max(0.0).sqrt(), Do::Exp => a.min(50.0).exp(), Do::Log => a.max(1e-9).ln(), Do::Tanh => a.tanh(), Do::Clamp => a.max(b).min(c), Do::Mix => a + (b - a) * c,
        }; n += 1;
    }
    if st[0].is_finite() { st[0].clamp(-1000.0, 1000.0) } else { 0.0 }
}
#[derive(Default)] pub struct Formula { code: Vec<Do>, t: u64 }
impl Dsp for Formula {
    fn tick(&mut self, n: &Now, _p: &[f32], i: &[In; INS], o: &mut [St; OUTS]) {
        let time = self.t as f64 / RATE as f64; self.t += 1; let side = |k: usize| work(&self.code, &[i[0].v[k] as f64, i[1].v[k] as f64, i[2].v[k] as f64, i[3].v[k] as f64, i[4].v[k] as f64, i[5].v[k] as f64, n.note.pitch as f64, time]) as f32;
        let l = side(0); o[0] = [l, if i[..6].iter().all(|x| x.v[0] == x.v[1]) { l } else { side(1) }];
    }
    /// A formula with a mistake leaves the last good one playing.
    fn text(&mut self, _k: usize, s: &str) -> Result<(), String> { self.code = compile(s)?; Ok(()) }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn formulas_follow_the_rules_of_math() {
        let v = [0.5, -2.0, 3.0, 0.0, 7.0, -4.0, 1.0, 2.5];
        for (s, x) in [("1 + 2 * 3", 7.0), ("(1 + 2) * 3", 9.0), ("2 ^ 3 ^ 2", 512.0), ("-c ^ 2", -9.0), ("2 ^ -1", 0.5), ("10 - 4 - 3", 3.0), ("8 / 4 / 2", 1.0), ("b % 3", 1.0), ("a < c", 1.0), ("1 + 1 >= 3", 0.0), ("a == .5", 1.0), ("a != 0.5", 0.0), ("--a", 0.5), ("c*-a", -1.5),
            ("sin(pi / 2)", 1.0), ("cos(0)", 1.0), ("tan(0)", 0.0), ("abs(b)", 2.0), ("min(a, b)", -2.0), ("max(a, c)", 3.0), ("floor(-a)", -1.0), ("fract(time)", 0.5), ("sqrt(9)", 3.0), ("sqrt(b)", 0.0), ("exp(0)", 1.0), ("log(exp(2))", 2.0), ("tanh(0)", 0.0), ("clamp(5, 0, 1)", 1.0), ("mix(2, 4, a)", 3.0), ("pitch * 2", 2.0), ("e - f", 11.0), ("1 / d", 0.0), ("b ^ 0.5", 0.0), ("9 ^ 99", 1000.0), ("clamp(1, 2, 0)", 0.0), ("clamp(1, b ^ 0.5, 2)", 1.0)] { let y = work(&compile(s).unwrap(), &v); assert!((y - x).abs() < 1e-9, "{s} = {y}, not {x}"); }
        for (s, x) in [("", "write a formula"), ("1 +", "too early"), ("(1 + 2", ") is missing"), ("1)", ") too many"), ("sin 2", "parentheses"), ("sin(1, 2)", "needs 1 value, not 2"), ("mix(1)", "needs 3 values"), ("foo + 1", "\"foo\" is unknown"), ("2 a", "operator missing"), ("1.2.3", "not a number"), ("a * * b", "missing before"), ("a $ b", "does not fit"), ("min(1, 2", ") is missing after min")] { let e = compile(s).unwrap_err(); assert!(e.contains(x), "{s}: {e}"); }
        assert!(compile(&"(".repeat(9999)).is_err() && compile(&"2^".repeat(9999)).is_err() && compile(&"1+".repeat(400)).is_err()); assert!(compile(&("1+(".repeat(38) + "1" + &")".repeat(38))).is_err(), "deeper than the stack");
    }
}
