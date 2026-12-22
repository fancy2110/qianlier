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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FilterStatus {
    Unavailable,
    Disabled,
    Enabled,
    Unknown,
}
const UNAVAILABLE: &str = "Network Extension is unavailable in this host. Use a signed Qianlier application with Network Extension support.";
type StatusReply = Arc<Mutex<Option<tokio::sync::oneshot::Sender<FilterStatus>>>>;
type ActivationReply = Arc<Mutex<Option<Result<(), String>>>>;

/// Bundle identifier of the packet-capture system extension. Must match
/// `QIANLIER_NE_BUNDLE_ID` in `build-nepacket-extension.sh`, the extension's
/// `CFBundleIdentifier`, and `NEFilterProviderConfiguration.filterPacketProviderBundleIdentifier`.
pub(crate) const EXTENSION_BUNDLE_ID: &str = "com.fancy2110.qianlier.ProxyProvider";

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use block2::RcBlock;
    use dispatch2::DispatchQueue;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, NSObject, ProtocolObject};
    use objc2::{AnyThread, ClassType, DefinedClass, define_class, msg_send};
    use objc2_foundation::{NSError, NSObjectProtocol, NSString};
    use objc2_system_extensions::{
        OSSystemExtensionManager, OSSystemExtensionProperties, OSSystemExtensionReplacementAction,
        OSSystemExtensionRequest, OSSystemExtensionRequestDelegate, OSSystemExtensionRequestResult,
    };
    use tracing::{debug, error, info};

    // The two NE classes below are looked up by name. Without this framework
    // the standalone host has no symbol reference that loads them.
    #[link(name = "NetworkExtension", kind = "framework")]
    unsafe extern "C" {}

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
                result: OSSystemExtensionRequestResult,
            ) {
                if result != OSSystemExtensionRequestResult::Completed {
                    let reason = if result
                        == OSSystemExtensionRequestResult::WillCompleteAfterReboot
                    {
                        "Restart your Mac to finish activating the system extension, then start Capture again."
                    } else {
                        "System extension activation did not complete."
                    };
                    fail(&self.ivars().slot, reason);
                    return;
                }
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
                fail(
                    &self.ivars().slot,
                    &format!("System extension activation failed: {msg}"),
                );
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
        fn new(slot: ActivationReply) -> Option<Retained<Self>> {
            let this = Self::alloc().set_ivars(SysExtDelegateIvars { slot });
            unsafe { msg_send![super(this), init] }
        }
    }

    // An unsigned/unentitled host can load the class but receive nil from
    // sharedManager. objc2 must decode this as Optional even on a signed host.
    fn filter_manager() -> Option<Retained<AnyObject>> {
        let class = AnyClass::get(c"NEFilterManager")?;
        // SAFETY: sharedManager is a class method returning a nullable +0 object.
        unsafe { msg_send![class, sharedManager] }
    }

    fn fail(slot: &ActivationReply, error: &str) {
        let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(Err(error.into()));
    }
    fn require_manager<T>(manager: Option<T>, slot: &ActivationReply) -> Option<T> {
        if manager.is_none() {
            fail(slot, UNAVAILABLE);
        }
        manager
    }

    /// Fail before submitting an installation request in an unsupported host.
    pub fn submit_activation(result: ActivationReply) {
        if require_manager(filter_manager(), &result).is_none() {
            return;
        }
        let identifier = NSString::from_str(super::EXTENSION_BUNDLE_ID);
        let queue = DispatchQueue::main();
        // SAFETY: same selectors and argument types as the generated bindings.
        // Accept nil instead of constructing a non-null Retained in an OS callback.
        let manager: Option<Retained<OSSystemExtensionManager>> =
            unsafe { msg_send![OSSystemExtensionManager::class(), sharedManager] };
        let Some(manager) = require_manager(manager, &result) else {
            return;
        };
        let request: Option<Retained<OSSystemExtensionRequest>> = unsafe {
            msg_send![OSSystemExtensionRequest::class(), activationRequestForExtension: &*identifier, queue: queue]
        };
        let Some(request) = require_manager(request, &result) else {
            return;
        };
        let Some(delegate) = require_manager(QianlierSysExtDelegate::new(result.clone()), &result)
        else {
            return;
        };
        unsafe { request.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
        *SYSEXT_DELEGATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(delegate);
        unsafe { manager.submitRequest(&request) };
    }

    /// Step 2: load then save the `NEFilterManager` configuration. Runs inside
    /// the step-1 completion handler on the main queue (an active run loop).
    fn submit_nefilter_activation(result: Arc<Mutex<Option<Result<(), String>>>>) {
        unsafe {
            let Some(manager) = require_manager(filter_manager(), &result) else {
                return;
            };
            let manager_in_block = manager.clone();

            let result_load = result.clone();
            let load_block = RcBlock::new(move |load_error: *mut AnyObject| {
                if !load_error.is_null() {
                    let msg = describe_error(load_error);
                    error!(target: "qianlier_nepacket", "nepacket.activation.load_failed: {msg}");
                    fail(&result_load, &format!("NE preferences load failed: {msg}"));
                    return;
                }

                let description = NSString::from_str("Qianlier traffic inspection");
                let _: () = msg_send![&manager_in_block, setLocalizedDescription: &*description];

                let Some(config_cls) = AnyClass::get(c"NEFilterProviderConfiguration") else {
                    fail(&result_load, "NEFilterProviderConfiguration is unavailable");
                    return;
                };
                let config: Option<Retained<AnyObject>> = msg_send![config_cls, new];
                let Some(config) = require_manager(config, &result_load) else {
                    return;
                };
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
                    *result_save.lock().unwrap_or_else(|e| e.into_inner()) = Some(outcome);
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
    pub fn query_status(result: StatusReply) {
        DispatchQueue::main().exec_async(move || load_status(filter_manager(), result));
    }

    fn complete(result: &StatusReply, status: FilterStatus) {
        let tx = result.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(tx) = tx
            && tx.send(status).is_err()
        {
            debug!(target: "qianlier_nepacket","nepacket.status_channel_closed");
        }
    }
    fn packet_filter_enabled(manager: &AnyObject) -> bool {
        // SAFETY: called on the main queue after loading NEFilterManager.
        // Both providerConfiguration and its packet provider ID are nullable.
        unsafe {
            let enabled: bool = msg_send![manager, isEnabled];
            if !enabled {
                return false;
            }
            let config: Option<Retained<AnyObject>> = msg_send![manager, providerConfiguration];
            let Some(config) = config else {
                return false;
            };
            let packets: bool = msg_send![&config, filterPackets];
            let identifier: Option<Retained<NSString>> =
                msg_send![&config, filterPacketProviderBundleIdentifier];
            packets && identifier.is_some_and(|id| id.to_string() == EXTENSION_BUNDLE_ID)
        }
    }

    fn load_status(manager: Option<Retained<AnyObject>>, result: StatusReply) {
        let Some(manager) = manager else {
            complete(&result, FilterStatus::Unavailable);
            return;
        };
        let retained = manager.clone();
        let block = RcBlock::new(move |error: *mut AnyObject| {
            let status = if !error.is_null() {
                FilterStatus::Unknown
            } else if packet_filter_enabled(&retained) {
                FilterStatus::Enabled
            } else {
                FilterStatus::Disabled
            };
            complete(&result, status);
        });
        // SAFETY: the main-queue load API copies its completion block.
        unsafe {
            let _: () = msg_send![&manager,loadFromPreferencesWithCompletionHandler:&*block];
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[tokio::test]
        async fn nil_manager_settles_read_and_activation_without_submission_on_every_retry() {
            for _ in 0..2 {
                let (tx, rx) = tokio::sync::oneshot::channel();
                let reply = Arc::new(Mutex::new(Some(tx)));
                load_status(None, reply.clone());
                complete(&reply, FilterStatus::Enabled);
                assert_eq!(rx.await.unwrap(), FilterStatus::Unavailable);
                let result =
                    activate(|slot| assert!(require_manager::<()>(None, &slot).is_none())).await;
                assert!(result.unwrap_err().to_string().contains("unavailable"));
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
        if let Some(outcome) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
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

pub(crate) async fn status() -> FilterStatus {
    let (tx, rx) = tokio::sync::oneshot::channel();
    imp::query_status(Arc::new(Mutex::new(Some(tx))));
    tokio::time::timeout(std::time::Duration::from_secs(5), rx)
        .await
        .ok()
        .and_then(|result| result.ok())
        .unwrap_or(FilterStatus::Unknown)
}

pub(crate) async fn is_enabled() -> bool {
    status().await == FilterStatus::Enabled
}
