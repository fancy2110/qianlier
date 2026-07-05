use gpui::*;
use gpui_component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};

use crate::ui::settings_window::SettingsWindow;

fn info_field(text: SharedString) -> SettingField<SharedString> {
    SettingField::<SharedString>::render(move |_opts, _window, _cx| {
        div()
            .p_2()
            .text_xs()
            .font_family("monospace")
            .child(text.clone())
    })
}

impl SettingsWindow {
    pub fn help_setting_page(
        &self,
        _resettable: bool,
        _cx: &mut Context<SettingsWindow>,
    ) -> SettingPage {
        let cert_path = std::env::var("HOME")
            .map(|h| format!("{}/.qianlier/ca/root-ca.pem", h))
            .unwrap_or_else(|_| "~/.qianlier/ca/root-ca.pem".to_string());

        SettingPage::new("Help")
            .default_open(true)
            .groups(vec![
                SettingGroup::new()
                    .title("Certificate Location")
                    .item(SettingItem::new("CA Path", info_field(SharedString::from(cert_path.clone())))
                        .description("Generated automatically on first proxy start."))
                    .item(SettingItem::new("Downloads Copy", info_field(SharedString::from(
                        format!("~/Downloads/qianlier-root-ca.pem\n(Auto-copied on proxy start for easy sharing)")
                    )))
                        .description("AirDrop or share this file to your phone. QR code below.")),
                SettingGroup::new()
                    .title("macOS — Terminal")
                    .item(SettingItem::new("Command",
                        info_field(SharedString::from(
                            "sudo security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain ~/.qianlier/ca/root-ca.pem"
                        )))
                        .description("Run in Terminal. Admin password required."))
                    .item(SettingItem::new("Keychain (GUI)",
                        info_field(SharedString::from(
                            "1. Open Keychain Access\n2. Drag root-ca.pem into System keychain\n3. Double-click Qianlier Proxy Root CA\n4. Expand Trust, set to Always Trust"
                        )))
                        .description("Manual GUI method.")),
                SettingGroup::new()
                    .title("iOS")
                    .item(SettingItem::new("Steps",
                        info_field(SharedString::from(
                            "1. Transfer cert via AirDrop or Safari\n2. Settings > General > VPN & Device Mgmt > Install\n3. Settings > About > Certificate Trust Settings > Enable"
                        )))
                        .description("Set Wi-Fi proxy to Mac IP:8080.")),
                SettingGroup::new()
                    .title("Android")
                    .item(SettingItem::new("Steps",
                        info_field(SharedString::from(
                            "1. Download cert to device\n2. Settings > Security > Install cert > CA cert\n3. Set Wi-Fi proxy to Mac IP:8080"
                        )))
                        .description("Screen lock required.")),
                SettingGroup::new()
                    .title("Windows")
                    .item(SettingItem::new("Steps",
                        info_field(SharedString::from(
                            "1. Download root-ca.pem\n2. Double-click > Install Certificate > Local Machine\n3. Place in Trusted Root Certification Authorities"
                        )))
                        .description("Admin required.")),
                SettingGroup::new()
                    .title("Proxy Setup")
                    .item(SettingItem::new("Config",
                        info_field(SharedString::from(
                            "HTTP Proxy: your-mac-ip : 8080\nFind IP: System Settings > Network > Wi-Fi > Details"
                        )))
                        .description("Point each device to Qianlier.")),
            ])
    }
}
