//! A small D-Bus client over the Unix socket, enough to publish objects (the tray) and to call
//! methods. No library: zbus and its async stack would add about a megabyte for the same thing.
//! Nothing here starts threads; the owner waits on [`Connection::fd`] and calls
//! [`Connection::receive`].

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::time::{Duration, Instant};

pub const CALL: u8 = 1;
pub const RETURN: u8 = 2;
pub const ERROR: u8 = 3;
pub const SIGNAL: u8 = 4;
const NO_REPLY: u8 = 1;
/// The specification's limit; anything larger is a broken stream.
const MAX_MESSAGE: usize = 128 * 1024 * 1024;

/// A D-Bus value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Byte(u8),
    Bool(bool),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    Double(f64),
    Str(String),
    Path(String),
    Sig(String),
    /// `ay`.
    Bytes(Vec<u8>),
    /// Element signature and elements.
    Array(String, Vec<Value>),
    Struct(Vec<Value>),
    Entry(Box<Value>, Box<Value>),
    Variant(Box<Value>),
}

impl Value {
    pub fn str(s: impl Into<String>) -> Value {
        Value::Str(s.into())
    }

    pub fn variant(v: Value) -> Value {
        Value::Variant(Box::new(v))
    }

    /// `a{sv}`.
    pub fn dict<'a>(entries: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
        Value::Array("{sv}".into(), entries.into_iter().map(|(k, v)| Value::Entry(Box::new(Value::str(k)), Box::new(Value::variant(v)))).collect())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) | Value::Path(s) | Value::Sig(s) => Some(s),
            Value::Variant(v) => v.as_str(),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Value::I32(v) => Some(*v),
            Value::U32(v) => i32::try_from(*v).ok(),
            Value::Variant(v) => v.as_i32(),
            _ => None,
        }
    }

    /// The elements of an array or the fields of a struct.
    pub fn items(&self) -> &[Value] {
        match self {
            Value::Array(_, v) | Value::Struct(v) => v,
            Value::Variant(v) => v.items(),
            _ => &[],
        }
    }

    fn signature(&self, out: &mut String) {
        match self {
            Value::Byte(_) => out.push('y'),
            Value::Bool(_) => out.push('b'),
            Value::I16(_) => out.push('n'),
            Value::U16(_) => out.push('q'),
            Value::I32(_) => out.push('i'),
            Value::U32(_) => out.push('u'),
            Value::I64(_) => out.push('x'),
            Value::U64(_) => out.push('t'),
            Value::Double(_) => out.push('d'),
            Value::Str(_) => out.push('s'),
            Value::Path(_) => out.push('o'),
            Value::Sig(_) => out.push('g'),
            Value::Bytes(_) => out.push_str("ay"),
            Value::Array(sig, _) => {
                out.push('a');
                out.push_str(sig);
            }
            Value::Struct(fields) => {
                out.push('(');
                fields.iter().for_each(|f| f.signature(out));
                out.push(')');
            }
            Value::Entry(k, v) => {
                out.push('{');
                k.signature(out);
                v.signature(out);
                out.push('}');
            }
            Value::Variant(_) => out.push('v'),
        }
    }
}

