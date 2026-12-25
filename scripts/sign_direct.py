"""Developer ID distribution on an isolated GitHub-hosted Mac. Never run the payload."""
import base64
import hashlib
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
import unicodedata

sys.path.insert(0, str(Path(__file__).resolve().parent))
from package_macos import BINARY, check_layout, package_signed
from release_draft import authorize
from verify_macos import APP, DESKTOP, assemble, check_arm64, require

TEAM = "A54YRR8B6N"
KEYCHAIN_SETTINGS = ("list-keychains", "default-keychain")
INPUTS = ("APPLE_CERTIFICATE", "APPLE_CERTIFICATE_PASSWORD", "APPLE_ID", "APPLE_PASSWORD",
          "APPLE_TEAM_ID", "APPLE_SIGNING_IDENTITY")


def run(*args, timeout=120):
    # Tool output and exceptions can include credentials, subjects and command lines.
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          timeout=timeout).stdout.decode()


def read_setting(key):
    return shlex.split(run("security", key, "-d", "user"))


def cleanup(private):
    require(private.name == "direct-private" and not private.is_symlink(), "unsafe signing directory")
    state = private.with_suffix(".state.json")
    chain = private / "direct.keychain-db"
    require(not state.is_symlink(), "unsafe recovery file")
    if not state.exists():
        # No keychain was created. Never recursively delete an unowned directory.
        if private.exists():
            private.rmdir()
        return

    failed = False
    try:
        saved = json.loads(state.read_text())
        require(isinstance(saved, dict) and set(saved) == set(KEYCHAIN_SETTINGS), "bad snapshot")
    except Exception:
        failed = True
        saved = {}

    try:
        require(not chain.is_symlink(), "unsafe signing keychain")
        if chain.exists():
            run("security", "delete-keychain", chain)
    except Exception:
        failed = True

    for key, values in saved.items():
        try:
            require(isinstance(values, list) and all(isinstance(v, str) for v in values), "bad setting")
            run("security", key, "-d", "user", "-s", *values)
        except Exception:
            failed = True
    for key, values in saved.items():
        try:
            require(read_setting(key) == values, "restore mismatch")
        except Exception:
            failed = True
    try:
        if private.exists():
            shutil.rmtree(private)
    except Exception:
        failed = True

    # Keep the settings snapshot for the always() retry even if the private directory is gone.
    require(not failed, "signing cleanup failed")
    state.unlink()


# One-way commitment to SHA-256(DER) from the independently verified local 0.3.2 app.
# Diagnostic only. Neither a matching certificate nor normalized text authorizes signing.
REFERENCE = "f2602aae80331fc739f616334f591cdc7ff3e2ab6d8daf6f91750112fdd932c3"


# Public references only. The CN and trusted Apple root come from the verified
# local 0.3.2 signature. A matching Sift leaf is corroboration, never authority.
LOCAL_CN = "72133768a8b01e185a9396c59a611cb43ae1302fe1065ebf1a779fc5feebc138"
APPLE_ROOT = "b0b1730ecbc7ff4505142c49f1295e6eda6bcaed7e2c68c5be91b5a11001f024"
SIFT_LEAF = "921864784eb6563f32127709aa62133c3f7a8b72fd8e19d4410c0fe6e031c9f1"


