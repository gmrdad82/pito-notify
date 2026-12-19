use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::burst::{Book, Step, UPDATES, UPDATES_KEY};
use crate::text::{body_lines, summary_line};
use crate::{App, Click, Clicks, Notice, Shown, Urgency, lines, text};

fn app() -> App {
    App::new("Sample", "sample.desktop").icon("/opt/sample/sample.png")
}

fn shown(key: &str, summary: &str, body: &[&str], click: Click) -> Shown {
    Shown {
        key: key.into(),
        summary: summary.into(),
        body: body.iter().map(|line| line.to_string()).collect(),
        urgency: Urgency::Normal,
        click,
    }
}

fn shows(steps: &[Step]) -> Vec<(String, String)> {
    steps
        .iter()
        .map(|step| match step {
            Step::Show(s) => (s.key.clone(), s.summary.clone()),
            Step::Close(key) => (format!("close {key}"), String::new()),
        })
        .collect()
}

#[test]
fn the_desktop_id_drops_its_suffix_and_the_windows_id_starts_as_the_name() {
    let app = app();
    assert_eq!(app.desktop_id, "sample");
    assert_eq!(app.windows_id, "Sample");
    assert_eq!(app.updates, "{n} updates");
}

#[test]
fn osascript_quotes_quotes_backslashes_and_newlines() {
    let script = lines::osascript(
        &App::new("Sa\"mple", "sample"),
        &shown("k", "He said \"go\"", &["C:\\ one", "two"], Click::Nothing),
    );
    assert_eq!(
        script,
        "display notification \"C:\\\\ one\\ntwo\" with title \"Sa\\\"mple\" subtitle \"He said \\\"go\\\"\""
    );
    let bare = lines::osascript(
        &App::new("Sample", "sample"),
        &shown("k", "Done", &[], Click::Nothing),
    );
    assert_eq!(bare, "display notification \"Done\" with title \"Sample\"");
    assert_eq!(text::applescript("a\tb\rc"), "abc");
}

#[test]
fn the_toast_escapes_its_text_stays_silent_and_launches_the_link() {
    let xml = lines::toast_xml(&shown(
        "k",
        "Tom & Jerry <won>",
        &["it's \"done\""],
        Click::open("sample://map/7?a=1&b=2"),
    ));
    assert_eq!(
        xml,
        "<toast launch=\"sample://map/7?a=1&amp;b=2\" activationType=\"protocol\"><visual><binding template=\"ToastGeneric\"><text>Tom &amp; Jerry &lt;won&gt;</text><text>it&apos;s &quot;done&quot;</text></binding></visual><audio silent=\"true\"/></toast>"
    );
    let run = lines::toast_xml(&shown("plan", "Done", &[], Click::run(|| {})));
    assert!(run.starts_with("<toast launch=\"plan\" activationType=\"foreground\">"));
    let none = lines::toast_xml(&shown("plan", "Done", &[], Click::Nothing));
    assert!(none.starts_with("<toast><visual>"));
}

#[test]
fn the_toast_tag_is_short_and_stable_per_key() {
    let key = "a key far longer than the sixty four characters a toast tag may hold, by far";
    let tag = lines::toast_tag(key);
    assert_eq!(tag.len(), 16);
    assert_eq!(tag, lines::toast_tag(key));
    assert_ne!(lines::toast_tag("a"), lines::toast_tag("b"));
}

#[test]
fn the_summary_is_one_line_trimmed_at_sixty_characters() {
    let long = "Sample finished rendering the whole northern district of the harbour town tonight";
    let line = summary_line(long);
    assert!(line.chars().count() <= 60, "{line}");
    assert_eq!(
        line,
        "Sample finished rendering the whole northern district of…"
    );
    assert_eq!(summary_line("Sample merged\nsecond line"), "Sample merged");
    assert_eq!(summary_line(&"x".repeat(80)).chars().count(), 60);
    assert_eq!(summary_line("Sample  merged   it"), "Sample merged it");
    assert_eq!(summary_line("Sample built"), "Sample built");
}

#[test]
fn the_body_keeps_two_short_lines_of_words() {
    assert_eq!(body_lines("one\n\ntwo\nthree"), ["one", "two"]);
    let long = body_lines(&"word ".repeat(40));
    assert!(long[0].chars().count() <= 80);
    assert!(long[0].ends_with('…'));
}

