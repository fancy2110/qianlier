"""Ephemeral Mac App Store validation. No publishing or local signing interface."""
import base64
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import secrets
import shlex
import shutil
import signal
import ssl
import struct
import subprocess
import sys
import xml.etree.ElementTree as ET
import zlib

# Invoked with -I. Load only the pinned checkout's modules alongside the stdlib.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify_macos import (APP, APP_ICON, DESKTOP, EXTENSION, EXT_PATH, GROUP, MAS_NE,
                          MINIMUM, PROVIDER, check_icon_seal, check_mas_layout)

TEAM = "A54YRR8B6N"
APP_ID = "com.apple.application-identifier"
TEAM_ID = "com.apple.developer.team-identifier"
NE = "com.apple.developer.networking.networkextension"
INSTALL = "com.apple.developer.system-extension.install"
GROUPS = "com.apple.security.application-groups"
SANDBOX = "com.apple.security.app-sandbox"
PROFILE = "Contents/embedded.provisionprofile"
ITEMS = [(EXT_PATH, EXTENSION, PROVIDER), (Path("."), APP, DESKTOP)]
IDENTITIES = {
    "APP": ("3rd Party Mac Developer Application", "Apple Distribution", "Mac App Distribution"),
    "INSTALLER": ("3rd Party Mac Developer Installer", "Mac Installer Distribution"),
}
SECRET_NAMES = ["QIANLIER_MAC_" + role + "_" + suffix
                for role in IDENTITIES for suffix in ("P12_BASE64", "P12_PASSWORD")]
SECRET_NAMES += ["QIANLIER_MAC_APP_PROFILE_BASE64", "QIANLIER_MAC_EXTENSION_PROFILE_BASE64"]


class Rejected(Exception):
    """Only static policy labels are safe to report."""


def require(condition, label):
    if not condition:
        raise Rejected(label)


def run(*args, data=None):
    # Never stream tool output or format exceptions (they can contain argv or private data).
    return subprocess.run(args, input=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          check=True, timeout=90).stdout


def stage(label):
    print("MAS | " + label, flush=True)


def rights_for(profile, identifier, certificate):
    now = datetime.now(timezone.utc).replace(tzinfo=None)
    require(profile["Platform"] in (["OSX"], ["macOS"]) and
            "ProvisionedDevices" not in profile and "ProvisionsAllDevices" not in profile
            and profile["CreationDate"] <= now < profile["ExpirationDate"], "channel or dates")
    require(profile["TeamIdentifier"] == [TEAM] and
            profile["ApplicationIdentifierPrefix"] == [TEAM], "team or prefix")
    require(isinstance(profile["DeveloperCertificates"], list)
            and certificate in profile["DeveloperCertificates"], "certificate")
    grants = profile["Entitlements"]
    expected_id = TEAM + "." + identifier
    require(grants[APP_ID] == expected_id and grants[TEAM_ID] == TEAM
            and grants.get("application-identifier", expected_id) == expected_id,
            "profile identifier")
    require(all(grants.get(key, False) is False for key in
                ("get-task-allow", "com.apple.security.get-task-allow")), "debugging")
    require(isinstance(grants[GROUPS], list) and GROUP in grants[GROUPS], "group")
    require(isinstance(grants[NE], list) and MAS_NE in grants[NE], "content filter")
    # Sandbox entitlements are unrestricted on macOS. They can be absent from
    # the profile, but must be enabled on both actual signatures.
    rights = {APP_ID: expected_id, TEAM_ID: TEAM, GROUPS: [GROUP], NE: [MAS_NE], SANDBOX: True}
    if identifier == APP:
        require(grants[INSTALL] is True, "system extension install")
        rights.update({INSTALL: True, "com.apple.security.network.client": True,
                       "com.apple.security.network.server": True})
    else:
        require(identifier == EXTENSION, "unknown component")
    for key in rights:
        if key.startswith("com.apple.security.") and key != GROUPS:
            require(grants.get(key, True) is True, "sandbox")
    return rights


def identity(keychain, role):
    policy = ["-p", "codesigning"] if role == "APP" else []
    listing = run("security", "find-identity", "-v", *policy, keychain).decode()
    identities = re.findall(r'^\s*\d+\) ([A-Fa-f0-9]{40}) "(.+)"$', listing, re.M)
    matches = [(fingerprint, name) for fingerprint, name in identities
               if name.startswith(tuple(prefix + ": " for prefix in IDENTITIES[role]))]
    require(len(matches) == 1, "missing or ambiguous private key")
    fingerprint, name = matches[0]
    pem = run("security", "find-certificate", "-a", "-p", keychain).decode()
    certs = [ssl.PEM_cert_to_DER_cert(c) for c in re.findall(
        r"-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----", pem, re.S)]
    cert, = [c for c in certs if hashlib.sha1(c).hexdigest() == fingerprint.lower()]
    subject = run("openssl", "x509", "-inform", "DER", "-noout", "-subject",
                  "-nameopt", "RFC2253", data=cert).decode()
    require(re.search(r"\bOU=" + TEAM + r"(?:,|$)", subject), "certificate team")
    return fingerprint, name, cert


