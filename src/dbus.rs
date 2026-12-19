use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub(crate) const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
pub(crate) const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";
const METHOD_CALL: u8 = 1;
const METHOD_RETURN: u8 = 2;
const ERROR: u8 = 3;
pub(crate) const SIGNAL: u8 = 4;
const NO_REPLY: u8 = 1;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Byte(u8),
    Bool(bool),
    Int(i32),
    Uint(u32),
    Str(String),
    Strs(Vec<String>),
    Hints(Vec<(String, Value)>),
}

impl Value {
    fn signature(&self) -> &'static str {
        match self {
            Value::Byte(_) => "y",
            Value::Bool(_) => "b",
            Value::Int(_) => "i",
            Value::Uint(_) => "u",
            Value::Str(_) => "s",
            Value::Strs(_) => "as",
            Value::Hints(_) => "a{sv}",
        }
    }
}

#[derive(Default)]
struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn align(&mut self, to: usize) {
        while !self.buf.len().is_multiple_of(to) {
            self.buf.push(0);
        }
    }

    fn u32(&mut self, value: u32) {
        self.align(4);
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn str(&mut self, text: &str) {
        self.u32(text.len() as u32);
        self.buf.extend_from_slice(text.as_bytes());
        self.buf.push(0);
    }

    fn sig(&mut self, sig: &str) {
        self.buf.push(sig.len() as u8);
        self.buf.extend_from_slice(sig.as_bytes());
        self.buf.push(0);
    }

    fn array(&mut self, element_align: usize, fill: impl FnOnce(&mut Writer)) {
        self.u32(0);
        let at = self.buf.len() - 4;
        self.align(element_align);
        let start = self.buf.len();
        fill(self);
        let len = (self.buf.len() - start) as u32;
        self.buf[at..at + 4].copy_from_slice(&len.to_le_bytes());
    }

    fn value(&mut self, value: &Value) {
        match value {
            Value::Byte(b) => self.buf.push(*b),
            Value::Bool(b) => self.u32(u32::from(*b)),
            Value::Int(i) => self.u32(*i as u32),
            Value::Uint(u) => self.u32(*u),
            Value::Str(s) => self.str(s),
            Value::Strs(items) => self.array(4, |w| items.iter().for_each(|s| w.str(s))),
            Value::Hints(pairs) => self.array(8, |w| {
                for (name, value) in pairs {
                    w.align(8);
                    w.str(name);
                    w.sig(value.signature());
                    w.value(value);
                }
            }),
        }
    }
}

pub(crate) struct Call<'a> {
    pub kind: u8,
    pub flags: u8,
    pub serial: u32,
    pub path: &'a str,
    pub interface: &'a str,
    pub member: &'a str,
    pub destination: &'a str,
    pub body: &'a [Value],
}

pub(crate) fn message(call: &Call) -> Vec<u8> {
    let mut body = Writer::default();
    body.buf.reserve(256);
    let signature: String = call.body.iter().map(Value::signature).collect();
    for value in call.body {
        body.value(value);
    }
    let mut out = Writer::default();
    out.buf.extend_from_slice(&[b'l', call.kind, call.flags, 1]);
    out.u32(body.buf.len() as u32);
    out.u32(call.serial);
    let fields: [(u8, &str, &str); 4] = [
        (1, "o", call.path),
        (2, "s", call.interface),
        (3, "s", call.member),
        (6, "s", call.destination),
    ];
    out.array(8, |w| {
        for (code, sig, text) in fields {
            w.align(8);
            w.buf.push(code);
            w.sig(sig);
            w.str(text);
        }
        if !signature.is_empty() {
            w.align(8);
            w.buf.push(8);
            w.sig("g");
            w.sig(&signature);
        }
    });
    out.align(8);
    out.buf.extend_from_slice(&body.buf);
    out.buf
}

fn call(to: (&str, &str), serial: u32, flags: u8, member: &str, body: &[Value]) -> Vec<u8> {
    message(&Call {
        kind: METHOD_CALL,
        flags,
        serial,
        path: to.1,
        interface: to.0,
        member,
        destination: to.0,
        body,
    })
}

pub(crate) fn method(serial: u32, member: &str, body: &[Value]) -> Vec<u8> {
    call((NOTIFICATIONS, NOTIFICATIONS_PATH), serial, 0, member, body)
}

#[derive(Debug, PartialEq)]
pub(crate) enum Incoming {
    Reply {
        to: u32,
        id: Option<u32>,
        strings: Vec<String>,
    },
    Failed {
        to: u32,
    },
    Action {
        id: u32,
        action: String,
    },
    Closed {
        id: u32,
    },
    Token {
        id: u32,
        token: String,
    },
    Other,
}

pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pub at: usize,
    big: bool,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8], at: usize) -> Reader<'a> {
        Reader {
            big: buf.first() == Some(&b'B'),
            buf,
            at,
        }
    }

    fn align(&mut self, to: usize) {
        self.at = self.at.div_ceil(to) * to;
    }

    fn u8(&mut self) -> Option<u8> {
        let b = *self.buf.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.align(4);
        let bytes: [u8; 4] = self.buf.get(self.at..self.at + 4)?.try_into().ok()?;
        self.at += 4;
        Some(if self.big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    }

    fn bytes(&mut self, len: usize) -> Option<&[u8]> {
        let out = self.buf.get(self.at..self.at + len)?;
        self.at += len + 1;
        Some(out)
    }

    pub fn str(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        Some(String::from_utf8_lossy(self.bytes(len)?).into_owned())
    }

    fn sig(&mut self) -> Option<String> {
        let len = self.u8()? as usize;
        Some(String::from_utf8_lossy(self.bytes(len)?).into_owned())
    }
}

