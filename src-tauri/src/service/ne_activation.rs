//! macOS Network Extension activation for the packet-filter system extension.
//!
//! Two independent steps are required:
//!
//! 1. **System extension activation** via `OSSystemExtensionRequest` — registers
//!    the embedded `.systemextension` bundle and, on first activation, presents
//!    the system authorization dialog.
//! 2. **Filter configuration** via `NEFilterManager` — saves the configuration
//!    (`filterPackets = true` + the extension bundle id) so the system starts
//!    the `NEFilterPacketProvider`.
//!
//! `NEFilterManager.saveToPreferences…` alone does not register a system
//! extension; without step 1 the system reports `NEAgentErrorDomain` code 2.
//!
//! All `NEFilterManager` / `OSSystemExtensionManager` calls must run on the main
//! thread (that is where their completion-handler blocks are scheduled).

use std::sync::{Arc, Mutex};

use anyhow::Result;

/// Bundle identifier of the packet-capture system extension. Must match
/// `QIANLIER_NE_BUNDLE_ID` in `build-nepacket-extension.sh`, the extension's
/// `CFBundleIdentifier`, and `NEFilterProviderConfiguration.bundleIdentifier`.
pub(crate) const EXTENSION_BUNDLE_ID: &str = "com.fancy2110.qianlier.ProxyProvider";

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use block2::RcBlock;
    use dispatch2::DispatchQueue;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, NSObject, ProtocolObject};
    use objc2::{AnyThread, DefinedClass, define_class, msg_send};
    use objc2_foundation::{NSError, NSObjectProtocol, NSString};
    use objc2_system_extensions::{
        OSSystemExtensionManager, OSSystemExtensionProperties, OSSystemExtensionReplacementAction,
        OSSystemExtensionRequest, OSSystemExtensionRequestDelegate, OSSystemExtensionRequestResult,
    };
    use tracing::{debug, error, info};

    /// Holds the most recent activation delegate for the process lifetime. The
    /// request's `delegate` is a weak property, so it must be retained here.
    static SYSEXT_DELEGATE: Mutex<Option<Retained<QianlierSysExtDelegate>>> = Mutex::new(None);

    /// Format an NSError-like object as `domain=… code=… description=…`.
    fn describe_error(error: *mut AnyObject) -> String {
        unsafe {
            let domain: *mut NSString = msg_send![error, domain];
            let code: isize = msg_send![error, code];
            let desc: *mut NSString = msg_send![error, localizedDescription];
            let domain = if domain.is_null() {
                "<null>".to_string()
            } else {
                format!("{}", *domain)
            };
            let desc = if desc.is_null() {
                "<null>".to_string()
            } else {
                format!("{}", *desc)
            };
            format!("domain={domain} code={code} description={desc}")
        }
    }

    #[derive(Debug)]
    struct SysExtDelegateIvars {
        slot: Arc<Mutex<Option<Result<(), String>>>>,
    }

    define_class!(
        #[unsafe(super = NSObject)]
        #[ivars = SysExtDelegateIvars]
        struct QianlierSysExtDelegate;

        unsafe impl NSObjectProtocol for QianlierSysExtDelegate {}

        unsafe impl OSSystemExtensionRequestDelegate for QianlierSysExtDelegate {
            #[unsafe(method(request:didFinishWithResult:))]
            fn did_finish(
                &self,
                _request: &OSSystemExtensionRequest,
                _result: OSSystemExtensionRequestResult,
            ) {
                info!(target: "qianlier_nepacket", "sysext.activation.succeeded");
                let slot = self.ivars().slot.clone();
                submit_nefilter_activation(slot);
            }

            #[unsafe(method(request:didFailWithError:))]
            fn did_fail(&self, _request: &OSSystemExtensionRequest, error: &NSError) {
                let domain = error.domain().to_string();
                let code = error.code();
                let msg = error.localizedDescription().to_string();
                error!(target: "qianlier_nepacket", "sysext.activation.failed: domain={domain} code={code} description={msg}");
                if let Ok(mut slot) = self.ivars().slot.lock() {
                    *slot = Some(Err(format!("System extension activation failed: {msg}")));
                }
            }

            #[unsafe(method(request:actionForReplacingExtension:withExtension:))]
            fn action_for_replacing(
                &self,
                _request: &OSSystemExtensionRequest,
                _existing: &OSSystemExtensionProperties,
                _ext: &OSSystemExtensionProperties,
            ) -> OSSystemExtensionReplacementAction {
                info!(target: "qianlier_nepacket", "sysext.replacement_requested");
                OSSystemExtensionReplacementAction::Replace
            }

            #[unsafe(method(requestNeedsUserApproval:))]
            fn request_needs_user_approval(&self, _request: &OSSystemExtensionRequest) {
                info!(target: "qianlier_nepacket", "sysext.request_needs_user_approval");
            }
        }
    );

    impl QianlierSysExtDelegate {
        fn new(slot: Arc<Mutex<Option<Result<(), String>>>>) -> Retained<Self> {
            let this = Self::alloc().set_ivars(SysExtDelegateIvars { slot });
            unsafe { msg_send![super(this), init] }
        }
    }

    /// Step 1: submit the system extension activation request. On success the
    /// delegate continues with `submit_nefilter_activation` (step 2).
    pub fn submit_activation(result: Arc<Mutex<Option<Result<(), String>>>>) {
        let identifier = NSString::from_str(super::EXTENSION_BUNDLE_ID);
        let queue = DispatchQueue::main();
        let request = unsafe {
            OSSystemExtensionRequest::activationRequestForExtension_queue(&identifier, queue)
        };

        let delegate = QianlierSysExtDelegate::new(result);
        unsafe { request.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };

        if let Ok(mut guard) = SYSEXT_DELEGATE.lock() {
            *guard = Some(delegate);
        }

        let manager = unsafe { OSSystemExtensionManager::sharedManager() };
        unsafe { manager.submitRequest(&request) };
    }

    /// Step 2: load then save the `NEFilterManager` configuration. Runs inside
    /// the step-1 completion handler on the main queue (an active run loop).
    fn submit_nefilter_activation(result: Arc<Mutex<Option<Result<(), String>>>>) {
        unsafe {
            let Some(manager_cls) = AnyClass::get(c"NEFilterManager") else {
                if let Ok(mut slot) = result.lock() {
                    *slot = Some(Err("NEFilterManager is unavailable on this system".into()));
                }
                return;
            };

            let manager: Retained<AnyObject> = msg_send![manager_cls, sharedManager];
            let manager_in_block = manager.clone();

            let result_load = result.clone();
            let load_block = RcBlock::new(move |load_error: *mut AnyObject| {
                if !load_error.is_null() {
                    let msg = describe_error(load_error);
                    error!(target: "qianlier_nepacket", "nepacket.activation.load_failed: {msg}");
                    if let Ok(mut slot) = result_load.lock() {
                        *slot = Some(Err(format!("NE preferences load failed: {msg}")));
                    }
                    return;
                }

                let description = NSString::from_str("Qianlier traffic inspection");
                let _: () = msg_send![&manager_in_block, setLocalizedDescription: &*description];

                let Some(config_cls) = AnyClass::get(c"NEFilterProviderConfiguration") else {
                    if let Ok(mut slot) = result_load.lock() {
                        *slot = Some(Err("NEFilterProviderConfiguration is unavailable".into()));
                    }
                    return;
                };
                let config: Retained<AnyObject> = msg_send![config_cls, new];
                let _: () = msg_send![&config, setFilterPackets: true];
                let bundle_id = NSString::from_str(super::EXTENSION_BUNDLE_ID);
                let _: () = msg_send![
                    &config,
                    setFilterPacketProviderBundleIdentifier: &*bundle_id
                ];
                let _: () = msg_send![&manager_in_block, setProviderConfiguration: &*config];
                let _: () = msg_send![&manager_in_block, setEnabled: true];

                info!(target: "qianlier_nepacket", "nepacket.activation.submitting");

                let result_save = result_load.clone();
                let save_block = RcBlock::new(move |save_error: *mut AnyObject| {
                    let outcome = if save_error.is_null() {
                        info!(target: "qianlier_nepacket", "nepacket.activation.succeeded");
                        Ok(())
                    } else {
                        let msg = describe_error(save_error);
                        error!(target: "qianlier_nepacket", "nepacket.activation.failed: {msg}");
                        Err(format!("Network Extension activation failed: {msg}"))
                    };
                    if let Ok(mut slot) = result_save.lock() {
                        *slot = Some(outcome);
                    }
                });
                let _: () = msg_send![
                    &manager_in_block,
                    saveToPreferencesWithCompletionHandler: &*save_block
                ];
            });

            let _: () = msg_send![
                &manager,
                loadFromPreferencesWithCompletionHandler: &*load_block
            ];
        }
    }

    /// Load persisted preferences, then report whether the packet filter is
    /// enabled. A bare `sharedManager.isEnabled` reads an unloaded in-memory
    /// object and returns false in a newly launched container app even when
    /// the filter is already installed.
    pub fn query_is_enabled(result: Arc<Mutex<Option<tokio::sync::oneshot::Sender<bool>>>>) {
        DispatchQueue::main().exec_async(move || unsafe {
            let Some(manager_cls) = AnyClass::get(c"NEFilterManager") else {
                if let Ok(mut result) = result.lock() {
                    if let Some(result) = result.take() {
                        if let Err(error) = result.send(false) {
                            debug!(target: "qianlier_nepacket", %error, "nepacket.status_channel_closed");
                        }
                    }
                }
                return;
            };
            let manager: Retained<AnyObject> = msg_send![manager_cls, sharedManager];
            let manager_in_block = manager.clone();
            let block = RcBlock::new(move |load_error: *mut AnyObject| {
                let enabled = load_error.is_null() && {
                    let value: bool = msg_send![&manager_in_block, isEnabled];
                    value
                };
                if let Ok(mut result) = result.lock() {
                    if let Some(result) = result.take() {
                        if let Err(error) = result.send(enabled) {
                            debug!(target: "qianlier_nepacket", %error, "nepacket.status_channel_closed");
                        }
                    }
                }
            });
            let _: () = msg_send![
                &manager,
                loadFromPreferencesWithCompletionHandler: &*block
            ];
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    pub fn submit_activation(result: Arc<Mutex<Option<Result<(), String>>>>) {
        if let Ok(mut slot) = result.lock() {
            *slot = Some(Err("Network Extension is macOS-only".into()));
        }
    }

    pub fn query_is_enabled(result: Arc<Mutex<Option<tokio::sync::oneshot::Sender<bool>>>>) {
        if let Ok(mut result) = result.lock() {
            if let Some(result) = result.take() {
                let _ = result.send(false);
            }
        }
    }
}

/// Poll for the two-step activation outcome. The system authorization dialog
/// can stay open while the user approves, so the wait is bounded generously.
pub(crate) async fn activate(
    submit: impl FnOnce(Arc<Mutex<Option<Result<(), String>>>>),
) -> Result<()> {
    let slot: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
    submit(slot.clone());

    for _ in 0..600 {
        if let Some(outcome) = slot.lock().ok().and_then(|mut g| g.take()) {
            return outcome.map_err(anyhow::Error::msg);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    anyhow::bail!(
        "Network Extension activation is waiting for approval.          Open System Settings → Privacy & Security → allow the Qianlier          system extension, then start Capture again."
    )
}

pub(crate) fn submit_on_main_thread(slot: Arc<Mutex<Option<Result<(), String>>>>) {
    imp::submit_activation(slot);
}

pub(crate) async fn is_enabled() -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    imp::query_is_enabled(Arc::new(Mutex::new(Some(tx))));
    tokio::time::timeout(std::time::Duration::from_secs(5), rx)
        .await
        .ok()
        .and_then(|result| result.ok())
        .unwrap_or(false)
}
