//! The window owns form fields and a single scoped pairing, never a copy of the registry.
use super::*;
use commands::tunnel::{
    self, Certificate, ConfirmPairingInput, StartTunnelGatewayInput, TunnelGatewayStatusDto,
};
use std::{net::Ipv4Addr, time::Instant};

mod qr;
#[cfg(test)]
pub(super) mod tests;
mod view;

struct Bind {
    host: Entity<InputState>,
    port: Entity<InputState>,
    pair_start: FocusHandle,
    stop: FocusHandle,
}
struct Pairing {
    lease: Lease,
    id: Entity<InputState>,
    name: Entity<InputState>,
    code: Entity<InputState>,
    image: Option<Arc<RenderImage>>,
    // Switching the displayed QR must never replace the lease or the draft.
    validation: Option<String>,
    show_certificate: bool,
    switch_focus: FocusHandle,
}

/// Even if a start result arrives after navigation, its code is retired.
/// The exact deadline protects a reused six-digit code.
struct Lease {
    backend: Arc<Backend>,
    code: String,
    deadline: Instant,
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.backend
            .gateway
            .session_manager()
            .cancel_pairing(&self.code, self.deadline);
    }
}
impl Lease {
    fn active(&self) -> bool {
        self.deadline > Instant::now()
            && self
                .backend
                .gateway
                .session_manager()
                .active_pairings()
                .iter()
                .any(|p| p.code == self.code && p.expires_at == self.deadline)
    }
}

struct Snapshot {
    status: TunnelGatewayStatusDto,
    lan: Vec<Ipv4Addr>,
    proxy: Option<tunnel::RegularProxyEndpoint>,
    certificate: Certificate,
}

impl Snapshot {
    async fn load(b: Arc<Backend>) -> Self {
        #[cfg(not(test))]
        let lan = tunnel::detect_lan_ipv4s().await;
        #[cfg(test)]
        let lan: Vec<Ipv4Addr> = Vec::new();
        let proxy = tunnel::regular_proxy_endpoint(&b.state).await;
        let certificate = tunnel::device_certificate(&b.state, lan.first().copied()).await;
        let mut status = tunnel::bound_gateway_status(&b.gateway, &b.gateway.session_manager());
        status.devices.sort_by(|a, b| a.device_id.cmp(&b.device_id));
        Self {
            status,
            lan,
            proxy,
            certificate,
        }
    }
    fn listening(&self) -> bool {
        matches!(
            self.status.state.as_str(),
            "listening" | "pairing" | "connected"
        )
    }
    fn endpoint(&self) -> Option<(Ipv4Addr, u16)> {
        let host = self.status.host.parse::<Ipv4Addr>().ok()?;
        let ip = if host.is_unspecified() {
            self.lan.first().copied()?
        } else {
            host
        };
        (self.listening()
            && !ip.is_loopback()
            && !ip.is_unspecified()
            && !ip.is_link_local()
            && !ip.is_multicast()
            && !ip.is_broadcast()
            && self.status.port != 0)
            .then_some((ip, self.status.port))
    }
}

#[derive(Default)]
pub(crate) struct State {
    navigation: Option<Subscription>,
    timer: Option<Task<()>>,
    snapshot: Option<Snapshot>,
    bind: Option<Bind>,
    pair: Option<Pairing>,
    cert_image: Option<Arc<RenderImage>>,
    error: Option<String>,
    busy: Option<Operation>,
    cert_copied: bool,
    cert_copy_reset: Option<Task<()>>,
    proxy_copied: Option<String>,
    proxy_copy_reset: Option<Task<()>>,
    expired: bool,
    refresh_failed: bool,
    save_failed: bool,
    authorized: Option<(String, FocusHandle)>,
    scroll: ScrollHandle,
    vpn_focus: Option<FocusHandle>,
    visit: u64,
    request: u64,
    read: Option<tokio::task::AbortHandle>,
    pending_reveal: std::rc::Rc<std::cell::RefCell<Option<String>>>,
    focused_row: std::rc::Rc<std::cell::RefCell<Option<String>>>,
    user_scrolled_focus: std::rc::Rc<std::cell::RefCell<Option<String>>>,
    last_reveal_attempt: std::rc::Rc<std::cell::RefCell<Option<view::RevealAttempt>>>,
}

