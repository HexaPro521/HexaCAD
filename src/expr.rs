//! Sizes that can be calculated: `width / 2 - 3`, `2in`, `max(a, 10)`. Lengths are in mm, angles in degrees.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Values = BTreeMap<String, f64>;

/// What was typed for a size.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Num(pub String);

impl From<f64> for Num {
    fn from(v: f64) -> Num {
        Num(short(v))
    }
}
impl Num {
    pub fn get(&self, v: &Values) -> Result<f64, String> {
        eval(&self.0, v)
    }
    /// The value, if it is a number and not a calculation.
    pub fn plain(&self) -> Option<f64> {
        self.0.trim().parse().ok()
    }
    /// Moves by a distance. A calculation gets it added at the end.
    pub fn shift(&mut self, d: f64) {
        match self.plain() {
            Some(v) => *self = (v + d).into(),
            None if d.abs() < 5e-5 => {}
            None => {
                // Adds to what an earlier shift has added.
                let (base, old) = match self.0.rsplit_once([' ']) {
                    Some((b, n)) if b.ends_with(" +") || b.ends_with(" -") => match n.parse::<f64>() {
                        Ok(n) => (b[..b.len() - 2].to_string(), if b.ends_with('-') { -n } else { n }),
                        Err(_) => (self.0.clone(), 0.0),
                    },
                    _ => (self.0.clone(), 0.0),
                };
                let sum = old + d;
                self.0 = if sum.abs() < 5e-5 { base } else { format!("{base} {} {}", if sum < 0.0 { '-' } else { '+' }, short(sum.abs())) };
            }
        }
    }
}

/// A number with at most four decimals and no needless zeros.
pub fn short(v: f64) -> String {
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.into() }
}

pub fn is_name(t: &str) -> bool {
    let mut c = t.chars();
    c.next().is_some_and(|c| c.is_alphabetic() || c == '_') && c.all(|c| c.is_alphanumeric() || c == '_') && !["pi", "mm", "cm", "m", "in"].contains(&t)
}

pub fn eval(text: &str, values: &Values) -> Result<f64, String> {
    let mut p = Parser { rest: text.trim(), values, depth: 0 };
    if p.rest.is_empty() {
        return Err("a value is missing".into());
    }
    let v = p.sum()?;
    if !p.rest.is_empty() {
        return Err(format!("unexpected \"{}\"", p.rest));
    }
    if v.is_finite() { Ok(v) } else { Err("the result is not a number".into()) }
}

struct Parser<'a> {
    rest: &'a str,
    values: &'a Values,
    depth: u32,
}