def keychain_state():
    return {key: shlex.split(run("security", key, "-d", "user").decode())
            for key in ("list-keychains", "default-keychain")}


def import_keys(work, inputs):
    keychain = work / "sign.keychain-db"
    password = secrets.token_hex(32)
    state = keychain_state()
    require(len(state["default-keychain"]) == 1, "default keychain")
    (work / "state.json").write_text(json.dumps(state))
    run("security", "create-keychain", "-p", password, keychain)
    run("security", "list-keychains", "-d", "user", "-s", keychain)
    run("security", "set-keychain-settings", "-lut", "900", keychain)
    run("security", "unlock-keychain", "-p", password, keychain)
    for role, tool in [("APP", "codesign"), ("INSTALLER", "productbuild")]:
        stage(role + " P12 import and identity check")
        prefix = "QIANLIER_MAC_" + role + "_P12_"
        p12 = work / (role + ".p12")
        p12.write_bytes(inputs[prefix + "BASE64"])
        run("security", "import", p12, "-k", keychain, "-f", "pkcs12", "-x",
            "-P", inputs[prefix + "PASSWORD"], "-T", "/usr/bin/" + tool)
        p12.unlink()
        identity(keychain, role)
    stage("both valid private-key identities found")
    run("security", "set-key-partition-list", "-S", "apple-tool:,apple:", "-s",
        "-k", password, keychain)
    app = identity(keychain, "APP")
    installer = identity(keychain, "INSTALLER")
    require(app[0] != installer[0], "reused identity")
    return keychain, app, installer


def cleanup(work):
    if not work.exists():
        return
    state_file = work / "state.json"
    keychain = work / "sign.keychain-db"
    try:
        if state_file.exists():
            state = json.loads(state_file.read_text())
            try:
                if keychain.exists():
                    run("security", "delete-keychain", keychain)
            finally:
                for key, value in state.items():
                    run("security", key, "-d", "user", "-s", *value)
                require(keychain_state() == state, "keychain restore failed")
    finally:
        shutil.rmtree(work)
    stage("private files removed and keychain state checked")


def manifest(root):
    result = {}
    for path in root.rglob("*"):
        require(not path.is_symlink() and (path.is_file() or path.is_dir()), "special file")
        result[path.relative_to(root)] = hashlib.sha256(path.read_bytes()).digest() if path.is_file() else None
    return result


def prepare(root, build_number):
    # Copy only regular input files, never preserve links, ACLs or xattrs.
    source = root / "build/Qianlier.app"
    app = root / "private/Qianlier.app"
    require(not source.is_symlink() and not (root / "build").is_symlink(), "unsafe build root")
    expected = {base / "Contents" / name for base, _, binary in ITEMS
                for name in ("Info.plist", "MacOS/" + binary)}
    expected.add(APP_ICON)
    require({p for p, digest in manifest(source).items() if digest} == expected, "extra inputs")
    app.mkdir()
    for relative in expected:
        output = app / relative
        output.parent.mkdir(parents=True, exist_ok=True)
        data = (source / relative).read_bytes()
        if relative.name == "Info.plist":
            info = plistlib.loads(data)
            info["CFBundleVersion"] = str(build_number)
            data = plistlib.dumps(info)
        output.write_bytes(data)
    for path in [app, *app.rglob("*")]:
        path.chmod(0o644 if path.name == "Info.plist" or path == app / APP_ICON else 0o755)
    check_mas_layout(app)
    return app


def sign(app, work, inputs, keychain, signer):
    policies = {}
    for base, identifier, _ in ITEMS:
        role = "APP" if identifier == APP else "EXTENSION"
        profile = inputs["QIANLIER_MAC_" + role + "_PROFILE_BASE64"]
        stage(role + " profile CMS and Apple trust")
        try:
            decoded = plistlib.loads(run(work / "cms", data=profile))
        except subprocess.CalledProcessError as error:
            reason = {10: "policy unavailable", 11: "invalid envelope", 12: "signature",
                      13: "Apple macOS profile trust", 14: "missing payload"}
            raise Rejected("CMS " + reason.get(error.returncode, "decoder")) from None
        stage(role + " profile channel, dates, identity and grants")
        rights = rights_for(decoded, identifier, signer[2])
        policies[identifier] = (profile, rights)
        (app / base / PROFILE).write_bytes(profile)
    stage("both distribution profiles matched the app identity and capabilities")
    for base, identifier, _ in ITEMS:
        rights = work / "rights.plist"
        rights.write_bytes(plistlib.dumps(policies[identifier][1]))
        run("codesign", "--force", "--sign", signer[0], "--keychain", keychain,
            "--options", "runtime", "--generate-entitlement-der", "--timestamp=none",
            "--entitlements", rights, app / base)
        stage(("host" if identifier == APP else "system extension") + " signed")
    return policies