impl Panel for State {
    fn enter(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        if s.pages.devices.vpn_focus.is_none() {
            s.pages.devices.vpn_focus = Some(cx.focus_handle().tab_stop(true));
        }
        if s.pages.devices.navigation.is_none() {
            s.pages.devices.navigation = Some(cx.subscribe_in(
                &cx.entity(),
                w,
                |s, _, event: &WorkspaceEvent, w, cx| match event {
                    WorkspaceEvent::Navigated(route)
                        if *route != Route::Devices && s.pages.devices.timer.is_some() =>
                    {
                        s.pages.devices.leave(w, cx)
                    }
                    WorkspaceEvent::ServiceChanged(_) if s.route == Route::Devices => {
                        let state = &mut s.pages.devices;
                        state.clear_certificate(w, cx);
                        Self::refresh(s, w, cx);
                        cx.notify();
                    }
                    _ => {}
                },
            ));
        }
        if s.pages.devices.timer.is_none() {
            s.pages.devices.timer = Some(cx.spawn_in(w, async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if !matches!(
                        this.update_in(cx, |s, w, cx| {
                            if s.route != Route::Devices {
                                return false;
                            }
                            let state = &mut s.pages.devices;
                            if state.pair.is_some() {
                                state.check_pair(w, cx);
                                cx.notify();
                            }
                            if state.read.is_none() && state.busy.is_none() {
                                Self::refresh(s, w, cx);
                            }
                            true
                        }),
                        Ok(true)
                    ) {
                        break;
                    }
                }
            }));
        }
        Self::refresh(s, w, cx);
    }

    fn render(&self, s: &Workspace, w: &mut Window, cx: &mut Cx) -> AnyElement {
        self.page(s, w, cx)
    }
}

impl State {
    pub(super) fn return_from_vpn(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        s.navigate(Route::Devices, w, cx);
        if let Some(focus) = &s.pages.devices.vpn_focus {
            w.focus(focus, cx);
        }
    }

    fn check_pair(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(pair) = &self.pair
            && !pair.lease.active()
        {
            self.expired = pair.lease.deadline <= Instant::now();
            let focus = self.expired && !w.has_active_dialog(cx);
            self.cancel_pair(w, cx);
            if focus {
                self.focus_start(w, cx);
            }
        }
    }

    fn focus_start(&self, w: &mut Window, cx: &mut Cx) {
        self.scroll.set_offset(point(px(0.), px(0.)));
        if let Some(bind) = &self.bind {
            w.focus(&bind.pair_start, cx);
        }
    }

    fn dismiss(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        let state = &mut s.pages.devices;
        if state.busy.is_some() {
            return;
        }
        state.cancel_pair(w, cx);
        state.expired = false;
        state.error = None;
        state.focus_start(w, cx);
        Self::refresh(s, w, cx);
    }

    // This only switches the view. The same lease, inputs and timer remain mounted in State.
    fn toggle_certificate(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(pair) = &mut self.pair else {
            return;
        };
        if !pair.lease.active() {
            self.check_pair(w, cx);
            return;
        }
        pair.show_certificate = !pair.show_certificate;
        self.scroll.set_offset(point(px(0.), px(0.)));
        if pair.show_certificate {
            w.focus(&pair.switch_focus, cx);
        } else {
            w.focus(&pair.id.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn copy_certificate(s: &mut Workspace, w: &Window, cx: &mut Cx) {
        const COPIED_FEEDBACK: Duration = Duration::from_millis(1600);
        let Some(url) =
            s.pages
                .devices
                .snapshot
                .as_ref()
                .and_then(|snapshot| match &snapshot.certificate {
                    Certificate::Ready { url: Some(url), .. } => Some(url.clone()),
                    _ => None,
                })
        else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(url));
        let state = &mut s.pages.devices;
        state.cert_copied = true;
        state.cert_copy_reset = Some(cx.spawn_in(w, async move |this, cx| {
            cx.background_executor().timer(COPIED_FEEDBACK).await;
            if let Err(error) = this.update_in(cx, |s, _w, cx| {
                let state = &mut s.pages.devices;
                if s.route == Route::Devices && state.cert_copied {
                    state.cert_copied = false;
                    cx.notify();
                }
            }) {
                eprintln!("Devices window closed: {error}");
            }
        }));
        cx.notify();
    }

    fn copy_proxy_address(s: &mut Workspace, w: &Window, cx: &mut Cx, address: String) {
        const COPIED_FEEDBACK: Duration = Duration::from_millis(1600);
        let offered = s.pages.devices.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot.proxy.as_ref().is_some_and(|proxy| {
                snapshot
                    .lan
                    .iter()
                    .any(|ip| format!("{ip}:{}", proxy.http_port) == address)
            })
        });
        if !offered {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
        let state = &mut s.pages.devices;
        state.proxy_copied = Some(address.clone());
        state.proxy_copy_reset = Some(cx.spawn_in(w, async move |this, cx| {
            cx.background_executor().timer(COPIED_FEEDBACK).await;
            if let Err(error) = this.update_in(cx, |s, _w, cx| {
                let state = &mut s.pages.devices;
                if s.route == Route::Devices
                    && state.proxy_copied.as_deref() == Some(address.as_str())
                {
                    state.proxy_copied = None;
                    cx.notify();
                }
            }) {
                eprintln!("Devices window closed: {error}");
            }
        }));
        cx.notify();
    }

    fn invalidate(&mut self) {
        self.request = self.request.wrapping_add(1);
        if let Some(job) = self.read.take() {
            job.abort();
        }
    }

    fn clear_certificate(&mut self, w: &mut Window, cx: &mut Cx) {
        self.cert_copied = false;
        self.cert_copy_reset = None;
        if let Some(image) = self.cert_image.take() {
            cx.drop_image(image, Some(w));
        }
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.certificate = Certificate::Unavailable;
        }
    }

