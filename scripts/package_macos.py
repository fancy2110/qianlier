"""Create and round-trip the public Apple Silicon validation ZIP."""
import argparse
import hashlib
from pathlib import Path
import plistlib
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory
import zipfile

from verify_macos import APP, DESKTOP, MINIMUM, build, check_arm64, require

BINARY = Path("Contents/MacOS", DESKTOP)
PLIST = Path("Contents/Info.plist")
SEAL = Path("Contents/_CodeSignature/CodeResources")


def check_layout(app, signed):
    files = {PLIST, BINARY}
    if signed:
        files.add(SEAL)
    dirs = {parent for path in files for parent in path.parents if parent != Path(".")}
    entries = {p.relative_to(app): p for p in app.rglob("*")}
    require(entries.keys() == files | dirs and all(
        not p.is_symlink() and (p.is_file() if rel in files else p.is_dir())
        for rel, p in entries.items()), "unexpected public bundle contents")
    require((app / BINARY).stat().st_mode & 0o111 == 0o111, "lost executable mode")


def verify(app, version):
    check_layout(app, signed=True)
    info = plistlib.loads((app / PLIST).read_bytes())
    expected = dict(CFBundleIdentifier=APP, CFBundleExecutable=DESKTOP,
                    CFBundlePackageType="APPL", CFBundleShortVersionString=version,
                    CFBundleVersion=version, LSMinimumSystemVersion=MINIMUM)
    require(expected.items() <= info.items(), "unexpected public app metadata")
    binary = app / BINARY
    check_arm64(binary)
    subprocess.run(["codesign", "--verify", "--strict", "--all-architectures", app], check=True)
    signature = subprocess.check_output(["codesign", "-dv", app],
                                        stderr=subprocess.STDOUT, text=True).splitlines()
    require("Signature=adhoc" in signature and f"Identifier={APP}" in signature,
            "unexpected arm64 signature")
    output = subprocess.check_output(["arch", "-arm64", binary, "--version"], timeout=30)
    require(output == f"Qianlier {version}\n".encode(), "wrong arm64 CLI version")
    print(f"Verified arm64 {version}: macOS {MINIMUM}, ad hoc, arm64 CLI")


def archive(app, destination, version):
    check_layout(app, signed=False)
    subprocess.run(["codesign", "--force", "--sign", "-", "--timestamp=none", app], check=True)
    check_layout(app, signed=True)
    path = destination / f"Qianlier-{version}-macos-arm64.zip"
    subprocess.run(["ditto", "-c", "-k", "--norsrc", "--keepParent", app, path], check=True)
    with zipfile.ZipFile(path) as z:
        expected = {str(Path("Qianlier.app", rel)) for rel in (PLIST, BINARY, SEAL)}
        files = [i for i in z.infolist() if not i.is_dir()]
        require(sorted(i.filename for i in files) == sorted(expected) and
                all(stat.S_ISREG(i.external_attr >> 16) for i in files), "unexpected ZIP files")
    with TemporaryDirectory() as tmp:
        subprocess.run(["ditto", "-x", "-k", path, tmp], check=True)
        verify(Path(tmp, "Qianlier.app"), version)
    return f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n"


def package(destination):
    require(sys.platform == "darwin", "expected macOS")
    destination.mkdir(parents=True)
    with TemporaryDirectory() as tmp:
        app = Path(tmp, "Qianlier.app")
        version = build(app)
        sums = archive(app, destination, version)
        (destination / "SHA256SUMS").write_text(sums)
        print(sums, end="")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="fresh output directory")
    args = parser.parse_args()
    try:
        package(args.destination)
    except (OSError, ValueError, KeyError, subprocess.SubprocessError, zipfile.BadZipFile) as error:
        sys.exit(f"public packaging failed: {error}")