def verify_code(bundle, requirement):
    # A bare -R argument denotes a path. The leading "=" means inline source.
    run("codesign", "--verify", "--strict", "--all-architectures", "-R=" + requirement, bundle)


def verify_app(app, policies, signer, work):
    check_mas_layout(app)
    check_icon_seal(app)
    for base, identifier, _ in ITEMS:
        bundle = app / base
        profile, rights = policies[identifier]
        require((bundle / PROFILE).read_bytes() == profile, "embedded profile changed")
        stage(("host" if identifier == APP else "SYSX") + " strict signature check")
        verify_code(bundle, f'anchor apple generic and identifier "{identifier}" '
                    f'and certificate leaf[subject.OU] = "{TEAM}"')
        stage("leaf, team, runtime and entitlements check")
        prefix = work / "leaf"
        run("codesign", "-d", "--extract-certificates=" + str(prefix), bundle)
        leaf = work / "leaf0"
        require(leaf.read_bytes() == signer[2], "wrong signing leaf")
        leaf.unlink()
        detail = subprocess.run(["codesign", "-dvvv", bundle], capture_output=True,
                                check=True, timeout=30).stderr.decode()
        require("TeamIdentifier=" + TEAM in detail.splitlines() and
                re.search(r"flags=.*\bruntime\b", detail), "team or hardened runtime")
        actual = plistlib.loads(run("codesign", "-d", "--entitlements", "-", "--xml", bundle))
        require(plistlib.dumps(actual) == plistlib.dumps(rights), "signed entitlements")
    stage("host and SYSX arm64, strict Apple signatures, profiles and exact rights verified")


def check_package_leaf(pkg, expected):
    # Only read the small signed XAR table of contents after pkgutil has
    # authenticated the package. Do not parse a display-formatted fingerprint.
    with pkg.open("rb") as stream:
        magic, offset, version, size, length, _ = struct.unpack(">4sHHQQI", stream.read(28))
        require(magic == b"xar!" and version == 1 and offset >= 28 and
                0 < size <= 1024 * 1024 and 0 < length <= 4 * 1024 * 1024, "XAR header")
        stream.seek(offset)
        decoder = zlib.decompressobj()
        xml = decoder.decompress(stream.read(size), length + 1)
        require(decoder.eof and not decoder.unused_data and len(xml) == length, "XAR table")
    toc = ET.fromstring(xml).find("toc")
    signatures = toc.findall("signature")
    require(len(signatures) == 1, "missing or ambiguous XAR signature")
    for signature in signatures + toc.findall("x-signature"):
        certificates = signature.findall("{*}KeyInfo/{*}X509Data/{*}X509Certificate")
        if signature.tag == "x-signature" and not certificates:
            # Extended CMS signatures can carry their own chain inside CMS.
            continue
        require(certificates and certificates[0].text, "missing installer certificate")
        leaf = base64.b64decode("".join(certificates[0].text.split()), validate=True)
        require(leaf == expected, "installer certificate mismatch")


def verify_installer(output, installer, verifier, pkg):
    _, name, cert = installer
    # Pre-submission MAS packages can be labelled "(Development)" by pkgutil.
    # Pin the installer certificate policy and match the actual package leaf.
    try:
        run(verifier, "installer", data=cert)
    except subprocess.CalledProcessError:
        raise Rejected("MacDistributionInstaller certificate policy") from None
    stage("Apple MacDistributionInstaller trust policy verified")
    require(re.search(r"^\s*Status: signed by a (?:certificate trusted by macOS|"
                      r"developer certificate issued by Apple (?:for distribution|\(Development\)))\s*$",
                      output, re.M), "untrusted installer")
    stage("pkgutil signature status verified")
    require(re.search(r"^\s*1\. " + re.escape(name) + r"\s*$", output, re.M)
            and "Apple Root CA" in output and "Worldwide Developer Relations" in output,
            "installer chain")
    check_package_leaf(pkg, cert)


