//! Small helpers shared by both games: JS-compatible number handling, rounding, JSON field access.
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}
pub fn hyp(a: f64, b: f64) -> f64 { a.hypot(b) }
pub fn hyp3(a: f64, b: f64, c: f64) -> f64 { (a * a + b * b + c * c).sqrt() }
pub fn rnd01() -> f64 { fastrand::f64() }
pub fn rnd(a: f64, b: f64) -> f64 { a + fastrand::f64() * (b - a) }
pub fn clamp(v: f64, a: f64, b: f64) -> f64 { if v < a { a } else if v > b { b } else { v } }
/// JS `Math.round` (rounds .5 up, towards +infinity).
pub fn jsround(v: f64) -> f64 { (v + 0.5).floor() }
pub fn r1(v: f64) -> f64 { jsround(v * 10.0) / 10.0 }
pub fn r2(v: f64) -> f64 { jsround(v * 100.0) / 100.0 }
/// `+v.toFixed(n)`
pub fn fix(v: f64, n: i32) -> f64 { let p = 10f64.powi(n); jsround(v * p) / p }
/// Clamp to +-lim, non-finite becomes 0 (server.js `num`).
pub fn num(v: f64, lim: f64) -> f64 { if v.is_finite() { v.max(-lim).min(lim) } else { 0.0 } }

/// JS unary plus on a JSON field: NaN when missing / not numeric.
pub fn jf(m: &Value, k: &str) -> f64 {
    match m.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::Bool(b)) => if *b { 1.0 } else { 0.0 },
        Some(Value::Null) => 0.0,
        Some(Value::String(s)) => { let t = s.trim(); if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) } }
        _ => f64::NAN,
    }
}
/// `+m.k || 0`
pub fn jf0(m: &Value, k: &str) -> f64 { let v = jf(m, k); if v.is_finite() { v } else { 0.0 } }
/// JS `x | 0` (ToInt32) on a number
pub fn toi(v: f64) -> i32 { if v.is_finite() { (v.trunc() as i64) as i32 } else { 0 } }
/// `m.k | 0`
pub fn ji(m: &Value, k: &str) -> i32 { toi(jf(m, k)) }
/// Truthiness of a JSON field like JS (`m.m ? 1 : 0`).
pub fn jtruthy(m: &Value, k: &str) -> bool {
    match m.get(k) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        Some(Value::String(s)) => !s.is_empty(),
        _ => true,
    }
}
/// `String(m.k || fallback)`
pub fn jstr_or(m: &Value, k: &str, fallback: &str) -> String {
    match m.get(k) {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::Number(n)) if n.as_f64() != Some(0.0) => n.to_string(),
        Some(Value::Bool(true)) => "true".into(),
        _ => fallback.to_string(),
    }
}
pub fn strip_chars(s: &str, bad: &[char]) -> String { s.chars().filter(|c| !bad.contains(c)).collect() }
pub fn take_chars(s: &str, n: usize) -> String { s.chars().take(n).collect() }