#[test]
fn path_in_a_sentence_becomes_its_last_name() {
    assert_eq!(
        body_lines("shows ~/Videos/Takes as the folder"),
        ["shows Takes as the folder"]
    );
    assert_eq!(
        summary_line("Sample's complete demo shows ~/Videos/Takes as the recordings folder now"),
        "Sample's complete demo shows Takes as the recordings…"
    );
}

#[test]
fn path_to_a_file_keeps_its_punctuation() {
    assert_eq!(
        body_lines("Saved /home/ada/take.mp4, then (~/notes/a.md)."),
        ["Saved take.mp4, then (a.md)."]
    );
}

#[test]
fn path_on_windows_keeps_its_folder_name() {
    assert_eq!(
        body_lines("Saved in C:\\Users\\ada\\Videos\\ today"),
        ["Saved in Videos today"]
    );
}

#[test]
fn path_with_no_name_shows_an_ellipsis() {
    assert_eq!(body_lines("Wrote / and ~/ again"), ["Wrote … and … again"]);
}

#[test]
fn path_beside_a_link_still_drops_the_link() {
    assert_eq!(
        body_lines("Open ~/Videos/Takes or https://example.com/a/b now"),
        ["Open Takes or now"]
    );
}

#[test]
fn path_ending_in_an_id_is_still_dropped() {
    assert_eq!(
        body_lines("Kept /var/cache/1796508553735abcdef here"),
        ["Kept here"]
    );
}

#[test]
fn ids_links_keys_and_stack_traces_never_reach_the_screen() {
    let body = body_lines(
        "thread 'main' panicked at src/main.rs:12:5\nPlan p-1796508553735 merged in /home/grace/work\nat core::limit::desktop (limit.rs:83)\nOpen sample://plan/12 or ~/notes/a.md",
    );
    assert_eq!(body, ["Plan merged in work", "Open or a.md"]);
    assert_eq!(
        body_lines(
            "key tok-AbCdEf123456GhIjKl7890 and c6b5ff99d and 550e8400-e29b-41d4-a716-446655440000"
        ),
        ["key and and"]
    );
    assert_eq!(
        body_lines("North wing, 4/5 rooms, 2026-12-07, v5.0.71"),
        ["North wing, 4/5 rooms, 2026-12-07, v5.0.71"]
    );
    assert_eq!(
        summary_line("Sample failed: sample_core::limit::desktop"),
        "Sample failed:"
    );
}

#[test]
fn more_than_three_in_a_minute_collapse_into_one_updates_notice() {
    let mut book = Book::new(UPDATES);
    let at = |s: u64| s * 1000;
    for (i, second) in [0, 10, 20].into_iter().enumerate() {
        let steps = book.notice(
            at(second),
            Notice::new(format!("Sample merged {i}")).key(format!("k{i}")),
        );
        assert_eq!(
            shows(&steps),
            [(format!("k{i}"), format!("Sample merged {i}"))]
        );
    }
    let fourth = book.notice(at(30), Notice::new("Sample merged 3").key("k3"));
    assert_eq!(
        shows(&fourth),
        [
            ("close k0".into(), String::new()),
            ("close k1".into(), String::new()),
            ("close k2".into(), String::new()),
            (UPDATES_KEY.into(), "4 updates".into()),
        ]
    );
    let Step::Show(collapsed) = &fourth[3] else {
        panic!()
    };
    assert_eq!(collapsed.body, ["Sample merged 3"]);
    book.updates = "{n} actualizări".into();
    let fifth = book.notice(at(40), Notice::new("Sample merged 4"));
    assert_eq!(
        shows(&fifth),
        [(UPDATES_KEY.into(), "5 actualizări".into())]
    );
    let later = book.notice(at(101), Notice::new("Sample merged 5").key("k5"));
    assert_eq!(shows(&later), [("k5".into(), "Sample merged 5".into())]);
}

#[test]
fn a_replacement_or_a_critical_notice_never_counts_toward_a_burst() {
    let mut book = Book::new(UPDATES);
    for i in 0..3 {
        book.notice(i * 1000, Notice::new("Sample working").key(format!("k{i}")));
    }
    let again = book.notice(4000, Notice::new("Sample still working").key("k1"));
    assert_eq!(
        shows(&again),
        [("k1".into(), "Sample still working".into())]
    );
    let critical = book.notice(
        5000,
        Notice::new("Sample needs you")
            .key("c")
            .urgency(Urgency::Critical),
    );
    assert_eq!(shows(&critical), [("c".into(), "Sample needs you".into())]);
}

