use std::fmt;
use std::rc::Rc;

use super::syntax::Op;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Undef,
    Bool(bool),
    Num(f64),
    Str(Rc<str>),
    List(Rc<Vec<Value>>),
    Range(f64, f64, f64),
}

const MAX_RANGE: f64 = 100_000.0;

impl Value {
    pub fn list(values: Vec<Value>) -> Self {
        Self::List(Rc::new(values))
    }

    pub fn text(value: &str) -> Self {
        Self::Str(value.into())
    }

    pub fn truthy(&self) -> bool {
        match self {
            Self::Undef => false,
            Self::Bool(b) => *b,
            Self::Num(n) => *n != 0.0,
            Self::Str(s) => !s.is_empty(),
            Self::List(v) => !v.is_empty(),
            Self::Range(..) => true,
        }
    }

    pub fn num(&self) -> Option<f64> {
        match self {
            Self::Num(n) if n.is_finite() => Some(*n),
            _ => None,
        }
    }

    pub fn nums(&self) -> Option<Vec<f64>> {
        match self {
            Self::List(v) => v.iter().map(Value::num).collect(),
            _ => None,
        }
    }

    /// The values a `for` loop or `each` walks through.
    pub fn items(&self) -> Result<Vec<Value>, String> {
        match self {
            Self::Undef => Ok(Vec::new()),
            Self::List(v) => Ok(v.to_vec()),
            Self::Str(s) => Ok(s.chars().map(|c| Self::text(&c.to_string())).collect()),
            Self::Range(start, step, end) => {
                let count = ((end - start) / step + 1e-9).floor() + 1.0;
                if *step == 0.0 || !count.is_finite() || count > MAX_RANGE {
                    return Err("this range has too many steps".into());
                }
                Ok((0..count.max(0.0) as usize)
                    .map(|i| Self::Num(start + step * i as f64))
                    .collect())
            }
            single => Ok(vec![single.clone()]),
        }
    }

