mod burst;
#[cfg(target_os = "linux")]
mod dbus;
#[cfg(any(test, target_os = "macos", windows))]
mod lines;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
mod text;
#[cfg(windows)]
mod win;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

#[derive(Clone, Default)]
pub enum Click {
    #[default]
    Nothing,
    Run(Arc<dyn Fn(Option<String>) + Send + Sync>),
    Open(String),
}

impl Click {
    pub fn run(action: impl Fn() + Send + Sync + 'static) -> Click {
        Click::Run(Arc::new(move |_| action()))
    }

    pub fn run_with(action: impl Fn(Option<String>) + Send + Sync + 'static) -> Click {
        Click::Run(Arc::new(action))
    }

    pub fn open(link: impl Into<String>) -> Click {
        Click::Open(link.into())
    }

    pub(crate) fn is_nothing(&self) -> bool {
        matches!(self, Click::Nothing)
    }

    fn fire(&self, token: Option<String>) {
        match self {
            Click::Nothing => {}
            Click::Run(action) => action(token),
            Click::Open(link) => open_link(link),
        }
    }
}

impl std::fmt::Debug for Click {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Click::Nothing => f.write_str("Nothing"),
            Click::Run(_) => f.write_str("Run"),
            Click::Open(link) => f.debug_tuple("Open").field(link).finish(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub icon: Option<PathBuf>,
    pub desktop_id: String,
    pub windows_id: String,
    pub updates: String,
}

impl App {
    pub fn new(name: impl Into<String>, desktop_id: impl Into<String>) -> App {
        let name = name.into();
        let desktop_id = desktop_id.into();
        let desktop_id = desktop_id
            .strip_suffix(".desktop")
            .unwrap_or(&desktop_id)
            .to_string();
        App {
            windows_id: name.clone(),
            name,
            icon: None,
            desktop_id,
            updates: burst::UPDATES.into(),
        }
    }

    pub fn icon(mut self, path: impl Into<PathBuf>) -> App {
        self.icon = Some(path.into());
        self
    }

    pub fn windows_id(mut self, aumid: impl Into<String>) -> App {
        self.windows_id = aumid.into();
        self
    }

