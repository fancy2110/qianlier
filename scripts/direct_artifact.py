"""Read-only re-signing input and independent download checks for Qianlier 0.3.2."""
import hashlib
import os
from pathlib import Path
import plistlib
import subprocess
import sys
from tempfile import TemporaryDirectory
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from package_macos import APP_ICON, BINARY, ICON, PLIST, check_volume, mounted, verify
from release_draft import REPO, api, assets, authorize, names
from sign_direct import DistributionVerifier, run
from verify_native import DESKTOP, require

VERSION = "0.3.2"
TAG = "v" + VERSION
COMMIT = "a7b379e72e62ed40d2c05576eecaffa6b9727dd2"
ZIP = f"Qianlier-{VERSION}-macos-arm64.zip"
SHA256 = "1ea45585043682713f597f783db53af7231ef0a616ffbe61712eef8dfe1fea6d"


def check_source():
    ref = api("git/ref/tags/" + TAG)["object"]
    require(ref["type"] == "tag", "expected annotated release tag")
    target = api("git/tags/" + ref["sha"])["object"]
    require(target["type"] == "commit" and target["sha"] == COMMIT, "release tag moved")
    release = api("releases/tags/" + TAG)
    require(release["id"] == 496790264 and release["tag_name"] == TAG
            and not release["draft"] and release["published_at"], "wrong release")
    source, = [row for row in release["assets"] if row["name"] == ZIP]
    require(source["id"] == 937727748 and source["state"] == "uploaded"
            and source["digest"] == "sha256:" + SHA256, "unexpected release asset")


def stage_binary(archive, root):
    require(hashlib.sha256(archive.read_bytes()).hexdigest() == SHA256, "ZIP digest mismatch")
    with zipfile.ZipFile(archive) as z:
        info = plistlib.loads(z.read("Qianlier.app/" + str(PLIST)))
        require(info["CFBundleShortVersionString"] == info["CFBundleVersion"] == VERSION
                and info["CFBundleExecutable"] == DESKTOP and info["CFBundleIconFile"] == APP_ICON.name
                and z.read("Qianlier.app/" + str(APP_ICON)) == ICON.read_bytes(), "wrong release metadata")
        # Copy one fixed member only. Never execute the payload on the signing runner.
        dest = root / "direct-input"
        dest.mkdir()
        (dest / DESKTOP).write_bytes(z.read("Qianlier.app/" + str(BINARY)))


def prepare(root):
    _, reviewed = authorize(os.environ, artifact=True)
    require(run("git", "rev-parse", "HEAD").strip() == reviewed, "workflow checkout mismatch")
    head = api("git/ref/" + os.environ["GITHUB_REF"].removeprefix("refs/"))["object"]
    require(head["type"] == "commit" and head["sha"] == reviewed, "workflow branch moved")
    check_source()
    with TemporaryDirectory() as tmp:
        run("gh", "release", "download", TAG, "--repo", REPO, "--pattern", ZIP, "--dir", tmp)
        stage_binary(Path(tmp, ZIP), root)
    print("Verified published 0.3.2 arm64 input at " + COMMIT)


def manifest_digest(directory):
    return assets(directory, VERSION)["SHA256SUMS-macos.txt"].removeprefix("sha256:")


def verify_download(directory, expected):
    require(manifest_digest(directory) == expected, "downloaded manifest digest mismatch")
    dmg, tar, _ = names(VERSION)
    image = directory / dmg
    run("hdiutil", "verify", "-quiet", image)
    with TemporaryDirectory() as tmp:
        # Only the public leaf certificate from the downloaded signature is needed.
        prefix = Path(tmp, "leaf")
        run("codesign", "-d", "--extract-certificates=" + str(prefix), image)
        verifier = DistributionVerifier(hashlib.sha1(Path(tmp, "leaf0").read_bytes()).hexdigest())
        verifier.assess(image)
        copy = Path(tmp, "Qianlier.app")
        with mounted(image, readonly=True) as volume:
            check_volume(volume)
            app = volume / copy.name
            verify(app, VERSION, verifier)
            run("ditto", app, copy)
        verify(copy, VERSION, verifier)
        extracted = Path(tmp, "archive")
        extracted.mkdir()
        run("/usr/bin/tar", "-xzf", directory / tar, "-C", extracted)
        require(list(extracted.iterdir()) == [extracted / copy.name], "unexpected archive root")
        verify(extracted / copy.name, VERSION, verifier, copy)
        require(run("arch", "-arm64", copy / BINARY, "--version") == f"Qianlier {VERSION}\n",
                "wrong native version")
    print("Downloaded DMG, copied application and tarball verified")


if __name__ == "__main__":
    try:
        root = Path(os.environ["RUNNER_TEMP"]).resolve()
        if sys.argv[1:] == ["prepare"]:
            prepare(root)
        elif sys.argv[1:] == ["manifest"]:
            digest = manifest_digest(root / "direct-output")
            with open(os.environ["GITHUB_OUTPUT"], "a") as output:
                print("manifest=" + digest, file=output)
        elif sys.argv[1:] == ["verify"]:
            verify_download(root / "verified-download", os.environ["EXPECTED_MANIFEST"])
        else:
            sys.exit("expected prepare, manifest or verify")
    except subprocess.SubprocessError:
        sys.exit("Artifact tool failed. No command output or credentials logged.")