fn alignment(sig: u8) -> usize {
    match sig {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

/// The first complete type of a signature and the rest.
fn split_type(sig: &str) -> Option<(&str, &str)> {
    let b = sig.as_bytes();
    let mut i = 0;
    while *b.get(i)? == b'a' {
        i += 1;
    }
    if matches!(b[i], b'(' | b'{') {
        let mut depth = 0;
        loop {
            match b.get(i)? {
                b'(' | b'{' => depth += 1,
                b')' | b'}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
            i += 1;
        }
    }
    Some(sig.split_at(i + 1))
}

// ---- writing --------------------------------------------------------------------------------

fn pad(buf: &mut Vec<u8>, n: usize) {
    while buf.len() % n != 0 {
        buf.push(0);
    }
}

/// Fixed size values and string lengths, little endian, aligned to their size.
fn put<const N: usize>(buf: &mut Vec<u8>, bytes: [u8; N]) {
    pad(buf, N);
    buf.extend_from_slice(&bytes);
}

fn write(buf: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Byte(v) => buf.push(*v),
        Value::Bool(v) => put(buf, u32::from(*v).to_le_bytes()),
        Value::I16(v) => put(buf, v.to_le_bytes()),
        Value::U16(v) => put(buf, v.to_le_bytes()),
        Value::I32(v) => put(buf, v.to_le_bytes()),
        Value::U32(v) => put(buf, v.to_le_bytes()),
        Value::I64(v) => put(buf, v.to_le_bytes()),
        Value::U64(v) => put(buf, v.to_le_bytes()),
        Value::Double(v) => put(buf, v.to_le_bytes()),
        Value::Str(s) | Value::Path(s) => {
            put(buf, (s.len() as u32).to_le_bytes());
            buf.extend_from_slice(s.as_bytes());
            buf.push(0);
        }
        Value::Sig(s) => {
            buf.push(s.len() as u8);
            buf.extend_from_slice(s.as_bytes());
            buf.push(0);
        }
        Value::Bytes(bytes) => {
            put(buf, (bytes.len() as u32).to_le_bytes());
            buf.extend_from_slice(bytes);
        }
        Value::Array(sig, items) => {
            put(buf, 0u32.to_le_bytes());
            let at = buf.len() - 4;
            pad(buf, alignment(sig.as_bytes()[0]));
            let start = buf.len();
            items.iter().for_each(|v| write(buf, v));
            let len = (buf.len() - start) as u32;
            buf[at..at + 4].copy_from_slice(&len.to_le_bytes());
        }
        Value::Struct(fields) => {
            pad(buf, 8);
            fields.iter().for_each(|f| write(buf, f));
        }
        Value::Entry(k, v) => {
            pad(buf, 8);
            write(buf, k);
            write(buf, v);
        }
        Value::Variant(v) => {
            let mut sig = String::new();
            v.signature(&mut sig);
            write(buf, &Value::Sig(sig));
            write(buf, v);
        }
    }
}

// ---- reading --------------------------------------------------------------------------------

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    big: bool,
    depth: u32,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.data.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }

    fn align(&mut self, n: usize) -> Option<()> {
        self.take((n - self.at % n) % n).map(|_| ())
    }

    fn fixed<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.align(N)?;
        let mut b: [u8; N] = self.take(N)?.try_into().ok()?;
        if self.big {
            b.reverse();
        }
        Some(b)
    }

    fn u32(&mut self) -> Option<u32> {
        self.fixed().map(u32::from_le_bytes)
    }

    fn text(&mut self, len: usize) -> Option<String> {
        let s = String::from_utf8(self.take(len)?.to_vec()).ok()?;
        self.take(1)?;
        Some(s)
    }

    fn value(&mut self, sig: &str) -> Option<Value> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let v = self.value_of(sig);
        self.depth -= 1;
        v
    }

    fn value_of(&mut self, sig: &str) -> Option<Value> {
        let code = *sig.as_bytes().first()?;
        Some(match code {
            b'y' => Value::Byte(self.take(1)?[0]),
            b'b' => Value::Bool(self.u32()? != 0),
            b'n' => Value::I16(i16::from_le_bytes(self.fixed()?)),
            b'q' => Value::U16(u16::from_le_bytes(self.fixed()?)),
            b'i' => Value::I32(i32::from_le_bytes(self.fixed()?)),
            b'u' | b'h' => Value::U32(self.u32()?),
            b'x' => Value::I64(i64::from_le_bytes(self.fixed()?)),
            b't' => Value::U64(u64::from_le_bytes(self.fixed()?)),
            b'd' => Value::Double(f64::from_le_bytes(self.fixed()?)),
            b's' | b'o' => {
                let n = self.u32()? as usize;
                let s = self.text(n)?;
                if code == b's' {
                    Value::Str(s)
                } else {
                    Value::Path(s)
                }
            }
            b'g' => {
                let n = self.take(1)?[0] as usize;
                Value::Sig(self.text(n)?)
            }
            b'a' => {
                let element = split_type(&sig[1..])?.0;
                let len = self.u32()? as usize;
                self.align(alignment(element.as_bytes()[0]))?;
                if element == "y" {
                    return Some(Value::Bytes(self.take(len)?.to_vec()));
                }
                let end = self.at.checked_add(len).filter(|&e| e <= self.data.len())?;
                let mut items = Vec::new();
                while self.at < end {
                    items.push(self.value(element)?);
                }
                Value::Array(element.to_string(), items)
            }
            b'(' | b'{' => {
                self.align(8)?;
                let mut rest = sig.get(1..sig.len() - 1)?;
                let mut fields = Vec::new();
                while !rest.is_empty() {
                    let (one, after) = split_type(rest)?;
                    fields.push(self.value(one)?);
                    rest = after;
                }
                if code == b'(' {
                    Value::Struct(fields)
                } else {
                    let mut it = fields.into_iter();
                    Value::Entry(Box::new(it.next()?), Box::new(it.next()?))
                }
            }
            b'v' => {
                let n = self.take(1)?[0] as usize;
                let inner = self.text(n)?;
                Value::variant(self.value(split_type(&inner)?.0)?)
            }
            _ => return None,
        })
    }
}

