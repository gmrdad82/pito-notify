use std::collections::VecDeque;
use std::sync::mpsc::Sender;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
    ToastNotification, ToastNotificationManager, ToastNotificationPriority,
};
use windows::core::HSTRING;

use crate::lines::{toast_tag, toast_xml};
use crate::{App, Click, Cmd, Event, Shown, Urgency};

const GROUP: &str = "pito-notify";
const KEPT: usize = 32;

pub(crate) struct Win {
    events: Sender<Cmd>,
    listening: VecDeque<(String, ToastNotification)>,
}

impl Win {
    pub fn new(events: Sender<Cmd>) -> Win {
        Win {
            events,
            listening: VecDeque::new(),
        }
    }

    fn toast(&self, app: &App, shown: &Shown) -> windows::core::Result<ToastNotification> {
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(toast_xml(shown)))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        toast.SetTag(&HSTRING::from(toast_tag(&shown.key)))?;
        toast.SetGroup(&HSTRING::from(GROUP))?;
        if shown.urgency == Urgency::Critical {
            toast.SetPriority(ToastNotificationPriority::High)?;
        }
        if let Click::Run(_) = &shown.click {
            let events = self.events.clone();
            let key = shown.key.clone();
            toast.Activated(&TypedEventHandler::new(move |_, _| {
                let _ = events.send(Cmd::Event(Event::Clicked(key.clone(), None)));
                Ok(())
            }))?;
        }
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
            app.windows_id.as_str(),
        ))?
        .Show(&toast)?;
        Ok(toast)
    }
}

impl crate::Backend for Win {
    fn show(&mut self, app: &App, shown: Shown) {
        let Ok(toast) = self.toast(app, &shown) else {
            return;
        };
        self.listening.retain(|(k, _)| *k != shown.key);
        if let Click::Run(_) = shown.click {
            self.listening.push_back((shown.key, toast));
            if self.listening.len() > KEPT {
                self.listening.pop_front();
            }
        }
    }

    fn close(&mut self, app: &App, key: &str) {
        self.listening.retain(|(k, _)| k != key);
        if let Ok(history) = ToastNotificationManager::History() {
            let _ = history.RemoveGroupedTagWithId(
                &HSTRING::from(toast_tag(key)),
                &HSTRING::from(GROUP),
                &HSTRING::from(app.windows_id.as_str()),
            );
        }
    }
}
