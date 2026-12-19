//! Expressions for Pixel Math and for numbers on the command line.
//!
//! An expression becomes a flat list of operations, each using earlier results. The CPU can evaluate
//! the list, and it translates line by line to a shader. Operations without a real result, such as
//! x / 0 or the root of a negative number, give 0, so one bad pixel cannot spoil a later blur.
use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Var {
    /// The channel being computed, of input 0 to 2.
    Same(usize),
    /// A given channel of an input.
    Channel(usize, usize),
    /// 0 to 3: pixel position x and y, image width and height.
    Place(usize),
}

type Cpu = fn([f32; 3]) -> f32;

/// Name, number of arguments, shader code and the same on the CPU.
struct Func(&'static str, usize, &'static str, Cpu);

const fn truth(v: bool) -> f32 {
    if v { 1.0 } else { 0.0 }
}

/// Functions by name; from `OPERATORS` on, what the operators stand for.
const FUNCS: &[Func] = &[
    Func("min", 2, "min($0, $1)", |[a, b, _]| a.min(b)),
    Func("max", 2, "max($0, $1)", |[a, b, _]| a.max(b)),
    Func("abs", 1, "abs($0)", |[a, ..]| a.abs()),
    Func("sign", 1, "sign($0)", |[a, ..]| if a == 0.0 { 0.0 } else { a.signum() }),
    Func("floor", 1, "floor($0)", |[a, ..]| a.floor()),
    Func("ceil", 1, "ceil($0)", |[a, ..]| a.ceil()),
    Func("round", 1, "floor($0 + 0.5)", |[a, ..]| (a + 0.5).floor()),
    Func("sqrt", 1, "sqrt(max($0, 0.0))", |[a, ..]| a.max(0.0).sqrt()),
    Func("exp", 1, "exp($0)", |[a, ..]| a.exp()),
    Func("ln", 1, "f_ln($0)", |[a, ..]| if a > 0.0 { a.ln() } else { 0.0 }),
    Func("log10", 1, "(f_ln($0) * 0.4342945)", |[a, ..]| if a > 0.0 { a.log10() } else { 0.0 }),
    Func("sin", 1, "sin($0)", |[a, ..]| a.sin()),
    Func("cos", 1, "cos($0)", |[a, ..]| a.cos()),
    Func("asinh", 1, "asinh($0)", |[a, ..]| a.asinh()),
    Func("pow", 2, "f_pow($0, $1)", |[a, b, _]| pow(a, b)),
    Func("clamp", 3, "min(max($0, $1), $2)", |[a, b, c]| a.max(b).min(c)),
    Func("mix", 3, "($0 * (1.0 - $2) + $1 * $2)", |[a, b, c]| a * (1.0 - c) + b * c),
    Func("iif", 3, "select($2, $1, $0 != 0.0)", |[a, b, c]| if a != 0.0 { b } else { c }),
    Func("mtf", 2, "f_mtf($0, $1)", |[m, x, _]| {
        let x = x.clamp(0.0, 1.0);
        div((m - 1.0) * x, (2.0 * m - 1.0) * x - m)
    }),
    Func("+", 2, "($0 + $1)", |[a, b, _]| a + b),
    Func("-", 2, "($0 - $1)", |[a, b, _]| a - b),
    Func("*", 2, "($0 * $1)", |[a, b, _]| a * b),
    Func("/", 2, "f_div($0, $1)", |[a, b, _]| div(a, b)),
    Func("%", 2, "($0 - $1 * floor(f_div($0, $1)))", |[a, b, _]| a - b * div(a, b).floor()),
    Func("^", 2, "f_pow($0, $1)", |[a, b, _]| pow(a, b)),
    Func("neg", 1, "(-$0)", |[a, ..]| -a),
    Func("!", 1, "select(0.0, 1.0, $0 == 0.0)", |[a, ..]| truth(a == 0.0)),
    Func("<=", 2, "select(0.0, 1.0, $0 <= $1)", |[a, b, _]| truth(a <= b)),
    Func(">=", 2, "select(0.0, 1.0, $0 >= $1)", |[a, b, _]| truth(a >= b)),
    Func("==", 2, "select(0.0, 1.0, $0 == $1)", |[a, b, _]| truth(a == b)),
    Func("!=", 2, "select(0.0, 1.0, $0 != $1)", |[a, b, _]| truth(a != b)),
    Func("<", 2, "select(0.0, 1.0, $0 < $1)", |[a, b, _]| truth(a < b)),
    Func(">", 2, "select(0.0, 1.0, $0 > $1)", |[a, b, _]| truth(a > b)),
    Func("&&", 2, "select(0.0, 1.0, $0 != 0.0 && $1 != 0.0)", |[a, b, _]| truth(a != 0.0 && b != 0.0)),
    Func("||", 2, "select(0.0, 1.0, $0 != 0.0 || $1 != 0.0)", |[a, b, _]| truth(a != 0.0 || b != 0.0)),
];
const OPERATORS: usize = 19;