// ---- messages -------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub kind: u8,
    pub flags: u8,
    pub serial: u32,
    pub reply_serial: u32,
    pub path: String,
    pub interface: String,
    pub member: String,
    /// The error name of an [`ERROR`].
    pub error: String,
    pub destination: String,
    pub sender: String,
    pub body: Vec<Value>,
}

impl Message {
    pub fn call(destination: &str, path: &str, interface: &str, member: &str, body: Vec<Value>) -> Message {
        Message { kind: CALL, destination: destination.into(), path: path.into(), interface: interface.into(), member: member.into(), body, ..Message::default() }
    }

    pub fn signal(path: &str, interface: &str, member: &str, body: Vec<Value>) -> Message {
        Message { kind: SIGNAL, flags: NO_REPLY, path: path.into(), interface: interface.into(), member: member.into(), body, ..Message::default() }
    }

    pub fn reply(to: &Message, body: Vec<Value>) -> Message {
        Message { kind: RETURN, flags: NO_REPLY, reply_serial: to.serial, destination: to.sender.clone(), body, ..Message::default() }
    }

    pub fn error_reply(to: &Message, name: &str, text: &str) -> Message {
        Message { kind: ERROR, error: name.into(), ..Message::reply(to, vec![Value::str(text)]) }
    }

    pub fn wants_reply(&self) -> bool {
        self.kind == CALL && self.flags & NO_REPLY == 0
    }

    fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        let mut signature = String::new();
        for v in &self.body {
            v.signature(&mut signature);
            write(&mut body, v);
        }
        let mut fields = Vec::new();
        let mut field = |code: u8, v: Value| fields.push(Value::Struct(vec![Value::Byte(code), Value::variant(v)]));
        for (code, text) in [(1, &self.path), (2, &self.interface), (3, &self.member), (4, &self.error), (6, &self.destination), (7, &self.sender)] {
            if !text.is_empty() {
                field(code, if code == 1 { Value::Path(text.clone()) } else { Value::str(text.clone()) });
            }
        }
        if self.reply_serial != 0 {
            field(5, Value::U32(self.reply_serial));
        }
        if !signature.is_empty() {
            field(8, Value::Sig(signature));
        }
        let mut out = vec![b'l', self.kind, self.flags, 1];
        put(&mut out, (body.len() as u32).to_le_bytes());
        put(&mut out, self.serial.to_le_bytes());
        write(&mut out, &Value::Array("(yv)".into(), fields));
        pad(&mut out, 8);
        out.extend_from_slice(&body);
        out
    }

    /// The first message in `data` and its length, None while it is not complete.
    fn decode(data: &[u8]) -> Result<Option<(Message, usize)>, String> {
        let bad = || "D-Bus: broken message".to_string();
        if data.len() < 16 {
            return Ok(None);
        }
        let big = data[0] == b'B';
        let word = |i: usize| {
            let b: [u8; 4] = [data[i], data[i + 1], data[i + 2], data[i + 3]];
            if big {
                u32::from_be_bytes(b)
            } else {
                u32::from_le_bytes(b)
            }
        };
        let (body_len, fields_len) = (word(4) as usize, word(12) as usize);
        if body_len > MAX_MESSAGE || fields_len > MAX_MESSAGE {
            return Err(bad());
        }
        let body_at = (16 + fields_len + 7) & !7;
        let total = body_at + body_len;
        if data.len() < total {
            return Ok(None);
        }
        let mut m = Message { kind: data[1], flags: data[2], serial: word(8), ..Message::default() };
        let mut header = Reader { data: &data[..16 + fields_len], at: 12, big, depth: 0 };
        let fields = header.value("a(yv)").ok_or_else(bad)?;
        let mut signature = String::new();
        for f in fields.items() {
            let [Value::Byte(code), v] = f.items() else { return Err(bad()) };
            let text = || v.as_str().unwrap_or_default().to_string();
            match code {
                1 => m.path = text(),
                2 => m.interface = text(),
                3 => m.member = text(),
                4 => m.error = text(),
                5 => m.reply_serial = v.as_i32().unwrap_or(0) as u32,
                6 => m.destination = text(),
                7 => m.sender = text(),
                8 => signature = text(),
                _ => {}
            }
        }
        let mut body = Reader { data: &data[body_at..total], at: 0, big, depth: 0 };
        let mut rest = signature.as_str();
        while !rest.is_empty() {
            let (one, after) = split_type(rest).ok_or_else(bad)?;
            m.body.push(body.value(one).ok_or_else(bad)?);
            rest = after;
        }
        Ok(Some((m, total)))
    }
}

