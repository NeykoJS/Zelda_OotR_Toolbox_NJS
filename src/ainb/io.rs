//! Little-endian reader and writer with an offset-keyed string pool, as in the
//! `ainb` 0.2.17 library (`ReaderWithStrPool` / `WriterWithStrPool`).

use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;

pub struct Reader<'a> {
    pub data: &'a [u8],
    pub pos: usize,
    pool: HashMap<u32, String>,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self { Reader { data, pos: 0, pool: HashMap::new() } }

    /// `StringPool.from_bytes`: split on NUL, drop a trailing empty piece, offsets
    /// are where each piece starts.
    pub fn init_pool(&mut self, start: usize) -> Result<()> {
        let tail = self.data.get(start..).unwrap_or(&[]);
        let mut parts: Vec<&[u8]> = tail.split(|b| *b == 0).collect();
        if parts.last().map(|p| p.is_empty()).unwrap_or(false) { parts.pop(); }
        let mut off = 0u32;
        let mut pool = HashMap::new();
        for p in parts {
            let s = std::str::from_utf8(p).map_err(|e| anyhow!("string pool utf-8: {e}"))?.to_string();
            pool.insert(off, s);
            off += p.len() as u32 + 1;
        }
        self.pool = pool;
        Ok(())
    }

    pub fn string(&self, off: u32) -> Result<String> {
        self.pool.get(&off).cloned().ok_or_else(|| anyhow!("KeyError when accessing string from StringPool: {off:#x} at {:#x}", self.pos))
    }

    pub fn seek(&mut self, p: usize) { self.pos = p; }
    pub fn tell(&self) -> usize { self.pos }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or_else(|| anyhow!("overflow"))?;
        if end > self.data.len() { bail!("read past end at {:#x} (+{n})", self.pos); }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    pub fn u8(&mut self) -> Result<u8> { Ok(self.bytes(1)?[0]) }
    pub fn u16(&mut self) -> Result<u16> { let b = self.bytes(2)?; Ok(u16::from_le_bytes([b[0], b[1]])) }
    pub fn s16(&mut self) -> Result<i16> { Ok(self.u16()? as i16) }
    pub fn u32(&mut self) -> Result<u32> { let b = self.bytes(4)?; Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]])) }
    pub fn s32(&mut self) -> Result<i32> { Ok(self.u32()? as i32) }
    pub fn f32(&mut self) -> Result<f32> { Ok(f32::from_bits(self.u32()?)) }
    pub fn vec3(&mut self) -> Result<[f64; 3]> { Ok([self.f32()? as f64, self.f32()? as f64, self.f32()? as f64]) }
    pub fn str_off(&mut self) -> Result<String> { let o = self.u32()?; self.string(o) }
    pub fn guid(&mut self) -> Result<String> {
        let a = self.u32()?; let b = self.u16()?; let c = self.u16()?;
        let d: Vec<u8> = self.bytes(8)?.to_vec();
        Ok(format!("{a:08x}-{b:04x}-{c:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}", d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]))
    }
}

#[derive(Default)]
pub struct Writer {
    pub buf: Vec<u8>,
    map: HashMap<String, u32>,
    order: Vec<String>,
    next: u32,
}

