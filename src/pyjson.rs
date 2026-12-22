//! JSON written exactly like Python's `json.dumps` (key order, separators, escapes, floats),
//! so hashes, manifests and saved state stay byte-compatible with the Python Toolbox.
use serde_json::{Map, Value};

#[derive(Clone, Copy)]
pub struct Opts {
    pub indent: Option<usize>,
    pub sort_keys: bool,
    pub ensure_ascii: bool,
    /// (item separator, key separator); None = Python default for the indent mode.
    pub compact: bool,
}

impl Default for Opts {
    fn default() -> Self { Opts { indent: None, sort_keys: false, ensure_ascii: true, compact: false } }
}

/// `json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(',', ':'))`
pub fn canonical(value: &Value) -> String {
    dumps(value, Opts { indent: None, sort_keys: true, ensure_ascii: false, compact: true })
}

/// `json.dumps(value, ensure_ascii=False, indent=2)`
pub fn pretty(value: &Value) -> String {
    dumps(value, Opts { indent: Some(2), sort_keys: false, ensure_ascii: false, compact: false })
}

/// `json.dumps(value, indent=2, sort_keys=True)` (ASCII)
pub fn pretty_sorted(value: &Value) -> String {
    dumps(value, Opts { indent: Some(2), sort_keys: true, ensure_ascii: true, compact: false })
}

pub fn dumps(value: &Value, opts: Opts) -> String {
    let mut out = String::new();
    write_value(&mut out, value, &opts, 0);
    out
}

pub fn py_float(f: f64) -> String {
    if f.is_nan() { return "NaN".into(); }
    if f.is_infinite() { return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() }; }
    if f == 0.0 { return if f.is_sign_negative() { "-0.0".into() } else { "0.0".into() }; }
    // shortest round-trip digits via Rust's {:e}
    let mut s = format!("{:e}", f);
    // 17 digits: Python takes the correctly rounded string (ties to even), not any round-trip one.
    let n = s.trim_start_matches('-').split_once('e').map(|(m, _)| m.chars().filter(|c| c.is_ascii_digit()).count()).unwrap_or(0);
    if n >= 15 {
        s = correctly_rounded(f, n);
    }
    let (mant, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let neg = mant.starts_with('-');
    let mant = mant.trim_start_matches('-');
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let sign = if neg { "-" } else { "" };
    if exp < -4 || exp >= 16 {
        let m = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits.clone() };
        let e = if exp < 0 { format!("-{:02}", -exp) } else { format!("+{:02}", exp) };
        return format!("{sign}{m}e{e}");
    }
    let n = digits.len() as i32;
    let body = if exp < 0 {
        format!("0.{}{}", "0".repeat((-exp - 1) as usize), digits)
    } else if exp + 1 >= n {
        format!("{}{}.0", digits, "0".repeat((exp + 1 - n) as usize))
    } else {
        let p = (exp + 1) as usize;
        format!("{}.{}", &digits[..p], &digits[p..])
    };
    format!("{sign}{body}")
}

pub fn write_str(out: &mut String, s: &str, ascii: bool) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if ascii && !(' '..='~').contains(&c) => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) { out.push_str(&format!("\\u{:04x}", unit)); }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn newline(out: &mut String, opts: &Opts, level: usize) {
    if let Some(n) = opts.indent { out.push('\n'); out.push_str(&" ".repeat(n * level)); }
}

