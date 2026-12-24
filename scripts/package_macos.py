"""Create and round-trip public Apple Silicon and Universal validation ZIPs."""
import argparse
import hashlib
from pathlib import Path
import plistlib
import re
import shutil
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory
import zipfile

from verify_macos import APP, DESKTOP, MINIMUM, build, require

BINARY = Path("Contents/MacOS", DESKTOP)
PLIST = Path("Contents/Info.plist")
SEAL = Path("Contents/_CodeSignature/CodeResources")
ARCHES = {"arm64": {"arm64"}, "universal": {"arm64", "x86_64"}}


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


def verify(app, variant, version):
    check_layout(app, signed=True)
    info = plistlib.loads((app / PLIST).read_bytes())
    expected = dict(CFBundleIdentifier=APP, CFBundleExecutable=DESKTOP,
                    CFBundlePackageType="APPL", CFBundleShortVersionString=version,
                    CFBundleVersion=version, LSMinimumSystemVersion=MINIMUM)
    require(expected.items() <= info.items(), "unexpected public app metadata")
    binary = app / BINARY
    arches = subprocess.check_output(["lipo", "-archs", binary], text=True).split()
    require(sorted(arches) == sorted(ARCHES[variant]), f"unexpected {variant} slices: {arches}")
    subprocess.run(["codesign", "--verify", "--strict", "--all-architectures", app], check=True)
    for arch in arches:
        def otool(option):
            return subprocess.check_output(["otool", "-arch", arch, option, binary], text=True)

        load = otool("-l")
        require(re.findall(r"^\s*minos\s+(\S+)", load, re.M) == [MINIMUM] and
                re.search(r"^\s*platform\s+(1|MACOS)$", load, re.M) and
                "EXECUTE" in otool("-hv"), f"unexpected {arch} Mach-O or deployment target")
        libraries = otool("-L").splitlines()[1:]
        require(libraries and all(line.strip().startswith(("/System/Library/", "/usr/lib/"))
                                  for line in libraries), f"unexpected {arch} dynamic dependency")
        signature = subprocess.check_output(["codesign", "-dv", "--arch", arch, app],
                                            stderr=subprocess.STDOUT, text=True).splitlines()
        require("Signature=adhoc" in signature and f"Identifier={APP}" in signature,
                f"unexpected {arch} signature")
    output = subprocess.check_output(["arch", "-arm64", binary, "--version"], timeout=30)
    require(output == f"Qianlier {version}\n".encode(), "wrong arm64 CLI version")
    print(f"Verified {variant} {version}: {arches}, macOS {MINIMUM}, ad hoc, arm64 CLI")


def archive(app, destination, variant, version):
    check_layout(app, signed=False)
    subprocess.run(["codesign", "--force", "--sign", "-", "--timestamp=none", app], check=True)
    check_layout(app, signed=True)
    path = destination / f"Qianlier-{version}-macos-{variant}.zip"
    subprocess.run(["ditto", "-c", "-k", "--norsrc", "--keepParent", app, path], check=True)
    with zipfile.ZipFile(path) as z:
        expected = {str(Path("Qianlier.app", rel)) for rel in (PLIST, BINARY, SEAL)}
        files = [i for i in z.infolist() if not i.is_dir()]
        require(sorted(i.filename for i in files) == sorted(expected) and
                all(stat.S_ISREG(i.external_attr >> 16) for i in files), "unexpected ZIP files")
    with TemporaryDirectory() as tmp:
        subprocess.run(["ditto", "-x", "-k", path, tmp], check=True)
        verify(Path(tmp, "Qianlier.app"), variant, version)
    return f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n"


def package(destination, arm64_only):
    require(sys.platform == "darwin", "expected macOS")
    destination.mkdir(parents=True)
    with TemporaryDirectory() as tmp:
        app = Path(tmp, "Qianlier.app")
        version = build(app, universal=not arm64_only)
        if arm64_only:
            thin = app
        else:
            thin = Path(tmp, "arm64/Qianlier.app")
            (thin / BINARY).parent.mkdir(parents=True)
            shutil.copyfile(app / PLIST, thin / PLIST)
            subprocess.run(["lipo", app / BINARY, "-thin", "arm64", "-output", thin / BINARY],
                           check=True)
        sums = archive(thin, destination, "arm64", version)
        if not arm64_only:
            sums += archive(app, destination, "universal", version)
        (destination / "SHA256SUMS").write_text(sums)
        print(sums, end="")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="fresh output directory")
    parser.add_argument("--arm64-only", action="store_true", help="native Apple Silicon CI check")
    args = parser.parse_args()
    try:
        package(args.destination, args.arm64_only)
    except (OSError, ValueError, KeyError, subprocess.SubprocessError, zipfile.BadZipFile) as error:
        sys.exit(f"public packaging failed: {error}")
