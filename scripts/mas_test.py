"""Synthetic policy tests. No Keychain, profiles, network or signing credentials."""
from datetime import datetime, timedelta
import base64
import struct
import zlib
from pathlib import Path
import plistlib
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import sign_mas as mas
from verify_macos import DEV_ID_NE, ICON


def profile(identifier):
    now = datetime.now()
    return {
        "TeamIdentifier": [mas.TEAM], "ApplicationIdentifierPrefix": [mas.TEAM],
        "CreationDate": now - timedelta(days=1), "ExpirationDate": now + timedelta(days=1),
        "Platform": ["OSX"], "DeveloperCertificates": [b"fixture"],
        "Entitlements": {mas.APP_ID: mas.TEAM + "." + identifier, mas.TEAM_ID: mas.TEAM,
                         mas.NE: [mas.MAS_NE, "some-other-provider"], mas.GROUPS: [mas.GROUP],
                         mas.INSTALL: True, "keychain-access-groups": ["unused"]},
    }


class Policy(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "darwin", "macOS codesign")
    def test_inline_requirements(self):
        mas.verify_code("/usr/bin/true", "anchor apple")
        with self.assertRaises(subprocess.CalledProcessError) as failure:
            mas.verify_code("/usr/bin/true", f'identifier "{mas.APP}"')
        self.assertEqual(failure.exception.returncode, 3)  # requirement mismatch, not a file error

    def test_minimal_claims(self):
        for identifier in (mas.APP, mas.EXTENSION):
            rights = mas.rights_for(profile(identifier), identifier, b"fixture")
            self.assertIs(rights[mas.SANDBOX], True)
            self.assertEqual(rights[mas.NE], ["content-filter-provider"])
            self.assertEqual(mas.INSTALL in rights, identifier == mas.APP)
            self.assertNotIn("keychain-access-groups", rights)

    def test_wrong_profile(self):
        for key, value in [("TeamIdentifier", ["wrong"]), ("ApplicationIdentifierPrefix", ["wrong"]),
                           ("Platform", ["iOS"]), ("ProvisionsAllDevices", True),
                           ("ProvisionedDevices", []), ("DeveloperCertificates", [b"wrong"]),
                           ("ExpirationDate", datetime(2000, 1, 1)), ("CreationDate", datetime.max)]:
            invalid = profile(mas.APP)
            invalid[key] = value
            with self.subTest(key=key), self.assertRaises(mas.Rejected):
                mas.rights_for(invalid, mas.APP, b"fixture")

    def test_wrong_grants(self):
        for key, value in [(mas.APP_ID, mas.TEAM + ".*"), (mas.APP_ID, mas.TEAM + "." + mas.EXTENSION),
                           (mas.TEAM_ID, "wrong"), (mas.GROUPS, ["group.wrong"]),
                           (mas.NE, [DEV_ID_NE]), (mas.NE, mas.MAS_NE), (mas.INSTALL, False),
                           (mas.SANDBOX, False), ("com.apple.security.get-task-allow", True)]:
            invalid = profile(mas.APP)
            invalid["Entitlements"][key] = value
            with self.subTest(key=key), self.assertRaises(mas.Rejected):
                mas.rights_for(invalid, mas.APP, b"fixture")

    @patch.object(mas, "stage")
    @patch.object(mas, "run")
    def test_installer(self, run, _stage):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        pkg = Path(folder.name) / "sample.pkg"
        def write_package(cert):
            leaf = base64.b64encode(cert).decode()
            xml = (f'<xar><toc><signature><KeyInfo xmlns="http://www.w3.org/2000/09/xmldsig#">'
                   f'<X509Data><X509Certificate>{leaf}</X509Certificate></X509Data>'
                   '</KeyInfo></signature></toc></xar>').encode()
            toc = zlib.compress(xml)
            pkg.write_bytes(struct.pack(">4sHHQQI", b"xar!", 28, 1, len(toc), len(xml), 1) + toc)
        write_package(b"leaf")
        name = "3rd Party Mac Developer Installer: Example"
        signature = ("Status: signed by a developer certificate issued by Apple for distribution\n"
                     f"  1. {name}\n"
                     "  2. Apple Worldwide Developer Relations Certification Authority\n"
                     "  3. Apple Root CA\n")
        installer = ("id", name, b"leaf")
        mas.verify_installer(signature, installer, "verifier", pkg)
        run.assert_called_once_with("verifier", "installer", data=b"leaf")
        submission = signature.replace("for distribution", "(Development)")
        mas.verify_installer(submission, installer, "verifier", pkg)
        write_package(b"wrong")
        with self.assertRaises(mas.Rejected):
            mas.verify_installer(submission, installer, "verifier", pkg)
        write_package(b"leaf")
        for invalid in [signature.replace(name, "Developer ID"),
                        signature.replace("for distribution", "(untrusted)")]:
            with self.assertRaises(mas.Rejected):
                mas.verify_installer(invalid, installer, "verifier", pkg)
        run.side_effect = subprocess.CalledProcessError(22, "verifier")
        with self.assertRaises(mas.Rejected):
            mas.verify_installer(submission, installer, "verifier", pkg)

    def test_missing_secret(self):
        with patch.dict(mas.os.environ, {}, clear=True), patch.object(mas, "stage") as log:
            with self.assertRaises(ValueError):
                mas.read_inputs()
            log.assert_called_once_with("missing QIANLIER_MAC_APP_P12_BASE64")

    def test_refuse_links(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "link").symlink_to("elsewhere")
            with self.assertRaises(mas.Rejected):
                mas.manifest(root)

    @patch("verify_macos.check_arm64")
    def test_staging_host_icon_only(self, _arch):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "build/Qianlier.app"
            (root / "private").mkdir()
            for base, identifier, binary in mas.ITEMS:
                contents = source / base / "Contents"
                (contents / "MacOS").mkdir(parents=True)
                (contents / "MacOS" / binary).touch()
                info = dict(CFBundleIdentifier=identifier, CFBundleExecutable=binary,
                            CFBundleVersion="1", CFBundleShortVersionString="1.0",
                            LSMinimumSystemVersion=mas.MINIMUM)
                if identifier == mas.APP:
                    info.update(CFBundleIconFile=mas.APP_ICON.name, CFBundlePackageType="APPL",
                                NSSystemExtensionUsageDescription="test")
                else:
                    info.update(CFBundlePackageType="SYSX", NetworkExtension={
                        "NEMachServiceName": mas.GROUP + "." + mas.EXTENSION,
                        "NEProviderClasses": {
                            "com.apple.networkextension.filter-data": mas.PROVIDER + ".FilterDataProvider",
                            "com.apple.networkextension.filter-packet": mas.PROVIDER + ".PacketCaptureProvider"}})
                (contents / "Info.plist").write_bytes(plistlib.dumps(info))
            with self.assertRaisesRegex(mas.Rejected, "extra inputs"):
                mas.prepare(root, 5)
            icon = source / mas.APP_ICON
            icon.parent.mkdir()
            icon.write_bytes(ICON.read_bytes())
            extra = icon.with_name("Other.icns")
            extra.touch()
            with self.assertRaisesRegex(mas.Rejected, "extra inputs"):
                mas.prepare(root, 5)
            extra.unlink()
            app = mas.prepare(root, 5)
            self.assertEqual((app / mas.APP_ICON).stat().st_mode & 0o777, 0o644)
            (app / mas.APP_ICON).write_bytes(b"corrupt")
            with self.assertRaisesRegex(ValueError, "icon resource"):
                mas.check_mas_layout(app)

    def test_metadata_and_payload(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "input"
            (app / "Contents").mkdir(parents=True)
            info = plistlib.dumps(dict(CFBundleVersion="5", CFBundleShortVersionString="1.0"))
            (app / "Contents/Info.plist").write_bytes(info)
            expanded = root / "expanded"
            component = expanded / (mas.APP + ".pkg")
            target = component / "Payload/Qianlier.app"
            (target / "Contents").mkdir(parents=True)
            (target / "Contents/Info.plist").write_bytes(info)
            (component / "Bom").touch()
            bundle = (f'<bundle id="{mas.APP}" path="Qianlier.app" '
                      'CFBundleVersion="5" CFBundleShortVersionString="1.0"/>')
            (expanded / "Distribution").write_text(
                f'<dist><product id="{mas.APP}" version="1.0"/><options hostArchitectures="arm64"/>'
                f'<os-version min="15.0"/>{bundle}<pkg-ref id="{mas.APP}">#{component.name}</pkg-ref></dist>')
            package = component / "PackageInfo"
            package.write_text(f'<pkg-info identifier="{mas.APP}" version="1.0" '
                               f'install-location="/Applications">{bundle}</pkg-info>')
            self.assertEqual(mas.payload(expanded, app), target)
            (target / "extra").touch()
            with self.assertRaises(mas.Rejected):
                mas.payload(expanded, app)
            (target / "extra").unlink()
            package.write_text(package.read_text().replace("/Applications", "/tmp"))
            with self.assertRaises(mas.Rejected):
                mas.payload(expanded, app)


if __name__ == "__main__":
    unittest.main()
