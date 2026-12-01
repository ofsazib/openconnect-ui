//! The notification adapter (task 015): `UNUserNotificationCenter` through
//! `objc2-user-notifications`, behind `ocui_core::notify::Notifier`. No `unsafe`: every call it
//! makes is a safe binding in objc2-user-notifications 0.3.2 / objc2-foundation 0.3.2.
//!
//! Without a bundle id (`NSBundle::mainBundle().bundleIdentifier()` is `None`, as in a
//! `cargo run` build or a test binary) the adapter never touches `UNUserNotificationCenter`
//! (it raises an Objective-C exception outside a bundle): authorization answers `Unavailable` at
//! once and `post` does nothing.
//!
//! macOS calls the two completion blocks on a queue of its own. They capture only `Send + Sync`
//! values: the authorization block a `Mutex` holding the one-shot answer callback (which sends a
//! message through the event-loop proxy), the post block the notice's kind and Profile id. The
//! `NSError` pointer they get is only checked for null, never read. Neither method waits.

use std::sync::Mutex;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNNotificationSound, UNUserNotificationCenter,
};
use ocui_core::notify::{AuthAnswer, Notice, Notifier};

/// The `UNUserNotificationCenter` notifier.
pub struct MacNotifier {
    center: Option<Retained<UNUserNotificationCenter>>,
}

impl std::fmt::Debug for MacNotifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacNotifier")
            .field("available", &self.center.is_some())
            .finish()
    }
}

impl MacNotifier {
    /// The notifier of this process: the current notification center when the process runs
    /// from a bundle with a bundle id, else none (every request answers `Unavailable`).
    #[must_use]
    pub fn new() -> Self {
        let bundled = NSBundle::mainBundle().bundleIdentifier().is_some();
        Self {
            center: bundled.then(UNUserNotificationCenter::currentNotificationCenter),
        }
    }

    /// `true` when a notification center is used.
    #[must_use]
    pub const fn available(&self) -> bool {
        self.center.is_some()
    }
}

impl Default for MacNotifier {
    fn default() -> Self {
        Self::new()
    }
}

/// The answer of the authorization completion: granted → `Granted`; refused with no error →
/// `Denied`; refused with an error → `Error`.
fn answer_of(granted: bool, error: bool) -> AuthAnswer {
    match (granted, error) {
        (true, _) => AuthAnswer::Granted,
        (false, false) => AuthAnswer::Denied,
        (false, true) => AuthAnswer::Error,
    }
}

/// The request of `notice`: identifier and thread id = its Profile id (a newer notice of the
/// Profile replaces the shown one), its title and body, the default sound, delivered now.
#[must_use]
pub(crate) fn request_for(notice: &Notice) -> Retained<UNNotificationRequest> {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(notice.title()));
    content.setBody(&NSString::from_str(notice.body()));
    content.setThreadIdentifier(&NSString::from_str(&notice.thread_id()));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&notice.identifier()),
        &content,
        None,
    )
}

impl Notifier for MacNotifier {
    fn request_authorization(&self, answer: Box<dyn FnOnce(AuthAnswer) + Send>) {
        let Some(center) = &self.center else {
            answer(AuthAnswer::Unavailable);
            return;
        };
        let slot = Mutex::new(Some(answer));
        let block = RcBlock::new(move |granted: Bool, error: *mut NSError| {
            let taken = slot.lock().ok().and_then(|mut s| s.take());
            if let Some(answer) = taken {
                answer(answer_of(granted.as_bool(), !error.is_null()));
            }
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &block,
        );
    }

    fn post(&self, notice: &Notice) {
        let Some(center) = &self.center else {
            return;
        };
        let (kind, profile_id) = (notice.kind().kind(), notice.profile_id());
        let block = RcBlock::new(move |error: *mut NSError| {
            if !error.is_null() {
                tracing::info!(event = "notice_post_failed", kind, profile_id = %profile_id);
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request_for(notice), Some(&block));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ocui_core::notify::Event;
    use ocui_core::profile::{ProfileId, ProfileName};

    use super::*;

    const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

    fn notice() -> Notice {
        Notice::render(
            &Event::Reconnected {
                profile_id: ProfileId::parse(P1).unwrap(),
                ip: "10.0.0.2".parse().unwrap(),
            },
            &ProfileName::try_from("Work").unwrap(),
        )
    }

    /// T8b: the request carries the Profile id as identifier and thread id, and the notice's
    /// title and body.
    #[test]
    fn request_carries_profile_id() {
        let n = notice();
        let request = request_for(&n);
        assert_eq!(request.identifier().to_string(), P1);
        let content = request.content();
        assert_eq!(content.threadIdentifier().to_string(), P1);
        assert_eq!(content.title().to_string(), "Reconnected to Work");
        assert_eq!(content.body().to_string(), "10.0.0.2");
    }

    /// T10: the unbundled test binary gets no center: authorization answers `Unavailable` before
    /// the call returns, and `post` returns without a call.
    #[test]
    fn no_bundle_answers_unavailable() {
        let notifier = MacNotifier::new();
        assert!(!notifier.available());
        let calls = Arc::new(AtomicUsize::new(0));
        let got = Arc::new(Mutex::new(None));
        let (c, g) = (Arc::clone(&calls), Arc::clone(&got));
        notifier.request_authorization(Box::new(move |a| {
            c.fetch_add(1, Ordering::SeqCst);
            *g.lock().unwrap() = Some(a);
        }));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(*got.lock().unwrap(), Some(AuthAnswer::Unavailable));
        notifier.post(&notice());
    }

    /// The completion's answer table.
    #[test]
    fn answer_of_table() {
        assert_eq!(answer_of(true, false), AuthAnswer::Granted);
        assert_eq!(answer_of(true, true), AuthAnswer::Granted);
        assert_eq!(answer_of(false, false), AuthAnswer::Denied);
        assert_eq!(answer_of(false, true), AuthAnswer::Error);
    }
}
