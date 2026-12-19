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
