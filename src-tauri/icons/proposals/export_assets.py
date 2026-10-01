from __future__ import annotations

import shutil
import subprocess
from pathlib import Path

from PIL import Image, ImageDraw


ROOT = Path(__file__).resolve().parent
OUT = ROOT / "generated"


def load_rgba(name: str) -> Image.Image:
    return Image.open(ROOT / name).convert("RGBA")


def resized(image: Image.Image, size: int, resample: Image.Resampling = Image.Resampling.LANCZOS) -> Image.Image:
    return image.resize((size, size), resample)


def write_png(image: Image.Image, relative: Path) -> None:
    path = OUT / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    image.save(path)


def export_desktop(desktop: Image.Image) -> None:
    desktop_dir = Path("desktop")
    for size in (32, 64, 128, 256, 512, 1024):
        write_png(resized(desktop, size), desktop_dir / f"{size}x{size}.png")
    write_png(resized(desktop, 256), desktop_dir / "128x128@2x.png")
    write_png(resized(desktop, 512), desktop_dir / "icon.png")

    ico_path = OUT / desktop_dir / "icon.ico"
    ico_path.parent.mkdir(parents=True, exist_ok=True)
    desktop.save(ico_path, format="ICO", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])

    iconset = OUT / desktop_dir / "icon.iconset"
    iconset.mkdir(parents=True, exist_ok=True)
    iconset_sizes = (
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    )
    for name, size in iconset_sizes:
        resized(desktop, size).save(iconset / name)

    iconutil = shutil.which("iconutil")
    if iconutil:
        subprocess.run([iconutil, "-c", "icns", "-o", str(OUT / desktop_dir / "icon.icns"), str(iconset)], check=True)
        shutil.rmtree(iconset)

def export_ios(ios: Image.Image) -> None:
    icons = (
        ("AppIcon-20x20@1x.png", 20),
        ("AppIcon-20x20@2x.png", 40),
        ("AppIcon-20x20@2x-1.png", 40),
        ("AppIcon-20x20@3x.png", 60),
        ("AppIcon-29x29@1x.png", 29),
        ("AppIcon-29x29@2x.png", 58),
        ("AppIcon-29x29@3x.png", 87),
        ("AppIcon-40x40@1x.png", 40),
        ("AppIcon-40x40@2x.png", 80),
        ("AppIcon-40x40@2x-1.png", 80),
        ("AppIcon-40x40@3x.png", 120),
        ("AppIcon-60x60@2x.png", 120),
        ("AppIcon-60x60@3x.png", 180),
        ("AppIcon-76x76@1x.png", 76),
        ("AppIcon-76x76@2x.png", 152),
        ("AppIcon-83.5x83.5@2x.png", 167),
        ("AppIcon-512@2x.png", 1024),
    )
    for name, size in icons:
        write_png(resized(ios.convert("RGB"), size), Path("ios") / name)


def export_windows(desktop: Image.Image) -> None:
    logos = (
        ("StoreLogo.png", 50),
        ("Square30x30Logo.png", 30),
        ("Square44x44Logo.png", 44),
        ("Square71x71Logo.png", 71),
        ("Square89x89Logo.png", 89),
        ("Square107x107Logo.png", 107),
        ("Square142x142Logo.png", 142),
        ("Square150x150Logo.png", 150),
        ("Square284x284Logo.png", 284),
        ("Square310x310Logo.png", 310),
    )
    for name, size in logos:
        write_png(resized(desktop, size), Path("windows") / name)


def export_android(background: Image.Image, foreground: Image.Image, notification: Image.Image) -> None:
    densities = (
        ("mdpi", 48, 108, 24),
        ("hdpi", 72, 162, 36),
        ("xhdpi", 96, 216, 48),
        ("xxhdpi", 144, 324, 72),
        ("xxxhdpi", 192, 432, 96),
    )

    composed = Image.alpha_composite(background, foreground)
    mask = Image.new("L", composed.size, 0)
    draw = ImageDraw.Draw(mask)
    draw.ellipse((0, 0, composed.size[0] - 1, composed.size[1] - 1), fill=255)
    round_icon = composed.copy()
    round_icon.putalpha(mask)

    for density, launcher_size, foreground_size, notification_size in densities:
        mipmap = Path("android") / f"mipmap-{density}"
        write_png(resized(composed, launcher_size), mipmap / "ic_launcher.png")
        write_png(resized(round_icon, launcher_size), mipmap / "ic_launcher_round.png")
        write_png(resized(background, launcher_size), mipmap / "ic_launcher_background.png")
        write_png(resized(foreground, foreground_size), mipmap / "ic_launcher_foreground.png")
        write_png(resized(notification, notification_size), mipmap / "ic_notification.png")

    adaptive_xml = """<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@mipmap/ic_launcher_background"/>
    <foreground android:drawable="@mipmap/ic_launcher_foreground"/>
</adaptive-icon>
"""
    adaptive_dir = OUT / "android" / "mipmap-anydpi-v26"
    adaptive_dir.mkdir(parents=True, exist_ok=True)
    (adaptive_dir / "ic_launcher.xml").write_text(adaptive_xml, encoding="utf-8")
    (adaptive_dir / "ic_launcher_round.xml").write_text(adaptive_xml, encoding="utf-8")


def export_tray_and_linux(desktop: Image.Image, tray: Image.Image, notification: Image.Image) -> None:
    write_png(resized(tray, 22, Image.Resampling.BICUBIC), Path("tray") / "tray-template.png")
    write_png(resized(tray, 44, Image.Resampling.BICUBIC), Path("tray") / "tray-template@2x.png")
    write_png(resized(tray, 66, Image.Resampling.BICUBIC), Path("tray") / "tray-template@3x.png")

    linux = Path("linux")
    (OUT / linux).mkdir(parents=True, exist_ok=True)
    shutil.copy2(ROOT / "aesthetic-app.svg", OUT / linux / "qianlier.svg")
    shutil.copy2(ROOT / "tray-template.svg", OUT / linux / "qianlier-symbolic.svg")
    desktop_entry = """[Desktop Entry]
Name=Qianlier
Comment=Inspect HTTP and HTTPS network traffic
Exec=qianlier %U
Icon=qianlier
Terminal=false
Type=Application
Categories=Development;Network;
StartupWMClass=Qianlier
"""
    desktop_path = OUT / linux / "qianlier.desktop"
    desktop_path.write_text(desktop_entry, encoding="utf-8")
    desktop_path.chmod(0o755)
    for size in (32, 64, 128, 256, 512):
        write_png(resized(desktop, size), linux / f"qianlier-{size}.png")
    write_png(resized(notification, 96), linux / "qianlier-notification-96.png")


def main() -> None:
    desktop = load_rgba("source-desktop.png")
    ios = load_rgba("source-ios.png")
    android_background = load_rgba("source-android-background.png")
    android_foreground = load_rgba("source-android-foreground.png")
    tray = load_rgba("source-tray.png")
    notification = load_rgba("source-notification.png")

    if OUT.exists():
        shutil.rmtree(OUT)
    OUT.mkdir(parents=True)

    export_desktop(desktop)
    export_ios(ios)
    export_windows(desktop)
    export_android(android_background, android_foreground, notification)
    export_tray_and_linux(desktop, tray, notification)
    print(f"Exported platform assets to {OUT}")


if __name__ == "__main__":
    main()