    fn cancel_pair(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(image) = self.pair.take().and_then(|p| p.image) {
            cx.drop_image(image, Some(w));
        }
        cx.notify();
    }

    fn leave(&mut self, w: &mut Window, cx: &mut Cx) {
        self.visit = self.visit.wrapping_add(1);
        self.invalidate();
        self.timer = None;
        self.expired = false;
        self.authorized = None;
        self.refresh_failed = false;
        self.save_failed = false;
        self.scroll = ScrollHandle::new();
        self.cancel_pair(w, cx);
        self.clear_certificate(w, cx);
        self.proxy_copied = None;
        self.proxy_copy_reset = None;
        self.snapshot = None;
        self.bind = None;
        self.error = None;
    }

    fn refresh(s: &mut Workspace, w: &Window, cx: &mut Cx) {
        let state = &mut s.pages.devices;
        state.invalidate();
        let request = state.request;
        let job = s.runtime.spawn(Snapshot::load(s.backend.clone()));
        state.read = Some(job.abort_handle());
        cx.spawn_in(w, async move |this, cx| {
            let result = job.await;
            if let Err(error) = this.update_in(cx, |s, w, cx| {
                Self::receive(s, request, result, w, cx);
            }) {
                eprintln!("Devices window closed: {error}");
            }
        })
        .detach();
    }

    fn receive(
        s: &mut Workspace,
        request: u64,
        result: Result<Snapshot, tokio::task::JoinError>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if s.route != Route::Devices || s.pages.devices.request != request {
            return;
        }
        let locale = s.locale();
        let state = &mut s.pages.devices;
        state.read = None;
        match result {
            Ok(snapshot) => {
                state.refresh_failed = false;
                let unsaved = snapshot.status.unsaved_devices;
                if let Some(Certificate::Ready { pem: previous, .. }) =
                    state.snapshot.as_ref().map(|old| &old.certificate)
                    && !matches!(&snapshot.certificate, Certificate::Ready{pem,..} if previous==pem)
                {
                    s.alert(
                        locale.text(
                            "Public certificate changed. Check it before sharing.",
                            "公开证书已更改，请核对后再分享。",
                        ),
                        w,
                        cx,
                    );
                }
                s.pages.devices.apply(snapshot, w, cx);
                s.resolve(Fault::Devices, w, cx);
                if unsaved {
                    s.observe_fault(Self::unsaved_access(), w, cx);
                } else {
                    s.resolve(Fault::DeviceSave, w, cx);
                }
            }
            Err(_) => {
                state.clear_certificate(w, cx);
                // Last known rows are useful for diagnosis, never for destructive actions.
                state.refresh_failed = true;
                s.observe_fault(
                    Issue::localized(Fault::Devices, "Couldn’t refresh devices", "刷新设备失败"),
                    w,
                    cx,
                );
            }
        }
        cx.notify();
    }