fn div(a: f32, b: f32) -> f32 {
    if b == 0.0 { 0.0 } else { a / b }
}
fn pow(a: f32, b: f32) -> f32 {
    match a {
        _ if b == 0.0 => 1.0,
        _ if b == 2.0 => a * a,
        0.0 => 0.0,
        _ if a > 0.0 => a.powf(b),
        _ if b.floor() != b => 0.0,
        _ => (-a).powf(b) * if b.rem_euclid(2.0) == 1.0 { -1.0 } else { 1.0 },
    }
}
const HELPERS: &str = "
fn f_div(a: f32, b: f32) -> f32 { if (b == 0.0) { return 0.0; } return a / b; }
fn f_ln(a: f32) -> f32 { if (a <= 0.0) { return 0.0; } return log(a); }
fn f_mtf(m: f32, v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0);
    return f_div((m - 1.0) * x, (2.0 * m - 1.0) * x - m);
}
fn f_pow(a: f32, b: f32) -> f32 {
    if (b == 0.0) { return 1.0; }
    if (b == 2.0) { return a * a; }
    if (a == 0.0) { return 0.0; }
    if (a > 0.0) { return pow(a, b); }
    if (floor(b) != b) { return 0.0; }
    let r = pow(-a, b);
    return select(r, -r, b - 2.0 * floor(b * 0.5) == 1.0);
}
";

