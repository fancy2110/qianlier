const COMMANDS: &[&str] = &[
    "start",
    "stop",
    "status",
    "network_status",
    "pair",
    "connect_to_tunnel",
    "disconnect",
    "list_devices",
    "list_sessions",
];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}
