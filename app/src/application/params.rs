//! The parameter library: every type of value a node can have, with its range, default, check and text form.
//! A node only names its parameters. `ui/props.rs` draws them, and the graph saves and undoes them.
use std::path::PathBuf;

use crate::application::graph::expr::Program;

#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Float(f32),
    Choice(usize),
    Path(PathBuf),
    /// Control points, sorted by x.
    Curve(Vec<[f32; 2]>),
    /// A Pixel Math program, or a name.
    Expr(String),
}

pub enum ParamKind {
    Float {
        min: f32,
        max: f32,
        default: f32,
        decimals: usize,
        scale: Scale,
        /// What project files may hold. Older versions had wider sliders, and their values still count.
        loads: [f32; 2],
    },
    Choice(&'static [&'static str]),
    /// A file to read.
    Open,
    /// Where files go.
    Folder,
    /// A file name.
    Name,
    Curve,
    /// A curve over the hue circle. One half changes nothing.
    Hue,
    Expr,
    /// A square of numbers with an odd side, rows apart by `;`. See [`grid`].
    Numbers,
    /// The name of an option of some choice.
    Option,
    /// Any words, in one line.
    Text,
}

/// How a slider spreads out its values.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scale {
    Even,
    /// The useful values are close to zero, as in linear data.
    Dark,
    /// Much room at the low end, and a far high end.
    Wide,
    /// A factor: twice as much is as far from 1 as half as much. The range must be above 0.
    Factor,
    /// Around a circle, with the first value in the middle: a hue from 0 to 360 has red there and cyan at the ends.
    Hue,
}

/// The colors a slider shows along its length.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Colors {
    None,
    /// The value is a hue.
    Hue,
    /// The value turns a hue. That is red, or halfway between the parameters this many and one more after it.
    Shift(Option<usize>),
    /// From one color through grey to the other.
    Ends(u32, u32),
}

/// How much more room the dark end gets than the bright one.
const DARK: f32 = 1000.0;

