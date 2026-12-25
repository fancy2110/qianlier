"""Create and round-trip Apple Silicon distribution archives and drag-install image."""
import argparse
from contextlib import contextmanager
import filecmp
import hashlib
import os
from pathlib import Path
import plistlib
import shutil
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory, mkdtemp
import zipfile

from verify_macos import (APP, APP_ICON, DESKTOP, ICON, MINIMUM, build, check_arm64,
                          check_icon, check_icon_seal, require)

BINARY = Path("Contents/MacOS", DESKTOP)
PLIST = Path("Contents/Info.plist")
SEAL = Path("Contents/_CodeSignature/CodeResources")
TICKET = Path("Contents/CodeResources")


def check_layout(app, signed, direct=False):
    require(app.is_dir() and not app.is_symlink(), "unexpected app root")
    files = {PLIST, BINARY, APP_ICON}
    if signed:
        files.add(SEAL)
    if direct and (app / TICKET).exists():
        files.add(TICKET)
    dirs = {parent for path in files for parent in path.parents if parent != Path(".")}
    entries = {p.relative_to(app): p for p in app.rglob("*")}
    require(entries.keys() == files | dirs and all(
        not p.is_symlink() and (p.is_file() if rel in files else p.is_dir())
        for rel, p in entries.items()), "unexpected public bundle contents")
    check_icon(app, plistlib.loads((app / PLIST).read_bytes()))
    require((app / BINARY).stat().st_mode & 0o111 == 0o111, "lost executable mode")


def verify(app, version, signer=None, source=None):
    check_layout(app, signed=True, direct=signer is not None)
    if source:
        for path in source.rglob("*"):
            copy = app / path.relative_to(source)
            require(stat.S_IMODE(path.stat().st_mode) == stat.S_IMODE(copy.stat().st_mode)
                    and (path.is_dir() or filecmp.cmp(path, copy, shallow=False)),
                    "signed app contents or permissions changed")
    info = plistlib.loads((app / PLIST).read_bytes())
    expected = dict(CFBundleIdentifier=APP, CFBundleExecutable=DESKTOP,
                    CFBundlePackageType="APPL", CFBundleShortVersionString=version,
                    CFBundleVersion=version, LSMinimumSystemVersion=MINIMUM)
    require(expected.items() <= info.items(), "unexpected public app metadata")
    binary = app / BINARY
    check_arm64(binary)
    subprocess.run(["codesign", "--verify", "--strict", "--all-architectures", app], check=True)
    check_icon_seal(app)
    if signer:
        # Never execute the payload on the signing runner.
        signer.assess(app)
        return
    signature = subprocess.check_output(["codesign", "-dv", app],
                                        stderr=subprocess.STDOUT, text=True).splitlines()
    require("Signature=adhoc" in signature and f"Identifier={APP}" in signature,
            "unexpected arm64 signature")
    output = subprocess.check_output(["arch", "-arm64", binary, "--version"], timeout=30)
    require(output == f"Qianlier {version}\n".encode(), "wrong arm64 CLI version")
    print(f"Verified arm64 {version}: macOS {MINIMUM}, ad hoc, arm64 CLI")


def archive(app, destination, version):
    path = destination / f"Qianlier-{version}-macos-arm64.zip"
    subprocess.run(["ditto", "-c", "-k", "--norsrc", "--keepParent", app, path], check=True)
    with zipfile.ZipFile(path) as z:
        expected = {str(Path("Qianlier.app", rel)) for rel in (PLIST, BINARY, APP_ICON, SEAL)}
        files = [i for i in z.infolist() if not i.is_dir()]
        require(sorted(i.filename for i in files) == sorted(expected) and
                all(stat.S_ISREG(i.external_attr >> 16) for i in files), "unexpected ZIP files")
    with TemporaryDirectory() as tmp:
        subprocess.run(["ditto", "-x", "-k", path, tmp], check=True)
        verify(Path(tmp, "Qianlier.app"), version, source=app)
    return path


@contextmanager
def mounted(image, readonly):
    # Never recursively remove a mount point, even when detach fails.
    root = Path(mkdtemp()).resolve()
    try:
        subprocess.run(["hdiutil", "attach", "-quiet", "-nobrowse", "-noautoopen",
                        "-readonly" if readonly else "-readwrite", "-mountpoint", root, image],
                       check=True)
        require(root.is_mount() and bool(os.statvfs(root).f_flag & os.ST_RDONLY) == readonly,
                "unexpected DMG mount mode")
        yield root
    finally:
        if root.is_mount():
            subprocess.run(["hdiutil", "detach", "-quiet", root], check=True)
        require(not root.is_mount(), "DMG still mounted")
        if root.exists():
            root.rmdir()