impl Writer {
    pub fn new() -> Self { Self::default() }
    pub fn tell(&self) -> usize { self.buf.len() }
    pub fn raw(&mut self, b: &[u8]) { self.buf.extend_from_slice(b); }
    pub fn zeros(&mut self, n: usize) { self.buf.resize(self.buf.len() + n, 0); }
    pub fn u8(&mut self, v: i64) -> Result<()> {
        if !(0..=0xff).contains(&v) { bail!("u8 out of range: {v}"); }
        self.buf.push(v as u8); Ok(())
    }
    pub fn u16(&mut self, v: i64) -> Result<()> {
        if !(0..=0xffff).contains(&v) { bail!("u16 out of range: {v}"); }
        self.raw(&(v as u16).to_le_bytes()); Ok(())
    }
    pub fn s16(&mut self, v: i64) -> Result<()> {
        if !(-0x8000..=0x7fff).contains(&v) { bail!("s16 out of range: {v}"); }
        self.raw(&(v as i16).to_le_bytes()); Ok(())
    }
    pub fn u32(&mut self, v: i64) -> Result<()> {
        if !(0..=0xffff_ffff).contains(&v) { bail!("u32 out of range: {v}"); }
        self.raw(&(v as u32).to_le_bytes()); Ok(())
    }
    pub fn s32(&mut self, v: i64) -> Result<()> {
        if !(-0x8000_0000..=0x7fff_ffff).contains(&v) { bail!("s32 out of range: {v}"); }
        self.raw(&(v as i32).to_le_bytes()); Ok(())
    }
    /// `struct.pack('<f', x)`: rounds to f32, overflow is an error.
    pub fn f32(&mut self, v: f64) -> Result<()> {
        let f = v as f32;
        if f.is_infinite() && v.is_finite() { bail!("float too large to pack with f format"); }
        self.raw(&f.to_le_bytes()); Ok(())
    }
    pub fn vec3(&mut self, v: &[f64; 3]) -> Result<()> { for x in v { self.f32(*x)?; } Ok(()) }
    pub fn guid(&mut self, g: &str) -> Result<()> {
        let p: Vec<&str> = g.split('-').collect();
        if p.len() != 5 || p[3].len() < 4 || p[4].len() < 12 { bail!("Invalid GUID: {g}"); }
        let h = |s: &str| i64::from_str_radix(s, 16).map_err(|_| anyhow!("Invalid GUID: {g}"));
        self.u32(h(p[0])?)?; self.u16(h(p[1])?)?; self.u16(h(p[2])?)?;
        self.u8(h(&p[3][0..2])?)?; self.u8(h(&p[3][2..4])?)?;
        for i in 0..6 { self.u8(h(&p[4][i * 2..i * 2 + 2])?)?; }
        Ok(())
    }
    pub fn add_string(&mut self, s: &str) -> u32 {
        if let Some(o) = self.map.get(s) { return *o; }
        let o = self.next;
        self.map.insert(s.to_string(), o);
        self.order.push(s.to_string());
        self.next += s.len() as u32 + 1;
        o
    }
    pub fn string_offset(&self, s: &str) -> Result<u32> { self.map.get(s).copied().ok_or_else(|| anyhow!("KeyError: {s}")) }
    pub fn str_off(&mut self, s: &str) -> Result<()> { let o = self.add_string(s); self.u32(o as i64) }
    pub fn write_pool(&mut self) {
        let order = std::mem::take(&mut self.order);
        for s in &order { self.buf.extend_from_slice(s.as_bytes()); self.buf.push(0); }
        self.order = order;
    }
}

/// Python slice `list[start:end]` for non-negative or negative bounds.
pub fn py_slice<T: Clone>(v: &[T], start: i64, end: i64) -> Vec<T> {
    let n = v.len() as i64;
    let norm = |x: i64| -> i64 { if x < 0 { (n + x).max(0) } else { x.min(n) } };
    let (s, e) = (norm(start), norm(end));
    if s >= e { Vec::new() } else { v[s as usize..e as usize].to_vec() }
}

/// Python `float.__repr__`.
pub fn py_float_repr(f: f64) -> String {
    if f.is_nan() { return "nan".into(); }
    if f.is_infinite() { return if f > 0.0 { "inf".into() } else { "-inf".into() }; }
    if f == 0.0 { return if f.is_sign_negative() { "-0.0".into() } else { "0.0".into() }; }
    // shortest digit count from Rust, then the correctly rounded digits at that
    // length (ties to even, as Python's dtoa picks the closest string)
    let short = format!("{:e}", f);
    let ndig = short.trim_start_matches('-').split('e').next().unwrap().chars().filter(|c| c.is_ascii_digit()).count();
    let s = format!("{:.*e}", ndig.saturating_sub(1), f);
    let s = if s.parse::<f64>().ok() == Some(f) { s } else { short };
    let (neg, s) =if let Some(r) = s.strip_prefix('-') { (true, r.to_string()) } else { (false, s) };
    let (mant, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let n = digits.len() as i32;
    let body = if (-4..16).contains(&exp) {
        if exp >= 0 {
            if n <= exp + 1 { format!("{}{}.0", digits, "0".repeat((exp + 1 - n) as usize)) }
            else { format!("{}.{}", &digits[..(exp + 1) as usize], &digits[(exp + 1) as usize..]) }
        } else {
            format!("0.{}{}", "0".repeat((-exp - 1) as usize), digits)
        }
    } else {
        let m = if n > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits.clone() };
        format!("{}e{}{:02}", m, if exp < 0 { '-' } else { '+' }, exp.abs())
    };
    if neg { format!("-{body}") } else { body }
}

#[cfg(test)]
mod tests {
    use super::py_float_repr as r;
    #[test]
    fn float_repr() {
        assert_eq!(r(1.0), "1.0");
        assert_eq!(r(0.1), "0.1");
        assert_eq!(r(1e-5), "1e-05");
        assert_eq!(r(0.0001), "0.0001");
        assert_eq!(r(1e16), "1e+16");
        assert_eq!(r(123456789012345.0), "123456789012345.0");
        assert_eq!(r(1.5e-7), "1.5e-07");
        assert_eq!(r(-2.5), "-2.5");
        assert_eq!(r(0.30000001192092896), "0.30000001192092896");
        assert_eq!(r(1e22), "1e+22");
        assert_eq!(r(160.600006103515625), "160.60000610351562");
    }
}
