"""Developer ID distribution on an isolated GitHub-hosted Mac. Never run the payload."""
import base64
import json
import os
from pathlib import Path
import re
import secrets
import shlex
import shutil
import signal
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from package_macos import BINARY, check_layout, package_signed
from release_draft import authorize
from verify_macos import APP, DESKTOP, assemble, check_arm64, require

TEAM = "A54YRR8B6N"
INPUTS = ("APPLE_CERTIFICATE", "APPLE_CERTIFICATE_PASSWORD", "APPLE_ID", "APPLE_PASSWORD",
          "APPLE_TEAM_ID", "APPLE_SIGNING_IDENTITY")


def run(*args, timeout=120):
    # Tool output and exceptions can include credentials, subjects and command lines.
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          timeout=timeout).stdout.decode()


def keychain_state():
    return {key: shlex.split(run("security", key, "-d", "user"))
            for key in ("list-keychains", "default-keychain")}


def cleanup(private):
    if not private.exists():
        return
    state = private / "state.json"
    chain = private / "direct.keychain-db"
    if state.exists():
        saved = json.loads(state.read_text())
        try:
            if chain.exists():
                run("security", "delete-keychain", chain)
        finally:
            for key, value in saved.items():
                run("security", key, "-d", "user", "-s", *value)
            require(keychain_state() == saved, "keychain restore failed")
    shutil.rmtree(private)


def identity(listing, expected, team):
    identities = re.findall(r'^\s*\d+\) ([a-fA-F0-9]{40}) "(.+)"$', listing, re.M)
    require(len(identities) == 1 and team == TEAM and identities[0][1] == expected
            and expected.startswith("Developer ID Application: ") and expected.endswith(f" ({TEAM})"),
            "expected one matching Developer ID Application identity")
    return identities[0][0]


class DeveloperID:
    def __init__(self, private, inputs):
        require(all(inputs.values()), "missing Developer ID credentials")
        self.inputs = inputs
        self.private = private
        self.chain = private / "direct.keychain-db"
        password = secrets.token_hex(32)
        state = keychain_state()
        require(len(state["default-keychain"]) == 1, "missing default keychain")
        (private / "state.json").write_text(json.dumps(state))
        run("security", "create-keychain", "-p", password, self.chain)
        run("security", "set-keychain-settings", "-lut", "3600", self.chain)
        run("security", "unlock-keychain", "-p", password, self.chain)
        p12 = private / "direct.p12"
        try:
            p12.write_bytes(base64.b64decode("".join(inputs["APPLE_CERTIFICATE"].split()), validate=True))
            run("security", "import", p12, "-k", self.chain, "-f", "pkcs12", "-x",
                "-P", inputs["APPLE_CERTIFICATE_PASSWORD"], "-T", "/usr/bin/codesign")
        finally:
            p12.unlink(missing_ok=True)
        self.fingerprint = identity(run("security", "find-identity", "-v", "-p", "codesigning",
                                        self.chain), inputs["APPLE_SIGNING_IDENTITY"], inputs["APPLE_TEAM_ID"])
        run("security", "set-key-partition-list", "-S", "apple-tool:,apple:", "-s",
            "-k", password, self.chain)

    def signature(self, path):
        policy = ('anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists '
                  'and certificate leaf[field.1.2.840.113635.100.6.1.13] exists '
                  f'and certificate leaf[subject.OU] = "{TEAM}" and certificate leaf = H"{self.fingerprint}"')
        run("codesign", "--verify", "--strict", "-R=" + policy, path)
        details = run("codesign", "-dvvv", path)
        require(f"TeamIdentifier={TEAM}" in details.splitlines()
                and re.search(r"^Timestamp=.+$", details, re.M), "missing team or timestamp")
        if path.suffix == ".app":
            require(f"Identifier={APP}" in details.splitlines()
                    and re.search(r"flags=0x[0-9a-f]+\([^)]*\bruntime\b", details),
                    "app identifier or hardened runtime")

    def assess(self, path):
        self.signature(path)
        run("xcrun", "stapler", "validate", path)
        mode = (["-t", "execute"] if path.suffix == ".app" else
                ["-t", "open", "--context", "context:primary-signature"])
        result = run("spctl", "-a", "-vv", *mode, path)
        require("source=Notarized Developer ID" in result.splitlines(), "Gatekeeper rejected")

    def seal(self, path):
        app = path.suffix == ".app"
        print("Developer ID signing and notarization " + path.suffix, flush=True)
        options = ["--options", "runtime"] if app else ["--identifier", APP + ".dmg"]
        run("codesign", "--force", "--keychain", self.chain, "--sign", self.fingerprint,
            "--timestamp", *options, path)
        self.signature(path)
        submission = path
        if app:
            submission = self.private / "submission.zip"
            run("ditto", "-c", "-k", "--keepParent", path, submission)
        response = run("xcrun", "notarytool", "submit", submission, "--apple-id",
                       self.inputs["APPLE_ID"], "--team-id", TEAM, "--password",
                       self.inputs["APPLE_PASSWORD"], "--output-format", "json", "--wait",
                       "--timeout", "20m", timeout=1300)
        require(json.loads(response)["status"] == "Accepted", "notarization rejected")
        run("xcrun", "stapler", "staple", path)
        if not app:
            self.assess(path)  # The app is assessed by package_signed before creating either asset.


def interrupt(*_):
    raise InterruptedError()


def main():
    tag, _ = authorize(os.environ)
    require(sys.platform == "darwin" and os.uname().machine == "arm64", "expected Apple Silicon")
    root = Path(os.environ["RUNNER_TEMP"]).resolve()
    private = root / "direct-private"
    require(not private.is_symlink(), "unsafe signing directory")
    inputs = {key: os.environ.pop(key, "") for key in INPUTS}
    home = os.environ["HOME"]
    os.environ.clear()
    os.environ.update(PATH="/usr/bin:/bin:/usr/sbin:/sbin", LC_ALL="C", HOME=home, TMPDIR=str(root))
    if sys.argv[1:] == ["cleanup"]:
        cleanup(private)
        return
    require(sys.argv[1:] == ["sign"], "unknown mode")
    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, interrupt)
    source = root / "direct-input" / DESKTOP
    require(source.is_file() and not source.is_symlink()
            and list(source.parent.iterdir()) == [source], "unexpected build input")
    version = tag[1:]
    require(f"Qianlier {version}\n".encode() in source.read_bytes(), "wrong desktop version")
    app = root / "Qianlier.app"
    os.umask(0o022)
    assemble(app, source, version)
    (app / BINARY).chmod(0o755)
    check_layout(app, signed=False)
    check_arm64(app / BINARY)
    output = root / "direct-output"
    output.mkdir()
    private.mkdir(mode=0o700)
    try:
        signer = DeveloperID(private, inputs)
        signer.seal(app)
        package_signed(app, output, version, signer)
    finally:
        cleanup(private)
    print("Developer ID application and DMG passed. Temporary keychain removed.")


if __name__ == "__main__":
    try:
        main()
    except BaseException:
        sys.exit("Direct distribution failed. No fallback or draft upload.")
