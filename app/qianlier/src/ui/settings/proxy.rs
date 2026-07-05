use gpui::{App, Context, SharedString};
use gpui_component::setting::{
    NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage,
};
use settings::DaoSettings;
use tracing::debug;

use crate::ui::settings_window::SettingsWindow;

impl SettingsWindow {
    pub fn proxy_setting_page(&self, _resettable: bool, cx: &mut Context<Self>) -> SettingPage {
        let _view = cx.entity();

        SettingPage::new("Proxy")
            .resettable(self.resettable)
            .groups(vec![
                SettingGroup::new().title("HTTP Proxy").items(vec![
                    SettingItem::new(
                        "HTTP Port",
                        SettingField::number_input(
                            NumberFieldOptions {
                                min: 1.0,
                                max: 65535.0,
                                ..Default::default()
                            },
                            |cx: &App| DaoSettings::global(cx).http_port.unwrap_or(8080) as f64,
                            |val: f64, cx: &mut App| {
                                let port = val as u16;
                                debug!("Setting http_port to {}", port);
                                DaoSettings::global_mut(cx).http_port = Some(port);
                            },
                        )
                        .default_value(8080.0),
                    )
                    .description("The port number for the HTTP proxy listener (1-65535)."),
                    SettingItem::new(
                        "HTTPS Port",
                        SettingField::number_input(
                            NumberFieldOptions {
                                min: 1.0,
                                max: 65535.0,
                                ..Default::default()
                            },
                            |cx: &App| DaoSettings::global(cx).https_port.unwrap_or(8443) as f64,
                            |val: f64, cx: &mut App| {
                                let port = val as u16;
                                debug!("Setting https_port to {}", port);
                                DaoSettings::global_mut(cx).https_port = Some(port);
                            },
                        )
                        .default_value(8443.0),
                    )
                    .description("The port number for the HTTPS proxy listener (1-65535)."),
                    SettingItem::new(
                        "Keepalive",
                        SettingField::switch(
                            |cx: &App| DaoSettings::global(cx).keepalive,
                            |val: bool, cx: &mut App| {
                                debug!("Setting keepalive to {}", val);
                                DaoSettings::global_mut(cx).keepalive = val;
                            },
                        )
                        .default_value(true),
                    )
                    .description("Enable TCP keepalive for proxy connections."),
                    SettingItem::new(
                        "SNI Consistency",
                        SettingField::switch(
                            |cx: &App| DaoSettings::global(cx).sni_consistency,
                            |val: bool, cx: &mut App| {
                                debug!("Setting sni_consistency to {}", val);
                                DaoSettings::global_mut(cx).sni_consistency = val;
                            },
                        )
                        .default_value(true),
                    )
                    .description("Enforce SNI consistency check for TLS connections."),
                ]),
                SettingGroup::new().title("Connection Limits").items(vec![
                    SettingItem::new(
                        "Max Clients",
                        SettingField::number_input(
                            NumberFieldOptions {
                                min: 1.0,
                                max: 65535.0,
                                ..Default::default()
                            },
                            |cx: &App| DaoSettings::global(cx).max_clients as f64,
                            |val: f64, cx: &mut App| {
                                let max = val as usize;
                                debug!("Setting max_clients to {}", max);
                                DaoSettings::global_mut(cx).max_clients = max;
                            },
                        )
                        .default_value(512.0),
                    )
                    .description("Maximum number of concurrent client connections allowed."),
                    SettingItem::new(
                        "Max Concurrent Streams",
                        SettingField::number_input(
                            NumberFieldOptions {
                                min: 1.0,
                                max: 1024.0,
                                ..Default::default()
                            },
                            |cx: &App| DaoSettings::global(cx).max_concurrent_streams as f64,
                            |val: f64, cx: &mut App| {
                                let max = val as u32;
                                debug!("Setting max_concurrent_streams to {}", max);
                                DaoSettings::global_mut(cx).max_concurrent_streams = max;
                            },
                        )
                        .default_value(64.0),
                    )
                    .description("Maximum number of concurrent HTTP/2 streams per connection."),
                    SettingItem::new(
                        "Proxy Idle Timeout (s)",
                        SettingField::number_input(
                            NumberFieldOptions {
                                min: 1.0,
                                max: 3600.0,
                                ..Default::default()
                            },
                            |cx: &App| DaoSettings::global(cx).proxy_idle_timeout_secs as f64,
                            |val: f64, cx: &mut App| {
                                let secs = val as u64;
                                debug!("Setting proxy_idle_timeout_secs to {}", secs);
                                DaoSettings::global_mut(cx).proxy_idle_timeout_secs = secs;
                            },
                        )
                        .default_value(20.0),
                    )
                    .description("Idle timeout in seconds before closing a proxy connection."),
                    SettingItem::new(
                        "Upstream Idle Timeout (s)",
                        SettingField::number_input(
                            NumberFieldOptions {
                                min: 1.0,
                                max: 3600.0,
                                ..Default::default()
                            },
                            |cx: &App| DaoSettings::global(cx).upstream_idle_timeout_secs as f64,
                            |val: f64, cx: &mut App| {
                                let secs = val as u64;
                                debug!("Setting upstream_idle_timeout_secs to {}", secs);
                                DaoSettings::global_mut(cx).upstream_idle_timeout_secs = secs;
                            },
                        )
                        .default_value(20.0),
                    )
                    .description("Idle timeout in seconds before closing an upstream connection."),
                ]),
                SettingGroup::new()
                    .title("SSL Proxying (MITM)")
                    .items(vec![
                        SettingItem::new(
                            "Enable SSL Proxying",
                            SettingField::switch(
                                |cx: &App| DaoSettings::global(cx).ssl_proxying_enabled,
                                |val: bool, cx: &mut App| {
                                    debug!("Setting ssl_proxying_enabled to {}", val);
                                    DaoSettings::global_mut(cx).ssl_proxying_enabled = val;
                                },
                            )
                            .default_value(false),
                        )
                        .description("Enable SSL/TLS MITM proxying to decrypt and inspect HTTPS traffic. Requires Root CA to be trusted."),
                        SettingItem::new(
                            "MITM Hosts",
                            SettingField::input(
                                |cx: &App| {
                                    SharedString::from(DaoSettings::global(cx).ssl_proxying_hosts.join(", "))
                                },
                                |val: SharedString, cx: &mut App| {
                                    let hosts: Vec<String> = val
                                        .split(',')
                                        .map(|s| s.trim().to_string())
                                        .filter(|s| !s.is_empty())
                                        .collect();
                                    debug!("Setting ssl_proxying_hosts to {:?}", hosts);
                                    DaoSettings::global_mut(cx).ssl_proxying_hosts = hosts;
                                },
                            ),
                        )
                        .description("Comma-separated list of hosts to intercept with MITM. Leave empty to intercept all HTTPS traffic."),
                    ]),
                SettingGroup::new()
                    .title("Bandwidth Throttling")
                    .items(vec![
                        SettingItem::new(
                            "Enable Throttling",
                            SettingField::switch(
                                |cx: &App| DaoSettings::global(cx).throttle_enabled,
                                |val: bool, cx: &mut App| {
                                    DaoSettings::global_mut(cx).throttle_enabled = val;
                                },
                            )
                            .default_value(false),
                        )
                        .description("Limit bandwidth to simulate slower network conditions for testing."),
                        SettingItem::new(
                            "Profile",
                            SettingField::dropdown(
                                vec![
                                    ("No Limit".into(), "No Limit".into()),
                                    ("56K Modem".into(), "56K Modem".into()),
                                    ("ISDN".into(), "ISDN".into()),
                                    ("3G".into(), "3G".into()),
                                    ("4G/LTE".into(), "4G/LTE".into()),
                                    ("WiFi".into(), "WiFi".into()),
                                ],
                                |cx: &App| SharedString::from(DaoSettings::global(cx).throttle_profile.clone()),
                                |val: SharedString, cx: &mut App| {
                                    DaoSettings::global_mut(cx).throttle_profile = val.to_string();
                                },
                            ),
                        )
                        .description("Select a preset bandwidth profile."),
                    ]),
                SettingGroup::new().title("Body Capture").items(vec![
                    SettingItem::new(
                        "Capture Body",
                        SettingField::switch(
                            |cx: &App| DaoSettings::global(cx).capture_body,
                            |val: bool, cx: &mut App| {
                                debug!("Setting capture_body to {}", val);
                                DaoSettings::global_mut(cx).capture_body = val;
                            },
                        )
                        .default_value(true),
                    )
                    .description("Enable capturing HTTP request and response bodies."),
                    SettingItem::new(
                        "Max Body Capture Size (bytes)",
                        SettingField::number_input(
                            NumberFieldOptions {
                                min: 0.0,
                                max: 104857600.0, // 100MB
                                ..Default::default()
                            },
                            |cx: &App| DaoSettings::global(cx).max_body_capture_size as f64,
                            |val: f64, cx: &mut App| {
                                let size = val as usize;
                                debug!("Setting max_body_capture_size to {}", size);
                                DaoSettings::global_mut(cx).max_body_capture_size = size;
                            },
                        )
                        .default_value((10 * 1024 * 1024) as f64),
                    )
                    .description(
                        "Maximum size in bytes for captured body content (default: 10MB).",
                    ),
                ]),
                SettingGroup::new().title("Storage").items(vec![
                    SettingItem::new(
                        "Enable Storage",
                        SettingField::switch(
                            |cx: &App| DaoSettings::global(cx).storage_enabled,
                            |val: bool, cx: &mut App| {
                                debug!("Setting storage_enabled to {}", val);
                                DaoSettings::global_mut(cx).storage_enabled = val;
                            },
                        )
                        .default_value(true),
                    )
                    .description("Enable persistent storage for captured traffic records."),
                    SettingItem::new(
                        "Retention Days",
                        SettingField::number_input(
                            NumberFieldOptions {
                                min: 1.0,
                                max: 365.0,
                                ..Default::default()
                            },
                            |cx: &App| DaoSettings::global(cx).storage_retention_days as f64,
                            |val: f64, cx: &mut App| {
                                let days = val as u32;
                                debug!("Setting storage_retention_days to {}", days);
                                DaoSettings::global_mut(cx).storage_retention_days = days;
                            },
                        )
                        .default_value(7.0),
                    )
                    .description("Number of days to retain stored traffic records."),
                    SettingItem::new(
                        "Max Records",
                        SettingField::number_input(
                            NumberFieldOptions {
                                min: 100.0,
                                max: 10_000_000.0,
                                ..Default::default()
                            },
                            |cx: &App| DaoSettings::global(cx).storage_max_records as f64,
                            |val: f64, cx: &mut App| {
                                let max = val as usize;
                                debug!("Setting storage_max_records to {}", max);
                                DaoSettings::global_mut(cx).storage_max_records = max;
                            },
                        )
                        .default_value(100_000.0),
                    )
                    .description("Maximum number of traffic records to store."),
                ]),
                SettingGroup::new()
                    .title("Reverse Proxy")
                    .items(vec![
                        SettingItem::new(
                            "Enable Reverse Proxy",
                            SettingField::switch(
                                |cx: &App| DaoSettings::global(cx).reverse_proxy_enabled,
                                |val: bool, cx: &mut App| {
                                    debug!("Setting reverse_proxy_enabled to {}", val);
                                    DaoSettings::global_mut(cx).reverse_proxy_enabled = val;
                                },
                            )
                            .default_value(false),
                        )
                        .description("Enable reverse proxy mode to forward requests to upstream servers."),
                        SettingItem::new(
                            "Upstream Servers",
                            SettingField::input(
                                |cx: &App| {
                                    SharedString::from(DaoSettings::global(cx).upstream_servers.join(", "))
                                },
                                |val: SharedString, cx: &mut App| {
                                    let servers: Vec<String> = val
                                        .split(',')
                                        .map(|s| s.trim().to_string())
                                        .filter(|s| !s.is_empty())
                                        .collect();
                                    debug!("Setting upstream_servers to {:?}", servers);
                                    DaoSettings::global_mut(cx).upstream_servers = servers;
                                },
                            ),
                        )
                        .description(
                            "Comma-separated list of upstream servers in 'host:port' format.",
                        ),
                        SettingItem::new(
                            "Load Balance Strategy",
                            SettingField::dropdown(
                                vec![
                                    ("Round Robin".into(), "round_robin".into()),
                                    ("Random".into(), "random".into()),
                                    ("Sticky Cookie".into(), "sticky_cookie".into()),
                                ],
                                |cx: &App| SharedString::from(DaoSettings::global(cx).load_balance_strategy.clone()),
                                |val: SharedString, cx: &mut App| {
                                    debug!("Setting load_balance_strategy to {}", val);
                                    DaoSettings::global_mut(cx).load_balance_strategy = val.to_string();
                                },
                            ),
                        )
                        .description("Load balancing strategy for distributing requests."),
                        SettingItem::new(
                            "Sticky Cookie Name",
                            SettingField::input(
                                |cx: &App| SharedString::from(DaoSettings::global(cx).sticky_cookie_name.clone()),
                                |val: SharedString, cx: &mut App| {
                                    debug!("Setting sticky_cookie_name to {}", val);
                                    DaoSettings::global_mut(cx).sticky_cookie_name = val.to_string();
                                },
                            ),
                        )
                        .description("Cookie name for sticky session affinity."),
                        SettingItem::new(
                            "Health Check Interval (s)",
                            SettingField::number_input(
                                NumberFieldOptions {
                                    min: 0.0,
                                    max: 3600.0,
                                    ..Default::default()
                                },
                                |cx: &App| {
                                    DaoSettings::global(cx).health_check_interval_secs as f64
                                },
                                |val: f64, cx: &mut App| {
                                    let secs = val as u64;
                                    debug!("Setting health_check_interval_secs to {}", secs);
                                    DaoSettings::global_mut(cx).health_check_interval_secs = secs;
                                },
                            )
                            .default_value(30.0),
                        )
                        .description(
                            "Health check interval in seconds (0 = disabled).",
                        ),
                        SettingItem::new(
                            "Health Check Path",
                            SettingField::input(
                                |cx: &App| SharedString::from(DaoSettings::global(cx).health_check_path.clone()),
                                |val: SharedString, cx: &mut App| {
                                    debug!("Setting health_check_path to {}", val);
                                    DaoSettings::global_mut(cx).health_check_path = val.to_string();
                                },
                            ),
                        )
                        .description("Path for upstream health check requests."),
                    ]),
                SettingGroup::new()
                    .title("Routing Rules")
                    .items(vec![SettingItem::new(
                        "Routing Rules",
                        SettingField::input(
                            |cx: &App| SharedString::from(DaoSettings::global(cx).routing_rules.join("\n")),
                            |val: SharedString, cx: &mut App| {
                                let rules: Vec<String> = val
                                    .split('\n')
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect();
                                debug!("Setting routing_rules to {:?}", rules);
                                DaoSettings::global_mut(cx).routing_rules = rules;
                            },
                        ),
                    )
                    .description("Path-based routing rules in format 'path_prefix -> upstream_index'.")]),
                SettingGroup::new()
                    .title("Static File Server")
                    .items(vec![
                        SettingItem::new(
                            "Enable Static File Server",
                            SettingField::switch(
                                |cx: &App| DaoSettings::global(cx).static_file_server_enabled,
                                |val: bool, cx: &mut App| {
                                    debug!("Setting static_file_server_enabled to {}", val);
                                    DaoSettings::global_mut(cx).static_file_server_enabled = val;
                                },
                            )
                            .default_value(false),
                        )
                        .description("Enable serving static files from a directory."),
                        SettingItem::new(
                            "Static File Root",
                            SettingField::input(
                                |cx: &App| SharedString::from(DaoSettings::global(cx).static_file_root.clone()),
                                |val: SharedString, cx: &mut App| {
                                    debug!("Setting static_file_root to {}", val);
                                    DaoSettings::global_mut(cx).static_file_root = val.to_string();
                                },
                            ),
                        )
                        .description("Root directory for static file serving."),
                    ]),
                SettingGroup::new()
                    .title("Default Internet Proxy")
                    .items(vec![SettingItem::new(
                        "Enable Default Internet Proxy",
                        SettingField::switch(
                            |cx: &App| DaoSettings::global(cx).default_internet_proxy_enabled,
                            |val: bool, cx: &mut App| {
                                debug!("Setting default_internet_proxy_enabled to {}", val);
                                DaoSettings::global_mut(cx).default_internet_proxy_enabled = val;
                            },
                        )
                        .default_value(false),
                    )
                    .description(
                        "When no upstream servers are configured, proxy requests directly to the internet.",
                    )]),
            ])
    }
}
