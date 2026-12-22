#!/usr/bin/env python3
"""Assertions beyond Cargo exit status for the native desktop ladder."""
import argparse
import collections
import json
from pathlib import Path
import re
import subprocess
import sys

DESKTOP = "qianlier-desktop"
BACKEND = "qianlier"
KIT_VERSION = "1.1.0"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def cargo(command, *args, echo=False):
    argv = ["cargo", command, "--locked", *args]
    print("+", *argv, flush=True)
    result = subprocess.run(argv, stdout=subprocess.PIPE, text=True)
    if echo or result.returncode:
        print(result.stdout, flush=True)
    result.check_returncode()
    return result.stdout


def graph():
    for tool in ("rustc", "cargo"):
        version = subprocess.check_output([tool, "-V"], text=True).strip()
        print(version)
        require(version.split()[1] == "1.100.1", "expected Rust/Cargo 1.100.1")
    meta = json.loads(cargo("metadata", "--format-version", "1", "--no-deps"))
    packages = {p["name"]: p for p in meta["packages"] if p["id"] in meta["workspace_members"]}
    for name, directory in [(DESKTOP, "desktop"), (BACKEND, "backend")]:
        manifest = Path(directory, "Cargo.toml").resolve()
        require(name in packages and Path(packages[name]["manifest_path"]) == manifest,
                f"expected {name} in {directory}")
        print(name, manifest)
    app = packages[DESKTOP]
    require(app["id"] in meta["workspace_default_members"], "unexpected default workspace member")
    require(any(t["name"] == DESKTOP and "bin" in t["kind"] for t in app["targets"]),
            "missing desktop binary")
    kit_deps = [d for d in app["dependencies"] if d["name"] == "gpui-kit"]
    require({d["kind"] for d in kit_deps} == {None, "dev"}, "expected normal and dev Kit dependencies")
    for dep in kit_deps:
        require(dep["req"] == f"={KIT_VERSION}" and dep["uses_default_features"],
                f"expected Kit ={KIT_VERSION} with defaults")
        require(("test-support" in dep["features"]) == (dep["kind"] == "dev"),
                "Kit test-support must be dev-only")
    require(not any(d["name"] == "ts-rs" for p in packages.values() for d in p["dependencies"]),
            "live ts-rs dependency requires the generation gate")
    for name, edges in [(DESKTOP, "normal,build"), (DESKTOP, "normal,build,dev"),
                        (BACKEND, "normal,build,dev")]:
        output = cargo("tree", "-p", name, "--target", "all", "--prefix", "none",
                       "--edges", edges, "--format", "{p}|{f}")
        versions = collections.defaultdict(set)
        features = collections.defaultdict(set)
        for line in output.splitlines():
            identity, enabled = line.removesuffix(" (*)").split("|", 1)
            package, version, *_ = identity.split()
            features[package].update(enabled.split(","))
            versions[package].add(version)
        require(name in versions, f"empty tree for {name}")
        for package in versions:
            # notify-rust's Windows toast adapter does not embed a Tauri runtime.
            if package == "tauri-winrt-notification":
                print(name, package, sorted(versions[package]))
                continue
            require(not package.startswith(("tauri", "wry", "webview", "webkit2gtk")),
                    f"{name} depends on {package}")
            if name == BACKEND:
                require(not package.startswith("gpui"), f"backend depends on {package}")
        if name == DESKTOP:
            require("gpui-pre" in features["gpui-kit"], "expected Kit default GPUI backend")
            require(not any(p in ("gpui-pre", "gpui-pre-wgpu") or p.startswith("gpui-fast")
                            for p in versions), "unexpected GPUI backend")
            for package in ("gpui-kit", "gpui", BACKEND):
                require(("test-support" in features[package]) == ("dev" in edges),
                        f"unexpected {package} test-support for {edges}")
            for package, version in [("gpui-kit", f"v{KIT_VERSION}"), ("gpui", "v0.3.0"),
                                     ("gpui_platform", "v0.3.0"), ("gpui_renderer_wgpu", "v0.3.0"),
                                     ("gpui_renderer_d3d11", "v0.3.0")]:
                print(package, sorted(versions[package]))
                require(versions[package] == {version}, f"expected only {package} {version}")


