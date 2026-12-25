"""Build a fresh validation .app, or inspect an externally signed NE candidate."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

from verify_native import DESKTOP, require

APP = "com.fancy2110.qianlier"
ICON = Path(__file__).resolve().parents[1] / "src-tauri/icons/icon.icns"
APP_ICON = Path("Contents/Resources/Qianlier.icns")
EXTENSION = APP + ".ProxyProvider"
MINIMUM = "15.0"
PROVIDER = "QianlierPacketCapture"
GROUP = "group." + APP
EXT_PATH = Path("Contents/Library/SystemExtensions", EXTENSION + ".systemextension")
MAS_NE = "content-filter-provider"
DEV_ID_NE = MAS_NE + "-systemextension"


def install_icon(app):
    icon = app / APP_ICON
    icon.parent.mkdir()
    shutil.copyfile(ICON, icon)
    icon.chmod(0o644)
    with TemporaryDirectory() as tmp:
        decoded = Path(tmp, "Qianlier.iconset")
        subprocess.run(["iconutil", "-c", "iconset", "-o", decoded, icon], check=True)
        for size in (16, 32, 128, 256, 512):
            for scale in ("", "@2x"):
                png = decoded / f"icon_{size}x{size}{scale}.png"
                require(png.is_file() and png.stat().st_size, f"missing icon size {png.name}")


def check_icon(app, info):
    icon = app / APP_ICON
    require(info.get("CFBundleIconFile") == APP_ICON.name
            and not {"CFBundleIconName", "CFBundleIcons"} & info.keys(),
            "invalid application icon declaration")
    require(not icon.parent.is_symlink() and not icon.is_symlink() and icon.is_file()
            and icon.stat().st_mode & 0o7777 == 0o644 and icon.read_bytes() == ICON.read_bytes(),
            "invalid application icon resource")


def check_icon_seal(app):
    seal = plistlib.loads((app / "Contents/_CodeSignature/CodeResources").read_bytes())
    entry = seal["files2"].get(str(APP_ICON.relative_to("Contents")), {})
    require(entry.get("hash2") == hashlib.sha256((app / APP_ICON).read_bytes()).digest(),
            "application icon missing from signature seal")


def build_provider(app):
    source = Path("src-tauri/nepacket-extension")
    contents = app / EXT_PATH / "Contents"
    binary = contents / "MacOS" / PROVIDER
    binary.parent.mkdir(parents=True)
    subprocess.run(["swiftc", "-O", "-swift-version", "5", "-module-name", PROVIDER,
                    "-framework", "NetworkExtension", "-framework", "Network",
                    "-framework", "Foundation", "-target", "arm64-apple-macos" + MINIMUM,
                    *sorted((source / PROVIDER).glob("*.swift")), "-o", binary], check=True)
    host = app / "Contents/Info.plist"
    info = plistlib.loads(host.read_bytes())
    template = (source / "Info.plist").read_text()
    for key, value in dict(EXECUTABLE_NAME=PROVIDER, PRODUCT_MODULE_NAME=PROVIDER,
                           PRODUCT_BUNDLE_IDENTIFIER=EXTENSION,
                           MARKETING_VERSION=info["CFBundleShortVersionString"],
                           CURRENT_PROJECT_VERSION=info["CFBundleVersion"]).items():
        template = template.replace("$(" + key + ")", value)
    require("$(" not in template, "unresolved provider metadata")
    provider = plistlib.loads(template.encode())
    provider["LSMinimumSystemVersion"] = MINIMUM
    (contents / "Info.plist").write_bytes(plistlib.dumps(provider))
    info["NSSystemExtensionUsageDescription"] = provider["NSSystemExtensionUsageDescription"]
    info["LSApplicationCategoryType"] = "public.app-category.developer-tools"
    host.write_bytes(plistlib.dumps(info))


def check_arm64(binary):
    require(os.access(binary, os.X_OK) and subprocess.check_output(
        ["lipo", "-archs", binary], text=True).split() == ["arm64"], "expected arm64")
    load = subprocess.check_output(["otool", "-l", binary], text=True)
    require(re.findall(r"^\s*minos\s+(\S+)", load, re.M) == [MINIMUM] and
            re.search(r"^\s*platform\s+(1|MACOS)$", load, re.M) and
            "EXECUTE" in subprocess.check_output(["otool", "-hv", binary], text=True),
            "wrong Mach-O platform, type or deployment target")
    libraries = subprocess.check_output(["otool", "-L", binary], text=True).splitlines()[1:]
    require(libraries and all(line.strip().startswith(("/System/Library/", "/usr/lib/"))
                              for line in libraries), "unexpected dynamic dependency")


def check_mas_layout(app):
    host = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    check_icon(app, host)
    require(host.get("NSSystemExtensionUsageDescription"), "missing usage description")
    for path, name, identifier, kind in [(app, DESKTOP, APP, "APPL"),
                                         (app / EXT_PATH, PROVIDER, EXTENSION, "SYSX")]:
        info = plistlib.loads((path / "Contents/Info.plist").read_bytes())
        require((info["CFBundleIdentifier"], info["CFBundleExecutable"],
                 info["CFBundlePackageType"], info["LSMinimumSystemVersion"]) ==
                (identifier, name, kind, MINIMUM), "unexpected MAS bundle")
        for key in ("CFBundleVersion", "CFBundleShortVersionString"):
            require(re.fullmatch(r"[0-9]+(?:\.[0-9]+){0,2}", info[key])
                    and info[key] == host[key], "bundle version mismatch")
        binary = path / "Contents/MacOS" / name
        check_arm64(binary)
    require(info["NetworkExtension"] == {
        "NEMachServiceName": GROUP + "." + EXTENSION,
        "NEProviderClasses": {
            "com.apple.networkextension.filter-data": PROVIDER + ".FilterDataProvider",
            "com.apple.networkextension.filter-packet": PROVIDER + ".PacketCaptureProvider",
        }}, "unexpected system extension registration")


def build(output, mas=False):
    require(sys.platform == "darwin" and os.uname().machine == "arm64", "expected Apple Silicon")
    require(not output.exists(), f"refusing to overwrite {output}")
    os.environ["MACOSX_DEPLOYMENT_TARGET"] = MINIMUM
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"]))
    package = next(p for p in meta["packages"] if p["name"] == DESKTOP)
    require(Path(package["manifest_path"]) == Path("desktop/Cargo.toml").resolve(),
            "unexpected desktop manifest")
    subprocess.run(["cargo", "build", "--locked", "--release", "-p", DESKTOP, "--bin", DESKTOP],
                   check=True)
    source = Path(meta["target_directory"], "release", DESKTOP)
    require(("Qianlier " + package["version"] + "\n").encode() in source.read_bytes(),
            "desktop version mismatch")
    assemble(output, source, package["version"])
    if mas:
        build_provider(output)
        check_mas_layout(output)
    return package["version"]


def assemble(output, source, version):
    output.mkdir(parents=True)
    contents = output / "Contents"
    binary = contents / "MacOS" / DESKTOP
    binary.parent.mkdir(parents=True)
    shutil.copy2(source, binary)
    install_icon(output)
    info = dict(CFBundleIdentifier=APP, CFBundleExecutable=DESKTOP, CFBundleName="Qianlier",
                CFBundleIconFile=APP_ICON.name,
                CFBundlePackageType="APPL", CFBundleShortVersionString=version,
                CFBundleVersion=version, LSMinimumSystemVersion=MINIMUM,
                NSHighResolutionCapable=True,
                NSLocalNetworkUsageDescription="Accept traffic from your own test devices.")
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))


def inspect(app, ne):
    contents = app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    require(info["CFBundleIdentifier"] == APP and info["CFBundleExecutable"] == DESKTOP
            and info["CFBundlePackageType"] == "APPL", "unexpected application host")
    binary = contents / "MacOS" / DESKTOP
    check_arm64(binary)
    require(info["LSMinimumSystemVersion"] == MINIMUM, "deployment target mismatch")
    if not ne:
        check_icon(app, info)
        print("Validation build only. No NE, distribution signing or notarization.")
        return
    extension = app / EXT_PATH
    team = None
    for path, identifier in [(app, APP), (extension, EXTENSION)]:
        plist = plistlib.loads((path / "Contents/Info.plist").read_bytes())
        require(plist["CFBundleIdentifier"] == identifier, f"wrong identifier for {path}")
        profile = path / "Contents/embedded.provisionprofile"
        require(profile.is_file() and profile.stat().st_size, f"missing profile for {identifier}")
        subprocess.run(["codesign", "--verify", "--strict", "--deep", path], check=True)
        rights = plistlib.loads(subprocess.check_output(
            ["codesign", "-d", "--entitlements", "-", "--xml", path]))
        actual = rights["com.apple.developer.team-identifier"]
        require(actual and (team is None or team == actual), "team mismatch")
        team = actual
        require(rights["com.apple.application-identifier"] == f"{team}.{identifier}"
                and "group." + APP in rights["com.apple.security.application-groups"]
                and DEV_ID_NE in
                rights["com.apple.developer.networking.networkextension"], "wrong NE entitlements")
        if path == app:
            require(rights["com.apple.developer.system-extension.install"] is True,
                    "missing system extension installation entitlement")
    print("NE signature and entitlement checks passed. Activation and packet capture require a device.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="fresh .app destination, or existing bundle with --check-ne")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check-ne", action="store_true", help="read-only Developer ID NE checks")
    mode.add_argument("--build-mas", action="store_true", help="unsigned arm64 GPUI + SYSX")
    args = parser.parse_args()
    try:
        require(sys.platform == "darwin" and args.app.suffix == ".app", "expected macOS and .app path")
        if not args.check_ne:
            build(args.app, mas=args.build_mas)
        if not args.build_mas:
            inspect(args.app, args.check_ne)
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f"bundle verification failed: {error}")
