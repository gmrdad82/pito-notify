use std::process::Command;
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send, sel};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationInterruptionLevel, UNNotificationPresentationOptions, UNNotificationRequest,
    UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use crate::{App, Cmd, Event, Shown, Urgency};

static EVENTS: Mutex<Vec<Sender<Cmd>>> = Mutex::new(Vec::new());

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "PitoNotifyDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((
                UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,
            ));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &block2::DynBlock<dyn Fn()>,
        ) {
            let key = response.notification().request().identifier().to_string();
            if let Ok(mut events) = EVENTS.lock() {
                events.retain(|to| {
                    to.send(Cmd::Event(Event::Clicked(key.clone(), None)))
                        .is_ok()
                });
            }
            done.call(());
        }
    }
);

impl Delegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn in_bundle() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}

fn level(urgency: Urgency) -> UNNotificationInterruptionLevel {
    match urgency {
        Urgency::Low => UNNotificationInterruptionLevel::Passive,
        Urgency::Normal => UNNotificationInterruptionLevel::Active,
        Urgency::Critical => UNNotificationInterruptionLevel::TimeSensitive,
    }
}

pub(crate) struct Mac {
    bundle: bool,
    ready: bool,
}

impl Mac {
    pub fn new(events: Sender<Cmd>) -> Mac {
        if let Ok(mut slot) = EVENTS.lock() {
            slot.push(events);
        }
        Mac {
            bundle: in_bundle(),
            ready: false,
        }
    }

    fn center(&mut self) -> Retained<UNUserNotificationCenter> {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        if !self.ready {
            self.ready = true;
            let delegate = Delegate::new();
            center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            std::mem::forget(delegate);
            center.requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert,
                &RcBlock::new(|_granted: Bool, _error: *mut NSError| {}),
            );
        }
        center
    }
}

impl crate::Backend for Mac {
    fn show(&mut self, app: &App, shown: Shown) {
        if !self.bundle {
            let mut command = Command::new("osascript");
            command.args(["-e", &crate::lines::osascript(app, &shown)]);
            crate::spawn_and_reap(command);
            return;
        }
        let center = self.center();
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&shown.summary));
        content.setBody(&NSString::from_str(&shown.body.join("\n")));
        if content.respondsToSelector(sel!(setInterruptionLevel:)) {
            content.setInterruptionLevel(level(shown.urgency));
        }
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&shown.key),
            &content,
            None,
        );
        center.addNotificationRequest_withCompletionHandler(&request, None);
    }

    fn close(&mut self, _app: &App, key: &str) {
        if self.bundle {
            let ids = NSArray::from_retained_slice(&[NSString::from_str(key)]);
            self.center()
                .removeDeliveredNotificationsWithIdentifiers(&ids);
        }
    }
}
