//! Certificate utility: QR code generation and file download for CA cert.

use proxy::ca::RootCa;
use qrcode::QrCode;
use qrcode::render::svg;

/// Generate an SVG QR code from the CA certificate PEM content.
pub fn generate_cert_qr_svg(cert_pem: &str) -> String {
    let code = QrCode::new(cert_pem.as_bytes()).expect("Failed to generate QR code");
    code.render()
        .min_dimensions(200, 200)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build()
}

/// Generate QR code as compact ASCII art for terminal display.
pub fn generate_cert_qr_ascii(cert_pem: &str) -> String {
    let code = QrCode::new(cert_pem.as_bytes()).expect("Failed to generate QR code");
    code.render()
        .quiet_zone(false)
        .module_dimensions(1, 1)
        .dark_color(qrcode::render::unicode::Dense1x2::Dark)
        .light_color(qrcode::render::unicode::Dense1x2::Light)
        .build()
}

/// Copy the CA certificate to the user's Downloads folder.
/// Returns the destination path.
pub fn copy_cert_to_downloads(ca: &RootCa) -> Result<String, String> {
    let home = std::env::var("HOME").map_err(|_| "HOME not set".to_string())?;
    let downloads = std::path::PathBuf::from(home).join("Downloads");
    let dest = downloads.join("qianlier-root-ca.pem");
    std::fs::copy(ca.cert_path(), &dest)
        .map_err(|e| format!("Failed to copy cert: {}", e))?;
    Ok(dest.display().to_string())
}