def check_reference(path, result, label, subject):
    leaf = path.read_bytes()
    trusted = run("security", "verify-cert", "-p", "codeSign", "-c", path, "-P")
    blocks = re.findall(r"-----BEGIN CERTIFICATE-----([^-]+)-----END CERTIFICATE-----", trusted)
    chain = [base64.b64decode("".join(block.split()), validate=True) for block in blocks]
    require(len(chain) == 3 and chain[0] == leaf
            and hashlib.sha256(chain[2]).hexdigest() == APPLE_ROOT, "unexpected trust chain")
    require(re.findall(r"^ +OU=([^\r\n]+)$", result, re.M) == [TEAM]
            and subject == label and subject.startswith("Developer ID Application: ")
            and subject.endswith(f" ({TEAM})"), "unexpected certificate subject")
    issuer = path.with_name("issuer.der")
    with issuer.open("xb") as output:
        output.write(chain[1])
    try:
        for cert, oid in [(path, "1.2.840.113635.100.6.1.13"), (issuer, "1.2.840.113635.100.6.2.6")]:
            details = run("/usr/bin/openssl", "x509", "-inform", "DER", "-in", cert, "-text", "-noout")
            require(re.search(r"^ +" + re.escape(oid) + r":", details, re.M), "wrong certificate type")
    finally:
        issuer.unlink(missing_ok=True)
    print("Reference chain and type verified", flush=True)
    print("Independent CN match", hashlib.sha256(subject.encode()).hexdigest() == LOCAL_CN, flush=True)
    print("Public Sift leaf match", hashlib.sha256(leaf).hexdigest() == SIFT_LEAF, flush=True)


def name_difference(configured, subject, identifier, digest):
    if configured == subject:
        return "exact certificate common name"
    def normalize(text):
        return unicodedata.normalize("NFC", text)

    if normalize(configured) == normalize(subject):
        return "Unicode canonical representation"
    clean = configured.strip()
    if normalize(clean) == normalize(subject):
        return "outer whitespace"
    if len(clean) >= 2 and clean[0] in ("'", '"') and clean[0] == clean[-1]:
        if normalize(clean[1:-1]) == normalize(subject):
            return "quoted common name"
    if clean.lower() in (identifier.lower(), digest):
        return "certificate fingerprint instead of common name"
    return "different configured name"


def diagnose_name(listing, configured, chain):
    rows = identity_rows(listing)
    if len(rows) != 1 or rows[0][1] == configured:
        return
    identifier, label = rows[0]
    bundle = run("security", "find-certificate", "-a", "-p", chain)
    blocks = re.findall(r"-----BEGIN CERTIFICATE-----([^-]+)-----END CERTIFICATE-----", bundle)
    certs = [base64.b64decode("".join(block.split()), validate=True) for block in blocks]
    # Match the one valid signing identity by its system identifier, never try other keys.
    leaf, = [der for der in certs if hashlib.sha1(der).hexdigest() == identifier.lower()]
    digest = hashlib.sha256(leaf).digest()
    same = hashlib.sha256(digest).hexdigest() == REFERENCE
    print("Local reference leaf matches" if same else "Local reference leaf differs", flush=True)
    path = chain.parent / "public.der"
    with path.open("xb") as stream:
        stream.write(leaf)
    try:
        result = run("/usr/bin/openssl", "x509", "-inform", "DER", "-in", path, "-noout",
                     "-subject", "-nameopt", "sep_multiline,utf8,esc_ctrl")
        subject, = re.findall(r"^ +CN=([^\r\n]+)$", result, re.M)
        print("Identity label matches subject" if label == subject else
              "Identity label differs from subject", flush=True)
        print("Name diagnostic: " + name_difference(configured, subject, identifier, digest.hex()),
              flush=True)
        check_reference(path, result, label, subject)
    finally:
        path.unlink(missing_ok=True)


def identity_rows(listing):
    return re.findall(r'^\s*\d+\) ([a-fA-F0-9]{40}) "(.+)"$', listing, re.M)


def identity(listing, expected, team):
    identities = identity_rows(listing)
    # Use fixed diagnostics only. Never log the listing, names, team or fingerprint.
    errors = []
    if team != TEAM:
        errors.append("APPLE_TEAM_ID does not match the pinned team")
    if not identities:
        errors.append("APPLE_CERTIFICATE has no recognizable valid signing identity")
    elif len(identities) != 1:
        errors.append("APPLE_CERTIFICATE has multiple signing identities")
    else:
        actual = identities[0][1]
        if not actual.startswith("Developer ID Application: "):
            errors.append("APPLE_CERTIFICATE is not a Developer ID Application identity")
        elif not actual.endswith(f" ({TEAM})"):
            errors.append("APPLE_CERTIFICATE does not match the pinned team")
        if actual != expected:
            errors.append("APPLE_SIGNING_IDENTITY does not match the imported common name")
    for error in errors:
        print(error, flush=True)
    require(not errors, "expected one matching Developer ID Application identity")
    return identities[0][0]


