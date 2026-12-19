# Desktop migration map

| Existing responsibility | Native owner |
| --- | --- |
| Svelte shell, Zustand, app.css, i18n | desktop Workspace, GPUI Kit Root, theme tokens, bilingual labels |
| Tauri commands, managed state and event emission | core commands taking borrowed state, Tokio Service broadcasts |
| Proxy sessions and Capture packets | virtual rows, selection by ID, resizable detail, on-demand TrafficStore reads |
| Body Worker, JSON search, formatters | Rust background tasks with bounded pages |
| HAR, replay, annotations, SSL and breakpoint decisions | typed core calls from desktop actions |
| Devices, pairing, CA guidance and VPN | tunnel and CA commands, QR rendering, readonly VPN diagnostics |
| Rules, settings and scripts | capability-filtered editors and readonly preview |
| Tray, menus, dialogs and window state | native desktop adapters |
| Mobile shell | outside this desktop branch |