#[derive(Clone, Debug, PartialEq)]
enum Op {
    Number(f32),
    Var(Var),
    /// Index in `FUNCS`, and the operations that give the arguments.
    Call(usize, [usize; 3]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr(Vec<Op>);

const MAX_TEXT: usize = 2000;
const MAX_DEPTH: usize = 48;

fn func(name: &str) -> usize {
    FUNCS.iter().position(|f| f.0 == name).expect("a function in the table")
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    ops: Vec<Op>,
    depth: usize,
}

type Parsed<T> = Result<T, String>;

impl Parser<'_> {
    fn rest(&mut self) -> &str {
        let rest = &self.text[self.at..];
        self.at += rest.len() - rest.trim_start().len();
        &self.text[self.at..]
    }

    fn eat(&mut self, what: &str) -> bool {
        let found = self.rest().starts_with(what);
        self.at += if found { what.len() } else { 0 };
        found
    }

    fn wrong(&mut self) -> String {
        match self.rest().chars().next() {
            Some(c) => format!("unexpected \"{c}\" at character {}", self.text[..self.at].chars().count() + 1),
            None => "the expression is not finished".into(),
        }
    }

    fn push(&mut self, op: Op) -> usize {
        self.ops.push(op);
        self.ops.len() - 1
    }
    fn call(&mut self, name: &str, args: &[usize]) -> usize {
        let mut a = [args[0]; 3];
        a[..args.len()].copy_from_slice(args);
        self.push(Op::Call(func(name), a))
    }

    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        if self.depth == MAX_DEPTH {
            return Err("the expression is nested too deeply".into());
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    fn expression(&mut self) -> Parsed<usize> {
        self.deeper(|p| {
            let cond = p.binary(0)?;
            if !p.eat("?") {
                return Ok(cond);
            }
            let yes = p.expression()?;
            if !p.eat(":") {
                return Err(p.wrong());
            }
            let no = p.expression()?;
            Ok(p.call("iif", &[cond, yes, no]))
        })
    }

    /// Binary operators, weakest first. Operators of one level work from left to right.
    fn binary(&mut self, level: usize) -> Parsed<usize> {
        const LEVELS: [&[&str]; 5] =
            [&["||"], &["&&"], &["<=", ">=", "==", "!=", "<", ">"], &["+", "-"], &["*", "/", "%"]];
        let Some(names) = LEVELS.get(level) else { return self.unary() };
        let mut left = self.binary(level + 1)?;
        while let Some(name) = names.iter().find(|n| self.eat(n)) {
            let right = self.binary(level + 1)?;
            left = self.call(name, &[left, right]);
        }
        Ok(left)
    }

    fn unary(&mut self) -> Parsed<usize> {
        self.deeper(|p| {
            for (sign, name) in [("-", "neg"), ("!", "!")] {
                if p.eat(sign) {
                    let v = p.unary()?;
                    return Ok(p.call(name, &[v]));
                }
            }
            if p.eat("+") {
                return p.unary();
            }
            let base = p.atom()?;
            if !p.eat("^") {
                return Ok(base);
            }
            let power = p.unary()?; // so 2^-1 works, and a^b^c is a^(b^c)
            Ok(p.call("^", &[base, power]))
        })
    }

    fn atom(&mut self) -> Parsed<usize> {
        if self.eat("(") {
            let v = self.expression()?;
            return if self.eat(")") { Ok(v) } else { Err(self.wrong()) };
        }
        let rest = self.rest();
        let first = rest.chars().next().unwrap_or(' ');
        if first.is_ascii_digit() || first == '.' {
            let b = rest.as_bytes();
            let digits = |mut i: usize| {
                while b.get(i).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
                    i += 1;
                }
                i
            };
            let mut end = digits(0);
            if matches!(b.get(end), Some(b'e' | b'E')) {
                let sign = matches!(b.get(end + 1), Some(b'+' | b'-')) as usize;
                if b.get(end + 1 + sign).is_some_and(u8::is_ascii_digit) {
                    end = digits(end + 1 + sign);
                }
            }
            let word = rest[..end].to_owned();
            let v = word.parse::<f32>().ok().filter(|v| v.is_finite());
            self.at += end;
            return Ok(self.push(Op::Number(v.ok_or(format!("\"{word}\" is not a number"))?)));
        }
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.').unwrap_or(rest.len());
        let word = rest[..end].to_ascii_lowercase();
        if word.is_empty() {
            return Err(self.wrong());
        }
        self.at += end;
        if let Some(i) = FUNCS[..OPERATORS].iter().position(|f| f.0 == word) {
            return self.arguments(i);
        }
        if word == "pi" {
            return Ok(self.push(Op::Number(std::f32::consts::PI)));
        }
        let var = variable(&word).ok_or_else(|| format!("\"{word}\" is not a known name"))?;
        Ok(self.push(Op::Var(var)))
    }

    fn arguments(&mut self, i: usize) -> Parsed<usize> {
        let Func(name, count, ..) = FUNCS[i];
        if !self.eat("(") {
            return Err(format!("{name} needs its values in brackets"));
        }
        let mut args = vec![self.expression()?];
        while self.eat(",") {
            args.push(self.expression()?);
        }
        if !self.eat(")") {
            return Err(self.wrong());
        }
        // min and max take any number of values.
        let many = matches!(name, "min" | "max") && args.len() > 2;
        if args.len() != count && !many {
            return Err(format!("{name} takes {count} value{}, not {}", if count == 1 { "" } else { "s" }, args.len()));
        }
        if many {
            return Ok(args.into_iter().reduce(|a, b| self.call(name, &[a, b])).unwrap());
        }
        Ok(self.call(name, &args))
    }
}

fn variable(word: &str) -> Option<Var> {
    let channel = |c: &str| ["r", "g", "b"].iter().position(|n| *n == c);
    if let Some(i) = ["x", "y", "w", "h"].iter().position(|n| *n == word) {
        return Some(Var::Place(i));
    }
    if word == "v" {
        return Some(Var::Same(0));
    }
    if let Some(c) = channel(word) {
        return Some(Var::Channel(0, c));
    }
    let (input, part) = word.split_once('.').map_or((word, None), |(a, b)| (a, Some(b)));
    let input = ["in1", "in2", "in3"].iter().position(|n| *n == input)?;
    match part {
        None => Some(Var::Same(input)),
        Some(p) => Some(Var::Channel(input, channel(p)?)),
    }
}

impl Expr {
    pub fn parse(text: &str) -> Parsed<Self> {
        if text.len() > MAX_TEXT {
            return Err(format!("the expression is longer than {MAX_TEXT} characters"));
        }
        let mut p = Parser { text, at: 0, ops: vec![], depth: 0 };
        let last = p.expression()?;
        if !p.rest().is_empty() {
            return Err(p.wrong());
        }
        debug_assert_eq!(last, p.ops.len() - 1);
        Ok(Self(p.ops))
    }

