"""Offline regression cases. No application, real listener, or live DTOs."""
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import package_macos as mac
from verify_native import bindings, kit_results, passed_tests, replay_results
from verify_tunnel import check_log
from verify_performance import startup


class Gates(unittest.TestCase):
    def test_public_mac_bundle(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = Path(tmp, "Qianlier.app")
            binary = app / mac.BINARY
            binary.parent.mkdir(parents=True)
            binary.touch()
            binary.chmod(0o755)
            version = "1.2.3"
            (app / mac.APP_ICON).parent.mkdir()
            shutil.copyfile(mac.ICON, app / mac.APP_ICON)
            (app / mac.APP_ICON).chmod(0o644)
            info = dict(CFBundleIconFile=mac.APP_ICON.name, CFBundleIdentifier=mac.APP,
                        CFBundleExecutable=mac.DESKTOP,
                        CFBundlePackageType="APPL", CFBundleShortVersionString=version,
                        CFBundleVersion=version, LSMinimumSystemVersion=mac.MINIMUM)
            (app / mac.PLIST).write_bytes(plistlib.dumps(info))
            mac.check_layout(app, signed=False)
            for changes in ({"CFBundleIconFile": "Wrong.icns"}, {"CFBundleIconName": "Other"}):
                (app / mac.PLIST).write_bytes(plistlib.dumps({**info, **changes}))
                with self.assertRaisesRegex(ValueError, "icon declaration"):
                    mac.check_layout(app, signed=False)
            (app / mac.PLIST).write_bytes(plistlib.dumps(info))
            icon = app / mac.APP_ICON
            icon.unlink()
            with self.assertRaisesRegex(ValueError, "contents"):
                mac.check_layout(app, signed=False)
            icon.write_bytes(b"icns")
            with self.assertRaisesRegex(ValueError, "icon resource"):
                mac.check_layout(app, signed=False)
            shutil.copyfile(mac.ICON, icon)
            icon.chmod(0o644)
            for extra in ("embedded.provisionprofile", "Library", "PlugIns"):
                path = app / "Contents" / extra
                path.touch()
                with self.assertRaisesRegex(ValueError, "contents"):
                    mac.check_layout(app, signed=False)
                path.unlink()
            (app / mac.SEAL).parent.mkdir()
            (app / mac.SEAL).write_bytes(plistlib.dumps({"files2": {}}))
            with self.assertRaisesRegex(ValueError, "signature seal"):
                mac.check_icon_seal(app)
            with self.assertRaisesRegex(ValueError, "metadata"):
                mac.verify(app, "1.2.4")
            for arches in ("x86_64 arm64", "x86_64", ""):
                with patch("package_macos.subprocess.check_output", return_value=arches), \
                     self.assertRaisesRegex(ValueError, "expected arm64"):
                    mac.verify(app, version)
            binary.chmod(0o644)
            with self.assertRaisesRegex(ValueError, "mode"):
                mac.check_layout(app, signed=True)

    def test_binding_gate_selects_from_locked_workspace(self):
        host = dict(name="qianlier", id="host", manifest_path="backend/Cargo.toml", dependencies=[])
        meta = dict(packages=[host], workspace_members=["host"])
        with patch("verify_native.cargo", side_effect=lambda *_: json.dumps(meta)), \
             patch("verify_native.snapshot") as frozen, patch("verify_native.subprocess.run") as live:
            bindings()
            frozen.assert_called_once()
            live.assert_not_called()
            host["dependencies"].append(dict(name="ts-rs"))
            bindings()
            live.assert_called_once_with(["./scripts/verify_ts_bindings.sh"], check=True)
            live.side_effect = subprocess.CalledProcessError(1, "verify_ts_bindings.sh")
            with self.assertRaises(subprocess.CalledProcessError):
                bindings()
            meta["packages"] = []
            with self.assertRaises(ValueError):
                bindings()
            frozen.assert_called_once()

    def test_invalid_tiers(self):
        for args in (["--tier"], ["--tier", "0"], ["--tier", "4"], ["--tier", "x"],
                     ["--tier", "2", "extra"], ["--unknown"]):
            with self.subTest(args=args):
                result = subprocess.run(["./scripts/verify_all.sh", *args], capture_output=True)
                self.assertEqual(result.returncode, 2)

    def test_replay(self):
        scenarios = json.loads(Path("src/lib/fixtures/scenarios.json").read_text())
        rows = "".join(f"PASS  {s['key']}  sample\n" for s in scenarios)
        summary = f"passed={len(scenarios)} failed=0 skipped=0"
        replay_results(rows + summary)
        for bad in ("", "passed=0 failed=0 skipped=1", rows + summary + "\n" + summary,
                    "PASS  sample\npassed=1 failed=0 skipped=0", rows + "passed=1 failed=1 skipped=0"):
            with self.assertRaises(ValueError):
                replay_results(bad)

    def test_empty_tests(self):
        with self.assertRaises(ValueError):
            passed_tests("test result: ok. 0 passed")
        with self.assertRaises(ValueError):
            kit_results("plain: test", "test plain ... ok")

    def test_incomplete_handshake(self):
        claim = "DEVICE_CLAIM device=android-dev\n"
        stream = "STREAM_OPEN device=android-dev stream=1 kind=TcpConnect target=127.0.0.1:80\n"
        passed = "PASS android_to_desktop=true\n"
        check_log(claim + stream + passed)
        for partial in (claim, claim + stream, claim + passed, "FAIL peer=x\n" + claim + stream + passed):
            with self.assertRaises(ValueError):
                check_log(partial)

    def test_startup_rejects_incomplete_or_invalid_timings(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp, "metrics.csv")
            header = "track,run,first_frame_ms,service_ready_ms,interactive_ms,recovery_done_ms\n"
            samples = [f"{track},{i},100,90,120,200\n" for track in ("legacy", "native")
                       for i in range(1, 6)]
            path.write_text(header + "".join(samples))
            self.assertIn(("native", "interactive_ms", 120.0), startup(path))
            for rows in (samples[:-1], samples[:-1] + [samples[0]],
                         samples[:-1] + [samples[-1].replace("120", "nan")]):
                path.write_text(header + "".join(rows))
                with self.assertRaises(ValueError):
                    startup(path)

    def test_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            scripts = root / "scripts"
            scripts.mkdir()
            for name in ("verify_ts_bindings.sh", "verify_fixtures.sh"):
                shutil.copy(Path("scripts", name), scripts)
            target = root / "src/lib/types/generated"
            target.mkdir(parents=True)
            (target / "example.ts").write_text("example\n")
            fixture = root / "src/lib/fixtures/scenarios.json"
            fixture.parent.mkdir()
            fixture.write_text('[{"key":"one"}]\n')
            # A hook may invoke this suite with repository-specific Git variables.
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
            env.update(HOME=tmp, XDG_CONFIG_HOME=tmp, GIT_CONFIG_NOSYSTEM="1")
            for args in (["init", "-q"], ["add", "src"], ["-c", "user.name=test", "-c",
                         "user.email=test@example.invalid", "commit", "-qm", "test"]):
                subprocess.run(["git", *args], cwd=root, env=env, check=True, capture_output=True)
            for tool in ("cargo", "diff"):
                (root / tool).write_text("#!/bin/bash\n" + ("exit 0" if tool == "diff" else '''
case "$1" in
  run) echo "$SAMPLE" ;;
  test)
    echo "test commands::export_bindings_example ... ok"
    [[ -n $SAMPLE ]] || exit 0
    out="$TS_RS_EXPORT_DIR/../../src/lib/types/generated"
    mkdir -p "$out"
    echo "$SAMPLE" > "$out/example.ts" ;;
esac
'''))
                (root / tool).chmod(0o755)
            for gate, sample in [("ts_bindings", "example"), ("fixtures", '[{"key":"one"}]')]:
                for value in [sample, "", "drift"]:
                    env.update(PATH=f"{root}:{os.environ['PATH']}", SAMPLE=value)
                    check = subprocess.run([scripts / f"verify_{gate}.sh"], cwd=root,
                                           env=env, capture_output=True)
                    self.assertEqual(check.returncode == 0, value == sample, check)


if __name__ == "__main__":
    unittest.main(verbosity=2)
