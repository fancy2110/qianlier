use crate::{Route, routes::devices::tests::Lab};
use gpui_kit::{TestAppContext, px, test::TestWindowExt};
use qianlier::commands::vpn::VpnInterface;
use std::time::Duration;

#[gpui_kit::test]
fn diagnostics_refresh_error_and_leave(cx: &mut TestAppContext) {
    let lab = Lab::new(cx, 880., 540.);
    lab.click(cx, "Devices");
    lab.click(cx, "vpn-diagnostics");
    cx.update(|cx| {
        let view = lab.view.read(cx);
        assert_eq!(view.route(), Route::Vpn);
        assert!(matches!(&view.pages.vpn.result,Some(Ok(rows)) if rows.is_empty()));
        lab.view.update(cx, |s, _| {
            s.pages.vpn.sample = Some(Err("Permission denied".into()))
        });
    });
    lab.click(cx, "vpn-refresh");
    cx.update(|cx| {
        assert!(
            matches!(&lab.view.read(cx).pages.vpn.result,Some(Err(e)) if e=="Permission denied")
        )
    });
    cx.update(|cx| {
        lab.view.update(cx, |s, _| {
            s.pages.vpn.sample = Some(Ok(vec![VpnInterface {
                name: "utun9".into(),
                protocol: "System Tunnel".into(),
                status: "Detected".into(),
                endpoint: String::new(),
                encryption: String::new(),
                handshake: String::new(),
                transfer: String::new(),
                warning: None,
            }]));
        });
    });
    lab.click(cx, "vpn-refresh");
    cx.update(|cx| {
        let state = &lab.view.read(cx).pages.vpn;
        let rows = state.result.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(rows[0].name, "utun9");
    });
    let back_label = cx.update(|cx| {
        lab.view
            .read(cx)
            .locale()
            .text("Back to devices", "返回设备")
    });
    lab.window(cx, |w, cx| {
        assert!(w.try_find("vpn-start").is_none());
        let back = w.find("vpn-back");
        assert!(back.visible());
        assert_eq!(back.label(), Some(back_label));
        assert_eq!(back.bounds().size.width, px(32.));
        assert_eq!(back.bounds().size.height, px(32.));
        w.hover("vpn-back", cx);
    });
    lab.click(cx, "vpn-back");
    cx.executor().advance_clock(Duration::from_secs(4));
    lab.settle(cx);
    cx.update(|cx| {
        assert_eq!(lab.view.read(cx).route(), Route::Devices);
        let state = &lab.view.read(cx).pages.vpn;
        assert!(state.polling.is_none() && state.result.is_none());
    });
}