    pub fn eval(&self, var: &dyn Fn(Var) -> Option<f32>) -> Parsed<f32> {
        let mut t: Vec<f32> = Vec::with_capacity(self.0.len());
        for op in &self.0 {
            t.push(match op {
                Op::Number(v) => *v,
                Op::Var(v) => var(*v).ok_or("pixel values are not available here")?,
                Op::Call(f, a) => FUNCS[*f].3(a.map(|i| t[i])),
            });
        }
        Ok(*t.last().unwrap())
    }

    /// The body of a shader function. Numbers go to `args`, so changing one needs no new shader.
    fn shader(&self, args: &mut Vec<f32>) -> String {
        let mut s = String::new();
        for (i, op) in self.0.iter().enumerate() {
            let code = match op {
                Op::Number(v) => {
                    args.push(*v);
                    format!("args[{}]", args.len() - 1)
                }
                Op::Var(Var::Same(n)) => format!("in{n}[c]"),
                Op::Var(Var::Channel(n, c)) => format!("in{n}[{c}]"),
                Op::Var(Var::Place(n)) => format!("place[{n}]"),
                Op::Call(f, a) => {
                    (0..3).fold(FUNCS[*f].2.to_owned(), |code, k| code.replace(&format!("${k}"), &format!("t{}", a[k])))
                }
            };
            let _ = writeln!(s, "    let t{i} = {code};");
        }
        s + &format!("    return t{};\n", self.0.len() - 1)
    }
}

/// A number typed by the user, where `v` is the current value.
pub fn number(text: &str, current: f32) -> Parsed<f32> {
    let v = Expr::parse(text)?.eval(&|v| (v == Var::Same(0)).then_some(current))?;
    if v.is_finite() { Ok(v) } else { Err("the result is too large".into()) }
}

/// What a Pixel Math expression writes.
#[derive(Clone, Debug, PartialEq)]
pub enum Program {
    /// One expression for every channel.
    All(Expr),
    /// One for each channel that is assigned. The others keep their values.
    Channels([Option<Expr>; 3]),
    /// `K = …`: a mono image.
    Mono(Expr),
}

impl Program {
    pub fn parse(text: &str) -> Parsed<Self> {
        if text.chars().any(char::is_control) {
            return Err("the expression must be one line".into());
        }
        let mut channels = [const { None }; 3];
        let parts: Vec<&str> = text.split(';').filter(|s| !s.trim().is_empty()).collect();
        let mut mono = None;
        for part in &parts {
            // A single "=" assigns; "==", "<=", ">=" and "!=" compare.
            let name = part.split('=').next().unwrap();
            let assigns =
                part.len() > name.len() && !part[name.len() + 1..].starts_with('=') && !name.ends_with(['<', '>', '!']);
            if !assigns {
                if parts.len() > 1 {
                    return Err("with several parts, each one must assign R, G or B".into());
                }
                return Ok(Self::All(Expr::parse(part)?));
            }
            let expr = Expr::parse(&part[name.len() + 1..])?;
            let name = name.trim().to_ascii_lowercase();
            let slot = match name.as_str() {
                "r" => &mut channels[0],
                "g" => &mut channels[1],
                "b" => &mut channels[2],
                "k" => &mut mono,
                _ => return Err(format!("\"{name}\" cannot be assigned, only R, G, B or K")),
            };
            if slot.replace(expr).is_some() {
                return Err(format!("{} is assigned twice", name.to_uppercase()));
            }
        }
        match mono {
            Some(k) if parts.len() == 1 => Ok(Self::Mono(k)),
            Some(_) => Err("K makes a mono image, so it must be the only part".into()),
            None if parts.is_empty() => Err("the expression is empty".into()),
            None => Ok(Self::Channels(channels)),
        }
    }

