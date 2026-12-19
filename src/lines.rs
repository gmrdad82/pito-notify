use crate::{Shown, text};

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn osascript(app: &crate::App, shown: &Shown) -> String {
    let (message, subtitle) = if shown.body.is_empty() {
        (shown.summary.clone(), None)
    } else {
        (shown.body.join("\n"), Some(&shown.summary))
    };
    let mut script = format!(
        "display notification \"{}\" with title \"{}\"",
        text::applescript(&message),
        text::applescript(&app.name)
    );
    if let Some(subtitle) = subtitle {
        script.push_str(&format!(" subtitle \"{}\"", text::applescript(subtitle)));
    }
    script
}

#[cfg(any(test, windows))]
pub(crate) fn toast_xml(shown: &Shown) -> String {
    use crate::Click;
    let launch = match &shown.click {
        Click::Nothing => String::new(),
        Click::Open(link) => format!(
            " launch=\"{}\" activationType=\"protocol\"",
            text::xml(link)
        ),
        Click::Run(_) => format!(
            " launch=\"{}\" activationType=\"foreground\"",
            text::xml(&shown.key)
        ),
    };
    let lines: String = std::iter::once(&shown.summary)
        .chain(&shown.body)
        .map(|line| format!("<text>{}</text>", text::xml(line)))
        .collect();
    format!(
        "<toast{launch}><visual><binding template=\"ToastGeneric\">{lines}</binding></visual><audio silent=\"true\"/></toast>"
    )
}

#[cfg(any(test, windows))]
pub(crate) fn toast_tag(key: &str) -> String {
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}
