"""Offline release policy tests. No credentials, remote calls, builds or mounts."""
import base64
import hashlib
import json
import os
from pathlib import Path
import plistlib
import shlex
import subprocess
import sys
import tempfile
import unittest
import zipfile
from unittest.mock import Mock, patch

import direct_artifact as artifact
import package_macos as mac
import release_draft as draft
import sign_direct as direct

SHA = "a" * 40
TAG = "v1.2.3"


class Release(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_mount_failure_cleanup(self):
        with patch.object(Path, "is_mount", side_effect=[True, True, False]), \
             patch.object(os, "statvfs", return_value=Mock(f_flag=os.ST_RDONLY)), \
             patch.object(subprocess, "run") as run, self.assertRaisesRegex(ValueError, "bad app"):
            with mac.mounted("sample.dmg", True) as root:
                raise ValueError("bad app")
        self.assertIn("-readonly", run.call_args_list[0].args[0])
        run.assert_called_with(["hdiutil", "detach", "-quiet", root], check=True)
        self.assertFalse(root.exists())

    def test_wrong_volume_link_or_extra_payload(self):
        info = dict(VolumeName="Qianlier", FilesystemName="HFS+", WritableVolume=False,
                    WritableMedia=False)
        link = self.root / "Applications"
        link.symlink_to("/tmp")
        with patch.object(subprocess, "check_output", return_value=plistlib.dumps(info)), \
             self.assertRaisesRegex(ValueError, "shortcut"):
            mac.check_volume(self.root)
        link.unlink()
        link.symlink_to("/Applications")
        (self.root / "extra").touch()
        with patch.object(subprocess, "check_output", side_effect=[plistlib.dumps(info), b"1"]), \
             patch.object(mac.filecmp, "cmp", return_value=True), \
             self.assertRaisesRegex(ValueError, "contents"):
            mac.check_volume(self.root)

    def test_dispatch_boundary(self):
        env = dict(RELEASE_TAG=TAG, CANDIDATE_SHA=SHA, GITHUB_SHA=SHA,
                   GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REPOSITORY=draft.REPO,
                   GITHUB_REPOSITORY_ID="1358044390", GITHUB_ACTOR_ID="708841",
                   GITHUB_TRIGGERING_ACTOR="fancy2110", GITHUB_REF="refs/heads/main",
                   RUNNER_ENVIRONMENT="github-hosted")
        self.assertEqual(draft.authorize(env), (TAG, SHA))
        for key in env.keys() | {"RUNNER_DEBUG"}:
            with self.subTest(key=key), self.assertRaises(ValueError):
                draft.authorize({**env, key: "1"})
        for tag in ("v1.2", "1.2.3", "v01.2.3", "v1.2.3/other", "v1.2.3\n"):
            with self.assertRaises(ValueError):
                draft.authorize({**env, "RELEASE_TAG": tag})

    def test_artifact_dispatch_is_separate_from_draft(self):
        env = dict(RELEASE_TAG="v0.3.2", CANDIDATE_SHA=SHA, GITHUB_SHA=SHA,
                   GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REPOSITORY=draft.REPO,
                   GITHUB_REPOSITORY_ID="1358044390", GITHUB_ACTOR_ID="708841",
                   GITHUB_TRIGGERING_ACTOR="fancy2110", GITHUB_JOB="direct-artifact",
                   GITHUB_REF="refs/heads/fancy2110/wt-mac-direct-032", RUNNER_ENVIRONMENT="github-hosted")
        self.assertEqual(draft.authorize(env, artifact=True), ("v0.3.2", SHA))
        with self.assertRaises(ValueError):
            draft.authorize(env)
        for change in [dict(RELEASE_TAG=TAG), dict(GITHUB_JOB="macos-draft"), dict(RUNNER_DEBUG="1"),
                       dict(GITHUB_REF="refs/tags/v0.3.2"), dict(GITHUB_ACTOR_ID="123"),
                       dict(GITHUB_TRIGGERING_ACTOR="other"), dict(GITHUB_SHA="b" * 40),
                       dict(GITHUB_REPOSITORY="other/qianlier"), dict(GITHUB_EVENT_NAME="push")]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                draft.authorize({**env, **change}, artifact=True)

    def test_published_artifact_provenance(self):
        ref = {"object": dict(type="tag", sha="b" * 40)}
        target = {"object": dict(type="commit", sha=artifact.COMMIT)}
        asset = dict(name=artifact.ZIP, id=937727748, state="uploaded", digest="sha256:" + artifact.SHA256)
        release = dict(id=496790264, tag_name=artifact.TAG, published_at="now", draft=False, assets=[asset])
        with patch.object(artifact, "api", side_effect=[ref, target, release]):
            artifact.check_source()
        for change in [dict(draft=True), dict(id=42), dict(tag_name=TAG), dict(assets=[]),
                       dict(assets=[asset, asset]), dict(assets=[{**asset, "digest": "wrong"}]),
                       dict(assets=[{**asset, "id": 42}])]:
            with patch.object(artifact, "api", side_effect=[ref, target, {**release, **change}]), \
                 self.assertRaises(ValueError):
                artifact.check_source()
        with patch.object(artifact, "api", side_effect=[ref, {"object": dict(type="commit", sha=SHA)}]), \
             self.assertRaises(ValueError):
            artifact.check_source()

    def test_artifact_extracts_only_pinned_binary(self):
        archive = self.root / artifact.ZIP
        info = dict(CFBundleVersion=artifact.VERSION, CFBundleShortVersionString=artifact.VERSION,
                    CFBundleIconFile=mac.APP_ICON.name, CFBundleExecutable=mac.DESKTOP)
        with zipfile.ZipFile(archive, "w") as z:
            z.writestr("Qianlier.app/" + str(mac.PLIST), plistlib.dumps(info))
            z.writestr("Qianlier.app/" + str(mac.BINARY), b"sample")
            z.writestr("Qianlier.app/" + str(mac.APP_ICON), mac.ICON.read_bytes())
            z.writestr("../unexpected", b"unused")
        with self.assertRaisesRegex(ValueError, "digest"):
            artifact.stage_binary(archive, self.root)
        dest = self.root / "direct-input"
        self.assertFalse(dest.exists())
        with patch.object(artifact, "SHA256", hashlib.sha256(archive.read_bytes()).hexdigest()):
            artifact.stage_binary(archive, self.root)
        self.assertEqual(list(dest.iterdir()), [dest / mac.DESKTOP])
        self.assertEqual((dest / mac.DESKTOP).read_bytes(), b"sample")
        self.assertFalse((self.root / "unexpected").exists())

    def test_artifact_manifest_bound_to_signing_job(self):
        dmg, tar, manifest = [self.root / n for n in draft.names(artifact.VERSION)]
        dmg.write_bytes(b"image")
        tar.write_bytes(b"archive")
        manifest.write_text(mac.checksums(dmg, tar))
        original = artifact.manifest_digest(self.root)
        dmg.write_bytes(b"replacement")
        manifest.write_text(mac.checksums(dmg, tar))
        with patch.object(artifact, "run") as run, self.assertRaisesRegex(ValueError, "digest"):
            artifact.verify_download(self.root, original)
        run.assert_not_called()

    def test_direct_notes_and_changelog(self):
        version = TAG[1:]
        notes = f"# Qianlier {version}\nDeveloper ID\n" + "\n".join(draft.names(version))
        heading = f"## [{version}]"
        with patch.object(Path, "read_text", side_effect=[notes, heading]):
            self.assertEqual(draft.notes_for(version), notes)
        for text, log in [(notes.replace(version, version + "0", 1), heading),
                          (notes.replace("Developer ID", "ad hoc"), heading), (notes, ""),
                          (notes.replace("SHA256SUMS-macos.txt", "SHA256SUMS"), heading)]:
            with patch.object(Path, "read_text", side_effect=[text, log]), self.assertRaises(ValueError):
                draft.notes_for(version)

    def test_ref_and_release_preflight(self):
        commit = {"object": dict(type="commit", sha=SHA)}
        tag = {"object": dict(type="tag", sha="b" * 40)}
        with patch.object(draft, "api", side_effect=[commit, tag, commit, []]):
            draft.preflight(TAG, SHA)
        for responses in ([commit, {"object": dict(type="commit", sha="b" * 40)}],
                          [commit, commit, [{"tag_name": TAG, "draft": False}]],
                          [commit, commit, [{"tag_name": "other"}] * 100, [{"tag_name": TAG}]]):
            with patch.object(draft, "api", side_effect=responses), self.assertRaises(ValueError):
                draft.preflight(TAG, SHA)

    def fixture(self):
        dmg, tar, manifest = [self.root / name for name in draft.names(TAG[1:])]
        dmg.write_bytes(b"image")
        tar.write_bytes(b"app")
        manifest.write_text(mac.checksums(dmg, tar))
        return dmg, tar, manifest

    def test_exact_manifest(self):
        dmg, tar, manifest = self.fixture()
        self.assertEqual(len(draft.assets(self.root, TAG[1:])), 3)
        for paths in ((dmg,), (dmg, dmg), (tar, dmg), (tar, tar)):
            manifest.write_text(mac.checksums(*paths))
            with self.assertRaises(ValueError):
                draft.assets(self.root, TAG[1:])
        manifest.write_text(mac.checksums(dmg, tar))
        dmg.write_bytes(b"changed")
        with self.assertRaises(ValueError):
            draft.assets(self.root, TAG[1:])
        self.fixture()
        (self.root / "extra").touch()
        with self.assertRaises(ValueError):
            draft.assets(self.root, TAG[1:])

    def test_draft_upload_and_remote_checks(self):
        self.fixture()
        release = dict(id=42, tag_name=TAG, draft=True, published_at=None, assets=[])
        expected = draft.assets(self.root, TAG[1:])

        def api(path, data=None, upload=False):
            if path == "releases":
                self.assertIs(json.loads(data)["draft"], True)
            elif upload:
                prefix = "releases/42/assets?name="
                self.assertTrue(path.startswith(prefix))
                name = path[len(prefix):]
                self.assertEqual(data, (self.root / name).read_bytes())
                release["assets"].append(dict(name=name, digest=expected[name], state="uploaded"))
            else:
                self.assertEqual(path, "releases/42")
                self.assertIsNone(data)
            return release

        with patch.object(draft, "api", side_effect=api), patch.object(draft, "preflight"), \
             patch.object(draft, "check_refs"), patch("builtins.print"):
            draft.upload(self.root, TAG, SHA, "notes")
        rows = release["assets"]
        for change in [dict(draft=False), dict(tag_name="other"), dict(published_at="now"),
                       dict(assets=rows[:-1]), dict(assets=rows + rows[:1])] + [
                dict(assets=[{**rows[0], key: "wrong"}] + rows[1:])
                for key in ("digest", "name", "state")]:
            with self.assertRaises(ValueError):
                draft.check_draft({**release, **change}, TAG, expected)

    def test_identity_policy(self):
        name = f"Developer ID Application: Example ({direct.TEAM})"
        listing = f'  1) {SHA} "{name}"\n'
        self.assertEqual(direct.identity(listing, name, direct.TEAM), SHA)
        store = name.replace("Developer ID Application", "Apple Distribution")
        other = name.replace(direct.TEAM, "private-team")
        for rows, identity, team, reasons in [
            ("", name, direct.TEAM, ["APPLE_CERTIFICATE has no recognizable valid signing identity"]),
            (listing, name, "private-team", ["APPLE_TEAM_ID does not match the pinned team"]),
            (listing * 2, name, direct.TEAM, ["APPLE_CERTIFICATE has multiple signing identities"]),
            (listing, "private-name", direct.TEAM,
             ["APPLE_SIGNING_IDENTITY does not match the imported common name"]),
            (listing.replace(name, other), other, direct.TEAM,
             ["APPLE_CERTIFICATE does not match the pinned team"]),
            (listing.replace(name, store), store, direct.TEAM,
             ["APPLE_CERTIFICATE is not a Developer ID Application identity"]),
            (listing.replace(name, store), name, "private-team",
             ["APPLE_TEAM_ID does not match the pinned team",
              "APPLE_CERTIFICATE is not a Developer ID Application identity",
              "APPLE_SIGNING_IDENTITY does not match the imported common name"]),
        ]:
            with patch("builtins.print") as log, self.assertRaises(ValueError):
                direct.identity(rows, identity, team)
            self.assertEqual([call.args for call in log.call_args_list], [(r,) for r in reasons])
        with self.assertRaises(ValueError):
            direct.DeveloperID(self.root, dict.fromkeys(direct.INPUTS, ""))

    def test_independent_reference_diagnostic(self):
        name = f"Developer ID Application: Example ({direct.TEAM})"
        cert = self.root / "leaf.der"
        cert.write_bytes(b"leaf")
        subject = "    OU=" + direct.TEAM
        pem = "".join("-----BEGIN CERTIFICATE-----\n" + base64.b64encode(x).decode() +
                      "\n-----END CERTIFICATE-----\n" for x in [b"leaf", b"issuer", b"root"])
        leaf = "    1.2.840.113635.100.6.1.13: critical"
        issuer = "    1.2.840.113635.100.6.2.6: critical"
        with patch.object(direct, "APPLE_ROOT", hashlib.sha256(b"root").hexdigest()):
            for expected in (name, name + " "):
                with patch.object(direct, "run", side_effect=[pem, leaf, issuer]), \
                     patch.object(direct, "LOCAL_CN", hashlib.sha256(expected.encode()).hexdigest()), \
                     patch("builtins.print") as log:
                    direct.check_reference(cert, subject, name, name)
                    self.assertEqual([c.args for c in log.call_args_list], [
                        ("Reference chain and type verified",), ("Independent CN match", name == expected),
                        ("Public Sift leaf match", False)])
            for trust, ou, label, signature, ca in [
                    (pem, subject, name, leaf, issuer.replace("6:", "60:")),
                    (pem, subject, name, leaf.replace("13:", "130:"), issuer),
                    (pem, "wrong", name, leaf, issuer), (pem, subject, "wrong", leaf, issuer),
                    (pem + pem, subject, name, leaf, issuer),
                    (pem.replace("cm9vdA==", "YmFk"), subject, name, leaf, issuer)]:
                with patch.object(direct, "run", side_effect=[trust, signature, ca]), \
                     self.assertRaises(ValueError), patch("builtins.print") as log:
                    direct.check_reference(cert, ou, label, name)
                log.assert_not_called()
                self.assertFalse((self.root / "issuer.der").exists())

    @patch.object(direct, "check_reference")
    def test_name_diagnostic_never_authorizes_or_logs_values(self, check):
        leaf = b"mock public leaf"
        digest = hashlib.sha256(leaf).digest()
        identifier = hashlib.sha1(leaf).hexdigest()
        name = f"Developer ID Application: Caf\u00e9 ({direct.TEAM})"
        listing = f'  1) {identifier} "{name}"\n'
        chain = self.root / "direct.keychain-db"
        pem = "-----BEGIN CERTIFICATE-----\n" + base64.b64encode(leaf).decode() + "\n-----END CERTIFICATE-----"
        for expected, category in [
                (name.replace("\u00e9", "e\u0301"), "Unicode canonical representation"),
                (name + "\n", "outer whitespace"), ('"' + name + '"', "quoted common name"),
                (identifier, "certificate fingerprint instead of common name"),
                (digest.hex(), "certificate fingerprint instead of common name"),
                ("different", "different configured name")]:
            with patch.object(direct, "run", side_effect=[pem, "    CN=" + name + "\n"]), \
                 patch.object(direct, "REFERENCE", hashlib.sha256(digest).hexdigest()), \
                 patch("builtins.print") as log:
                direct.diagnose_name(listing, expected, chain)
                self.assertEqual([c.args[0] for c in log.call_args_list], [
                    "Local reference leaf matches", "Identity label matches subject",
                    "Name diagnostic: " + category])
                with self.assertRaises(ValueError):
                    direct.identity(listing, expected, direct.TEAM)
                self.assertFalse((self.root / "public.der").exists())
        with patch.object(direct, "run", side_effect=[pem, "    CN=other\n"]), \
             patch("builtins.print") as log:
            direct.diagnose_name(listing, "other", chain)
            self.assertEqual([c.args[0] for c in log.call_args_list], [
                "Local reference leaf differs", "Identity label differs from subject",
                "Name diagnostic: exact certificate common name"])
        with patch.object(direct, "run") as run:
            direct.diagnose_name(listing, name, chain)
            direct.diagnose_name(listing * 2, name, chain)
            run.assert_not_called()
        with patch.object(direct, "run", return_value=pem * 2), self.assertRaises(ValueError):
            direct.diagnose_name(listing, "other", chain)

    @unittest.skipUnless(sys.platform == "darwin", "macOS codesign")
    def test_real_developer_id_policy_rejects_system_binary(self):
        signer = object.__new__(direct.DeveloperID)
        signer.fingerprint = SHA
        with self.assertRaises(subprocess.CalledProcessError) as failure:
            signer.signature(Path("/usr/bin/true"))
        self.assertEqual(failure.exception.returncode, 3)  # parsed requirement, wrong identity

    def test_application_rules(self):
        signer = object.__new__(direct.DeveloperID)
        signer.fingerprint = SHA
        lines = [f"TeamIdentifier={direct.TEAM}", "Timestamp=now", f"Identifier={mac.APP}",
                 "CodeDirectory flags=0x10000(runtime)"]
        with patch.object(direct, "run", return_value="\n".join(lines)):
            signer.signature(Path("Qianlier.app"))
        with patch.object(direct, "run", return_value="\n".join(lines)):
            with self.assertRaisesRegex(ValueError, "image identifier"):
                signer.signature(Path("Qianlier.dmg"))
        with patch.object(direct, "run", return_value="\n".join(lines[:2] + [lines[2] + ".dmg"])):
            signer.signature(Path("Qianlier.dmg"))
        for i in range(len(lines)):
            with patch.object(direct, "run", return_value="\n".join(lines[:i] + lines[i+1:])), \
                 self.assertRaises(ValueError):
                signer.signature(Path("Qianlier.app"))

    def test_separate_notary_and_gatekeeper_assessments(self):
        signer = object.__new__(direct.DeveloperID)
        signer.private, signer.chain, signer.fingerprint = self.root, "dummy", SHA
        signer.inputs = dict.fromkeys(direct.INPUTS, "fixture")
        signer.signature = Mock()
        for suffix in (".app", ".dmg"):
            item = self.root / ("Qianlier" + suffix)
            with patch.object(direct, "run", return_value='{"status":"Invalid"}') as run, \
                 patch("builtins.print"), self.assertRaises(ValueError):
                signer.seal(item)
            self.assertFalse(any("staple" in c.args for c in run.call_args_list))
            with patch.object(direct, "run", return_value="source=Developer ID") as run, \
                 self.assertRaises(ValueError):
                signer.assess(item)
            self.assertIn("validate", run.call_args_list[0].args)
            self.assertIn("execute" if suffix == ".app" else "context:primary-signature",
                          run.call_args_list[1].args)
            with patch.object(direct, "run", side_effect=subprocess.CalledProcessError(1, "stapler")), \
                 self.assertRaises(subprocess.CalledProcessError):
                signer.assess(item)

    def test_accepted_submissions_and_ticket_order(self):
        signer = object.__new__(direct.DeveloperID)
        signer.private, signer.chain, signer.fingerprint = self.root, "dummy", SHA
        signer.inputs = dict.fromkeys(direct.INPUTS, "fixture")
        signer.signature = Mock()
        app, image = self.root / "Qianlier.app", self.root / "Qianlier.dmg"

        def tool(*args, **kwargs):
            if "submit" in args:
                return '{"status":"Accepted"}'
            if args[0] == "spctl":
                return "source=Notarized Developer ID"

        with patch.object(direct, "run", side_effect=tool) as run, patch("builtins.print"):
            signer.seal(app)
            signer.assess(app)
            signer.seal(image)
        calls = [c.args for c in run.call_args_list]
        self.assertEqual([c[3] for c in calls if "submit" in c], [self.root / "submission.zip", image])
        self.assertEqual([(c[2], c[3]) for c in calls if "stapler" in c],
                         [("staple", app), ("validate", app), ("staple", image), ("validate", image)])
        self.assertEqual([c[-1] for c in calls if c[0] == "spctl"], [app, image])

    @patch.object(direct, "run")
    def test_cleanup_snapshot_precedes_keychain_creation(self, run):
        private = self.root / "direct-private"
        private.mkdir()
        state = self.root / "direct-private.state.json"
        run.side_effect = ["login other", "login", OSError("creation failed")]
        with patch("builtins.print"), self.assertRaises(OSError):
            direct.DeveloperID(private, dict.fromkeys(direct.INPUTS, "fixture"))
        self.assertEqual(run.call_args.args[1], "create-keychain")
        self.assertEqual(state.stat().st_mode & 0o777, 0o600)
        self.assertEqual(json.loads(state.read_text()),
                         {"list-keychains": ["login", "other"], "default-keychain": ["login"]})
        run.side_effect = ["", "", "login other", "login"]
        direct.cleanup(private)
        self.assertFalse(private.exists() or state.exists())

    def test_signing_failure_redaction(self):
        for error, labels in [
            (subprocess.CalledProcessError(1, ["codesign", "private"],
                                           output=b"private errSecInternalComponent"),
             ["Failed tool codesign", "Failure category key access"]),
            (subprocess.CalledProcessError(1, ["xcrun", "notarytool", "private"],
                                           output=b"HTTP status code: 401 private"),
             ["Failed tool notarytool", "Failure category authentication"]),
            (ValueError("private"), []),
            (ValueError("missing team or timestamp"), ["Rejected missing team or timestamp"])]:
            with patch("builtins.print") as log:
                direct.report_failure(error)
                self.assertEqual([c.args for c in log.call_args_list], [(s,) for s in labels])

    def test_cleanup_independent_failures_and_retry(self):
        private = self.root / "direct-private"
        state = self.root / "direct-private.state.json"
        chain = private / "direct.keychain-db"
        saved = {"list-keychains": ["login", "other keychain"], "default-keychain": ["login"]}
        steps = ["delete", "set list-keychains", "set default-keychain",
                 "get list-keychains", "get default-keychain", "remove"]
        remove = direct.shutil.rmtree

        def record(step):
            calls.append(step)
            if step in faults:
                raise OSError("sensitive fixture")

        def security(tool, command, *args):
            self.assertEqual(tool, "security")
            if command == "delete-keychain":
                self.assertEqual(args, (chain,))
                record("delete")
                chain.unlink()
            elif "-s" in args:
                self.assertEqual(args, ("-d", "user", "-s", *saved[command]))
                record("set " + command)
            else:
                self.assertEqual(args, ("-d", "user"))
                record("get " + command)
                return "mismatch" if "mismatch" in faults else shlex.join(saved[command])

        def remove_private(path):
            self.assertEqual(path, private)
            record("remove")
            remove(path)

        for faults in [set(), *({s} for s in steps), {"mismatch"}, set(steps)]:
            with self.subTest(faults=sorted(faults)), patch.object(direct, "run", side_effect=security), \
                 patch.object(direct.shutil, "rmtree", side_effect=remove_private):
                private.mkdir()
                chain.touch()
                (private / "direct.p12").write_bytes(b"fixture")
                state.write_text(json.dumps(saved))
                calls = []
                if faults:
                    with self.assertRaisesRegex(ValueError, "^signing cleanup failed$"):
                        direct.cleanup(private)
                    self.assertTrue(state.exists())
                    self.assertEqual(private.exists(), "remove" in faults)
                else:
                    direct.cleanup(private)
                self.assertEqual(calls, steps)
                retry = [s for s in steps if (s != "delete" or chain.exists())
                         and (s != "remove" or private.exists())] if faults else []
                calls.clear()
                faults.clear()
                direct.cleanup(private)
                direct.cleanup(private)
                self.assertEqual(calls, retry)
                self.assertFalse(state.exists())
                self.assertFalse(private.exists())

    @patch.object(direct, "run")
    def test_cleanup_refuses_foreign_paths(self, run):
        private = self.root / "direct-private"
        foreign = self.root / "other"
        foreign.mkdir()
        other_chain = foreign / "user.keychain-db"
        other_chain.touch()
        private.symlink_to(foreign)
        for path in (private, foreign):
            with self.assertRaises(ValueError):
                direct.cleanup(path)
        private.unlink()
        private.mkdir()
        (private / "direct.keychain-db").symlink_to(other_chain)
        state = self.root / "direct-private.state.json"
        state.write_text(json.dumps({"delete-keychain": [str(other_chain)]}))
        with self.assertRaises(ValueError):
            direct.cleanup(private)
        run.assert_not_called()
        self.assertTrue(other_chain.exists())


if __name__ == "__main__":
    unittest.main(verbosity=2)
