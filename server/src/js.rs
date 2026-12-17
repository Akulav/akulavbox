//! JavaScript's coercions of JSON input, where the API's behaviour depends on them (`Number(v)`,
//! `String(v ?? '')`, truthiness). The pages and AI apps send what they always sent; the answers must
//! not change with the language behind them.

use serde_json::Value;

/// `Number(v)`: null → 0, booleans → 0/1, numeric strings (trimmed, empty → 0), else NaN.
pub fn num(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                i64::from_str_radix(hex, 16).map_or(f64::NAN, |n| n as f64)
            } else if t == "Infinity" || t == "+Infinity" {
                f64::INFINITY
            } else if t == "-Infinity" {
                f64::NEG_INFINITY
            } else if t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-')) {
                t.parse().unwrap_or(f64::NAN)
            } else {
                f64::NAN
            }
        }
        Some(Value::Array(a)) => match a.as_slice() {
            [] => 0.0,
            [one] => num(Some(one)),
            _ => f64::NAN,
        },
        Some(Value::Object(_)) => f64::NAN,
    }
}

/// `Number(v)` as an integer when it is one (`Number.isInteger`).
pub fn int(v: Option<&Value>) -> Option<i64> {
    let n = num(v);
    (n.is_finite() && n.fract() == 0.0 && n.abs() < 9.007_199_254_740_992e15).then_some(n as i64)
}

/// `String(v ?? '')`.
pub fn string(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => number_to_string(n.as_f64().unwrap_or(0.0)),
        Some(Value::Array(a)) => a.iter().map(|x| string(Some(x))).collect::<Vec<_>>().join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// How JavaScript prints a number (integers without ".0").
pub fn number_to_string(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// JavaScript truthiness.
pub fn truthy(v: Option<&Value>) -> bool {
    crate::util::truthy(v)
}

/// `v === undefined || v === null`
pub fn nullish(v: Option<&Value>) -> bool {
    matches!(v, None | Some(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_like_javascript() {
        assert_eq!(num(Some(&json!("12"))), 12.0);
        assert_eq!(num(Some(&json!(" 3 "))), 3.0);
        assert_eq!(num(Some(&json!(""))), 0.0);
        assert_eq!(num(Some(&json!(null))), 0.0);
        assert!(num(Some(&json!("12abc"))).is_nan());
        assert!(num(None).is_nan());
        assert_eq!(int(Some(&json!(true))), Some(1));
        assert_eq!(int(Some(&json!(2.5))), None);
    }

    #[test]
    fn strings_like_javascript() {
        assert_eq!(string(Some(&json!(5))), "5");
        assert_eq!(string(Some(&json!(2.5))), "2.5");
        assert_eq!(string(Some(&json!(null))), "");
        assert_eq!(string(Some(&json!({}))), "[object Object]");
    }
}
