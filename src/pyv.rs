//! Python-like helpers over `serde_json::Value` (insertion-ordered dicts), used by the
//! ports of the randomizer layers whose data are plain Python dicts and lists.
use crate::formats::byml::Node;
use serde_json::{Map, Number, Value};

pub type Obj = Map<String, Value>;

/// `d.get(k, '')` for a string field ('' when absent or not a string).
pub fn gs<'a>(v: &'a Value, k: &str) -> &'a str { v.get(k).and_then(Value::as_str).unwrap_or("") }

/// `type(x) is int` → its value (bools excluded).
pub fn int_of(v: Option<&Value>) -> Option<i128> {
    match v? {
        Value::Number(n) if n.is_i64() => n.as_i64().map(|x| x as i128),
        Value::Number(n) if n.is_u64() => n.as_u64().map(|x| x as i128),
        _ => None,
    }
}

/// `x if isinstance(x, dict) else {}`.
pub fn dict_of<'a>(v: &'a Value, k: &str) -> Option<&'a Obj> { v.get(k).and_then(Value::as_object) }

static EMPTY: Vec<Value> = Vec::new();
/// `d.get(k, []) or []` for a list field.
pub fn list_of<'a>(v: &'a Value, k: &str) -> &'a [Value] { v.get(k).and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or(&EMPTY) }

/// Python truthiness.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

pub fn opt_truthy(v: Option<&Value>) -> bool { v.map(truthy).unwrap_or(false) }

/// Python `==` between JSON-like values (1 == 1.0 == True, dicts unordered).
pub fn py_eq(a: &Value, b: &Value) -> bool { crate::logic::rando_options::py_eq(a, b) }

/// `x not in (None, False, '')` for an optional value.
pub fn not_none_false_empty(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(x) => !(py_eq(x, &Value::Bool(false)) || x.as_str() == Some("")),
    }
}

pub fn num(v: &Value) -> Option<f64> {
    match v { Value::Number(n) => n.as_f64(), Value::Bool(b) => Some(*b as i32 as f64), _ => None }
}

pub fn f(x: f64) -> Value { Number::from_f64(x).map(Value::Number).unwrap_or(Value::Null) }

pub fn s(x: &str) -> Value { Value::String(x.to_string()) }

pub fn strs<I: IntoIterator<Item = S>, S: AsRef<str>>(items: I) -> Value {
    Value::Array(items.into_iter().map(|x| Value::String(x.as_ref().to_string())).collect())
}

/// A `[x, y, z]` position of floats, when the value is a list of three numbers.
pub fn pos3(v: Option<&Value>) -> Option<[f64; 3]> {
    let a = v?.as_array()?;
    if a.len() != 3 { return None; }
    Some([num(&a[0])?, num(&a[1])?, num(&a[2])?])
}

/// BYML node as the Python dict/list/scalar tree (inspect_resources.Byml.root).
pub fn node_value(n: &Node) -> Value {
    match n {
        Node::Null => Value::Null,
        Node::Bool(b) => Value::Bool(*b),
        Node::Int(v) => Value::from(*v),
        Node::U32(v) => Value::from(*v),
        Node::I64(v) => Value::from(*v),
        Node::U64(v) => Value::from(*v),
        Node::Float(v) => f(*v as f64),
        Node::F64(v) => f(*v),
        Node::Str(x) => Value::String(x.clone()),
        Node::Arr(a) => Value::Array(a.iter().map(node_value).collect()),
        Node::Map(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), node_value(v))).collect()),
    }
}

/// Python `str(int)` of an integer value.
pub fn int_str(v: &Value) -> String {
    match v { Value::Number(n) => n.to_string(), Value::String(x) => x.clone(), other => other.to_string() }
}

pub fn set_key(v: &mut Value, k: &str, x: Value) { if let Value::Object(m) = v { m.insert(k.to_string(), x); } }

/// Python `sorted()` of strings (code point order = byte order for UTF-8).
pub fn sorted_strings<I: IntoIterator<Item = String>>(items: I) -> Vec<String> {
    let mut v: Vec<String> = items.into_iter().collect();
    v.sort();
    v
}