    pub fn updates(mut self, template: impl Into<String>) -> App {
        self.updates = template.into();
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct Notice {
    pub summary: String,
    pub body: String,
    pub urgency: Urgency,
    pub key: Option<String>,
    pub kind: Option<String>,
    pub click: Click,
}

impl Notice {
    pub fn new(summary: impl Into<String>) -> Notice {
        Notice {
            summary: summary.into(),
            ..Notice::default()
        }
    }

    pub fn body(mut self, body: impl Into<String>) -> Notice {
        self.body = body.into();
        self
    }

    pub fn urgency(mut self, urgency: Urgency) -> Notice {
        self.urgency = urgency;
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Notice {
        self.key = Some(key.into());
        self
    }

    pub fn kind(mut self, kind: impl Into<String>) -> Notice {
        self.kind = Some(kind.into());
        self
    }

    pub fn on_click(mut self, click: Click) -> Notice {
        self.click = click;
        self
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Shown {
    pub key: String,
    pub summary: String,
    pub body: Vec<String>,
    pub urgency: Urgency,
    pub click: Click,
}

pub(crate) enum Cmd {
    Send(Notice),
    Close(String),
    Enabled(bool),
    Kind(String, bool),
    Identity(App),
    Event(Event),
    Flush(Sender<()>),
    Quit,
}

pub(crate) enum Event {
    #[cfg(target_os = "linux")]
    Bus(u32, Vec<u8>),
    #[cfg(target_os = "linux")]
    BusLost(u32),
    #[cfg(target_os = "linux")]
    Assigned(String, u32),
    #[cfg_attr(
        not(any(target_os = "linux", target_os = "macos", windows)),
        allow(dead_code)
    )]
    Clicked(String, Option<String>),
}

pub(crate) trait Backend {
    fn show(&mut self, app: &App, shown: Shown);
    fn close(&mut self, app: &App, key: &str);
    #[cfg(target_os = "linux")]
    fn event(&mut self, app: &App, event: Event);
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
struct Quiet;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
impl Backend for Quiet {
    fn show(&mut self, _app: &App, _shown: Shown) {}
    fn close(&mut self, _app: &App, _key: &str) {}
}

fn backend(events: Sender<Cmd>) -> Box<dyn Backend> {
    #[cfg(target_os = "linux")]
    return Box::new(linux::Linux::new(events));
    #[cfg(target_os = "macos")]
    return Box::new(mac::Mac::new(events));
    #[cfg(windows)]
    return Box::new(win::Win::new(events));
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        drop(events);
        Box::new(Quiet)
    }
}

const CLICKS_KEPT: usize = 64;

#[derive(Default)]
struct Clicks(VecDeque<(String, Click)>);

impl Clicks {
    fn set(&mut self, key: &str, click: &Click) {
        self.0.retain(|(k, _)| k != key);
        if !click.is_nothing() {
            self.0.push_back((key.to_string(), click.clone()));
        }
        if self.0.len() > CLICKS_KEPT {
            self.0.pop_front();
        }
    }

    fn fire(&self, key: &str, token: Option<String>) {
        if let Some((_, click)) = self.0.iter().find(|(k, _)| k == key) {
            click.fire(token);
        }
    }
}

pub struct Notifier {
    to: Sender<Cmd>,
    app: Mutex<App>,
}

impl Notifier {
    pub fn new(app: App) -> Notifier {
        let (to, from) = mpsc::channel();
        let events = to.clone();
        let started = app.clone();
        let _ = std::thread::Builder::new()
            .name("pito-notify".into())
            .spawn(move || run(started, backend(events), from));
        Notifier {
            to,
            app: Mutex::new(app),
        }
    }

    pub fn send(&self, notice: Notice) {
        let _ = self.to.send(Cmd::Send(notice));
    }

    pub fn close(&self, key: &str) {
        let _ = self.to.send(Cmd::Close(key.to_string()));
    }

    pub fn set_enabled(&self, on: bool) {
        let _ = self.to.send(Cmd::Enabled(on));
    }

    pub fn set_kind(&self, kind: &str, on: bool) {
        let _ = self.to.send(Cmd::Kind(kind.to_string(), on));
    }

    pub fn flush(&self) {
        let (done, wait) = mpsc::channel();
        if self.to.send(Cmd::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(3));
        }
    }

    fn app(&self) -> Option<App> {
        self.app.lock().ok().map(|app| app.clone())
    }

    fn identity(&self, app: App) {
        if let Ok(mut current) = self.app.lock()
            && *current != app
        {
            *current = app.clone();
            let _ = self.to.send(Cmd::Identity(app));
        }
    }
}

impl Drop for Notifier {
    fn drop(&mut self) {
        let _ = self.to.send(Cmd::Quit);
    }
}

fn run(mut app: App, mut backend: Box<dyn Backend>, from: Receiver<Cmd>) {
    let start = Instant::now();
    let mut book = burst::Book::new(&app.updates);
    let mut clicks = Clicks::default();
    while let Ok(cmd) = from.recv() {
        let now = start.elapsed().as_millis() as u64;
        match cmd {
            Cmd::Send(notice) => {
                for step in book.notice(now, notice) {
                    match step {
                        burst::Step::Show(shown) => {
                            clicks.set(&shown.key, &shown.click);
                            backend.show(&app, shown);
                        }
                        burst::Step::Close(key) => {
                            clicks.set(&key, &Click::Nothing);
                            backend.close(&app, &key);
                        }
                    }
                }
            }
            Cmd::Close(key) => {
                book.forget(&key);
                clicks.set(&key, &Click::Nothing);
                backend.close(&app, &key);
            }
            Cmd::Enabled(on) => book.muted = !on,
            Cmd::Kind(kind, on) => book.kind(kind, on),
            Cmd::Identity(next) => {
                book.updates.clone_from(&next.updates);
                app = next;
            }
            Cmd::Event(Event::Clicked(key, token)) => clicks.fire(&key, token),
            #[cfg(target_os = "linux")]
            Cmd::Event(event) => backend.event(&app, event),
            Cmd::Flush(done) => {
                let _ = done.send(());
            }
            Cmd::Quit => break,
        }
    }
}

fn registry() -> &'static Mutex<HashMap<String, Arc<Notifier>>> {
    static NOTIFIERS: OnceLock<Mutex<HashMap<String, Arc<Notifier>>>> = OnceLock::new();
    NOTIFIERS.get_or_init(Default::default)
}

fn registered(name: &str, identity: impl FnOnce(Option<App>) -> App) -> Option<Arc<Notifier>> {
    let mut notifiers = registry().lock().ok()?;
    let app = identity(notifiers.get(name).and_then(|n| n.app()));
    let notifier = notifiers
        .entry(name.to_string())
        .or_insert_with(|| Arc::new(Notifier::new(app.clone())))
        .clone();
    drop(notifiers);
    notifier.identity(app);
    Some(notifier)
}

fn existing(name: &str) -> Option<Arc<Notifier>> {
    registry().lock().ok()?.get(name).cloned()
}

#[allow(clippy::too_many_arguments)]
pub fn notify(
    app: &str,
    icon: impl AsRef<Path>,
    desktop_id: &str,
    summary: &str,
    body: &str,
    urgency: Urgency,
    replace_key: Option<&str>,
    on_click: Click,
) {
    let mut notice = Notice::new(summary)
        .body(body)
        .urgency(urgency)
        .on_click(on_click);
    if let Some(key) = replace_key {
        notice = notice.key(key);
    }
    let fresh = App::new(app, desktop_id).icon(icon.as_ref());
    let notifier = registered(app, |current| match current {
        Some(current) => App {
            icon: fresh.icon,
            desktop_id: fresh.desktop_id,
            ..current
        },
        None => fresh,
    });
    if let Some(notifier) = notifier {
        notifier.send(notice);
    }
}

pub fn with_notifier(app: App, then: impl FnOnce(&Notifier)) {
    if let Some(notifier) = registered(&app.name.clone(), |_| app) {
        then(&notifier);
    }
}

pub fn close(app: &str, key: &str) {
    if let Some(notifier) = existing(app) {
        notifier.close(key);
    }
}

pub fn set_enabled(app: &str, on: bool) {
    if let Some(notifier) = existing(app) {
        notifier.set_enabled(on);
    }
}

pub fn flush(app: &str) {
    if let Some(notifier) = existing(app) {
        notifier.flush();
    }
}

pub(crate) fn spawn_and_reap(mut command: std::process::Command) {
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Ok(mut child) = command.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

fn open_link(link: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let mut command = std::process::Command::new(opener);
    command.arg(link);
    spawn_and_reap(command);
}

#[cfg(test)]
mod tests;
