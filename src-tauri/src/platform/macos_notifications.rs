use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, MutexGuard, Once},
    thread,
};

use block2::{DynBlock, RcBlock};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
    AnyThread,
};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use tauri::AppHandle;

use crate::alerts::Alert;

type Clicked = Arc<Mutex<Box<dyn Fn() + Send>>>;

/// What a click does, by agent.
fn shown() -> MutexGuard<'static, HashMap<String, Clicked>> {
    static SHOWN: LazyLock<Mutex<HashMap<String, Clicked>>> = LazyLock::new(Mutex::default);
    SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this one has no fields.
    #[unsafe(super(NSObject))]
    #[name = "WhosonitNotifications"]
    struct Listener;

    unsafe impl NSObjectProtocol for Listener {}

    unsafe impl UNUserNotificationCenterDelegate for Listener {
        /// Without this, macOS shows nothing while the widget is the active app.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let id = response.notification().request().identifier().to_string();
            if let Some(clicked) = shown().remove(&id) {
                // Opening an agent reads files, so not on the thread that draws the widget.
                thread::spawn(move || (clicked.lock().unwrap_or_else(|e| e.into_inner()))());
            }
            done.call(());
        }
    }
);

/// None if this is not a real app, such as during development. macOS stops programs that try it anyway.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    let center = UNUserNotificationCenter::currentNotificationCenter();
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: this is how every NSObject is made.
        let listener: Retained<Listener> = unsafe { msg_send![Listener::alloc(), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
        // The center does not keep it alive, and it is needed until the app stops.
        std::mem::forget(listener);
    });
    Some(center)
}

/// The first time, macOS asks the user for permission. The notification follows after that.
pub fn notify(_app: &AppHandle, alert: &Alert, sound: bool, clicked: impl Fn() + Send + 'static) -> Result<(), String> {
    let center = center().ok_or("notifications only work in the installed app")?;
    shown().insert(alert.id.clone(), Arc::new(Mutex::new(Box::new(clicked))));

    let (id, heading, title, source) = (alert.id.clone(), alert.heading, alert.title.clone(), alert.source);
    let allowed = RcBlock::new(move |granted: Bool, error: *mut NSError| {
        // SAFETY: macOS gives an error that lives during this call, or null.
        if let Some(error) = unsafe { error.as_ref() } {
            eprintln!("macOS does not allow notifications: {}", error.localizedDescription());
        }
        // It may be over by the time the user answers.
        if !granted.as_bool() || !shown().contains_key(&id) {
            return;
        }
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(heading));
        content.setSubtitle(&NSString::from_str(&title));
        content.setBody(&NSString::from_str(source));
        if sound {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        let id = NSString::from_str(&id);
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, None);
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &allowed,
    );
    Ok(())
}

pub fn clear_notification(_app: &AppHandle, id: &str) {
    if shown().remove(id).is_none() {
        return;
    }
    if let Some(center) = center() {
        let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
        center.removeDeliveredNotificationsWithIdentifiers(&ids);
    }
}
