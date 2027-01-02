//! Compressed websocket messages (permessage-deflate, RFC 7692), which tungstenite does not know.
//!
//! `Inflating` sits between the socket and tungstenite. It reads the server's answer to the
//! handshake; when the server accepted the compression, every compressed message is handed to
//! tungstenite as the plain message it stands for. What we send stays uncompressed, which the RFC
//! allows: our messages are a few bytes long.
use flate2::{Decompress, FlushDecompress, Status};
use std::io::{Error, ErrorKind, Read, Result, Write};

/// Value of the `Sec-WebSocket-Extensions` header to send with the handshake.
pub const OFFER: &str = "permessage-deflate";
const RSV1: u8 = 0x40;
const FIN: u8 = 0x80;
const MAX_HEAD: usize = 64 << 10;

enum Stage { Handshake, Plain, Deflate { reset: bool } }

pub struct Inflating<S> {
    inner: S,
    stage: Stage,
    /// Read from the socket, not understood yet.
    raw: Vec<u8>,
    /// Ready for tungstenite.
    out: Vec<u8>,
    served: usize,
    inflater: Decompress,
    /// Compressed message under way: its opcode and what came of it.
    message: Option<(u8, Vec<u8>)>,
    max: usize,
}

fn invalid(text: &str) -> Error { Error::new(ErrorKind::InvalidData, text) }

/// What the server answered to `OFFER`: None when it did not take it, else whether each message
/// starts with an empty dictionary.
fn accepted(head: &str) -> Option<bool> {
    head.lines().filter_map(|l| l.split_once(':')).filter(|(k, _)| k.trim().eq_ignore_ascii_case("sec-websocket-extensions"))
        .flat_map(|(_, v)| v.split(',')).find_map(|extension| {
            let mut parts = extension.split(';').map(str::trim);
            if !parts.next()?.eq_ignore_ascii_case(OFFER) { return None; }
            Some(parts.any(|p| p.eq_ignore_ascii_case("server_no_context_takeover")))
        })
}

impl<S> Inflating<S> {
    /// `max`: longest message accepted, in bytes, once decompressed.
    pub fn new(inner: S, max: usize) -> Self {
        Inflating { inner, stage: Stage::Handshake, raw: vec![], out: vec![], served: 0, inflater: Decompress::new(false), message: None, max }
    }

    pub fn inner(&self) -> &S { &self.inner }

    /// Turn what was read into something to serve; false when more bytes are needed.
    fn advance(&mut self) -> Result<bool> {
        match self.stage {
            Stage::Handshake => {
                let Some(end) = self.raw.windows(4).position(|w| w == b"\r\n\r\n") else {
                    if self.raw.len() > MAX_HEAD { return Err(invalid("handshake answer too long")); }
                    return Ok(false);
                };
                self.stage = match accepted(&String::from_utf8_lossy(&self.raw[..end])) { Some(reset) => Stage::Deflate { reset }, None => Stage::Plain };
                self.out.extend(self.raw.drain(..end + 4));
                Ok(true)
            }
            Stage::Plain => {
                let some = !self.raw.is_empty();
                self.out.append(&mut self.raw);
                Ok(some)
            }
            Stage::Deflate { reset } => self.frame(reset),
        }
    }

    fn frame(&mut self, reset: bool) -> Result<bool> {
        if self.raw.len() < 2 { return Ok(false); }
        let (first, second) = (self.raw[0], self.raw[1]);
        if second & 0x80 != 0 { return Err(invalid("masked frame from the server")); }
        let (head, length) = match second {
            126 => { if self.raw.len() < 4 { return Ok(false); } (4, u16::from_be_bytes([self.raw[2], self.raw[3]]) as u64) }
            127 => { if self.raw.len() < 10 { return Ok(false); } (10, u64::from_be_bytes(self.raw[2..10].try_into().unwrap())) }
            n => (2, n as u64),
        };
        if length > self.max as u64 { return Err(invalid("message too long")); }
        let end = head + length as usize;
        if self.raw.len() < end { return Ok(false); }
        let opcode = first & 0x0F;
        let starts = opcode < 8 && opcode != 0 && first & RSV1 != 0;
        let goes_on = opcode == 0 && first & RSV1 == 0 && self.message.is_some();
        if starts && self.message.is_some() { return Err(invalid("message started inside another one")); }
        if !starts && !goes_on {
            // Pings and uncompressed messages: as they are.
            self.out.extend(self.raw.drain(..end));
            return Ok(true);
        }
        let (kind, mut data) = self.message.take().unwrap_or((opcode, vec![]));
        data.extend_from_slice(&self.raw[head..end]);
        self.raw.drain(..end);
        if data.len() > self.max { return Err(invalid("message too long")); }
        if first & FIN == 0 { self.message = Some((kind, data)); return Ok(true); }
        // The sender takes these four bytes off the end of every message.
        data.extend_from_slice(&[0, 0, 0xFF, 0xFF]);
        if reset { self.inflater.reset(false); }
        let text = self.inflate(&data)?;
        self.out.push(FIN | kind);
        match text.len() {
            n @ 0..=125 => self.out.push(n as u8),
            n @ 126..=65535 => { self.out.push(126); self.out.extend((n as u16).to_be_bytes()); }
            n => { self.out.push(127); self.out.extend((n as u64).to_be_bytes()); }
        }
        self.out.extend(text);
        Ok(true)
    }

