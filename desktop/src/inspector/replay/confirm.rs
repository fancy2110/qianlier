//! Keep Return and Escape on the safe choice. Kit assigns an Escape
//! equivalent to Cancel and initially focuses the other button on macOS.
use super::*;

pub(super) fn ask(
    question: &str,
    locale: Locale,
    w: &mut Window,
    cx: &mut Cx,
) -> impl Future<Output = bool> + use<> {
    let cancel = locale.text("Cancel", "取消");
    let proceed = locale.text("Continue", "继续");
    #[cfg(target_os = "macos")]
    let sheet = if !cx.is_test() {
        native_sheet(question, cancel, proceed, w.is_window_active())
    } else {
        None
    };
    #[cfg(not(target_os = "macos"))]
    let sheet: Option<tokio::sync::oneshot::Receiver<bool>> = None;
    let fallback = sheet.is_none().then(|| {
        w.prompt(
            PromptLevel::Warning,
            question,
            None,
            &[PromptButton::cancel(cancel), PromptButton::new(proceed)],
            cx,
        )
    });
    async move {
        if let Some(response) = sheet {
            return matches!(response.await, Ok(true));
        }
        if let Some(response) = fallback {
            return response.await == Ok(1);
        }
        false
    }
}

#[cfg(target_os = "macos")]
fn native_sheet(
    question: &str,
    cancel: &str,
    proceed: &str,
    active: bool,
) -> Option<tokio::sync::oneshot::Receiver<bool>> {
    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAlert, NSApplication, NSButtonCell};
    use objc2_foundation::NSString;
    use std::cell::Cell;
    let main = MainThreadMarker::new()?;
    let app = NSApplication::sharedApplication(main);
    let windows = app.windows();
    let mut candidates = windows
        .iter()
        .filter(|w| w.isVisible() && w.canBecomeMainWindow());
    let first = candidates.next()?;
    let parent = if candidates.next().is_none() {
        first
    } else if active {
        app.keyWindow().filter(|w| w.canBecomeMainWindow())?
    } else {
        return None;
    };
    if parent.attachedSheet().is_some() {
        return None;
    }
    let alert = NSAlert::new(main);
    alert.setMessageText(&NSString::from_str(question));
    let reject = alert.addButtonWithTitle(&NSString::from_str(cancel));
    let accept = alert.addButtonWithTitle(&NSString::from_str(proceed));
    reject.setTag(0);
    accept.setTag(1);
    alert.setAccessoryView(Some(&keys::ReplaySheetKeys::new(main)));
    let window = alert.window();
    let cell = reject.cell()?.downcast::<NSButtonCell>().ok()?;
    window.setInitialFirstResponder(Some(&reject));
    accept.setKeyEquivalent(&NSString::from_str(""));
    window.setDefaultButtonCell(Some(&cell));
    let (tx, rx) = tokio::sync::oneshot::channel();
    let tx = Cell::new(Some(tx));
    let done = RcBlock::new(move |answer: isize| {
        if let Some(tx) = tx.take()
            && tx.send(answer == 1).is_err()
        {
            // The owning selection or window is already gone.
            eprintln!("Replay confirmation expired before delivery");
        }
    });
    alert.beginSheetModalForWindow_completionHandler(&parent, Some(&done));
    reject.setKeyEquivalent(&NSString::from_str("\r"));
    if !window.makeFirstResponder(Some(&reject)) {
        window.setInitialFirstResponder(Some(&reject));
    }
    Some(rx)
}

// NSButton accepts one key equivalent. Leave Return on Cancel and route
// Escape through this sheet's responder chain, without an app event monitor.
#[cfg(target_os = "macos")]
mod keys {
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, extern_methods, rc::Retained};
    use objc2_app_kit::{NSEvent, NSView};

    define_class!(
        // SAFETY: an empty, main-thread-only NSView with no ivars or Drop.
        #[unsafe(super = NSView)]
        #[thread_kind = MainThreadOnly]
        pub(super) struct ReplaySheetKeys;
        impl ReplaySheetKeys {
            // SAFETY: matches NSResponder's performKeyEquivalent: signature.
            #[unsafe(method(performKeyEquivalent:))]
            fn route(&self, event: &NSEvent) -> bool {
                if event.keyCode() == 53
                    && let Some(sheet) = self.window()
                    && let Some(parent) = sheet.sheetParent()
                {
                    parent.endSheet_returnCode(&sheet, 0);
                    true
                } else {
                    false
                }
            }
        }
    );
    impl ReplaySheetKeys {
        extern_methods!(
            // SAFETY: inherited NSView initializer, no subclass state.
            #[unsafe(method(new))]
            pub(super) fn new(main: MainThreadMarker) -> Retained<Self>;
        );
    }
}
