use gpui_kit::RenderImage;
use std::{net::Ipv4Addr, sync::Arc};

const MODULE_PIXELS: u32 = 6;

pub(super) fn encode(text: &str) -> Option<Arc<RenderImage>> {
    // Opaque monochrome pixels work in both RGBA and GPUI's BGRA texture.
    let bitmap = qrcode::QrCode::new(text.as_bytes())
        .ok()?
        .render::<image::Rgba<u8>>()
        .quiet_zone(true)
        .module_dimensions(MODULE_PIXELS, MODULE_PIXELS)
        .build();
    Some(Arc::new(RenderImage::new([image::Frame::new(bitmap)])))
}
fn payload(host: Ipv4Addr, port: u16, code: &str) -> String {
    serde_json::json!({"v":1,"host":host,"port":port,"code":code}).to_string()
}
pub(super) fn pair(endpoint: Option<(Ipv4Addr, u16)>, code: &str) -> Option<Arc<RenderImage>> {
    let (host, port) = endpoint?;
    encode(&payload(host, port, code))
}

/// Preserve the four-module quiet zone and snap every module to physical pixels.
pub(super) fn display_size(
    image: &RenderImage,
    target: f32,
    w: &gpui_kit::Window,
) -> gpui_kit::Pixels {
    let modules = image.size(0).width.0 as f32 / MODULE_PIXELS as f32;
    let scale = w.scale_factor();
    let physical = target * f32::from(w.rem_size()) / 16. * scale;
    gpui_kit::px((physical / modules).round().max(1.) * modules / scale)
}

#[test]
fn pairing_image_needs_reachable_endpoint_and_preserves_code_width() {
    let host = Ipv4Addr::new(192, 0, 2, 10);
    let code = "000012";
    let value: serde_json::Value = serde_json::from_str(&payload(host, 19843, code)).unwrap();
    assert!(value == serde_json::json!({"v":1,"host":"192.0.2.10","port":19843,"code":code}));
    assert!(pair(None, code).is_none());
    let image = pair(Some((host, 19843)), code).unwrap();
    let pixels = image.as_bytes(0).unwrap();
    assert!(pixels.starts_with(&[255; 4]));
    assert!(pixels.as_chunks::<4>().0.contains(&[0, 0, 0, 255]));
}
