use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::dbus::{self, Incoming, Value};
use crate::{App, Cmd, Event, Shown, text};

const RETRY: Duration = Duration::from_secs(30);

pub(crate) type Clicked = (String, Option<String>);

fn hints(app: &App, shown: &Shown) -> Vec<(String, Value)> {
    let mut hints = vec![
        ("urgency".to_string(), Value::Byte(shown.urgency as u8)),
        ("suppress-sound".to_string(), Value::Bool(true)),
    ];
    if !app.desktop_id.is_empty() {
        hints.push((
            "desktop-entry".to_string(),
            Value::Str(app.desktop_id.clone()),
        ));
    }
    hints
}

fn actions(app: &App, shown: &Shown) -> Vec<String> {
    if shown.click.is_nothing() {
        Vec::new()
    } else {
        vec!["default".to_string(), app.name.clone()]
    }
}

fn icon(app: &App) -> String {
    app.icon
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(crate) fn notify_body(app: &App, shown: &Shown, replaces: u32, markup: bool) -> Vec<Value> {
    let joined = shown.body.join("\n");
    let body = if markup { text::xml(&joined) } else { joined };
    vec![
        Value::Str(app.name.clone()),
        Value::Uint(replaces),
        Value::Str(icon(app)),
        Value::Str(shown.summary.clone()),
        Value::Str(body),
        Value::Strs(actions(app, shown)),
        Value::Hints(hints(app, shown)),
        Value::Int(-1),
    ]
}

pub(crate) fn notify_send_args(app: &App, shown: &Shown, replaces: Option<u32>) -> Vec<String> {
    let mut args = vec!["-a".to_string(), app.name.clone()];
    let icon = icon(app);
    if !icon.is_empty() {
        args.extend(["-i".into(), icon]);
    }
    for (name, value) in hints(app, shown) {
        let hint = match value {
            Value::Byte(b) => format!("byte:{name}:{b}"),
            Value::Bool(b) => format!("boolean:{name}:{b}"),
            Value::Str(s) => format!("string:{name}:{s}"),
            _ => continue,
        };
        args.extend(["-h".into(), hint]);
    }
    args.push("-p".into());
    if let Some(id) = replaces {
        args.extend(["-r".into(), id.to_string()]);
    }
    if let [action, label] = actions(app, shown).as_slice() {
        args.extend(["-A".into(), format!("{action}={label}"), "--wait".into()]);
    }
    args.extend(["--".into(), shown.summary.clone(), shown.body.join("\n")]);
    args
}

pub(crate) struct Session {
    pub serial: u32,
    pub markup: bool,
    pub ids: HashMap<String, u32>,
    pending: HashMap<u32, String>,
    waiting: HashMap<String, Shown>,
    closing: HashSet<String>,
    tokens: HashMap<u32, String>,
}

impl Session {
    pub fn new(markup: bool) -> Session {
        Session {
            serial: dbus::FIRST_SERIAL,
            markup,
            ids: HashMap::new(),
            pending: HashMap::new(),
            waiting: HashMap::new(),
            closing: HashSet::new(),
            tokens: HashMap::new(),
        }
    }

    fn next(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1).max(1);
        self.serial
    }

    fn is_pending(&self, key: &str) -> bool {
        self.pending.values().any(|k| k == key)
    }

    pub fn show(&mut self, app: &App, shown: Shown) -> Option<Vec<u8>> {
        if self.is_pending(&shown.key) {
            self.closing.remove(&shown.key);
            self.waiting.insert(shown.key.clone(), shown);
            return None;
        }
        let replaces = self.ids.get(&shown.key).copied().unwrap_or(0);
        let serial = self.next();
        let message = dbus::method(
            serial,
            "Notify",
            &notify_body(app, &shown, replaces, self.markup),
        );
        self.pending.insert(serial, shown.key);
        Some(message)
    }

    pub fn close(&mut self, key: &str) -> Option<Vec<u8>> {
        self.waiting.remove(key);
        if self.is_pending(key) {
            self.closing.insert(key.to_string());
            return None;
        }
        let id = self.ids.remove(key)?;
        let serial = self.next();
        Some(dbus::method(
            serial,
            "CloseNotification",
            &[Value::Uint(id)],
        ))
    }

    pub fn incoming(&mut self, app: &App, incoming: Incoming) -> (Vec<Vec<u8>>, Option<Clicked>) {
        match incoming {
            Incoming::Reply { to, id, .. } => {
                let Some(key) = self.pending.remove(&to) else {
                    return (Vec::new(), None);
                };
                if let Some(id) = id.filter(|id| *id != 0) {
                    self.ids.insert(key.clone(), id);
                }
                (self.after(app, &key), None)
            }
            Incoming::Failed { to } => match self.pending.remove(&to) {
                Some(key) => (self.after(app, &key), None),
                None => (Vec::new(), None),
            },
            Incoming::Token { id, token } => {
                self.tokens.insert(id, token);
                (Vec::new(), None)
            }
            Incoming::Action { id, action } => {
                let token = self.tokens.remove(&id);
                if action != "default" {
                    return (Vec::new(), None);
                }
                let key = self
                    .ids
                    .iter()
                    .find(|(_, v)| **v == id)
                    .map(|(k, _)| (k.clone(), token));
                (Vec::new(), key)
            }
            Incoming::Closed { id } => {
                self.ids.retain(|_, v| *v != id);
                self.tokens.remove(&id);
                (Vec::new(), None)
            }
            _ => (Vec::new(), None),
        }
    }

    fn after(&mut self, app: &App, key: &str) -> Vec<Vec<u8>> {
        if self.closing.remove(key) {
            return self.close(key).into_iter().collect();
        }
        match self.waiting.remove(key) {
            Some(shown) => self.show(app, shown).into_iter().collect(),
            None => Vec::new(),
        }
    }
}