    pub fn index(&self, at: &Value) -> Value {
        let Some(at) = at.num().filter(|n| *n >= 0.0) else {
            return Self::Undef;
        };
        let at = at as usize;
        match self {
            Self::List(v) => v.get(at).cloned().unwrap_or(Self::Undef),
            Self::Str(s) => s.chars().nth(at).map_or(Self::Undef, |c| Self::text(&c.to_string())),
            Self::Range(start, step, end) => {
                [*start, *step, *end].get(at).map_or(Self::Undef, |n| Self::Num(*n))
            }
            _ => Self::Undef,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Undef => f.write_str("undef"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Num(n) => write!(f, "{}", (n * 1e6).round() / 1e6),
            Self::Str(s) => f.write_str(s),
            Self::List(v) => {
                f.write_str("[")?;
                for (i, item) in v.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str("]")
            }
            Self::Range(a, b, c) => write!(f, "[{a} : {b} : {c}]"),
        }
    }
}

pub fn negate(value: &Value) -> Value {
    match value {
        Value::Num(n) => Value::Num(-n),
        Value::List(v) => Value::list(v.iter().map(negate).collect()),
        _ => Value::Undef,
    }
}

pub fn binary(op: Op, a: &Value, b: &Value) -> Value {
    use Value::{Bool, List, Num, Str, Undef};
    match (op, a, b) {
        (Op::Eq, ..) => Bool(a == b),
        (Op::Ne, ..) => Bool(a != b),
        (Op::And, ..) => Bool(a.truthy() && b.truthy()),
        (Op::Or, ..) => Bool(a.truthy() || b.truthy()),
        (Op::Lt, Num(x), Num(y)) => Bool(x < y),
        (Op::Le, Num(x), Num(y)) => Bool(x <= y),
        (Op::Gt, Num(x), Num(y)) => Bool(x > y),
        (Op::Ge, Num(x), Num(y)) => Bool(x >= y),
        (Op::Lt, Str(x), Str(y)) => Bool(x < y),
        (Op::Le, Str(x), Str(y)) => Bool(x <= y),
        (Op::Gt, Str(x), Str(y)) => Bool(x > y),
        (Op::Ge, Str(x), Str(y)) => Bool(x >= y),
        (Op::Add, Num(x), Num(y)) => Num(x + y),
        (Op::Sub, Num(x), Num(y)) => Num(x - y),
        (Op::Mul, Num(x), Num(y)) => Num(x * y),
        (Op::Div, Num(x), Num(y)) => Num(x / y),
        (Op::Rem, Num(x), Num(y)) => Num(x % y),
        (Op::Pow, Num(x), Num(y)) => Num(x.powf(*y)),
        (Op::Add | Op::Sub, List(x), List(y)) => {
            Value::list(x.iter().zip(y.iter()).map(|(x, y)| binary(op, x, y)).collect())
        }
        (Op::Mul, Num(_), List(y)) => Value::list(y.iter().map(|y| binary(op, a, y)).collect()),
        (Op::Mul | Op::Div, List(x), Num(_)) => {
            Value::list(x.iter().map(|x| binary(op, x, b)).collect())
        }
        (Op::Mul, List(x), List(y)) => multiply(x, y),
        _ => Undef,
    }
}

/// Dot product, or the matrix products OpenSCAD writes with the same operator.
fn multiply(a: &[Value], b: &[Value]) -> Value {
    let is_matrix = |v: &[Value]| matches!(v.first(), Some(Value::List(_)));
    if is_matrix(a) {
        return Value::list(a.iter().map(|row| row_times(row, b)).collect());
    }
    if is_matrix(b) {
        let width = b.iter().map(|row| row.items().map_or(0, |r| r.len())).min().unwrap_or(0);
        let column = |i: usize| -> Vec<Value> {
            b.iter().map(|row| row.index(&Value::Num(i as f64))).collect()
        };
        return Value::list((0..width).map(|i| multiply(a, &column(i))).collect());
    }
    if a.len() != b.len() {
        return Value::Undef;
    }
    a.iter()
        .zip(b)
        .map(|(x, y)| binary(Op::Mul, x, y))
        .reduce(|x, y| binary(Op::Add, &x, &y))
        .unwrap_or(Value::Undef)
}

fn row_times(row: &Value, b: &[Value]) -> Value {
    match row {
        Value::List(row) => multiply(row, b),
        _ => Value::Undef,
    }
}

/// Built-in functions. `None` means there is no function with that name.
pub fn call(name: &str, args: &[Value]) -> Option<Value> {
    let num = |i: usize| args.get(i).and_then(Value::num);
    let real = |f: fn(f64) -> f64| num(0).map_or(Value::Undef, |x| Value::Num(f(x)));
    let is = |test: fn(&Value) -> bool| Value::Bool(args.first().is_some_and(test));
    Some(match name {
        "abs" => real(f64::abs),
        "sign" => real(|x| if x == 0.0 { 0.0 } else { x.signum() }),
        "floor" => real(f64::floor),
        "ceil" => real(f64::ceil),
        "round" => real(f64::round),
        "sqrt" => real(f64::sqrt),
        "exp" => real(f64::exp),
        "ln" => real(f64::ln),
        "log" => real(f64::log10),
        "sin" => real(sin),
        "cos" => real(|x| sin(x + 90.0)),
        "tan" => real(|x| sin(x) / sin(x + 90.0)),
        "asin" => real(|x| x.asin().to_degrees()),
        "acos" => real(|x| x.acos().to_degrees()),
        "atan" => real(|x| x.atan().to_degrees()),
        "atan2" => match (num(0), num(1)) {
            (Some(y), Some(x)) => Value::Num(y.atan2(x).to_degrees()),
            _ => Value::Undef,
        },
        "pow" => match (num(0), num(1)) {
            (Some(x), Some(y)) => Value::Num(x.powf(y)),
            _ => Value::Undef,
        },
        "min" => extreme(args, f64::min),
        "max" => extreme(args, f64::max),
        "len" => match args.first() {
            Some(Value::List(v)) => Value::Num(v.len() as f64),
            Some(Value::Str(s)) => Value::Num(s.chars().count() as f64),
            _ => Value::Undef,
        },
        "norm" => args
            .first()
            .and_then(Value::nums)
            .map_or(Value::Undef, |v| Value::Num(v.iter().map(|x| x * x).sum::<f64>().sqrt())),
        "cross" => cross(args),
        "concat" => Value::list(
            args.iter()
                .flat_map(|a| match a {
                    Value::List(v) => v.to_vec(),
                    single => vec![single.clone()],
                })
                .collect(),
        ),
        "str" => Value::text(&args.iter().map(Value::to_string).collect::<String>()),
        "chr" => num(0)
            .and_then(|n| char::from_u32(n as u32))
            .map_or(Value::Undef, |c| Value::text(&c.to_string())),
        "ord" => match args.first() {
            Some(Value::Str(s)) => {
                s.chars().next().map_or(Value::Undef, |c| Value::Num(f64::from(c as u32)))
            }
            _ => Value::Undef,
        },
        "lookup" => lookup(args),
        "rands" => rands(args),
        "is_undef" => is(|v| *v == Value::Undef),
        "is_num" => is(|v| matches!(v, Value::Num(_))),
        "is_bool" => is(|v| matches!(v, Value::Bool(_))),
        "is_string" => is(|v| matches!(v, Value::Str(_))),
        "is_list" => is(|v| matches!(v, Value::List(_))),
        _ => return None,
    })
}

/// Exact at multiples of 90°, so right angles do not leave slivers behind.
fn sin(degrees: f64) -> f64 {
    match degrees.rem_euclid(360.0) {
        0.0 | 180.0 => 0.0,
        90.0 => 1.0,
        270.0 => -1.0,
        30.0 | 150.0 => 0.5,
        210.0 | 330.0 => -0.5,
        other => other.to_radians().sin(),
    }
}

fn extreme(args: &[Value], pick: fn(f64, f64) -> f64) -> Value {
    let values = match args {
        [single @ Value::List(_)] => single.nums(),
        many => many.iter().map(Value::num).collect(),
    };
    values
        .and_then(|v| v.into_iter().reduce(pick))
        .map_or(Value::Undef, Value::Num)
}

fn cross(args: &[Value]) -> Value {
    let vectors = (args.first().and_then(Value::nums), args.get(1).and_then(Value::nums));
    let (Some(a), Some(b)) = vectors else {
        return Value::Undef;
    };
    match (&a[..], &b[..]) {
        ([ax, ay], [bx, by]) => Value::Num(ax * by - ay * bx),
        ([ax, ay, az], [bx, by, bz]) => Value::list(
            [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
                .map(Value::Num)
                .to_vec(),
        ),
        _ => Value::Undef,
    }
}

fn lookup(args: &[Value]) -> Value {
    let (Some(key), Some(Value::List(table))) = (args.first().and_then(Value::num), args.get(1))
    else {
        return Value::Undef;
    };
    let mut rows: Vec<(f64, f64)> = table
        .iter()
        .filter_map(|row| match row.nums()?[..] {
            [k, v] => Some((k, v)),
            _ => None,
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let above = rows.iter().position(|(k, _)| *k >= key);
    match (above, rows.last()) {
        (Some(0), _) => Value::Num(rows[0].1),
        (Some(i), _) => {
            let ((k0, v0), (k1, v1)) = (rows[i - 1], rows[i]);
            Value::Num(v0 + (v1 - v0) * (key - k0) / (k1 - k0))
        }
        (None, Some((_, v))) => Value::Num(*v),
        (None, None) => Value::Undef,
    }
}

/// Repeatable random numbers, so the same source always builds the same part.
fn rands(args: &[Value]) -> Value {
    let num = |i: usize| args.get(i).and_then(Value::num);
    let (Some(low), Some(high), Some(count)) = (num(0), num(1), num(2)) else {
        return Value::Undef;
    };
    let mut state = num(3).unwrap_or(1.0).to_bits() | 1;
    Value::list(
        (0..count.clamp(0.0, MAX_RANGE) as usize)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                Value::Num(low + (high - low) * (state >> 11) as f64 / (1u64 << 53) as f64)
            })
            .collect(),
    )
}