    fn parts(&self) -> Vec<(usize, &Expr)> {
        match self {
            Self::All(e) | Self::Mono(e) => vec![(0, e)],
            Self::Channels(c) => c.iter().enumerate().filter_map(|(i, e)| Some((i, e.as_ref()?))).collect(),
        }
    }

    pub fn uses(&self, input: usize) -> bool {
        let reads = |op: &Op| matches!(op, Op::Var(Var::Same(n) | Var::Channel(n, _)) if *n == input);
        self.parts().iter().any(|(_, e)| e.0.iter().any(reads))
    }

    /// Channels of the result, when the widest input that is read has `c`.
    pub fn channels(&self, c: u32) -> u32 {
        match self {
            Self::All(_) => c,
            Self::Channels([_, None, None]) => c,
            Self::Channels(_) => 3,
            Self::Mono(_) => 1,
        }
    }

    /// Number of operations, for judging the cost.
    pub fn len(&self) -> usize {
        self.parts().iter().map(|(_, e)| e.0.len()).sum()
    }

    /// Shader code to go after `kernels.wgsl`. Appends the numbers it uses to `args`, which must
    /// start with the preview scale and the full image size.
    pub fn shader(&self, args: &mut Vec<f32>) -> String {
        let call = |i: usize, c: usize| format!("e{i}({c}u, in0, in1, in2, place)");
        let mut s = HELPERS.to_owned();
        let mut body = String::new();
        let mut dry = "in0";
        for (i, e) in self.parts() {
            let _ = write!(
                s,
                "fn e{i}(c: u32, in0: vec3f, in1: vec3f, in2: vec3f, place: vec4f) -> f32 {{\n{}}}\n",
                e.shader(args)
            );
            body += &match self {
                Self::All(_) => format!("    o = vec3f({}, {}, {});\n", call(i, 0), call(i, 1), call(i, 2)),
                Self::Channels(_) => format!("    o[{i}] = {};\n", call(i, i)),
                Self::Mono(_) => {
                    dry = "vec3f((in0.x + in0.y + in0.z) / 3.0)";
                    format!("    o = vec3f({});\n", call(i, 0))
                }
            };
        }
        s + &format!(
            "@compute @workgroup_size(8, 8)
fn math_main(@builtin(global_invocation_id) id: vec3u) {{
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) {{ return; }}
    let in0 = load_src(p);
    let in1 = load_other(p);
    let in2 = load_third(p);
    let place = vec4f((vec2f(p) + 0.5) * args[0] - 0.5, args[1], args[2]);
    var o = in0;
{body}    store(p, blend_in({dry}, o, p));
}}
"
        )
    }
}

