//! Python value semantics over `serde_json::Value`, for the dict form of AINB
//! documents (`int(x)`, `float(x)`, `bool(x)`, `str(x)`, dict helpers).

use super::io::py_float_repr;
use anyhow::{anyhow, bail, Result};
use serde_json::{Map, Number, Value};

pub fn obj(items: Vec<(&str, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in items { m.insert(k.to_string(), v); }
    Value::Object(m)
}

pub fn fnum(f: f64) -> Result<Value> {
    Number::from_f64(f).map(Value::Number).ok_or_else(|| anyhow!("non-finite float {f} cannot be held in the document"))
}

pub fn get<'a>(v: &'a Value, k: &str) -> Result<&'a Value> {
    v.get(k).ok_or_else(|| anyhow!("KeyError: '{k}'"))
}

pub fn has(v: &Value, k: &str) -> bool { v.get(k).is_some() }

/// `data.get(k, {}) != {}`
pub fn non_empty<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v.get(k) {
        None => None,
        Some(Value::Object(m)) if m.is_empty() => None,
        Some(x) => Some(x),
    }
}

pub fn list<'a>(v: &'a Value, k: &str) -> Result<&'a Vec<Value>> {
    get(v, k)?.as_array().ok_or_else(|| anyhow!("'{k}' is not a list"))
}

pub fn py_int(v: &Value) -> Result<i64> {
    match v {
        Value::Bool(b) => Ok(*b as i64),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() { Ok(i) }
            else if let Some(u) = n.as_u64() { i64::try_from(u).map_err(|_| anyhow!("int too large")) }
            else {
                let f = n.as_f64().unwrap();
                if !f.is_finite() { bail!("cannot convert float {f} to integer"); }
                Ok(f.trunc() as i64)
            }
        }
        Value::String(s) => s.trim().replace('_', "").parse::<i64>().map_err(|_| anyhow!("invalid literal for int(): '{s}'")),
        _ => bail!("int() argument must be a number, not {v}"),
    }
}

pub fn py_float(v: &Value) -> Result<f64> {
    match v {
        Value::Bool(b) => Ok(*b as i64 as f64),
        Value::Number(n) => Ok(n.as_f64().unwrap()),
        Value::String(s) => parse_py_float(s),
        _ => bail!("float() argument must be a number, not {v}"),
    }
}

pub fn parse_py_float(s: &str) -> Result<f64> {
    let t = s.trim().replace('_', "");
    let l = t.to_ascii_lowercase();
    let (sign, body) = if let Some(r) = l.strip_prefix('-') { (-1.0, r) } else if let Some(r) = l.strip_prefix('+') { (1.0, r) } else { (1.0, l.as_str()) };
    match body {
        "inf" | "infinity" => return Ok(sign * f64::INFINITY),
        "nan" => return Ok(f64::NAN),
        _ => {}
    }
    t.parse::<f64>().map_err(|_| anyhow!("could not convert string to float: '{s}'"))
}

pub fn py_bool(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

pub fn py_str(v: &Value) -> Result<String> {
    Ok(match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        Value::Number(n) => {
            if n.is_f64() { py_float_repr(n.as_f64().unwrap()) } else { n.to_string() }
        }
        _ => bail!("str() of a container is not supported here"),
    })
}

pub fn as_str(v: &Value, what: &str) -> Result<String> {
    v.as_str().map(|s| s.to_string()).ok_or_else(|| anyhow!("{what} must be a string"))
}

/// `x in data` where data is a list of strings.
pub fn list_contains(v: &Value, s: &str) -> bool {
    match v {
        Value::Array(a) => a.iter().any(|x| x.as_str() == Some(s)),
        Value::Object(m) => m.contains_key(s),
        Value::String(t) => t.contains(s),
        _ => false,
    }
}

/// `json.dumps(v, ensure_ascii=False, separators=(',', ':'))`
pub fn dumps(v: &Value) -> String {
    let mut out = String::new();
    dump_into(v, &mut out);
    out
}

fn dump_into(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if n.is_f64() {
                let f = n.as_f64().unwrap();
                out.push_str(&match py_float_repr(f).as_str() { "nan" => "NaN".to_string(), "inf" => "Infinity".to_string(), "-inf" => "-Infinity".to_string(), s => s.to_string() });
            } else { out.push_str(&n.to_string()); }
        }
        Value::String(s) => dump_str(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() { if i > 0 { out.push(','); } dump_into(x, out); }
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 { out.push(','); }
                dump_str(k, out); out.push(':'); dump_into(x, out);
            }
            out.push('}');
        }
    }
}

fn dump_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}
