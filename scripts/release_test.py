"""Offline release policy tests. No credentials, remote calls, builds or mounts."""
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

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
        for rows, identity, team in [("", name, direct.TEAM), (listing, name, "other"),
                                     (listing * 2, name, direct.TEAM), (listing, "other", direct.TEAM),
                                     (listing.replace(name, store), store, direct.TEAM)]:
            with self.assertRaises(ValueError):
                direct.identity(rows, identity, team)
        with self.assertRaises(ValueError):
            direct.DeveloperID(self.root, dict.fromkeys(direct.INPUTS, ""))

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

    def test_cleanup_restores_keychains(self):
        private = self.root / "private"
        private.mkdir()
        saved = {"default-keychain": ["login"], "list-keychains": ["login", "other"]}
        (private / "state.json").write_text(json.dumps(saved))
        (private / "direct.keychain-db").touch()
        with patch.object(direct, "run") as run, patch.object(direct, "keychain_state", return_value=saved):
            direct.cleanup(private)
            direct.cleanup(private)
        self.assertFalse(private.exists())
        self.assertEqual([c.args[1] for c in run.call_args_list],
                         ["delete-keychain", "default-keychain", "list-keychains"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
