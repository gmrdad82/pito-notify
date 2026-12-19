const SUMMARY_LIMIT: usize = 60;
const LINE_LIMIT: usize = 80;
const BODY_LINES: usize = 2;

pub(crate) fn summary_line(text: &str) -> String {
    let line = text
        .lines()
        .map(words)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    trimmed(&line, SUMMARY_LIMIT)
}

pub(crate) fn body_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !is_trace(line))
        .map(words)
        .filter(|line| !line.is_empty())
        .take(BODY_LINES)
        .map(|line| trimmed(&line, LINE_LIMIT))
        .collect()
}

fn words(line: &str) -> String {
    line.split_whitespace()
        .filter_map(shown_word)
        .map(|word| word.chars().filter(|c| !c.is_control()).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

fn trimmed(line: &str, limit: usize) -> String {
    if line.chars().count() <= limit {
        return line.to_string();
    }
    let cut: String = line.chars().take(limit - 1).collect();
    let cut = match cut.rfind(' ') {
        Some(space) if cut[..space].chars().count() >= limit * 2 / 3 => cut[..space].to_string(),
        _ => cut,
    };
    format!("{}…", cut.trim_end_matches([' ', ',', ';', ':', '-']))
}

fn is_trace(line: &str) -> bool {
    let line = line.trim();
    line.contains("panicked at")
        || line.starts_with("stack backtrace")
        || line.contains(".rs:")
        || (line.starts_with("at ")
            && (line.contains("::") || line.contains('(') || line.contains('/')))
}

const EDGES: [char; 12] = ['(', ')', '[', ']', '"', '\'', ',', ';', '.', ':', '!', '?'];
const OPENERS: [char; 4] = ['(', '[', '"', '\''];

fn shown_word(word: &str) -> Option<String> {
    let rest = word.trim_start_matches(OPENERS);
    let bare = rest.trim_end_matches(EDGES);
    if bare.contains("://") || bare.contains("::") {
        return None;
    }
    if !is_path(bare) {
        return (!is_opaque(bare)).then(|| word.to_string());
    }
    let name = match last_name(bare) {
        Some(name) if is_opaque(name) => return None,
        Some(name) => name,
        None => "…",
    };
    let lead = &word[..word.len() - rest.len()];
    let trail = &rest[bare.len()..];
    Some(format!("{lead}{name}{trail}"))
}

fn last_name(path: &str) -> Option<&str> {
    let name = path
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or_default();
    Some(name)
        .filter(|name| *name != "~" && !name.ends_with(':') && !name.chars().all(|c| c == '.'))
}

fn is_opaque(word: &str) -> bool {
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    let length = word.chars().count();
    let hex = word.chars().all(|c| c.is_ascii_hexdigit());
    (length >= 12 && digits >= 4)
        || (length >= 20 && digits >= 1 && letters >= 1)
        || (hex && length >= 7 && digits >= 2 && letters >= 1)
}

fn is_path(word: &str) -> bool {
    let separators = word.matches(['/', '\\']).count();
    separators > 0
        && (word.starts_with(['/', '\\', '~', '.'])
            || word.chars().nth(1) == Some(':')
            || separators >= 2)
}

#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    allow(dead_code)
)]
fn escape(text: &str, table: fn(char) -> Option<&'static str>) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match table(c) {
            Some(swap) => out.push_str(swap),
            None if c.is_control() && c != '\n' => {}
            None => out.push(c),
        }
    }
    out
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn applescript(text: &str) -> String {
    escape(text, |c| match c {
        '\\' => Some("\\\\"),
        '"' => Some("\\\""),
        '\n' => Some("\\n"),
        _ => None,
    })
}

#[cfg(any(test, windows, target_os = "linux"))]
pub(crate) fn xml(text: &str) -> String {
    escape(text, |c| match c {
        '&' => Some("&amp;"),
        '<' => Some("&lt;"),
        '>' => Some("&gt;"),
        '"' => Some("&quot;"),
        '\'' => Some("&apos;"),
        _ => None,
    })
}