def payload(expanded, app):
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    version = info["CFBundleShortVersionString"]
    component = expanded / (APP + ".pkg")
    require(set(expanded.iterdir()) == {component, expanded / "Distribution"} and
            {p.name for p in component.iterdir()} == {"Bom", "PackageInfo", "Payload"},
            "unexpected components or scripts")
    distribution = ET.parse(expanded / "Distribution")
    package = ET.parse(component / "PackageInfo").getroot()
    require(distribution.find("product").attrib == {"id": APP, "version": version}
            and distribution.find("options").get("hostArchitectures") == "arm64"
            and distribution.find(".//os-version").get("min") == MINIMUM
            and distribution.find("script") is None
            and {ref.get("id") for ref in distribution.findall(".//pkg-ref")} == {APP}
            and [ref.text.strip() for ref in distribution.findall(".//pkg-ref")
                 if ref.text and ref.text.strip()] == ["#" + component.name]
            and package.get("identifier") == APP and package.get("version") == version
            and package.get("install-location") == "/Applications"
            and package.find("scripts") is None, "package metadata")
    for bundle in (distribution.find(".//bundle"), package.find("bundle")):
        require(bundle.get("id") == APP and bundle.get("path") in ("Qianlier.app", "./Qianlier.app")
                and bundle.get("CFBundleVersion") == info["CFBundleVersion"]
                and bundle.get("CFBundleShortVersionString") == version, "package bundle")
    target = component / "Payload/Qianlier.app"
    require(list(target.parent.iterdir()) == [target] and not target.is_symlink()
            and manifest(app) == manifest(target), "package contents changed")
    return target


def validate(root, inputs):
    work = root / "private"
    app = work / "Qianlier.app"
    check_mas_layout(app)
    keychain, signer, installer = import_keys(work, inputs)
    policies = sign(app, work, inputs, keychain, signer)
    verify_app(app, policies, signer, work)
    pkg = work / "Qianlier.pkg"
    require(not os.path.lexists(pkg), "existing package")
    run("productbuild", "--sign", installer[1], "--keychain", keychain,
        "--component", app, "/Applications", pkg)
    stage("productbuild completed")
    verify_installer(run("pkgutil", "--check-signature", pkg).decode(), installer, work / "cms", pkg)
    stage("Installer Distribution leaf and trusted package chain verified")
    expanded = work / "expanded"
    run("pkgutil", "--expand-full", pkg, expanded)
    unpacked = payload(expanded, app)
    version = plistlib.loads((unpacked / "Contents/Info.plist").read_bytes())["CFBundleShortVersionString"]
    stage("package metadata and byte-for-byte payload verified for " + version)
    verify_app(unpacked, policies, signer, work)
    return hashlib.sha256(pkg.read_bytes()).hexdigest()


def read_inputs():
    inputs = {}
    for key in SECRET_NAMES:
        value = os.environ.pop(key, "")
        if not value:
            stage("missing " + key)
            raise ValueError()
        try:
            inputs[key] = (base64.b64decode("".join(value.split()), validate=True)
                           if key.endswith("_BASE64") else value)
            require(inputs[key], "empty material")
        except (ValueError, Rejected):
            stage("invalid " + key)
            raise
    return inputs


def interrupt(*_):
    raise InterruptedError()


def main():
    os.umask(0o077)
    require(sys.platform == "darwin" and os.getenv("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.getenv("GITHUB_EVENT_NAME") == "workflow_dispatch"
            and os.getenv("GITHUB_REPOSITORY_ID") == "1358044390"
            and os.getenv("GITHUB_ACTOR_ID") == "708841"
            and os.getenv("GITHUB_TRIGGERING_ACTOR") == "fancy2110"
            and os.getenv("GITHUB_REF") == "refs/heads/fancy2110/wt-gpui-mas-sign"
            and os.getenv("RUNNER_DEBUG") != "1", "untrusted context")
    root = Path(os.environ["RUNNER_TEMP"]).resolve() / "qianlier-mas"
    work = root / "private"
    require(not root.is_symlink() and not work.is_symlink(), "unsafe directory")
    os.environ["PATH"] = "/usr/bin:/bin:/usr/sbin:/sbin"
    os.environ["LC_ALL"] = "C"
    if sys.argv[1:] == ["cleanup"]:
        cleanup(work)
        return
    if sys.argv[1:] == ["prepare"]:
        prepare(root, int(os.environ["GITHUB_RUN_NUMBER"]) + 4)
        stage("isolated GPUI and Swift inputs checked")
        return
    require(sys.argv[1:] == ["sign"], "unknown mode")
    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, interrupt)
    try:
        inputs = read_inputs()
        os.environ["TMPDIR"] = str(work) + "/"
        os.chdir(work)
        digest = validate(root, inputs)
    finally:
        os.chdir(root)
        cleanup(work)
    stage("verified PKG SHA-256 " + digest)


if __name__ == "__main__":
    try:
        main()
    except BaseException as failure:
        if isinstance(failure, Rejected):
            stage("rejected " + str(failure))
        if isinstance(failure, (subprocess.CalledProcessError, subprocess.TimeoutExpired)):
            tool = Path(failure.cmd[0]).name
            if tool in {"security", "cms", "openssl", "codesign", "productbuild", "pkgutil"}:
                stage(tool + " rejected operation")
        sys.exit("MAS validation failed (details withheld)")