def check_volume(root):
    info = plistlib.loads(subprocess.check_output(["diskutil", "info", "-plist", root]))
    require(info["VolumeName"] == "Qianlier" and info["FilesystemName"] == "HFS+"
            and not info["WritableVolume"] and not info["WritableMedia"], "wrong DMG volume")
    link = root / "Applications"
    require(link.is_symlink() and os.readlink(link) == "/Applications",
            "invalid Applications shortcut")
    icon = root / ".VolumeIcon.icns"
    require(not icon.is_symlink() and filecmp.cmp(icon, ICON, shallow=False)
            and subprocess.check_output(["GetFileInfo", "-aC", root]).strip() == b"1",
            "invalid volume icon")
    require({p.name for p in root.iterdir()} <= {
        "Applications", "Qianlier.app", ".VolumeIcon.icns", ".fseventsd", ".Trashes",
        ".Spotlight-V100"}, "unexpected DMG contents")


def disk_image(app, destination, version, signer):
    image = destination / f"Qianlier_{version}_aarch64.dmg"
    with TemporaryDirectory() as tmp:
        stage = Path(tmp, "volume")
        stage.mkdir()
        subprocess.run(["ditto", app, stage / "Qianlier.app"], check=True)
        (stage / "Applications").symlink_to("/Applications")
        shutil.copyfile(ICON, stage / ".VolumeIcon.icns")
        writable = Path(tmp, "stage.dmg")
        subprocess.run(["hdiutil", "create", "-quiet", "-fs", "HFS+", "-format", "UDRW",
                        "-volname", "Qianlier", "-srcfolder", stage, writable], check=True)
        with mounted(writable, readonly=False) as root:
            subprocess.run(["SetFile", "-a", "C", root], check=True)
        subprocess.run(["hdiutil", "convert", "-quiet", writable, "-format", "UDZO",
                        "-o", image], check=True)
    if signer:
        signer.seal(image)
    subprocess.run(["hdiutil", "verify", "-quiet", image], check=True)
    info = plistlib.loads(subprocess.check_output(["hdiutil", "imageinfo", "-plist", image]))
    require(info["Format"] == "UDZO", "expected compressed read-only DMG")
    with mounted(image, readonly=True) as root:
        check_volume(root)
        verify(root / "Qianlier.app", version, signer, app)
    print("Verified UDZO, read-only mount, Applications link, volume icon and detach")
    return image


def checksums(*paths):
    return "".join(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in paths)


def package_signed(app, destination, version, signer=None):
    verify(app, version, signer)
    tar = destination / "Qianlier_aarch64.app.tar.gz"
    subprocess.run(["/usr/bin/tar", "--uid", "0", "--gid", "0", "--uname", "root",
                    "--gname", "wheel", "-czf", tar, "-C", app.parent, app.name],
                   env={**os.environ, "COPYFILE_DISABLE": "1"}, check=True)
    with TemporaryDirectory() as tmp:
        subprocess.run(["/usr/bin/tar", "-xzf", tar, "-C", tmp], check=True)
        require(list(Path(tmp).iterdir()) == [Path(tmp, "Qianlier.app")], "unexpected tar root")
        verify(Path(tmp, "Qianlier.app"), version, signer, app)
    image = disk_image(app, destination, version, signer)
    sums = checksums(image, tar)
    (destination / "SHA256SUMS-macos.txt").write_text(sums)
    print(sums, end="")
    if not signer:
        legacy = checksums(archive(app, destination, version))
        (destination / "SHA256SUMS").write_text(legacy)
        print(legacy, end="")


def package(destination):
    require(sys.platform == "darwin", "expected macOS")
    destination.mkdir(parents=True)
    with TemporaryDirectory() as tmp:
        app = Path(tmp, "Qianlier.app")
        version = build(app)
        check_layout(app, signed=False)
        subprocess.run(["codesign", "--force", "--sign", "-", "--timestamp=none", app], check=True)
        package_signed(app, destination, version)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="fresh output directory")
    args = parser.parse_args()
    try:
        package(args.destination)
    except (OSError, ValueError, KeyError, subprocess.SubprocessError, zipfile.BadZipFile) as error:
        sys.exit(f"public packaging failed: {error}")