    fn apply(&mut self, snapshot: Snapshot, w: &mut Window, cx: &mut Cx) {
        let device_ids: std::collections::HashSet<_> = snapshot
            .status
            .devices
            .iter()
            .map(|device| device.device_id.as_str())
            .collect();
        if let Some(device_id) = self
            .pending_reveal
            .borrow()
            .clone()
            .filter(|device_id| !device_ids.contains(device_id.as_str()))
        {
            view::cancel_reveal(&mut self.pending_reveal.borrow_mut(), Some(&device_id));
            self.last_reveal_attempt.borrow_mut().take();
        }
        if self
            .focused_row
            .borrow()
            .as_ref()
            .is_some_and(|device_id| !device_ids.contains(device_id.as_str()))
        {
            self.focused_row.borrow_mut().take();
            self.user_scrolled_focus.borrow_mut().take();
            self.last_reveal_attempt.borrow_mut().take();
        }
        if self.bind.is_none() {
            let host = if snapshot.status.host == "0.0.0.0" {
                "127.0.0.1".to_string()
            } else {
                snapshot.status.host.clone()
            };
            self.bind = Some(Bind {
                stop: cx.focus_handle().tab_stop(true),
                pair_start: cx.focus_handle().tab_stop(true),
                host: cx.new(|cx| InputState::new(w, cx).default_value(host)),
                port: cx.new(|cx| {
                    InputState::new(w, cx).default_value(snapshot.status.port.to_string())
                }),
            });
        }
        let previous = self.snapshot.as_ref();
        let cert_changed = previous.is_none_or(|old| old.certificate != snapshot.certificate);
        let endpoint_changed = previous.and_then(Snapshot::endpoint) != snapshot.endpoint();
        if cert_changed {
            self.clear_certificate(w, cx);
            if let Certificate::Ready { url: Some(url), .. } = &snapshot.certificate {
                self.cert_image = qr::encode(url);
            }
        }
        self.check_pair(w, cx);
        if !snapshot.listening() {
            self.expired = false;
            if self.pair.is_some() {
                self.cancel_pair(w, cx);
            }
        } else if endpoint_changed && let Some(pair) = &mut self.pair {
            if let Some(image) = pair.image.take() {
                cx.drop_image(image, Some(w));
            }
            pair.image = qr::pair(snapshot.endpoint(), &pair.lease.code);
        }
        if self
            .authorized
            .as_ref()
            .is_some_and(|(id, _)| !snapshot.status.devices.iter().any(|d| &d.device_id == id))
        {
            self.authorized = None;
        }
        let proxy_addresses: Vec<String> = snapshot
            .proxy
            .as_ref()
            .map(|proxy| {
                snapshot
                    .lan
                    .iter()
                    .map(|ip| format!("{ip}:{}", proxy.http_port))
                    .collect()
            })
            .unwrap_or_default();
        if self
            .proxy_copied
            .as_ref()
            .is_some_and(|copied| !proxy_addresses.contains(copied))
        {
            self.proxy_copied = None;
            self.proxy_copy_reset = None;
        }
        self.snapshot = Some(snapshot);
    }

    fn unsaved_access() -> Issue {
        Issue::localized(
            Fault::DeviceSave,
            "Revoked access was not saved",
            "撤销授权未能保存",
        )
        .guidance(
            "Restarting may restore access. Retry saving in Devices before quitting.",
            "重启可能恢复旧授权。请在退出前前往设备页重试保存。",
        )
    }

