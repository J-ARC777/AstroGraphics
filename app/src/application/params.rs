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
    /// A Pixel Math program.
    Expr(String),
}

pub enum ParamKind {
    Float {
        min: f32,
        max: f32,
        default: f32,
        decimals: usize,
        /// The useful values are close to zero, so the slider gives those more room.
        dark: bool,
    },
    Choice(&'static [&'static str]),
    Open,
    Save,
    Curve,
    /// A curve over the hue circle. One half changes nothing.
    Hue,
    Expr,
}

pub struct Param {
    pub name: &'static str,
    pub kind: ParamKind,
}

impl Param {
    pub fn default(&self) -> Value {
        match self.kind {
            ParamKind::Float { default, .. } => Value::Float(default),
            ParamKind::Choice(_) => Value::Choice(0),
            ParamKind::Open | ParamKind::Save => Value::Path(PathBuf::new()),
            ParamKind::Curve => Value::Curve(vec![[0.0, 0.0], [1.0, 1.0]]),
            ParamKind::Hue => Value::Curve(vec![[0.0, 0.5], [1.0, 0.5]]),
            ParamKind::Expr => Value::Expr("v".into()),
        }
    }

    pub fn check(&self, v: &Value) -> Result<(), String> {
        let ok = match (&self.kind, v) {
            (ParamKind::Float { min, max, .. }, Value::Float(v)) => {
                return if (min..=max).contains(&v) {
                    Ok(())
                } else {
                    Err(format!("{} goes from {min} to {max}", self.name))
                };
            }
            (ParamKind::Choice(o), Value::Choice(i)) => *i < o.len(),
            (ParamKind::Open | ParamKind::Save, Value::Path(_)) => true,
            (ParamKind::Curve | ParamKind::Hue, Value::Curve(p)) => {
                (2..=MAX_POINTS).contains(&p.len())
                    && p.iter().flatten().all(|v| v.is_finite())
                    && p.windows(2).all(|q| q[1][0] > q[0][0])
            }
            (ParamKind::Expr, Value::Expr(s)) => return Program::parse(s).map(|_| ()),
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

    /// Reads what [`Param::show`] writes. `number` reads a number.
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
            ParamKind::Open | ParamKind::Save => Value::Path(bare.into()),
            ParamKind::Expr => Value::Expr(bare.into()),
            ParamKind::Curve | ParamKind::Hue => {
                let point = |p: &str| {
                    let (x, y) = p.split_once(',')?;
                    Some([x.parse().ok()?, y.parse().ok()?])
                };
                let points: Option<Vec<_>> = bare.split_whitespace().map(point).collect();
                Value::Curve(points.ok_or("a curve is a list of points, such as 0,0 0.5,0.6 1,1")?)
            }
        };
        self.check(&value)?;
        Ok(value)
    }
}

/// Most points of a curve.
pub const MAX_POINTS: usize = 16;

pub const fn float(name: &'static str, min: f32, max: f32, default: f32, decimals: usize) -> Param {
    Param { name, kind: ParamKind::Float { min, max, default, decimals, dark: false } }
}
/// A number whose useful values are close to zero, as in linear data.
pub const fn dark(name: &'static str, min: f32, max: f32, default: f32, decimals: usize) -> Param {
    Param { name, kind: ParamKind::Float { min, max, default, decimals, dark: true } }
}
/// The first option is the default.
pub const fn choice(name: &'static str, options: &'static [&'static str]) -> Param {
    Param { name, kind: ParamKind::Choice(options) }
}
pub const fn param(name: &'static str, kind: ParamKind) -> Param {
    Param { name, kind }
}
pub const OFF_ON: &[&str] = &["Off", "On"];