pub(crate) struct Linux {
    events: Sender<Cmd>,
    conn: Option<UnixStream>,
    tried: Option<Instant>,
    generation: u32,
    session: Session,
}

impl Linux {
    pub fn new(events: Sender<Cmd>) -> Linux {
        Linux {
            events,
            conn: None,
            tried: None,
            generation: 0,
            session: Session::new(false),
        }
    }

    fn bus(&mut self) -> bool {
        if self.conn.is_some() {
            return true;
        }
        if self.tried.is_some_and(|at| at.elapsed() < RETRY) {
            return false;
        }
        self.tried = Some(Instant::now());
        self.listen().is_some()
    }

    fn listen(&mut self) -> Option<()> {
        let (stream, markup) = dbus::connect()?;
        let mut reader = stream.try_clone().ok()?;
        let events = self.events.clone();
        let generation = self.generation.wrapping_add(1);
        std::thread::Builder::new()
            .name("pito-notify-bus".into())
            .spawn(move || {
                while let Some(frame) = dbus::read_frame(&mut reader) {
                    if events
                        .send(Cmd::Event(Event::Bus(generation, frame)))
                        .is_err()
                    {
                        return;
                    }
                }
                let _ = events.send(Cmd::Event(Event::BusLost(generation)));
            })
            .ok()?;
        self.generation = generation;
        self.session = Session::new(markup);
        self.conn = Some(stream);
        Some(())
    }

    fn write(&mut self, message: Vec<u8>) {
        if let Some(stream) = self.conn.as_mut()
            && stream.write_all(&message).is_err()
        {
            self.hang_up();
        }
    }

    fn hang_up(&mut self) {
        if let Some(stream) = self.conn.take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        self.tried = None;
    }

    fn fallback_show(&mut self, app: &App, shown: Shown) {
        let replaces = self.session.ids.get(&shown.key).copied();
        let mut command = Command::new("notify-send");
        command.args(notify_send_args(app, &shown, replaces));
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let Ok(mut child) = command.spawn() else {
            return;
        };
        let key = shown.key;
        let events = self.events.clone();
        std::thread::spawn(move || {
            if let Some(out) = child.stdout.take() {
                let mut lines = BufReader::new(out).lines().map_while(Result::ok);
                if let Some(id) = lines.next().and_then(|l| l.trim().parse::<u32>().ok()) {
                    let _ = events.send(Cmd::Event(Event::Assigned(key.clone(), id)));
                }
                for line in lines {
                    if line.trim() == "default" {
                        let _ = events.send(Cmd::Event(Event::Clicked(key.clone(), None)));
                    }
                }
            }
            let _ = child.wait();
        });
    }
}

impl Drop for Linux {
    fn drop(&mut self) {
        self.hang_up();
    }
}

impl crate::Backend for Linux {
    fn show(&mut self, app: &App, shown: Shown) {
        if !self.bus() {
            self.fallback_show(app, shown);
        } else if let Some(message) = self.session.show(app, shown) {
            self.write(message);
        }
    }

    fn close(&mut self, _app: &App, key: &str) {
        if let Some(message) = self.session.close(key)
            && self.conn.is_some()
        {
            self.write(message);
        }
    }

    fn event(&mut self, app: &App, event: Event) {
        match event {
            Event::Bus(generation, _) | Event::BusLost(generation)
                if generation != self.generation => {}
            Event::Bus(_, frame) => {
                let Some(incoming) = dbus::parse(&frame) else {
                    return;
                };
                let (messages, clicked) = self.session.incoming(app, incoming);
                for message in messages {
                    self.write(message);
                }
                if let Some((key, token)) = clicked {
                    let _ = self.events.send(Cmd::Event(Event::Clicked(key, token)));
                }
            }
            Event::BusLost(_) => self.hang_up(),
            Event::Assigned(key, id) => {
                self.session.ids.insert(key, id);
            }
            Event::Clicked(..) => {}
        }
    }
}
