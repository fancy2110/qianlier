use gpui::{App, Context};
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
            ])
    }
}