#[test]
fn the_switch_and_the_kinds_silence_notices() {
    let mut book = Book::new(UPDATES);
    book.kind("merge".into(), false);
    assert!(
        book.notice(0, Notice::new("Sample merged").kind("merge"))
            .is_empty()
    );
    assert_eq!(
        book.notice(0, Notice::new("Sample failed").kind("fail"))
            .len(),
        1
    );
    book.kind("merge".into(), true);
    assert_eq!(
        book.notice(0, Notice::new("Sample merged").kind("merge"))
            .len(),
        1
    );
    book.muted = true;
    assert!(book.notice(0, Notice::new("Sample failed")).is_empty());
    assert!(Book::new(UPDATES).notice(0, Notice::new("   ")).is_empty());
}

#[test]
fn a_notice_without_a_key_gets_its_own() {
    let mut book = Book::new(UPDATES);
    let a = book.notice(0, Notice::new("Sample one"));
    let b = book.notice(0, Notice::new("Sample two"));
    assert_ne!(shows(&a)[0].0, shows(&b)[0].0);
}

#[test]
fn a_click_runs_for_its_key_until_closed_and_old_ones_are_let_go() {
    let ran = Arc::new(AtomicUsize::new(0));
    let counter = ran.clone();
    let mut clicks = Clicks::default();
    clicks.set(
        "plan",
        &Click::run(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }),
    );
    clicks.fire("plan", None);
    clicks.fire("other", None);
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    clicks.set("plan", &Click::Nothing);
    clicks.fire("plan", None);
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    for i in 0..100 {
        clicks.set(&format!("k{i}"), &Click::open("sample://x/1"));
    }
    assert_eq!(clicks.0.len(), crate::CLICKS_KEPT);
    assert_eq!(clicks.0.front().map(|(k, _)| k.as_str()), Some("k36"));
}