    fn inflate(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity((data.len() * 4).clamp(1024, 1 << 20));
        let start = self.inflater.total_in();
        loop {
            let (used, made) = ((self.inflater.total_in() - start) as usize, out.len());
            let status = self.inflater.decompress_vec(&data[used..], &mut out, FlushDecompress::Sync).map_err(|_| invalid("damaged compressed message"))?;
            if out.len() > self.max { return Err(invalid("message too long")); }
            if status == Status::StreamEnd { self.inflater.reset(false); return Ok(out); }
            if out.len() < out.capacity() {
                let now = (self.inflater.total_in() - start) as usize;
                if now >= data.len() { return Ok(out); }
                if now == used && out.len() == made { return Err(invalid("damaged compressed message")); }
            }
            out.reserve(out.capacity().max(1024));
        }
    }
}

impl<S: Read> Read for Inflating<S> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        loop {
            if self.served < self.out.len() {
                let n = buf.len().min(self.out.len() - self.served);
                buf[..n].copy_from_slice(&self.out[self.served..self.served + n]);
                self.served += n;
                if self.served == self.out.len() { self.out.clear(); self.served = 0; }
                return Ok(n);
            }
            if self.advance()? { continue; }
            let mut chunk = [0u8; 16 << 10];
            let n = self.inner.read(&mut chunk)?;
            if n == 0 { return Ok(0); }
            self.raw.extend_from_slice(&chunk[..n]);
        }
    }
}

impl<S: Write> Write for Inflating<S> {
    fn write(&mut self, buf: &[u8]) -> Result<usize> { self.inner.write(buf) }
    fn flush(&mut self) -> Result<()> { self.inner.flush() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compress, Compression, FlushCompress};

    /// Gives `step` bytes at a time, with a timeout between two reads.
    struct Slow { data: Vec<u8>, at: usize, step: usize, wait: bool }
    impl Read for Slow {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
            self.wait = !self.wait;
            if self.wait { return Err(ErrorKind::WouldBlock.into()); }
            let n = self.step.min(buf.len()).min(self.data.len() - self.at);
            buf[..n].copy_from_slice(&self.data[self.at..self.at + n]);
            self.at += n;
            Ok(n)
        }
    }

    fn deflate(c: &mut Compress, text: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len() + 1024);
        c.compress_vec(text, &mut out, FlushCompress::Sync).unwrap();
        assert!(out.ends_with(&[0, 0, 0xFF, 0xFF]));
        out.truncate(out.len() - 4);
        out
    }
    fn frame(first: u8, data: &[u8]) -> Vec<u8> {
        let mut f = vec![first];
        match data.len() { n @ 0..=125 => f.push(n as u8), n @ 126..=65535 => { f.push(126); f.extend((n as u16).to_be_bytes()); } n => { f.push(127); f.extend((n as u64).to_be_bytes()); } }
        f.extend(data);
        f
    }
    fn read_all(data: Vec<u8>, step: usize, max: usize) -> Result<Vec<u8>> {
        let end = data.len();
        let mut s = Inflating::new(Slow { data, at: 0, step, wait: false }, max);
        let (mut got, mut buf) = (vec![], [0u8; 1000]);
        loop {
            match s.read(&mut buf) { Ok(0) => { assert_eq!(s.inner.at, end); return Ok(got); } Ok(n) => got.extend(&buf[..n]), Err(e) if e.kind() == ErrorKind::WouldBlock => {} Err(e) => return Err(e) }
        }
    }

    #[test]
    fn messages_come_out_plain() {
        let long: Vec<u8> = (0..200_000u32).flat_map(|i| format!("{} ", i * 7919 % 1000).into_bytes()).collect();
        for reset in [false, true] {
            let head = format!("HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Extensions: permessage-deflate; {}server_max_window_bits=11\r\n\r\n", if reset { "server_no_context_takeover; " } else { "" });
            let mut c = Compress::new(Compression::default(), false);
            let mut pack = |t: &[u8]| { if reset { c.reset(); } deflate(&mut c, t) };
            let (mut sent, mut expected) = (head.clone().into_bytes(), head.into_bytes());
            for text in [&b"hello hello hello"[..], b"hello hello again", b"", &long] { sent.extend(frame(FIN | RSV1 | 1, &pack(text))); expected.extend(frame(FIN | 1, text)); }
            // In three frames, with a ping between two of them, then an uncompressed message.
            let parts = pack(b"hello in three parts");
            let ping = frame(FIN | 9, b"?");
            for f in [frame(RSV1 | 1, &parts[..3]), ping.clone(), frame(0, &parts[3..5]), frame(FIN, &parts[5..]), frame(FIN | 1, b"plain")] { sent.extend(f); }
            for f in [ping, frame(FIN | 1, b"hello in three parts"), frame(FIN | 1, b"plain")] { expected.extend(f); }
            for step in [7, 4096, 1 << 20] { assert!(read_all(sent.clone(), step, 1 << 24).unwrap() == expected, "reset {reset}, step {step}"); }
            assert!(read_all(sent.clone(), 4096, 100_000).is_err(), "limit on the decompressed size");
        }
    }

    #[test]
    fn refused_compression_changes_nothing() {
        let mut data = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n".to_vec();
        data.extend(frame(FIN | 1, b"plain"));
        assert_eq!(read_all(data.clone(), 5, 1 << 20).unwrap(), data);
    }

    #[test]
    fn damaged_messages_are_refused() {
        let mut data = b"HTTP/1.1 101 X\r\nsec-websocket-extensions: permessage-deflate\r\n\r\n".to_vec();
        data.extend(frame(FIN | RSV1 | 1, &[0xFF; 40]));
        assert!(read_all(data, 64, 1 << 20).is_err());
    }
}
