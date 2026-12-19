# pito-notify

`pito_notify` is a Rust crate that posts real desktop notifications from an app's window, its service or a background job, in one format. It has no engine, GPU or window dependency: a command line tool, a service and an app window all take it with plain cargo. It is open source under the MIT licence, made by PITOMD.

## The one format

- **Who:** the product's name, its installed logo and its desktop entry id (on Windows its AppUserModelID).
- **What:** a summary "<who> <did what>" of at most 60 characters and a body of at most two short lines naming the item. Ids, links, keys and stack-trace lines are dropped; a path shows as its last folder or file name.
- **Urgency:** low for done-and-fine news, normal by default, critical only when the person must act and nothing clears it by itself.
- **Click:** focus the window on the item, or open the app's `<scheme>://<kind>/<id>` link from a service or job.
- **One per thing:** a notice with the same key replaces the one showing; more than 3 within a minute collapse into one "N updates" notice.
- **Quiet:** never a system sound; one Settings switch, on by default.

The full page, with what each system needs from the app's installer, is [docs/notify.md](docs/notify.md).

## Use it

Add it to your `Cargo.toml`:

```toml
[dependencies]
pito_notify = { git = "https://github.com/gmrdad82/pito-notify", tag = "v1.1.0" }
```

Then post a notice:

```rust
use pito_notify::{App, Click, Notice, Notifier, Urgency};

fn main() {
    let app = App::new("Sample", "sample").icon("/usr/share/icons/hicolor/256x256/apps/sample.png");
    let notifier = Notifier::new(app.windows_id("Example.Sample").updates("{n} updates"));
    let notice = Notice::new("Sample finished the north map").body("North wing\nTwo rooms left");
    let notice = notice.urgency(Urgency::Low).key("map-north").kind("maps");
    notifier.send(notice.on_click(Click::open("sample://map/north")));
    notifier.close("limit");
    notifier.flush();
}
```

`send` and `close` never block and never fail; `flush` waits up to 3 seconds for what was sent, for a short-lived job about to exit. The example is `examples/notify.rs`; running it posts a real notification.

## Platforms

| System | How it posts |
|---|---|
| Linux | D-Bus to `org.freedesktop.Notifications`, with `notify-send` only when the session bus cannot be reached |
| macOS | UserNotifications from inside the app's bundle; `osascript` without icon or click outside one |
| Windows | a silent toast under the app's AppUserModelID |

## Develop

Rust 1.97 (pinned in `rust-toolchain.toml`). `cargo test` runs the unit tests and the docs check; tests never post a real notification.

## Licence

MIT, see [LICENSE](LICENSE). Copyright (c) 2026 Catalin Ilinca.

By PITOMD. Questions and reports: support@pitomd.com.