// ---- the connection -------------------------------------------------------------------------

/// `%xx` in bus addresses.
fn unescape(value: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = value.as_bytes();
    while let Some((&c, after)) = rest.split_first() {
        let hex = (c == b'%').then(|| after.get(..2).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok())).flatten();
        match hex {
            Some(b) => {
                out.push(b);
                rest = &after[2..];
            }
            None => {
                out.push(c);
                rest = after;
            }
        }
    }
    out
}

/// The first usable `unix:` socket of a bus address list.
fn open(addresses: &str) -> std::io::Result<UnixStream> {
    use std::os::unix::ffi::OsStringExt;
    let mut last = std::io::Error::new(ErrorKind::Unsupported, "no unix: address");
    for address in addresses.split(';') {
        let Some(keys) = address.strip_prefix("unix:") else { continue };
        for (key, value) in keys.split(',').filter_map(|k| k.split_once('=')) {
            let stream = match key {
                "path" => UnixStream::connect(std::path::PathBuf::from(std::ffi::OsString::from_vec(unescape(value)))),
                "abstract" => SocketAddr::from_abstract_name(unescape(value)).and_then(|a| UnixStream::connect_addr(&a)),
                _ => continue,
            };
            match stream {
                Ok(s) => return Ok(s),
                Err(e) => last = e,
            }
        }
    }
    Err(last)
}

/// The address of the session bus.
pub fn session_address() -> Option<String> {
    let given = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().filter(|a| !a.is_empty());
    given.or_else(|| std::env::var("XDG_RUNTIME_DIR").ok().map(|d| format!("unix:path={d}/bus")))
}

pub struct Connection {
    stream: UnixStream,
    buffer: Vec<u8>,
    serial: u32,
    /// Messages that arrived while waiting for a reply.
    queue: VecDeque<Message>,
    /// Our unique name on the bus.
    pub name: String,
}