class DistributionVerifier:
    def __init__(self, fingerprint):
        require(re.fullmatch("[0-9a-fA-F]{40}", fingerprint), "invalid signing fingerprint")
        self.fingerprint = fingerprint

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
        else:
            require(path.suffix == ".dmg" and f"Identifier={APP}.dmg" in details.splitlines(),
                    "wrong image identifier")

    def assess(self, path):
        self.signature(path)
        print("Checking ticket and Gatekeeper for " + path.suffix, flush=True)
        run("xcrun", "stapler", "validate", path)
        mode = (["-t", "execute"] if path.suffix == ".app" else
                ["-t", "open", "--context", "context:primary-signature"])
        result = run("spctl", "-a", "-vv", "--ignore-cache", "--no-cache", *mode, path)
        require("source=Notarized Developer ID" in result.splitlines(), "Gatekeeper rejected")


class DeveloperID(DistributionVerifier):
    def __init__(self, private, inputs, *, diagnose=False):
        for key in INPUTS:
            if not inputs.get(key):
                print("Missing required input " + key, flush=True)
                raise ValueError("missing Developer ID credentials")
        print("Preparing isolated keychain", flush=True)
        self.inputs = inputs
        self.private = private
        self.chain = private / "direct.keychain-db"
        password = secrets.token_hex(32)
        state = {key: read_setting(key) for key in KEYCHAIN_SETTINGS}
        require(len(state["default-keychain"]) == 1, "missing default keychain")
        snapshot = private.with_suffix(".state.json")
        with os.fdopen(os.open(snapshot, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as file:
            json.dump(state, file)
        run("security", "create-keychain", "-p", password, self.chain)
        run("security", "list-keychains", "-d", "user", "-s", self.chain)
        run("security", "set-keychain-settings", "-lut", "3600", self.chain)
        run("security", "unlock-keychain", "-p", password, self.chain)
        print("Importing APPLE_CERTIFICATE using APPLE_CERTIFICATE_PASSWORD", flush=True)
        p12 = private / "direct.p12"
        try:
            p12.write_bytes(base64.b64decode("".join(inputs["APPLE_CERTIFICATE"].split()), validate=True))
            run("security", "import", p12, "-k", self.chain, "-f", "pkcs12", "-x",
                "-P", inputs["APPLE_CERTIFICATE_PASSWORD"], "-T", "/usr/bin/codesign")
        finally:
            p12.unlink(missing_ok=True)
        print("Checking APPLE_SIGNING_IDENTITY and APPLE_TEAM_ID", flush=True)
        listing = run("security", "find-identity", "-v", "-p", "codesigning", self.chain)
        print("Signing identity lookup completed", flush=True)
        if diagnose:
            diagnose_name(listing, inputs["APPLE_SIGNING_IDENTITY"], self.chain)
        super().__init__(identity(listing, inputs["APPLE_SIGNING_IDENTITY"], inputs["APPLE_TEAM_ID"]))
        print("Developer ID Application identity and team matched", flush=True)
        run("security", "set-key-partition-list", "-S", "apple-tool:,apple:", "-s",
            "-k", password, self.chain)

    def seal(self, path):
        app = path.suffix == ".app"
        print("Developer ID signing and notarization " + path.suffix, flush=True)
        options = ["--options", "runtime"] if app else ["--identifier", APP + ".dmg"]
        run("codesign", "--force", "--sign", self.fingerprint, "--keychain", self.chain,
            "--timestamp", *options, path)
        print("Signature written " + path.suffix, flush=True)
        self.signature(path)
        print("Signature policy passed " + path.suffix, flush=True)
        submission = path
        if app:
            submission = self.private / "submission.zip"
            run("ditto", "-c", "-k", "--keepParent", path, submission)
        print("Submitting " + path.suffix + " with APPLE_ID, APPLE_PASSWORD and APPLE_TEAM_ID", flush=True)
        response = run("xcrun", "notarytool", "submit", submission, "--apple-id",
                       self.inputs["APPLE_ID"], "--team-id", TEAM, "--password",
                       self.inputs["APPLE_PASSWORD"], "--output-format", "json", "--wait",
                       "--timeout", "20m", timeout=1300)
        require(json.loads(response)["status"] == "Accepted", "notarization rejected")
        print("Accepted " + path.suffix + ". Stapling ticket.", flush=True)
        run("xcrun", "stapler", "staple", path)
        if not app:
            self.assess(path)  # The app is assessed by package_signed before creating either asset.


def interrupt(*_):
    raise InterruptedError()


def main():
    tag, _ = authorize(os.environ, artifact=os.environ.get("GITHUB_JOB") == "direct-artifact")
    require(sys.platform == "darwin" and os.uname().machine == "arm64", "expected Apple Silicon")
    root = Path(os.environ["RUNNER_TEMP"]).resolve()
    private = root / "direct-private"
    require(not private.is_symlink(), "unsafe signing directory")
    inputs = {key: os.environ.pop(key, "") for key in INPUTS}
    diagnose = (os.environ.get("GITHUB_JOB") == "direct-artifact" and
                os.environ["GITHUB_REF"] == "refs/heads/fancy2110/wt-mac-direct-032")
    home = os.environ["HOME"]
    os.environ.clear()
    os.environ.update(PATH="/usr/bin:/bin:/usr/sbin:/sbin", LC_ALL="C", HOME=home, TMPDIR=str(root) + "/")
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
        signer = DeveloperID(private, inputs, diagnose=diagnose)
        signer.seal(app)
        package_signed(app, output, version, signer)
    finally:
        cleanup(private)
    print("Developer ID application and DMG passed. Temporary keychain removed.")


def report_failure(failure):
    # Only static labels may leave the signing step. Never print tool output or arguments.
    if isinstance(failure, (subprocess.CalledProcessError, subprocess.TimeoutExpired)):
        cmd = failure.cmd
        for tool in ("security", "codesign", "ditto", "notarytool", "stapler", "spctl", "hdiutil"):
            if cmd[0] == tool or (cmd[0] == "xcrun" and cmd[1] == tool):
                print("Failed tool " + tool, flush=True)
                break
        output = failure.output or b""
        if isinstance(output, bytes):
            for term, category in [(b"errSecInternalComponent", "key access"),
                                   (b"no identity found", "identity lookup"),
                                   (b"unable to build chain", "trust chain"),
                                   (b"invalid trust settings", "trust settings"),
                                   (b"timestamp service", "timestamp service"),
                                   (b"resource fork", "resource metadata"),
                                   (b"not satisfied", "signature requirement"),
                                   (b"interaction is not allowed", "interaction"),
                                   (b"HTTP status code: 401", "authentication"), (b"HTTP status code: 403", "authorization")]:
                if term in output:
                    print("Failure category " + category, flush=True)
                    break
    elif isinstance(failure, ValueError):
        for label in ("missing team or timestamp", "app identifier or hardened runtime",
                      "wrong image identifier", "notarization rejected", "Gatekeeper rejected",
                      "signing cleanup failed", "unexpected public bundle contents",
                      "signed app contents or permissions changed"):
            if failure.args == (label,):
                print("Rejected " + label, flush=True)
                break


if __name__ == "__main__":
    try:
        main()
    except BaseException as failure:
        if sys.argv[1:] == ["sign"]:
            report_failure(failure)
        sys.exit("Direct distribution failed. No fallback or draft upload.")