#[test]
fn a_click_hands_its_token_to_the_closure_that_asks_for_it() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let into = seen.clone();
    let mut clicks = Clicks::default();
    clicks.set(
        "plan",
        &Click::run_with(move |token| into.lock().unwrap().push(token)),
    );
    clicks.fire("plan", Some("sample-token".into()));
    clicks.fire("plan", None);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![Some("sample-token".to_string()), None]
    );
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{app, shown};
    use crate::dbus::{self, Call, Incoming, Reader, SIGNAL, Value};
    use crate::linux::{Session, notify_body, notify_send_args};
    use crate::{App, Click, Urgency};

    #[test]
    fn notify_send_carries_who_urgency_icon_entry_and_no_sound() {
        let args = notify_send_args(
            &app(),
            &shown("k", "Sample built the map", &["North wing"], Click::Nothing),
            None,
        );
        assert_eq!(
            args,
            [
                "-a",
                "Sample",
                "-i",
                "/opt/sample/sample.png",
                "-h",
                "byte:urgency:1",
                "-h",
                "boolean:suppress-sound:true",
                "-h",
                "string:desktop-entry:sample",
                "-p",
                "--",
                "Sample built the map",
                "North wing",
            ]
        );
    }

    #[test]
    fn notify_send_replaces_by_id_and_waits_for_a_click_only_when_there_is_one() {
        let mut notice = shown(
            "k",
            "Sample built the map",
            &["North wing", "Two rooms"],
            Click::open("sample://map/7"),
        );
        notice.urgency = Urgency::Critical;
        let args = notify_send_args(&App::new("Sample", ""), &notice, Some(41));
        assert_eq!(
            args,
            [
                "-a",
                "Sample",
                "-h",
                "byte:urgency:2",
                "-h",
                "boolean:suppress-sound:true",
                "-p",
                "-r",
                "41",
                "-A",
                "default=Sample",
                "--wait",
                "--",
                "Sample built the map",
                "North wing\nTwo rooms",
            ]
        );
    }

    #[test]
    fn every_message_is_framed_the_way_the_bus_reads_it() {
        let message = dbus::method(
            9,
            "Notify",
            &notify_body(&app(), &shown("k", "S", &[], Click::Nothing), 0, false),
        );
        assert_eq!(&message[..4], &[b'l', 1, 0, 1]);
        let head: [u8; 16] = message[..16].try_into().unwrap();
        assert_eq!(dbus::frame_len(&head), Some(message.len()));
        assert_eq!(u32::from_le_bytes(message[8..12].try_into().unwrap()), 9);
        let signature = b"\x08\x01g\x00\x0dsusssasa{sv}i\x00";
        assert!(message.windows(signature.len()).any(|w| w == signature));
    }

    struct Notify {
        name: String,
        replaces: u32,
        icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
    }

    fn notify_fields(message: &[u8]) -> Notify {
        let fields = u32::from_le_bytes(message[12..16].try_into().unwrap()) as usize;
        let mut r = Reader::new(message, dbus::body_start(fields));
        let name = r.str().unwrap();
        let replaces = r.u32().unwrap();
        let icon = r.str().unwrap();
        let summary = r.str().unwrap();
        let body = r.str().unwrap();
        let len = r.u32().unwrap() as usize;
        let end = r.at + len;
        let mut actions = Vec::new();
        while r.at < end {
            actions.push(r.str().unwrap());
        }
        Notify {
            name,
            replaces,
            icon,
            summary,
            body,
            actions,
        }
    }

    #[test]
    fn the_notify_call_names_the_app_icon_text_and_default_action() {
        let message = dbus::method(
            4,
            "Notify",
            &notify_body(
                &app(),
                &shown(
                    "k",
                    "Sample built",
                    &["a < b", "c"],
                    Click::open("sample://x/1"),
                ),
                0,
                true,
            ),
        );
        let notify = notify_fields(&message);
        assert_eq!(notify.name, "Sample");
        assert_eq!(notify.replaces, 0);
        assert_eq!(notify.icon, "/opt/sample/sample.png");
        assert_eq!(notify.summary, "Sample built");
        assert_eq!(notify.body, "a &lt; b\nc");
        assert_eq!(notify.actions, ["default", "Sample"]);
        for hint in ["urgency", "suppress-sound", "desktop-entry", "sample"] {
            assert!(
                message.windows(hint.len()).any(|w| w == hint.as_bytes()),
                "{hint}"
            );
        }
    }

    fn signal(member: &str, body: &[Value]) -> Vec<u8> {
        dbus::message(&Call {
            kind: SIGNAL,
            flags: 0,
            serial: 77,
            path: dbus::NOTIFICATIONS_PATH,
            interface: dbus::NOTIFICATIONS,
            member,
            destination: ":1.5",
            body,
        })
    }

    #[test]
    fn signals_and_replies_parse_back() {
        let action = signal(
            "ActionInvoked",
            &[Value::Uint(7), Value::Str("default".into())],
        );
        assert_eq!(
            dbus::parse(&action),
            Some(Incoming::Action {
                id: 7,
                action: "default".into()
            })
        );
        let closed = signal("NotificationClosed", &[Value::Uint(7), Value::Uint(2)]);
        assert_eq!(dbus::parse(&closed), Some(Incoming::Closed { id: 7 }));
        let token = signal(
            "ActivationToken",
            &[Value::Uint(7), Value::Str("sample-token".into())],
        );
        assert_eq!(
            dbus::parse(&token),
            Some(Incoming::Token {
                id: 7,
                token: "sample-token".into()
            })
        );
        let other = signal("Something", &[Value::Uint(7)]);
        assert_eq!(dbus::parse(&other), Some(Incoming::Other));
    }

    fn reply(to: u32, id: u32) -> Incoming {
        Incoming::Reply {
            to,
            id: Some(id),
            strings: Vec::new(),
        }
    }

    fn clicked(id: u32) -> Incoming {
        Incoming::Action {
            id,
            action: "default".into(),
        }
    }

    #[test]
    fn one_notice_per_key_the_second_replaces_the_first() {
        let app = app();
        let mut session = Session::new(false);
        let first = session
            .show(&app, shown("plan", "Sample started", &[], Click::Nothing))
            .unwrap();
        assert_eq!(notify_fields(&first).replaces, 0);
        assert!(
            session
                .incoming(&app, reply(session.serial, 41))
                .0
                .is_empty()
        );
        assert_eq!(session.ids.get("plan"), Some(&41));
        let second = session
            .show(&app, shown("plan", "Sample finished", &[], Click::Nothing))
            .unwrap();
        assert_eq!(notify_fields(&second).replaces, 41);
        let other = session
            .show(&app, shown("other", "Sample merged", &[], Click::Nothing))
            .unwrap();
        assert_eq!(notify_fields(&other).replaces, 0);
    }

    #[test]
    fn a_notice_sent_before_its_id_is_known_waits_and_then_replaces() {
        let app = app();
        let mut session = Session::new(false);
        session
            .show(&app, shown("limit", "Sample paused", &[], Click::Nothing))
            .unwrap();
        let asked = session.serial;
        assert!(
            session
                .show(
                    &app,
                    shown("limit", "Sample still paused", &[], Click::Nothing)
                )
                .is_none()
        );
        let (sent, _) = session.incoming(&app, reply(asked, 9));
        assert_eq!(sent.len(), 1);
        let notify = notify_fields(&sent[0]);
        assert_eq!(notify.replaces, 9);
        assert_eq!(notify.summary, "Sample still paused");
    }

    #[test]
    fn closing_by_key_closes_the_id_even_while_it_is_on_its_way() {
        let app = app();
        let mut session = Session::new(false);
        session
            .show(&app, shown("limit", "Sample paused", &[], Click::Nothing))
            .unwrap();
        let asked = session.serial;
        assert!(session.close("limit").is_none());
        let (sent, _) = session.incoming(&app, reply(asked, 12));
        assert_eq!(sent.len(), 1);
        assert!(sent[0].windows(17).any(|w| w == b"CloseNotification"));
        assert!(session.ids.is_empty());
        assert!(session.close("limit").is_none());
    }

    #[test]
    fn a_click_on_the_default_action_names_that_notice_key() {
        let app = app();
        let mut session = Session::new(false);
        session
            .show(
                &app,
                shown("plan", "Sample merged", &[], Click::open("sample://plan/3")),
            )
            .unwrap();
        session.incoming(&app, reply(session.serial, 5));
        assert_eq!(
            session.incoming(&app, clicked(5)).1,
            Some(("plan".to_string(), None))
        );
        assert_eq!(session.incoming(&app, clicked(6)).1, None);
        session.incoming(&app, Incoming::Closed { id: 5 });
        assert!(session.ids.is_empty());
        assert_eq!(session.incoming(&app, clicked(5)).1, None);
    }

    #[test]
    fn the_token_sent_before_a_click_rides_with_that_click_only() {
        let app = app();
        let mut session = Session::new(false);
        session
            .show(&app, shown("plan", "Sample merged", &[], Click::run(|| {})))
            .unwrap();
        session.incoming(&app, reply(session.serial, 5));
        session
            .show(&app, shown("map", "Sample drawn", &[], Click::run(|| {})))
            .unwrap();
        session.incoming(&app, reply(session.serial, 6));
        let frames = [
            signal(
                "ActivationToken",
                &[Value::Uint(5), Value::Str("sample-token".into())],
            ),
            signal(
                "ActionInvoked",
                &[Value::Uint(5), Value::Str("default".into())],
            ),
        ];
        let mut clicks = Vec::new();
        for frame in &frames {
            let (sent, click) = session.incoming(&app, dbus::parse(frame).unwrap());
            assert!(sent.is_empty());
            clicks.extend(click);
        }
        assert_eq!(
            clicks,
            vec![("plan".to_string(), Some("sample-token".to_string()))]
        );
        assert_eq!(
            session.incoming(&app, clicked(5)).1,
            Some(("plan".to_string(), None))
        );
        assert_eq!(
            session.incoming(&app, clicked(6)).1,
            Some(("map".to_string(), None))
        );
        session.incoming(
            &app,
            Incoming::Token {
                id: 6,
                token: "stale".into(),
            },
        );
        session.incoming(&app, Incoming::Closed { id: 6 });
        session
            .show(&app, shown("map", "Sample drawn", &[], Click::run(|| {})))
            .unwrap();
        session.incoming(&app, reply(session.serial, 6));
        assert_eq!(
            session.incoming(&app, clicked(6)).1,
            Some(("map".to_string(), None))
        );
    }
}