impl<'a> Parser<'a> {
    fn take(&mut self, c: char) -> bool {
        match self.rest.strip_prefix(c) {
            Some(r) => {
                self.rest = r.trim_start();
                true
            }
            None => false,
        }
    }
    fn word(&mut self) -> &'a str {
        let n = self.rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(self.rest.len());
        let (w, r) = self.rest.split_at(n);
        self.rest = r.trim_start();
        w
    }
    fn sum(&mut self) -> Result<f64, String> {
        self.depth += 1;
        if self.depth > 100 {
            return Err("too many brackets".into());
        }
        let mut v = self.product()?;
        loop {
            if self.take('+') {
                v += self.product()?;
            } else if self.take('-') || self.take('−') {
                v -= self.product()?;
            } else {
                self.depth -= 1;
                return Ok(v);
            }
        }
    }
    fn product(&mut self) -> Result<f64, String> {
        let mut v = self.sign()?;
        loop {
            if self.take('*') || self.take('×') {
                v *= self.sign()?;
            } else if self.take('/') || self.take('÷') {
                let d = self.sign()?;
                if d == 0.0 {
                    return Err("division by 0".into());
                }
                v /= d;
            } else {
                return Ok(v);
            }
        }
    }
    fn sign(&mut self) -> Result<f64, String> {
        let mut minus = false;
        loop {
            if self.take('-') || self.take('−') {
                minus = !minus;
            } else if !self.take('+') {
                break;
            }
        }
        let v = self.power()?;
        Ok(if minus { -v } else { v })
    }
    fn power(&mut self) -> Result<f64, String> {
        let v = self.unit()?;
        if self.take('^') {
            self.depth += 1;
            if self.depth > 100 {
                return Err("too many powers".into());
            }
            let e = self.sign()?;
            self.depth -= 1;
            return Ok(v.powf(e));
        }
        Ok(v)
    }
    fn unit(&mut self) -> Result<f64, String> {
        let number = self.rest.starts_with(|c: char| c.is_ascii_digit() || c == '.');
        let v = self.atom()?;
        if number {
            let before = self.rest;
            let k = match self.word() {
                "mm" | "" => 1.0,
                "cm" => 10.0,
                "m" => 1000.0,
                "in" => 25.4,
                w => return Err(format!("unknown unit \"{w}\"")),
            };
            if k == 1.0 && !before.starts_with("mm") {
                self.rest = before;
            }
            return Ok(v * k);
        }
        Ok(v)
    }
    fn atom(&mut self) -> Result<f64, String> {
        if self.take('(') {
            let v = self.sum()?;
            return if self.take(')') { Ok(v) } else { Err("a closing bracket is missing".into()) };
        }
        if self.rest.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
            let n = self.rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(self.rest.len());
            let (t, r) = self.rest.split_at(n);
            self.rest = r.trim_start();
            return t.parse().map_err(|_| format!("\"{t}\" is not a number"));
        }
        let w = self.word();
        if w.is_empty() {
            return Err(match self.rest.chars().next() {
                Some(',') => "use a point for decimals, not a comma".into(),
                Some(c) => format!("unexpected \"{c}\""),
                None => "the calculation is not complete".into(),
            });
        }
        if !self.take('(') {
            return match self.values.get(w) {
                Some(v) => Ok(*v),
                None if w == "pi" => Ok(std::f64::consts::PI),
                None => Err(format!("there is no parameter \"{w}\"")),
            };
        }
        let mut a = vec![self.sum()?];
        while self.take(',') || self.take(';') {
            a.push(self.sum()?);
        }
        if !self.take(')') {
            return Err("a closing bracket is missing".into());
        }
        let x = a[0];
        Ok(match (w, a.len()) {
            ("sin", 1) => x.to_radians().sin(),
            ("cos", 1) => x.to_radians().cos(),
            ("tan", 1) => x.to_radians().tan(),
            ("asin", 1) => x.asin().to_degrees(),
            ("acos", 1) => x.acos().to_degrees(),
            ("atan", 1) => x.atan().to_degrees(),
            ("sqrt", 1) => x.sqrt(),
            ("abs", 1) => x.abs(),
            ("round", 1) => x.round(),
            ("floor", 1) => x.floor(),
            ("ceil", 1) => x.ceil(),
            ("min", _) => a.iter().copied().fold(f64::MAX, f64::min),
            ("max", _) => a.iter().copied().fold(f64::MIN, f64::max),
            _ => return Err(format!("there is no function {w} with {} values", a.len())),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates() {
        let v = Values::from([("width".into(), 40.0), ("wall_2".into(), 1.5)]);
        for (t, want) in [
            ("5", 5.0),
            (" width/2 - 3 ", 17.0),
            ("-2^2", -4.0),
            ("2^3^2", 512.0),
            ("2in + 1cm", 60.8),
            ("max(width, 50; 3) * 2", 100.0),
            ("sin(30)", 0.5),
            ("(1+2)*wall_2", 4.5),
            ("--.5", 0.5),
            ("8/2/2", 2.0),
        ] {
            assert!((eval(t, &v).unwrap() - want).abs() < 1e-9, "{t}");
        }
        for t in ["", "2+", "(3", "height", "1/0", "2,5", "3 4", "sqrt(-1)", "foo(1)", "1.2.3", "5 apples"] {
            assert!(eval(t, &v).is_err(), "{t}");
        }
        assert!(eval(&"(".repeat(100_000), &v).is_err());
        assert!(eval(&"2^".repeat(100_000), &v).is_err());
    }

    #[test]
    fn shifting_keeps_calculations() {
        let mut n = Num("5".into());
        n.shift(2.5);
        assert_eq!(n.0, "7.5");
        let mut n = Num("width / 2".into());
        n.shift(3.0);
        assert_eq!(n.0, "width / 2 + 3");
        n.shift(-5.0);
        assert_eq!(n.0, "width / 2 - 2");
        n.shift(2.0);
        assert_eq!(n.0, "width / 2");
    }
}
