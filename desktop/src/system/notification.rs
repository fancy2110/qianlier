//! No URLs, payloads, IDs, or backend errors cross the notification boundary.
use qianlier_desktop::Locale;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Outcome {
    #[cfg(target_os = "macos")]
    Unbundled,
    #[cfg(target_os = "macos")]
    Denied,
    Failed,
    Accepted,
}

impl Outcome {
    pub(super) fn feedback(self, locale: Locale) -> Option<&'static str> {
        Some(match self {
            #[cfg(target_os = "macos")]
            Self::Unbundled => locale.text(
                "Breakpoint paused. System alerts require the packaged app.",
                "断点已暂停。请使用打包的应用接收系统通知。",
            ),
            #[cfg(target_os = "macos")]
            Self::Denied => locale.text(
                "Breakpoint paused. Notifications are disabled in System Settings.",
                "断点已暂停。系统设置中已关闭通知。",
            ),
            Self::Failed => locale.text(
                "Breakpoint paused. Couldn’t send a system notification.",
                "断点已暂停。无法发送系统通知。",
            ),
            Self::Accepted => return None,
        })
    }
}

pub(super) fn body(locale: Locale) -> &'static str {
    locale.text("A breakpoint needs your decision.", "有断点等待处理。")
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Locale, Outcome, body};
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
        UNUserNotificationCenter,
    };
    use tokio::sync::mpsc::{self, Receiver, Sender};

    fn complete(tx: &Sender<Outcome>, result: Outcome) {
        // App teardown drops the receiver. An OS callback may still arrive.
        if let Err(mpsc::error::TrySendError::Full(_)) = tx.try_send(result) {
            eprintln!("Duplicate notification callback");
        }
    }

    fn authorization(granted: bool, error: bool) -> Outcome {
        if error {
            Outcome::Failed
        } else if granted {
            Outcome::Accepted
        } else {
            Outcome::Denied
        }
    }

    fn authorize(tx: Sender<Outcome>) {
        let reply = RcBlock::new(move |granted: Bool, error: *mut NSError| {
            complete(&tx, authorization(granted.as_bool(), !error.is_null()));
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert,
                &reply,
            );
    }

    fn post(locale: Locale, tx: Sender<Outcome>) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str("Qianlier"));
        content.setBody(&NSString::from_str(body(locale)));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str("qianlier.breakpoint"),
            &content,
            None,
        );
        let reply = RcBlock::new(move |error: *mut NSError| {
            complete(
                &tx,
                if error.is_null() {
                    Outcome::Accepted
                } else {
                    Outcome::Failed
                },
            );
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, Some(&reply));
    }

    async fn response(start: impl FnOnce(Sender<Outcome>)) -> Outcome {
        let (tx, mut rx): (_, Receiver<Outcome>) = mpsc::channel(1);
        start(tx);
        rx.recv().await.unwrap_or(Outcome::Failed)
    }

    async fn deliver(
        bundled: bool,
        authorize: impl FnOnce(Sender<Outcome>),
        post: impl FnOnce(Sender<Outcome>),
    ) -> Outcome {
        // Calling currentNotificationCenter outside a bundle can abort the process.
        if !bundled {
            return Outcome::Unbundled;
        }
        match response(authorize).await {
            Outcome::Accepted => response(post).await,
            other => other,
        }
    }

    pub(super) async fn send(locale: Locale) -> Outcome {
        deliver(
            NSBundle::mainBundle().bundleIdentifier().is_some(),
            authorize,
            |tx| post(locale, tx),
        )
        .await
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[tokio::test]
        async fn unbundled_denied_failed_and_accepted_are_distinct() {
            let forbidden = |_| panic!("unexpected system call");
            assert_eq!(
                deliver(false, forbidden, forbidden).await,
                Outcome::Unbundled
            );
            for (granted, error, expected) in [
                (false, false, Outcome::Denied),
                (true, true, Outcome::Failed),
            ] {
                let value = deliver(
                    true,
                    |tx| complete(&tx, authorization(granted, error)),
                    forbidden,
                )
                .await;
                assert_eq!(value, expected);
                assert!(value.feedback(Locale::ZhCn).is_some());
            }
            let allow = |tx: Sender<_>| complete(&tx, authorization(true, false));
            assert_eq!(deliver(true, allow, drop).await, Outcome::Failed);
            assert_eq!(
                deliver(true, allow, |tx| complete(&tx, Outcome::Failed)).await,
                Outcome::Failed
            );
            assert_eq!(deliver(true, allow, allow).await, Outcome::Accepted);
            assert!(Outcome::Accepted.feedback(Locale::En).is_none());
        }

        #[tokio::test]
        async fn late_grant_after_cancellation_never_posts() {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let task = tokio::spawn(deliver(
                true,
                |reply| tx.send(reply).unwrap(),
                |_| panic!("post after exit"),
            ));
            let reply = rx.await.unwrap();
            task.abort();
            assert!(task.await.unwrap_err().is_cancelled());
            assert!(reply.is_closed());
            complete(&reply, Outcome::Accepted);
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) async fn send(locale: Locale) -> Outcome {
    mac::send(locale).await
}

#[cfg(not(target_os = "macos"))]
pub(super) async fn send(locale: Locale) -> Outcome {
    if matches!(
        tokio::task::spawn_blocking(move || {
            notify_rust::Notification::new()
                .summary("Qianlier")
                .body(body(locale))
                .show()
                .is_ok()
        })
        .await,
        Ok(true)
    ) {
        Outcome::Accepted
    } else {
        Outcome::Failed
    }
}
