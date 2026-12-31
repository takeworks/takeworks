//! macOS notifications. Clicking one opens the video it is about.
#![cfg(target_os = "macos")]
use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use std::sync::OnceLock;

type OpenVideo = Box<dyn Fn(String) + Send + Sync>;
static OPEN_VIDEO: OnceLock<OpenVideo> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this class has no fields and no Drop.
    #[unsafe(super(NSObject))]
    #[name = "TakeWorksNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// The window can be hidden while the app is still in front, so macOS is told to show the banner anyway.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            if let Some(open) = OPEN_VIDEO.get() {
                open(response.notification().request().identifier().to_string());
            }
            done.call(());
        }
    }
);

/// macOS stops a program that asks for notifications without being a real app, as in `cargo run`.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier().map(|_| UNUserNotificationCenter::currentNotificationCenter())
}

/// Call once while the app starts, so a click that opened the app is not lost.
#[allow(unsafe_code, reason = "creating an Objective-C object")]
pub fn start(open_video: impl Fn(String) + Send + Sync + 'static) {
    let _ = OPEN_VIDEO.set(Box::new(open_video));
    let Some(center) = center() else { return };
    // SAFETY: `init` of NSObject takes nothing and returns the object.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // the center does not keep its delegate alive, and this one lives as long as the app
    std::mem::forget(delegate);
}

#[allow(unsafe_code, reason = "macOS passes the error as a plain pointer")]
fn describe(error: *mut NSError) -> Option<String> {
    // SAFETY: the pointer is null or an error that macOS keeps alive for the length of the call.
    unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string())
}

/// macOS shows its question the first time only.
pub fn ask_permission() {
    let Some(center) = center() else { return };
    let answered = RcBlock::new(|_allowed: Bool, error: *mut NSError| {
        if let Some(reason) = describe(error) {
            takeworks_video::diagnostic!("notification: no permission ({reason})");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &answered,
    );
}

/// A later message about the same video replaces the earlier one.
pub fn show(video: &str, title: &str, body: &str) {
    let Some(center) = center() else { return };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    let request =
        UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(video), &content, None);
    let failed = RcBlock::new(|error: *mut NSError| {
        if let Some(reason) = describe(error) {
            takeworks_video::diagnostic!("notification: not shown ({reason})");
        }
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&failed));
}