def bindings():
    meta = json.loads(cargo("metadata", "--format-version", "1", "--no-deps"))
    members = set(meta["workspace_members"])
    packages = {p["id"]: p for p in meta["packages"] if p["id"] in members}
    require(members and members == set(packages), "incomplete workspace metadata")
    if any(dep["name"] == "ts-rs" for p in packages.values() for dep in p["dependencies"]):
        subprocess.run(["./scripts/verify_ts_bindings.sh"], check=True)
    else:
        require(any(p["name"] == BACKEND and
                    Path(p["manifest_path"]).resolve() == Path("backend/Cargo.toml").resolve()
                    for p in packages.values()), "unknown IPC host")
        snapshot()


def snapshot():
    # Git blobs from 6c10f6a. Works even in a shallow checkout.
    expected = {"ca.ts": "fd0abcb47b34a5a1f2770d2895f428f9ab974d21",
                "tunnel.ts": "e125e94b7d8fdf72bc4beb16613e5e9a50ff900d"}
    directory = Path("src/lib/types/generated")
    actual = {p.name: subprocess.check_output(["git", "hash-object", str(p)], text=True).strip()
              for p in directory.iterdir()}
    require(actual == expected, f"legacy frontend DTOs differ from 6c10f6a: {actual}")
    print("Legacy frontend snapshot matches 6c10f6a. Native desktop has no TS IPC generator.")


def passed_tests(output):
    names = re.findall(r"^test (\S+) \.\.\. ok$", output, re.M)
    require(names, "no passing tests")
    return names


def kit_results(listing, output):
    listed = set(re.findall(r"^(\S+): test$", listing, re.M))
    passed = set(passed_tests(output))
    # Match the module and test function, excluding plain #[test] helpers.
    kit = []
    for source in sorted(Path("desktop/src").rglob("*.rs")):
        path = list(source.relative_to("desktop/src").with_suffix("").parts)
        if path[-1] in ("mod", "lib", "main"):
            path.pop()
        for function in re.findall(r"^\s*#\[gpui_kit::test(?:\(.*?\))?\]\s*(?:async\s+)?fn\s+(\w+)",
                                   source.read_text(), re.M):
            matches = [n for n in listed if n.split("::")[:len(path)] == path
                       and n.split("::")[-1] == function]
            require(len(matches) == 1 and matches[0] in passed,
                    f"{source}: missing, ambiguous or unpassed Kit test {function}")
            kit.extend(matches)
    require(kit and len(set(kit)) == len(kit), "no distinct passing Kit tests")
    print(f"Passed {len(kit)} GPUI Kit tests:", *kit, sep="\n  ")


def kit():
    args = ["-p", DESKTOP, "--"]
    listing = cargo("test", *args, "--list", echo=True)
    # Keep diagnostics, but let libtest finish the result line before printing
    # captured output. --nocapture can insert multi-line packet IDs before "ok".
    output = cargo("test", *args, "--show-output", "--format", "pretty", echo=True)
    kit_results(listing, output)


def compat():
    for suite in ("compat_home", "compat_storage"):
        output = cargo("test", "-p", BACKEND, "--test", suite, "--", "--format", "pretty", echo=True)
        print(suite, len(passed_tests(output)), "passed")


def replay_results(output):
    summaries = re.findall(r"^passed=(\d+) failed=(\d+) skipped=(\d+)$", output, re.M)
    require(len(summaries) == 1, "missing or ambiguous replay summary")
    counts = tuple(map(int, summaries[0]))
    rows = re.findall(r"^(PASS|FAIL|SKIP)\s+(\S+)", output, re.M)
    require(counts[0] > 0 and counts[1] == 0, "empty or failed replay")
    require(counts == tuple(sum(status == kind for status, _ in rows)
                            for kind in ("PASS", "FAIL", "SKIP")), "inconsistent replay summary")
    corpus = json.loads(Path("src/lib/fixtures/scenarios.json").read_text())
    require(collections.Counter(key for _, key in rows) ==
            collections.Counter(item["key"] for item in corpus), "incomplete fixture replay")
    tunnels = {item["key"] for item in corpus
               if isinstance(item["ingress"], dict) and "tunnel" in item["ingress"]}
    for status, key in rows:
        if status == "SKIP":
            require(key in tunnels, f"unexpected replay skip: {key}")
            print(f"{key} skipped because trafficgen lacks gateway-to-proxy stream injection")


def replay():
    replay_results(cargo("run", "-q", "-p", "trafficgen", "--", "verify", echo=True))


if __name__ == "__main__":
    checks = {f.__name__: f for f in (graph, bindings, snapshot, kit, compat, replay)}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("check", choices=checks)
    try:
        checks[parser.parse_args().check]()
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"verification failed: {error}")