pub(crate) fn body_start(fields: usize) -> usize {
    (16 + fields).div_ceil(8) * 8
}

pub(crate) fn frame_len(head: &[u8; 16]) -> Option<usize> {
    if !matches!(head[0], b'l' | b'B') {
        return None;
    }
    let mut r = Reader::new(head, 4);
    let body = r.u32()? as usize;
    r.at = 12;
    Some(body_start(r.u32()? as usize) + body)
}

pub(crate) fn parse(frame: &[u8]) -> Option<Incoming> {
    let mut r = Reader::new(frame, 1);
    let kind = r.u8()?;
    r.at = 4;
    let body_len = r.u32()? as usize;
    let _serial = r.u32()?;
    let fields_len = r.u32()? as usize;
    let fields_end = r.at + fields_len;
    let (mut member, mut interface, mut signature, mut reply) =
        (String::new(), String::new(), String::new(), None);
    while r.at < fields_end {
        r.align(8);
        let code = r.u8()?;
        let sig = r.sig()?;
        match sig.as_str() {
            "u" => {
                let value = r.u32()?;
                if code == 5 {
                    reply = Some(value);
                }
            }
            "s" | "o" => {
                let value = r.str()?;
                match code {
                    2 => interface = value,
                    3 => member = value,
                    _ => {}
                }
            }
            "g" => signature = r.sig()?,
            _ => return None,
        }
    }
    let start = body_start(fields_len);
    let mut b = Reader::new(frame.get(..start + body_len)?, start);
    match kind {
        METHOD_RETURN => {
            let to = reply?;
            let id = if signature == "u" { b.u32() } else { None };
            let mut strings = Vec::new();
            if signature == "as" {
                let len = b.u32()? as usize;
                let end = b.at + len;
                while b.at < end {
                    strings.push(b.str()?);
                }
            }
            Some(Incoming::Reply { to, id, strings })
        }
        ERROR => Some(Incoming::Failed { to: reply? }),
        SIGNAL if interface == NOTIFICATIONS => match (member.as_str(), signature.as_str()) {
            ("ActionInvoked", "us") => Some(Incoming::Action {
                id: b.u32()?,
                action: b.str()?,
            }),
            ("NotificationClosed", "uu") => Some(Incoming::Closed { id: b.u32()? }),
            ("ActivationToken", "us") => Some(Incoming::Token {
                id: b.u32()?,
                token: b.str()?,
            }),
            _ => Some(Incoming::Other),
        },
        _ => Some(Incoming::Other),
    }
}

fn address() -> Option<String> {
    if let Ok(value) = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        && !value.is_empty()
    {
        return Some(value);
    }
    let dir = std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .filter(|d| !d.is_empty())
        .or_else(|| uid().map(|u| format!("/run/user/{u}")))?;
    Some(format!("unix:path={dir}/bus"))
}

fn uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").ok().map(|m| m.uid())
}

fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = value.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn open(address: &str) -> Option<UnixStream> {
    use std::os::linux::net::SocketAddrExt;
    for entry in address.split(';') {
        let Some(rest) = entry.strip_prefix("unix:") else {
            continue;
        };
        for pair in rest.split(',') {
            let stream = match pair.split_once('=') {
                Some(("path", path)) => UnixStream::connect(unescape(path)),
                Some(("abstract", name)) => {
                    std::os::unix::net::SocketAddr::from_abstract_name(unescape(name).as_bytes())
                        .and_then(|addr| UnixStream::connect_addr(&addr))
                }
                _ => continue,
            };
            if let Ok(stream) = stream {
                return Some(stream);
            }
        }
    }
    None
}

pub(crate) const FIRST_SERIAL: u32 = 3;

pub(crate) fn read_frame(stream: &mut impl Read) -> Option<Vec<u8>> {
    let mut head = [0u8; 16];
    stream.read_exact(&mut head).ok()?;
    let len = frame_len(&head)?;
    if len > 1 << 26 {
        return None;
    }
    let mut frame = head.to_vec();
    frame.resize(len, 0);
    stream.read_exact(&mut frame[16..]).ok()?;
    Some(frame)
}

pub(crate) fn connect() -> Option<(UnixStream, bool)> {
    let mut stream = open(&address()?)?;
    let wait = Some(Duration::from_secs(2));
    stream.set_read_timeout(wait).ok()?;
    stream.set_write_timeout(wait).ok()?;
    let hex: String = uid()?
        .to_string()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    stream
        .write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes())
        .ok()?;
    let mut line = String::new();
    BufReader::new(&mut stream)
        .take(512)
        .read_line(&mut line)
        .ok()?;
    if !line.starts_with("OK ") {
        return None;
    }
    stream.write_all(b"BEGIN\r\n").ok()?;
    stream
        .write_all(&call((BUS, BUS_PATH), 1, 0, "Hello", &[]))
        .ok()?;
    let rule = format!("type='signal',interface='{NOTIFICATIONS}',path='{NOTIFICATIONS_PATH}'");
    stream
        .write_all(&call(
            (BUS, BUS_PATH),
            2,
            NO_REPLY,
            "AddMatch",
            &[Value::Str(rule)],
        ))
        .ok()?;
    stream
        .write_all(&method(FIRST_SERIAL, "GetCapabilities", &[]))
        .ok()?;
    let mut markup = false;
    loop {
        match parse(&read_frame(&mut stream)?)? {
            Incoming::Reply {
                to: FIRST_SERIAL,
                strings,
                ..
            } => {
                markup = strings.iter().any(|s| s == "body-markup");
                break;
            }
            Incoming::Failed { to: FIRST_SERIAL } => break,
            _ => {}
        }
    }
    stream.set_read_timeout(None).ok()?;
    Some((stream, markup))
}
