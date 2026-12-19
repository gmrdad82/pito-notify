# Desktop notifications: pito_notify

`pito_notify` posts real system notifications from an app's window, its service or a background job, in one format every app shares. It has no engine, GPU or window dependency, so a command line tool, a service and an app window all take it with plain cargo, in their own `Cargo.toml`:

```toml
[dependencies]
pito_notify = { git = "https://github.com/gmrdad82/pito-notify", tag = "v1.1.0" }
```

On macOS it brings the objc2 UserNotifications bindings and on Windows the `windows` crate, each only on its own system; on Linux it needs nothing beyond the standard library.

## The format, which the crate enforces

- **Who:** `App::new(name, desktop_id)`: the product's name exactly as people know it, and its desktop file id (`sample` for `sample.desktop`). `.icon(path)` is the logo PNG the app's installer puts on disk, `.windows_id(aumid)` the AppUserModelID on Windows (the name when unset).
- **What:** the summary is one plain sentence, "<who> <did what>", cut at 60 characters with `…`. The body is at most two short lines naming the thing, 80 characters each. Ids, links, keys and stack-trace lines handed in are dropped and a path shows as its last folder or file name (`~/Videos/Takes` as `Takes`): pass words. All text is the caller's, in the app's own language; the one phrase the crate writes, the burst notice, is `.updates("{n} updates")`, translated by the app (`"{n} actualizări"`).
- **Urgency:** `Urgency::Low` for done-and-fine news, `Normal` (the default), `Critical` only when the person must act now and nothing clears it by itself.
- **Click:** `Click::run_with(|token| …)` from a window (focus the window on the item; the closure runs on the notifier's thread and gets the activation token the system hands over with the click, `Some` on Linux when the notification server sends one, else `None`: pass it to the window toolkit's activation call, and send the item to the window through a channel), `Click::run(closure)` when the token is not needed, `Click::open("<scheme>://<kind>/<id>")` from a service or job, which opens the app's own link. `Click::Nothing` makes no clickable notice.
- **One per thing:** `.key(k)` replaces the notice already showing with that key; `notifier.close(k)` takes it away (a condition that ends, such as a limit lifted, closes its own notice). More than 3 notices within a minute close the ones showing and become one notice, "N updates", naming the latest; a replacement of a notice still showing and a critical one never count.
- **Quiet:** no notice ever plays the system's sound. `notifier.set_enabled(on)` is the app's one Settings switch, on by default; `.kind("maps")` with `notifier.set_kind("maps", on)` only when a switch per kind is asked for.

What stays the caller's: never a notice about the person's own action, nor about what the focused window already shows. Notices come only from a process the app already runs (its window, service or jobs); the crate starts no daemon.

## In code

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

`send` and `close` never block and never fail: with nothing to post through, they do nothing. `flush` waits (3 seconds at most) until what was sent is posted; call it before a short-lived job exits. One call does the same without a `Notifier`, keeping one per app name for the process: `pito_notify::notify(app, icon, desktop_id, summary, body, urgency, replace_key, on_click)`, with `pito_notify::close(app, key)`, `set_enabled(app, on)` and `flush(app)`.

A click reaches the process while it runs. A job that has exited still opens its link from a Windows toast; on Linux and macOS a link click needs the process (a service, a window) to be running.

## Focus the window on a click

A window raises itself with the token the click brings: on Wayland a window takes focus only with it. pito_notify hands the token over; raising the window is the window toolkit's job. In the `Click::run_with` closure, which runs on the notifier's thread, send the item to the window through a channel, wake the window, and hand the token to the toolkit's activation call (xdg-activation on Wayland). With `None` (no token, or not on Wayland) use the system's focus call and ask for attention, so where focus is refused the window is at least marked.

## What each system needs from the app's installer

| System | How it posts | The installer provides |
|---|---|---|
| Linux | D-Bus to `org.freedesktop.Notifications` (`Notify` with the app name, icon, replace id, the `default` action, hints `desktop-entry`, `urgency` and `suppress-sound`; a click brings the `ActivationToken` the server sends with it); `notify-send` only when the session bus cannot be reached | the `.desktop` file under that id, the icon PNG at the path given, and the link scheme (`MimeType=x-scheme-handler/<scheme>;` with `Exec=… %u`) so `xdg-open` reaches the app |
| macOS | inside the app's bundle, UserNotifications: the bundle's icon shows, the first notice asks permission, a click comes back through the delegate; outside a bundle, `osascript` without icon or click | the `.app` bundle with its `CFBundleIdentifier` and icon, and `CFBundleURLTypes` for the link scheme |
| Windows | a toast through `ToastNotificationManager` under the AppUserModelID, silent, tagged per key; a link click activates the scheme even after the job exited | a Start-menu shortcut carrying that AppUserModelID (it registers the app for toasts and gives them its icon), and the scheme under `HKCU\Software\Classes\<scheme>` with `URL Protocol` and its `shell\open\command` |