/// For the console and the tooltip of the expression field.
pub fn syntax() -> Vec<String> {
    let names: Vec<_> = FUNCS[..OPERATORS].iter().map(|f| f.0).collect();
    vec![
        "One expression changes every channel: v * 1.5 + 0.01".into(),
        "Or set channels: R = in1; G = min(G, (R + B) / 2). Channels that are not set stay as they are.".into(),
        "K = max(R, G, B) makes a mono image, which can be used as a mask.".into(),
        "v or in1: the same channel of input 1. in2, in3: of the other inputs.".into(),
        "R, G, B: channels of input 1. in2.r, in3.b: channels of the other inputs.".into(),
        "x, y: pixel position. w, h: image size. pi. All names work in upper and lower case.".into(),
        "+ - * / % ^   < <= > >= == !=   && || !   a ? b : c".into(),
        format!("Functions: {}", names.join(" ")),
        "Where there is no real result, such as x / 0 or sqrt(-1), the result is 0.".into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(s: &str) -> f32 {
        let var = |v| match v {
            Var::Same(n) => Some(0.5 + n as f32),
            Var::Channel(n, c) => Some((n * 10 + c) as f32),
            Var::Place(n) => Some([3.0, 4.0, 100.0, 50.0][n]),
        };
        Expr::parse(s).unwrap_or_else(|e| panic!("{s}: {e}")).eval(&var).unwrap()
    }

    #[test]
    fn operators_bind_as_usual() {
        for (s, want) in [
            ("1 + 2 * 3", 7.0),
            ("(1 + 2) * 3", 9.0),
            ("10 - 3 - 2", 5.0),
            ("16 / 4 / 2", 2.0),
            ("-2 ^ 2", -4.0),
            ("2 ^ 3 ^ 2", 512.0),
            ("2 ^ -1", 0.5),
            ("(-2) ^ 3", -8.0),
            ("-7 % 3", 2.0),
            ("1 < 2 && 2 <= 2 || 0", 1.0),
            ("!(3 == 3)", 0.0),
            ("v > 0.2 ? 5 : 6", 5.0),
            ("0 ? 1 : 0 ? 2 : 3", 3.0),
            ("1.5e-1 + .5 + 2E2", 200.65),
            ("min(3, 1, 2) + max(1, 4)", 5.0),
            ("in2 + IN3.b + G", 1.5 + 22.0 + 1.0),
            ("x + y * w - h", 353.0),
            ("mix(2, 4, 0.25)", 2.5),
            ("clamp(7, 0, 1) + iif(0, 1, 2)", 3.0),
            ("mtf(0.25, 0.25)", 0.5),
            ("log10(1000)", 3.0),
            ("round(2.5) + floor(-0.5) + sign(-3)", 1.0),
        ] {
            assert!((eval(s) - want).abs() < 1e-4, "{s} = {}, not {want}", eval(s));
        }
    }

    #[test]
    fn no_real_result_gives_zero() {
        for s in ["1 / 0", "0 / 0", "sqrt(-1)", "ln(0)", "ln(-1)", "(-8) ^ 0.5", "0 ^ -1", "5 % 0 - 5", "mtf(0, 0)"] {
            assert_eq!(eval(s), 0.0, "{s}");
        }
    }

    #[test]
    fn mistakes_are_explained() {
        for (s, part) in [
            ("", "not finished"),
            ("1 +", "not finished"),
            ("(1", "not finished"),
            ("1 2", "unexpected \"2\" at character 3"),
            ("é", "unexpected \"é\""),
            ("foo + 1", "\"foo\" is not a known name"),
            ("in4", "not a known name"),
            ("in2.x", "not a known name"),
            ("1.2.3", "not a number"),
            ("1e99", "not a number"),
            ("sqrt 4", "brackets"),
            ("sqrt(1, 2)", "takes 1 value, not 2"),
            ("min(1)", "takes 2 values"),
            ("1 ? 2", "not finished"),
        ] {
            let e = Expr::parse(s).unwrap_err();
            assert!(e.contains(part), "{s}: {e}");
        }
        let deep = format!("{}1{}", "(".repeat(900), ")".repeat(900));
        assert!(Expr::parse(&deep).unwrap_err().contains("deeply"));
        assert!(Expr::parse(&"-".repeat(1900)).unwrap_err().contains("deeply"));
        assert!(Expr::parse(&"1+".repeat(1500)).unwrap_err().contains("longer"));
        assert!(Expr::parse(&("1+".repeat(990) + "1")).is_ok());
    }

    #[test]
    fn programs_assign_channels() {
        let p = |s: &str| Program::parse(s);
        assert!(matches!(p("v * 2"), Ok(Program::All(_))));
        assert!(matches!(p("R == G"), Ok(Program::All(_))));
        assert!(matches!(p("R <= G"), Ok(Program::All(_))));
        assert!(matches!(p("G = min(G, (R + B) / 2)"), Ok(Program::Channels([None, Some(_), None]))));
        assert!(matches!(p("r = in1; G=in2 ;b = in3;"), Ok(Program::Channels([Some(_), Some(_), Some(_)]))));
        assert!(matches!(p("K = R >= 0.5"), Ok(Program::Mono(_))));
        assert!(p("R = 1").unwrap().channels(1) == 1 && p("G = 1").unwrap().channels(1) == 3);
        for bad in ["", ";", "v; R = 1", "R = 1; R = 2", "K = 1; R = 2", "x = 1", "R = ", "R = 1\nG = 2", "= 1"] {
            assert!(p(bad).is_err(), "{bad:?} was accepted");
        }
        assert!(p("in2 + 1").unwrap().uses(1) && !p("in2 + 1").unwrap().uses(0));
    }

    #[test]
    fn numbers_can_build_on_the_current_value() {
        assert_eq!(number("v + 0.5", 1.0), Ok(1.5));
        assert_eq!(number("2 ^ 3", 0.0), Ok(8.0));
        assert!(number("in2", 0.0).is_err());
        assert!(number("exp(1000)", 0.0).is_err());
    }
}
