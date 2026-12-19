use std::collections::{HashSet, VecDeque};

use crate::{Notice, Shown, Urgency, text};

const BURST_WINDOW_MS: u64 = 60_000;
const BURST_AFTER: usize = 3;
pub(crate) const UPDATES_KEY: &str = "pito-notify:updates";
pub(crate) const UPDATES: &str = "{n} updates";

pub(crate) enum Step {
    Show(Shown),
    Close(String),
}

pub(crate) struct Burst {
    count: usize,
    urgency: Urgency,
}

#[derive(Default)]
pub(crate) struct Book {
    pub muted: bool,
    pub updates: String,
    off: HashSet<String>,
    recent: VecDeque<(u64, String)>,
    burst: Option<Burst>,
    next: u64,
}

impl Book {
    pub fn new(updates: &str) -> Book {
        Book {
            updates: updates.to_string(),
            ..Book::default()
        }
    }

    pub fn kind(&mut self, kind: String, on: bool) {
        if on {
            self.off.remove(&kind);
        } else {
            self.off.insert(kind);
        }
    }

    pub fn forget(&mut self, key: &str) {
        self.recent.retain(|(_, k)| k != key);
    }

    pub fn notice(&mut self, now: u64, notice: Notice) -> Vec<Step> {
        if self.muted
            || notice
                .kind
                .as_ref()
                .is_some_and(|kind| self.off.contains(kind))
        {
            return Vec::new();
        }
        let summary = text::summary_line(&notice.summary);
        if summary.is_empty() {
            return Vec::new();
        }
        let key = notice.key.clone().unwrap_or_else(|| {
            self.next += 1;
            format!("pito-notify:{}", self.next)
        });
        let shown = Shown {
            key,
            summary,
            body: text::body_lines(&notice.body),
            urgency: notice.urgency,
            click: notice.click,
        };
        if shown.urgency == Urgency::Critical {
            return vec![Step::Show(shown)];
        }
        while self
            .recent
            .front()
            .is_some_and(|(at, _)| now.saturating_sub(*at) >= BURST_WINDOW_MS)
        {
            self.recent.pop_front();
        }
        if self.recent.is_empty() {
            self.burst = None;
        }
        if let Some(burst) = self.burst.as_mut() {
            burst.count += 1;
            burst.urgency = burst.urgency.max(shown.urgency);
            self.recent.push_back((now, shown.key.clone()));
            let (count, urgency) = (burst.count, burst.urgency);
            return vec![Step::Show(collapsed(count, urgency, shown, &self.updates))];
        }
        if self.recent.iter().any(|(_, k)| *k == shown.key) {
            return vec![Step::Show(shown)];
        }
        self.recent.push_back((now, shown.key.clone()));
        if self.recent.len() <= BURST_AFTER {
            return vec![Step::Show(shown)];
        }
        let count = self.recent.len();
        let urgency = shown.urgency.max(Urgency::Normal);
        self.burst = Some(Burst { count, urgency });
        let mut steps: Vec<Step> = self
            .recent
            .iter()
            .filter(|(_, k)| *k != shown.key)
            .map(|(_, k)| Step::Close(k.clone()))
            .collect();
        steps.push(Step::Show(collapsed(count, urgency, shown, &self.updates)));
        steps
    }
}

fn collapsed(count: usize, urgency: Urgency, latest: Shown, updates: &str) -> Shown {
    Shown {
        key: UPDATES_KEY.into(),
        summary: text::summary_line(&updates.replace("{n}", &count.to_string())),
        body: vec![latest.summary],
        urgency,
        click: latest.click,
    }
}