impl Scale {
    /// Where a value is on the slider, from 0 to 1.
    pub fn place(self, v: f32, min: f32, max: f32) -> f32 {
        let t = if max > min { ((v - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
        match self {
            Scale::Even => t,
            Scale::Dark => (t * DARK).ln_1p() / DARK.ln_1p(),
            Scale::Wide => t.sqrt().sqrt(),
            Scale::Factor => (v.clamp(min, max) / min).ln() / (max / min).ln(),
            Scale::Hue if max > min => ((v - min) / (max - min) + 0.5).rem_euclid(1.0),
            Scale::Hue => 0.5,
        }
    }
    pub fn value(self, t: f32, min: f32, max: f32) -> f32 {
        let t = match self {
            Scale::Factor => return min * (max / min).powf(t),
            Scale::Even => t,
            Scale::Dark => (t * DARK.ln_1p()).exp_m1() / DARK,
            Scale::Wide => t * t * t * t,
            Scale::Hue => (t + 0.5).rem_euclid(1.0),
        };
        min + (max - min) * t
    }
}

pub struct Param {
    pub name: &'static str,
    pub kind: ParamKind,
    /// The option that a new node has.
    first: usize,
    pub colors: Colors,
    /// What it does, in a sentence. Shows over its name and in the documentation.
    pub tip: &'static str,
}

impl Param {
    pub fn default(&self) -> Value {
        match self.kind {
            ParamKind::Float { default, .. } => Value::Float(default),
            ParamKind::Choice(_) => Value::Choice(self.first),
            ParamKind::Open | ParamKind::Folder => Value::Path(PathBuf::new()),
            ParamKind::Name | ParamKind::Option | ParamKind::Text => Value::Expr(String::new()),
            ParamKind::Curve => Value::Curve(vec![[0.0, 0.0], [1.0, 1.0]]),
            ParamKind::Hue => Value::Curve(vec![[0.0, 0.5], [1.0, 0.5]]),
            ParamKind::Expr => Value::Expr("v".into()),
            ParamKind::Numbers => Value::Expr("0 -1 0; -1 5 -1; 0 -1 0".into()),
        }
    }

    pub const fn first(mut self, option: usize) -> Self {
        self.first = option;
        self
    }

    pub const fn tip(mut self, tip: &'static str) -> Self {
        self.tip = tip;
        self
    }

    /// A hue: the slider shows the colors, and red is in its middle.
    pub const fn hue(mut self) -> Self {
        if let ParamKind::Float { scale, .. } = &mut self.kind {
            *scale = Scale::Hue;
        }
        self.colors = Colors::Hue;
        self
    }
    /// A turn of hues, around red or around the middle of the parameters `start` and one more after this one.
    pub const fn shift(mut self, start: Option<usize>) -> Self {
        self.colors = Colors::Shift(start);
        self
    }
    /// From one color at the low end to another at the high end.
    pub const fn ends(mut self, low: u32, high: u32) -> Self {
        self.colors = Colors::Ends(low, high);
        self
    }

    /// What project files may hold from before the range of the slider got smaller.
    pub const fn was(mut self, min: f32, max: f32) -> Self {
        if let ParamKind::Float { loads, .. } = &mut self.kind {
            *loads = [min, max];
        }
        self
    }

    /// Whether a command may set this value.
    pub fn check(&self, v: &Value) -> Result<(), String> {
        match (&self.kind, v) {
            (ParamKind::Float { min, max, .. }, Value::Float(v)) if !(min..=max).contains(&v) => {
                Err(format!("{} goes from {min} to {max}", self.name))
            }
            _ => self.check_loaded(v),
        }
    }

    /// Whether a project may hold this value.
    pub fn check_loaded(&self, v: &Value) -> Result<(), String> {
        let ok = match (&self.kind, v) {
            (ParamKind::Float { min, max, loads: [a, b], .. }, Value::Float(v)) => {
                return if (min.min(*a)..=max.max(*b)).contains(v) {
                    Ok(())
                } else {
                    Err(format!("{} goes from {min} to {max}", self.name))
                };
            }
            (ParamKind::Choice(o), Value::Choice(i)) => *i < o.len(),
            (ParamKind::Open | ParamKind::Folder, Value::Path(_)) => true,
            (ParamKind::Name, Value::Expr(s)) if !s.chars().all(in_name) => {
                return Err("a file name cannot have any of these: < > : \" / \\ | ? *".into());
            }
            (ParamKind::Name, Value::Expr(_)) => true,
            (ParamKind::Option | ParamKind::Text, Value::Expr(s)) => {
                !s.contains('"') && !s.chars().any(char::is_control)
            }
            (ParamKind::Curve | ParamKind::Hue, Value::Curve(p)) => {
                (2..=MAX_POINTS).contains(&p.len())
                    && p.iter().flatten().all(|v| v.is_finite())
                    && p.windows(2).all(|q| q[1][0] > q[0][0])
            }
            (ParamKind::Expr, Value::Expr(s)) => return Program::parse(s).map(|_| ()),
            (ParamKind::Numbers, Value::Expr(s)) => return grid(s).map(|_| ()),
            _ => false,
        };
        if ok { Ok(()) } else { Err(format!("that value is not valid for {}", self.name)) }
    }

    /// The value as the console and project files show it.
    pub fn show(&self, v: &Value) -> String {
        match (v, &self.kind) {
            (Value::Float(v), _) => format!("{v}"),
            (Value::Choice(i), ParamKind::Choice(o)) => o[*i].to_lowercase(),
            (Value::Choice(i), _) => format!("{i}"),
            (Value::Path(p), _) => format!("\"{}\"", p.display()),
            (Value::Curve(c), _) => c.iter().map(|[x, y]| format!("{x},{y}")).collect::<Vec<_>>().join(" "),
            (Value::Expr(s), _) => format!("\"{s}\""),
        }
    }

    /// Reads what [`Param::show`] writes. The range is that of project files; the command checks its own. `number` reads a number.
    pub fn read(&self, text: &str, number: &dyn Fn(&str) -> Result<f32, String>) -> Result<Value, String> {
        let text = text.trim();
        let bare = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text);
        let value = match self.kind {
            ParamKind::Float { .. } => Value::Float(number(text)?),
            ParamKind::Choice(o) => Value::Choice(
                o.iter()
                    .position(|n| n.eq_ignore_ascii_case(bare))
                    .ok_or_else(|| format!("{} is one of: {}", self.name, o.join(", ").to_lowercase()))?,
            ),
            ParamKind::Open | ParamKind::Folder => Value::Path(bare.into()),
            ParamKind::Expr | ParamKind::Numbers | ParamKind::Name | ParamKind::Option | ParamKind::Text => {
                Value::Expr(bare.into())
            }
            ParamKind::Curve | ParamKind::Hue => {
                let point = |p: &str| {
                    let (x, y) = p.split_once(',')?;
                    Some([x.parse().ok()?, y.parse().ok()?])
                };
                let points: Option<Vec<_>> = bare.split_whitespace().map(point).collect();
                Value::Curve(points.ok_or("a curve is a list of points, such as 0,0 0.5,0.6 1,1")?)
            }
        };
        self.check_loaded(&value)?;
        Ok(value)
    }
}

/// The largest side of a square of numbers.
pub const MOST_NUMBERS: usize = 15;

/// Reads a square of numbers, such as `1 2 1; 2 4 2; 1 2 1`. Returns its side and the numbers, row by row.
pub fn grid(text: &str) -> Result<(usize, Vec<f32>), String> {
    let rows: Vec<&str> = text.split([';', '\n']).map(str::trim).filter(|r| !r.is_empty()).collect();
    let side = rows.len();
    let mut out = vec![];
    for row in &rows {
        let numbers: Vec<f32> = (row.split([' ', ',', '\t']).filter(|w| !w.is_empty()))
            .map(|w| w.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or(format!("\"{w}\" is not a number")))
            .collect::<Result<_, _>>()?;
        if numbers.len() != side {
            return Err(format!("every row needs {side} numbers, as many as there are rows"));
        }
        out.extend(numbers);
    }
    if side.is_multiple_of(2) || side > MOST_NUMBERS {
        return Err(format!("the square needs 1, 3, 5 … {MOST_NUMBERS} rows, with ; between them"));
    }
    Ok((side, out))
}

/// Whether Windows allows it in the name of a file.
pub fn in_name(c: char) -> bool {
    !c.is_control() && !"<>:\"/\\|?*".contains(c)
}

/// Most points of a curve.
pub const MAX_POINTS: usize = 16;

pub const fn float(name: &'static str, min: f32, max: f32, default: f32, decimals: usize) -> Param {
    scaled(name, min, max, default, decimals, Scale::Even)
}
/// A number whose useful values are close to zero, as in linear data.
pub const fn dark(name: &'static str, min: f32, max: f32, default: f32, decimals: usize) -> Param {
    scaled(name, min, max, default, decimals, Scale::Dark)
}
pub const fn scaled(name: &'static str, min: f32, max: f32, default: f32, decimals: usize, scale: Scale) -> Param {
    param(name, ParamKind::Float { min, max, default, decimals, scale, loads: [min, max] })
}
/// The first option is the default, or the one that [`Param::first`] names.
pub const fn choice(name: &'static str, options: &'static [&'static str]) -> Param {
    param(name, ParamKind::Choice(options))
}
pub const fn param(name: &'static str, kind: ParamKind) -> Param {
    Param { name, kind, first: 0, colors: Colors::None, tip: "" }
}
/// Words, which are none at first.
pub const fn text(name: &'static str) -> Param {
    param(name, ParamKind::Text)
}
/// The farthest that a number of a data node goes. The user sets its real range.
pub const FAR: f32 = 1e6;
pub const OFF_ON: &[&str] = &["Off", "On"];