    fn perform(s: &mut Workspace, w: &Window, cx: &mut Cx, action: Action) {
        if s.route != Route::Devices
            || s.pages.devices.busy.is_some()
            || s.pages.devices.refresh_failed
        {
            return;
        }
        let state = &mut s.pages.devices;
        let visit = state.visit;
        let operation = match &action {
            Action::Pair => {
                if state.pair.is_some() || !state.snapshot.as_ref().is_some_and(Snapshot::listening)
                {
                    return;
                }
                state.expired = false;
                state.authorized = None;
                Operation::Pair
            }
            Action::Confirm(_) => Operation::Confirm,
            Action::Stop => Operation::Stop,
            Action::Start(_) => Operation::Start,
            Action::Revoke(..) => Operation::Revoke,
            Action::RetrySave => Operation::RetrySave,
        };
        let confirmed = if let Action::Confirm(input) = &action {
            Some(input.device_id.clone())
        } else {
            None
        };
        state.invalidate();
        state.busy = Some(operation);
        state.save_failed = false;
        state.error = None;
        let b = s.backend.clone();
        let locale = s.locale();
        cx.notify();
        s.run(
            w,
            cx,
            async move { Ok(action.execute(b, locale).await) },
            move |s, result, w, cx| {
                // Registry writes outlive the originating page. Report their
                // result before discarding a stale visit's UI updates.
                s.pages.devices.busy = None;
                if matches!(operation, Operation::Revoke | Operation::RetrySave) {
                    if s.backend.gateway.session_manager().has_unsaved_devices() {
                        s.publish(Self::unsaved_access(), w, cx);
                    } else if result.is_ok() {
                        s.resolve(Fault::DeviceSave, w, cx);
                    }
                }
                if s.route != Route::Devices || s.pages.devices.visit != visit {
                    if s.route == Route::Devices {
                        Self::refresh(s, w, cx);
                    }
                    return;
                }
                if operation == Operation::Start {
                    if let Err(error) = &result {
                        s.publish(
                            Issue::localized(
                                Fault::Gateway,
                                "Gateway start failed",
                                "网关启动失败",
                            )
                            .detail(safe_reason(error))
                            .guidance(
                                "Check the bind address and port in Devices, then retry.",
                                "请在设备页检查绑定地址和端口占用后重试。",
                            ),
                            w,
                            cx,
                        );
                    } else {
                        s.resolve(Fault::Gateway, w, cx);
                    }
                }
                let state = &mut s.pages.devices;
                match result {
                    Ok(Some(lease)) if lease.active() => {
                        state.scroll.set_offset(point(px(0.), px(0.)));
                        let endpoint = state.snapshot.as_ref().and_then(Snapshot::endpoint);
                        let id = cx.new(|cx| InputState::new(w, cx));
                        w.focus(&id.focus_handle(cx), cx);
                        state.pair = Some(Pairing {
                            image: qr::pair(endpoint, &lease.code),
                            lease,
                            id,
                            name: cx.new(|cx| InputState::new(w, cx)),
                            code: cx.new(|cx| {
                                InputState::new(w, cx).masked(true).validate(|text, _| {
                                    text.len() <= 6 && text.bytes().all(|v| v.is_ascii_digit())
                                })
                            }),
                            validation: None,
                            show_certificate: false,
                            switch_focus: cx.focus_handle().tab_stop(true),
                        });
                    }
                    Ok(Some(_)) => state.expired = true,
                    Ok(None) => {
                        if let Some(id) = confirmed {
                            state.cancel_pair(w, cx);
                            state.expired = false;
                            let focus = cx.focus_handle();
                            w.focus(&focus, cx);
                            state.authorized = Some((id, focus));
                        }
                    }
                    Err(message) => {
                        state.save_failed =
                            matches!(operation, Operation::Revoke | Operation::RetrySave)
                                && s.backend.gateway.session_manager().has_unsaved_devices();
                        if confirmed.is_some()
                            && let Some(pair) = &mut state.pair
                        {
                            w.focus(&pair.id.focus_handle(cx), cx);
                            pair.validation = Some(message);
                        } else {
                            if state.save_failed {
                                state.error = Some(message);
                            } else if operation != Operation::Start {
                                // The gateway may return a dynamic OS error on stop.
                                let message = if operation == Operation::Stop {
                                    locale
                                        .text("Couldn’t stop the gateway", "无法停止网关")
                                        .to_owned()
                                } else {
                                    message
                                };
                                s.publish(Issue::new(Fault::Event, message), w, cx);
                            }
                        }
                    }
                }
                s.pages.devices.check_pair(w, cx);
                Self::refresh(s, w, cx);
            },
        );
    }

    fn start(s: &mut Workspace, w: &Window, cx: &mut Cx) {
        let Some(fields) = &s.pages.devices.bind else {
            return;
        };
        let host = fields.host.read(cx).value();
        let port = fields.port.read(cx).value();
        let input = host
            .trim()
            .parse::<Ipv4Addr>()
            .ok()
            .filter(|ip| !ip.is_multicast() && !ip.is_broadcast())
            .zip(port.trim().parse::<u16>().ok().filter(|port| *port != 0));
        if let Some((host, port)) = input {
            Self::perform(
                s,
                w,
                cx,
                Action::Start(StartTunnelGatewayInput {
                    host: host.to_string(),
                    port,
                }),
            );
        } else {
            s.pages.devices.error = Some(
                s.t(
                    "Enter an IPv4 address and a port from 1 to 65535.",
                    "请输入 IPv4 地址和 1 至 65535 的端口。",
                )
                .into(),
            );
            cx.notify();
        }
    }