fn write_value(out: &mut String, v: &Value, opts: &Opts, level: usize) {
    let item_sep = if opts.compact || opts.indent.is_some() { "," } else { ", " };
    let key_sep = if opts.compact { ":" } else { ": " };
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if n.is_f64() { out.push_str(&py_float(n.as_f64().unwrap())) } else { out.push_str(&n.to_string()) }
        }
        Value::String(s) => write_str(out, s, opts.ensure_ascii),
        Value::Array(a) => {
            if a.is_empty() { out.push_str("[]"); return; }
            out.push('[');
            for (i, item) in a.iter().enumerate() {
                if i > 0 { out.push_str(item_sep); }
                newline(out, opts, level + 1);
                write_value(out, item, opts, level + 1);
            }
            newline(out, opts, level);
            out.push(']');
        }
        Value::Object(m) => {
            if m.is_empty() { out.push_str("{}"); return; }
            out.push('{');
            let mut keys: Vec<&String> = m.keys().collect();
            if opts.sort_keys { keys.sort(); }
            for (i, k) in keys.iter().enumerate() {
                if i > 0 { out.push_str(item_sep); }
                newline(out, opts, level + 1);
                write_str(out, k, opts.ensure_ascii);
                out.push_str(key_sep);
                write_value(out, &m[*k], opts, level + 1);
            }
            newline(out, opts, level);
            out.push('}');
        }
    }
}

/// Parse JSON like Python's `json.loads` (also accepts NaN / Infinity).
pub fn loads(text: &str) -> anyhow::Result<Value> {
    match serde_json::from_str(text) {
        Ok(v) => Ok(v),
        Err(e) => {
            if text.contains("NaN") || text.contains("Infinity") {
                let fixed = text.replace("-Infinity", "-1e999").replace("Infinity", "1e999").replace("NaN", "null");
                if let Ok(v) = serde_json::from_str(&fixed) { return Ok(v); }
            }
            Err(e.into())
        }
    }
}

pub fn read(path: &std::path::Path) -> anyhow::Result<Value> {
    let text = std::fs::read_to_string(path)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    loads(text)
}

pub fn obj() -> Map<String, Value> { Map::new() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floats() {
        for (f, s) in [(1.0, "1.0"), (0.1, "0.1"), (1e-5, "1e-05"), (1e16, "1e+16"), (123456.75, "123456.75"),
                       (1.5e-7, "1.5e-07"), (0.0001, "0.0001"), (-2.5, "-2.5"), (1e15, "1000000000000000.0")] {
            assert_eq!(py_float(f), s);
        }
    }
    #[test]
    fn dump() {
        let v: Value = serde_json::from_str(r#"{"b":[1,2.0,{}],"a":"é\u0001"}"#).unwrap();
        assert_eq!(canonical(&v), "{\"a\":\"é\\u0001\",\"b\":[1,2.0,{}]}");
        assert_eq!(dumps(&v, Opts::default()), "{\"b\": [1, 2.0, {}], \"a\": \"\\u00e9\\u0001\"}");
        assert_eq!(pretty(&v), "{\n  \"b\": [\n    1,\n    2.0,\n    {}\n  ],\n  \"a\": \"é\\u0001\"\n}");
    }
}

/// `f` with 17 significant digits, rounded half to even from its exact decimal value ({:e} form).
fn correctly_rounded(f: f64, n: usize) -> String {
    let exact = format!("{:.1100e}", f.abs());
    let (mant, exp) = exact.split_once('e').unwrap();
    let mut exp: i32 = exp.parse().unwrap();
    let all: Vec<u8> = mant.bytes().filter(|c| c.is_ascii_digit()).map(|c| c - b'0').collect();
    let mut head: Vec<u8> = all[..n].to_vec();
    let rest = &all[n..];
    let up = match rest.first() { Some(d) if *d > 5 => true, Some(5) => rest[1..].iter().any(|d| *d != 0) || head[n - 1] % 2 == 1, _ => false };
    if up {
        let mut i = n - 1;
        loop {
            if head[i] == 9 { head[i] = 0; if i == 0 { head.insert(0, 1); head.pop(); exp += 1; break; } i -= 1; } else { head[i] += 1; break; }
        }
    }
    while head.len() > 1 && *head.last().unwrap() == 0 { head.pop(); }
    let digits: String = head.iter().map(|d| (b'0' + d) as char).collect();
    let m = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits };
    format!("{}{}e{}", if f < 0.0 { "-" } else { "" }, m, exp)
}