impl Connection {
    pub fn open(address: &str) -> Result<Connection, String> {
        let failed = |e: std::io::Error| format!("D-Bus: {e}");
        let mut stream = open(address).map_err(failed)?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).map_err(failed)?;
        stream.set_write_timeout(Some(Duration::from_secs(5))).map_err(failed)?;
        // SASL EXTERNAL: the socket tells the bus who we are.
        let uid = std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m)).map_err(failed)?;
        let hex: String = uid.to_string().bytes().map(|b| format!("{b:02x}")).collect();
        write!(stream, "\0AUTH EXTERNAL {hex}\r\n").map_err(failed)?;
        let mut line = Vec::new();
        while !line.ends_with(b"\r\n") && line.len() < 512 {
            let mut byte = [0];
            stream.read_exact(&mut byte).map_err(failed)?;
            line.push(byte[0]);
        }
        if !line.starts_with(b"OK ") {
            return Err("D-Bus: the bus refused the login".into());
        }
        stream.write_all(b"BEGIN\r\n").map_err(failed)?;
        let mut c = Connection { stream, buffer: Vec::new(), serial: 0, queue: VecDeque::new(), name: String::new() };
        let hello = c.bus("Hello", vec![])?;
        c.name = hello.body.first().and_then(Value::as_str).unwrap_or_default().to_string();
        Ok(c)
    }

    pub fn fd(&self) -> RawFd {
        self.stream.as_raw_fd()
    }

    /// Send a message and return its serial.
    pub fn send(&mut self, mut m: Message) -> Result<u32, String> {
        self.serial = self.serial.wrapping_add(1).max(1);
        m.serial = self.serial;
        self.stream.write_all(&m.encode()).map_err(|e| format!("D-Bus: {e}"))?;
        Ok(self.serial)
    }

    /// Call a method of the bus itself.
    pub fn bus(&mut self, member: &str, body: Vec<Value>) -> Result<Message, String> {
        self.call(Message::call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", member, body))
    }

    /// Send a call and wait for its answer; other messages are kept for [`Connection::receive`].
    pub fn call(&mut self, m: Message) -> Result<Message, String> {
        let member = m.member.clone();
        let serial = self.send(m)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            while let Some((m, used)) = Message::decode(&self.buffer)? {
                self.buffer.drain(..used);
                if m.reply_serial != serial || !matches!(m.kind, RETURN | ERROR) {
                    self.queue.push_back(m);
                } else if m.kind == ERROR {
                    return Err(format!("D-Bus {member}: {} {}", m.error, m.body.first().and_then(Value::as_str).unwrap_or_default()));
                } else {
                    return Ok(m);
                }
            }
            if Instant::now() > deadline || !self.fill()? {
                return Err(format!("D-Bus {member}: no answer"));
            }
        }
    }

    /// Read once; false when nothing came in time (or at once, when not blocking).
    fn fill(&mut self) -> Result<bool, String> {
        let mut chunk = [0; 4096];
        match self.stream.read(&mut chunk) {
            Ok(0) => Err("D-Bus: the bus closed the connection".into()),
            Ok(n) => {
                self.buffer.extend_from_slice(&chunk[..n]);
                Ok(true)
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(false),
            Err(e) if e.kind() == ErrorKind::Interrupted => Ok(true),
            Err(e) => Err(format!("D-Bus: {e}")),
        }
    }

    /// The messages that are there, without waiting.
    pub fn receive(&mut self) -> Result<Vec<Message>, String> {
        let failed = |e: std::io::Error| format!("D-Bus: {e}");
        self.stream.set_nonblocking(true).map_err(failed)?;
        let read = loop {
            match self.fill() {
                Ok(true) => {}
                other => break other,
            }
        };
        self.stream.set_nonblocking(false).map_err(failed)?;
        let mut out: Vec<Message> = self.queue.drain(..).collect();
        while let Some((m, used)) = Message::decode(&self.buffer)? {
            self.buffer.drain(..used);
            out.push(m);
        }
        // What arrived before the bus closed is still worth handling.
        if out.is_empty() {
            read?;
        }
        Ok(out)
    }

    /// Whether [`Connection::receive`] has something without the socket being readable.
    pub fn pending(&self) -> bool {
        !self.queue.is_empty() || matches!(Message::decode(&self.buffer), Ok(Some(_)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_wire() {
        let item = Value::Struct(vec![Value::I32(7), Value::dict([("label", Value::str("Ünicode")), ("enabled", Value::Bool(false))]), Value::Array("v".into(), vec![Value::variant(Value::Byte(1))])]);
        let mut m = Message::call("a.b", "/c", "d.e", "F", vec![Value::U32(3), item, Value::Bytes(vec![1, 2, 3]), Value::Array("(iiay)".into(), vec![]), Value::Double(0.5), Value::U64(9), Value::Path("/x".into()), Value::Array("i".into(), vec![Value::I32(-1)])]);
        m.serial = 5;
        let mut wire = m.encode();
        let len = wire.len();
        assert_eq!(Message::decode(&wire[..len - 1]).unwrap(), None, "incomplete");
        wire.extend_from_slice(b"more");
        assert_eq!(Message::decode(&wire).unwrap(), Some((m, len)));
    }

    #[test]
    fn types_split_off_the_front() {
        assert_eq!(split_type("a{sv}i"), Some(("a{sv}", "i")));
        assert_eq!(split_type("(ia{sv}av)u"), Some(("(ia{sv}av)", "u")));
        assert_eq!(split_type("aaiay"), Some(("aai", "ay")));
        assert_eq!(split_type("("), None);
        assert_eq!(split_type("a"), None);
    }

    #[test]
    fn addresses_are_unescaped() {
        assert_eq!(unescape("/tmp/dbus%2dx"), b"/tmp/dbus-x");
        assert_eq!(unescape("100%"), b"100%");
    }
}
