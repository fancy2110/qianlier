use std::ffi::c_void;

use core_foundation::array::CFArray;
use core_foundation::base::{CFGetTypeID, CFRelease, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::{CFNumber, CFNumberGetTypeID};
use core_foundation::string::{CFString, CFStringGetTypeID};
use core_foundation_sys::array::{CFArrayGetCount, CFArrayGetValueAtIndex};
use core_foundation_sys::base::CFTypeRef;
use core_foundation_sys::dictionary::CFDictionaryGetValueIfPresent;
use system_configuration::network_configuration::SCNetworkService;
use system_configuration::preferences::SCPreferences;
use system_configuration_sys::network_configuration::{
    SCNetworkProtocolGetConfiguration, SCNetworkServiceCopyProtocol, SCNetworkServiceGetEnabled,
    SCNetworkServiceGetName,
};
use system_configuration_sys::schema_definitions::{
    kSCEntNetProxies, kSCPropNetProxiesExceptionsList, kSCPropNetProxiesHTTPEnable,
    kSCPropNetProxiesHTTPPort, kSCPropNetProxiesHTTPProxy, kSCPropNetProxiesHTTPSEnable,
    kSCPropNetProxiesHTTPSPort, kSCPropNetProxiesHTTPSProxy,
    kSCPropNetProxiesProxyAutoConfigEnable, kSCPropNetProxiesProxyAutoDiscoveryEnable,
    kSCPropNetProxiesSOCKSEnable,
};

use super::backend::SystemProxyBackend;
use super::model::{
    NetworkServiceProxyState, ProxyEndpointState, ProxyEnvironmentState, SystemProxyBackendKind,
};

pub struct SystemConfigurationBackend;

impl SystemConfigurationBackend {
    /// Use the live route, including renamed services, before suggesting a
    /// fallback. A primary VPN may have no enabled networksetup counterpart.
    pub(super) fn primary_service() -> Option<String> {
        let store =
            system_configuration::dynamic_store::SCDynamicStoreBuilder::new("Qianlier").build()?;
        let key = CFString::new("PrimaryService");
        let services = Self::services().ok()?;
        ["State:/Network/Global/IPv4", "State:/Network/Global/IPv6"]
            .into_iter()
            .find_map(|path| {
                let global = store.get(path)?.downcast::<CFDictionary>()?;
                let id = cf_string(&global, key.as_concrete_TypeRef())?;
                services.iter().find_map(|service| {
                    if Self::service_enabled(&service) && service.id()? == id {
                        Self::service_name(&service)
                    } else {
                        None
                    }
                })
            })
    }

    pub fn read_available() -> bool {
        Self::new_preferences().is_ok()
    }

    fn new_preferences() -> anyhow::Result<SCPreferences> {
        Ok(SCPreferences::default(&CFString::new("Qianlier")))
    }

    fn services() -> anyhow::Result<CFArray<SCNetworkService>> {
        let prefs = Self::new_preferences()?;
        Ok(SCNetworkService::get_services(&prefs))
    }

    fn service_name(service: &SCNetworkService) -> Option<String> {
        // SAFETY: SystemConfiguration returns an unretained CFStringRef tied to the service.
        // It is wrapped with the get rule and immediately copied into Rust-owned String.
        unsafe {
            let name = SCNetworkServiceGetName(service.as_concrete_TypeRef());
            if name.is_null() {
                return None;
            }
            Some(CFString::wrap_under_get_rule(name).to_string())
        }
    }

    fn service_enabled(service: &SCNetworkService) -> bool {
        // SAFETY: The service reference is owned by the SCNetworkService wrapper.
        unsafe { SCNetworkServiceGetEnabled(service.as_concrete_TypeRef()) != 0 }
    }

    fn find_service(name: &str) -> anyhow::Result<SCNetworkService> {
        Self::services()?
            .into_iter()
            .find(|service| {
                Self::service_enabled(service)
                    && Self::service_name(service).as_deref() == Some(name)
            })
            .map(|service| service.clone())
            .ok_or_else(|| anyhow::anyhow!("Network service is unavailable or disabled: {name}"))
    }

    fn proxy_dictionary(
        service: &SCNetworkService,
    ) -> anyhow::Result<Option<CFDictionary<*const c_void, *const c_void>>> {
        // SAFETY: SCNetworkServiceCopyProtocol follows the create rule. The protocol is
        // released after copying the borrowed configuration dictionary wrapper.
        unsafe {
            let protocol =
                SCNetworkServiceCopyProtocol(service.as_concrete_TypeRef(), kSCEntNetProxies);
            if protocol.is_null() {
                return Ok(None);
            }
            let config = SCNetworkProtocolGetConfiguration(protocol);
            if config.is_null() {
                CFRelease(protocol as CFTypeRef);
                return Ok(None);
            }
            // The protocol owns the borrowed configuration, so retain the
            // dictionary before releasing the protocol.
            let dictionary = CFDictionary::wrap_under_get_rule(config);
            CFRelease(protocol as CFTypeRef);
            Ok(Some(dictionary))
        }
    }

    fn read_service_state(
        service: &SCNetworkService,
        name: &str,
    ) -> anyhow::Result<NetworkServiceProxyState> {
        let dictionary = Self::proxy_dictionary(service)?;
        let state = dictionary.as_ref();
        Ok(NetworkServiceProxyState {
            service: name.to_string(),
            web: ProxyEndpointState {
                enabled: state
                    .and_then(|dict| cf_bool(dict, unsafe { kSCPropNetProxiesHTTPEnable }))
                    .unwrap_or(false),
                server: state
                    .and_then(|dict| cf_string(dict, unsafe { kSCPropNetProxiesHTTPProxy }))
                    .unwrap_or_default(),
                port: state
                    .and_then(|dict| cf_u16(dict, unsafe { kSCPropNetProxiesHTTPPort }))
                    .unwrap_or(0),
                authenticated: false,
            },
            secure_web: ProxyEndpointState {
                enabled: state
                    .and_then(|dict| cf_bool(dict, unsafe { kSCPropNetProxiesHTTPSEnable }))
                    .unwrap_or(false),
                server: state
                    .and_then(|dict| cf_string(dict, unsafe { kSCPropNetProxiesHTTPSProxy }))
                    .unwrap_or_default(),
                port: state
                    .and_then(|dict| cf_u16(dict, unsafe { kSCPropNetProxiesHTTPSPort }))
                    .unwrap_or(0),
                authenticated: false,
            },
            environment: ProxyEnvironmentState {
                socks_enabled: state
                    .and_then(|dict| cf_bool(dict, unsafe { kSCPropNetProxiesSOCKSEnable }))
                    .unwrap_or(false),
                pac_enabled: state
                    .and_then(|dict| {
                        cf_bool(dict, unsafe { kSCPropNetProxiesProxyAutoConfigEnable })
                    })
                    .unwrap_or(false),
                auto_discovery_enabled: state
                    .and_then(|dict| {
                        cf_bool(dict, unsafe { kSCPropNetProxiesProxyAutoDiscoveryEnable })
                    })
                    .unwrap_or(false),
                bypass_domains: state
                    .and_then(|dict| {
                        cf_string_array(dict, unsafe { kSCPropNetProxiesExceptionsList })
                    })
                    .unwrap_or_default(),
            },
        })
    }
}

impl SystemProxyBackend for SystemConfigurationBackend {
    fn kind(&self) -> SystemProxyBackendKind {
        SystemProxyBackendKind::SystemConfiguration
    }

    fn list_services(&self) -> anyhow::Result<Vec<String>> {
        Ok(Self::services()?
            .into_iter()
            .filter(|service| Self::service_enabled(service))
            .filter_map(|service| Self::service_name(&service))
            .collect())
    }

    fn query_service(&self, service: &str) -> anyhow::Result<NetworkServiceProxyState> {
        let service_ref = Self::find_service(service)?;
        Self::read_service_state(&service_ref, service)
    }

    fn apply_state(&self, _: &NetworkServiceProxyState) -> anyhow::Result<()> {
        anyhow::bail!(
            "Native SystemConfiguration write backend is not enabled; networksetup remains the production writer"
        )
    }
}

fn cf_value(
    dictionary: &CFDictionary<*const c_void, *const c_void>,
    key: core_foundation_sys::string::CFStringRef,
) -> Option<CFTypeRef> {
    let mut value: *const c_void = std::ptr::null();
    // SAFETY: The dictionary and key references are valid for this call; the returned value is
    // borrowed and wrapped only with get-rule helpers by typed readers below.
    let found = unsafe {
        CFDictionaryGetValueIfPresent(
            dictionary.as_concrete_TypeRef(),
            key.cast::<c_void>(),
            &mut value,
        )
    };
    (found != 0 && !value.is_null()).then_some(value as CFTypeRef)
}

fn cf_bool(
    dictionary: &CFDictionary<*const c_void, *const c_void>,
    key: core_foundation_sys::string::CFStringRef,
) -> Option<bool> {
    let value = cf_value(dictionary, key)?;
    // SAFETY: Type ID checks protect the typed wrappers.
    unsafe {
        if CFGetTypeID(value) == CFNumberGetTypeID() {
            return CFNumber::wrap_under_get_rule(value.cast())
                .to_i64()
                .map(|value| value != 0);
        }
    }
    None
}

fn cf_u16(
    dictionary: &CFDictionary<*const c_void, *const c_void>,
    key: core_foundation_sys::string::CFStringRef,
) -> Option<u16> {
    cf_bool_or_number(dictionary, key).and_then(|value| u16::try_from(value).ok())
}

fn cf_bool_or_number(
    dictionary: &CFDictionary<*const c_void, *const c_void>,
    key: core_foundation_sys::string::CFStringRef,
) -> Option<i64> {
    let value = cf_value(dictionary, key)?;
    // SAFETY: Type ID check protects the typed wrapper.
    unsafe {
        if CFGetTypeID(value) == CFNumberGetTypeID() {
            return CFNumber::wrap_under_get_rule(value.cast()).to_i64();
        }
    }
    None
}

fn cf_string(
    dictionary: &CFDictionary<*const c_void, *const c_void>,
    key: core_foundation_sys::string::CFStringRef,
) -> Option<String> {
    let value = cf_value(dictionary, key)?;
    // SAFETY: Type ID check protects the typed wrapper.
    unsafe {
        if CFGetTypeID(value) == CFStringGetTypeID() {
            return Some(CFString::wrap_under_get_rule(value.cast()).to_string());
        }
    }
    None
}

fn cf_string_array(
    dictionary: &CFDictionary<*const c_void, *const c_void>,
    key: core_foundation_sys::string::CFStringRef,
) -> Option<Vec<String>> {
    let value = cf_value(dictionary, key)?;
    // SAFETY: SystemConfiguration uses CFArray<CFString> for ExceptionsList. Each item is
    // type-checked before wrapping.
    unsafe {
        let count = CFArrayGetCount(value.cast());
        let mut items = Vec::new();
        for index in 0..count {
            let item = CFArrayGetValueAtIndex(value.cast(), index);
            if item.is_null() || CFGetTypeID(item as CFTypeRef) != CFStringGetTypeID() {
                continue;
            }
            items.push(CFString::wrap_under_get_rule(item.cast()).to_string());
        }
        Some(items)
    }
}