    fn confirm(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        let locale = s.locale();
        let Some(pair) = &mut s.pages.devices.pair else {
            return;
        };
        if pair.show_certificate || s.pages.devices.busy.is_some() || s.pages.devices.refresh_failed
        {
            return;
        }
        let input = ConfirmPairingInput {
            code: pair.code.read(cx).value().to_string(),
            device_id: pair.id.read(cx).value().trim().to_owned(),
            device_name: pair.name.read(cx).value().trim().to_owned(),
            public_key_hex: None,
        };
        let invalid = |v: &str| v.is_empty() || v.len() > 256 || v.chars().any(char::is_control);
        if input.code != pair.lease.code || !pair.lease.active() {
            w.focus(&pair.code.focus_handle(cx), cx);
            pair.validation = Some(
                locale
                    .text("Check the six-digit code.", "请核对六位配对码。")
                    .into(),
            );
        } else if invalid(&input.device_id) || invalid(&input.device_name) {
            let (field, error) = if invalid(&input.device_id) {
                (
                    &pair.id,
                    locale.text(
                        "Enter a device ID (1–256 bytes).",
                        "请输入设备 ID（1–256 字节）。",
                    ),
                )
            } else {
                (
                    &pair.name,
                    locale.text(
                        "Enter a device name (1–256 bytes).",
                        "请输入设备名称（1–256 字节）。",
                    ),
                )
            };
            w.focus(&field.focus_handle(cx), cx);
            pair.validation = Some(error.into());
        } else {
            pair.validation = None;
            Self::perform(s, w, cx, Action::Confirm(input));
        }
        cx.notify();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Start,
    Stop,
    Pair,
    Confirm,
    Revoke,
    RetrySave,
}

enum Action {
    Start(StartTunnelGatewayInput),
    Stop,
    Pair,
    Confirm(ConfirmPairingInput),
    Revoke(String, String),
    RetrySave,
}
impl Action {
    async fn execute(self, b: Arc<Backend>, locale: Locale) -> Job<Option<Lease>> {
        let g = &b.gateway;
        let m = g.session_manager();
        match self {
            Self::Start(input) => {
                tunnel::start_tunnel_gateway(input, g, &m).await?;
            }
            Self::Stop => {
                tunnel::stop_tunnel_gateway(g, &m).await?;
            }
            Self::Pair => {
                let session = tunnel::start_tunnel_pairing(g, &m).await.map_err(|_| {
                    locale.text(
                        "Pairing unavailable. Check the gateway and retry.",
                        "配对不可用，请检查网关后重试。",
                    )
                })?;
                return Ok(Some(Lease {
                    backend: b,
                    code: session.code,
                    deadline: session.expires_at,
                }));
            }
            Self::Confirm(input) => {
                if m.authorized_devices()
                    .iter()
                    .any(|d| d.device_id.0 == input.device_id)
                {
                    return Err(locale
                        .text(
                            "Already authorized. Reconnect with this ID.",
                            "此 ID 已授权，请直接重新连接。",
                        )
                        .into());
                }
                tunnel::confirm_tunnel_pairing(input, &m)
                    .await
                    .map_err(|_| {
                        locale.text(
                            "Could not confirm pairing. Check the code and the authorized devices.",
                            "无法确认配对结果，请核对配对码和已授权设备。",
                        )
                    })?;
            }
            Self::Revoke(id, at) => {
                tunnel::revoke_current_device(id, Some(&at), &m).map_err(|error| match error {
                    tunnel::RegistryError::Changed => locale.text(
                        "Authorization changed. Review the device again.",
                        "授权已变更，请重新核对设备。",
                    ),
                    tunnel::RegistryError::Unsaved => locale.text(
                        "Access revoked for this run. Could not save the change.",
                        "本次运行中已撤销授权，但保存失败。",
                    ),
                })?
            }
            Self::RetrySave => tunnel::retry_device_save(&m).map_err(|_| {
                locale.text(
                    "Could not save. Check disk space and permissions.",
                    "保存失败，请检查磁盘空间和写入权限。",
                )
            })?,
        }
        Ok(None)
    }
}
