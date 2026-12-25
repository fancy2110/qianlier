"""Owner-dispatched macOS draft only. Never edit a release or replace an asset."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import urllib.request

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify_native import DESKTOP, require

REPO = "fancy2110/qianlier"


def authorize(env, *, artifact=False):
    tag = env["RELEASE_TAG"]
    sha = env["GITHUB_SHA"]
    allowed_refs = {"refs/heads/main"}
    if artifact:
        require(tag == "v0.3.2" and env.get("GITHUB_JOB") == "direct-artifact",
                "unexpected artifact job or source")
        allowed_refs.add("refs/heads/fancy2110/wt-mac-direct-032")
    require(re.fullmatch(r"v(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}", tag, re.ASCII)
            and re.fullmatch("[a-f0-9]{40}", sha) and sha == env["CANDIDATE_SHA"]
            and env["GITHUB_EVENT_NAME"] == "workflow_dispatch"
            and env["GITHUB_REPOSITORY"] == REPO and env["GITHUB_REPOSITORY_ID"] == "1358044390"
            and env["GITHUB_ACTOR_ID"] == "708841" and env["GITHUB_TRIGGERING_ACTOR"] == "fancy2110"
            and env["GITHUB_REF"] in allowed_refs and env["RUNNER_ENVIRONMENT"] == "github-hosted"
            and env.get("RUNNER_DEBUG") != "1", "untrusted distribution context")
    return tag, sha


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        raise ValueError("unexpected GitHub redirect")


def api(path, data=None, upload=False):
    host = "uploads" if upload else "api"
    headers = {"Authorization": "Bearer " + os.environ["GH_TOKEN"],
               "Accept": "application/vnd.github+json",
               "Content-Type": "application/octet-stream" if upload else "application/json"}
    request = urllib.request.Request(f"https://{host}.github.com/repos/{REPO}/{path}",
                                     data=data, headers=headers)
    with urllib.request.build_opener(NoRedirect).open(request, timeout=180) as response:
        return json.load(response)


def check_refs(tag, sha):
    main = api("git/ref/heads/main")["object"]
    ref = api("git/ref/tags/" + tag)["object"]
    if ref["type"] == "tag":
        ref = api("git/tags/" + ref["sha"])["object"]
    require(main["type"] == ref["type"] == "commit" and main["sha"] == ref["sha"] == sha,
            "tag and current main must match the reviewed commit")


def preflight(tag, sha):
    check_refs(tag, sha)
    page = 1
    while True:
        releases = api(f"releases?per_page=100&page={page}")
        require(all(r["tag_name"] != tag for r in releases), "release or draft already exists")
        if len(releases) < 100:
            break
        page += 1


def names(version):
    return f"Qianlier_{version}_aarch64.dmg", "Qianlier_aarch64.app.tar.gz", "SHA256SUMS-macos.txt"


def notes_for(version):
    notes = Path(f"docs/release-{version}.zh.md").read_text()
    require(re.match(r"# Qianlier " + re.escape(version) + r"(?:\s|$)", notes)
            and all(n in notes for n in names(version))
            and "Developer ID" in notes and f"## [{version}]" in Path("CHANGELOG.md").read_text(),
            "missing direct distribution notes or changelog")
    return notes


def assets(directory, version):
    dmg, tar, manifest = names(version)
    require({p.name for p in directory.iterdir()} == {dmg, tar, manifest}, "unexpected assets")
    result = {}
    for name in (dmg, tar, manifest):
        path = directory / name
        require(path.is_file() and not path.is_symlink() and path.stat().st_size, "invalid asset")
        result[name] = "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()
    expected = "".join(f"{result[n][7:]}  {n}\n" for n in (dmg, tar))
    require((directory / manifest).read_bytes() == expected.encode(), "wrong macOS checksums")
    return result


def check_draft(release, tag, expected):
    rows = release["assets"]
    require(release["draft"] is True and release["published_at"] is None
            and release["tag_name"] == tag and len(rows) == len(expected)
            and all(row["state"] == "uploaded" for row in rows)
            and {row["name"]: row["digest"] for row in rows} == expected,
            "expected a matching unpublished draft and GitHub digests")


def upload(directory, tag, sha, notes):
    digests = assets(directory, tag[1:])
    preflight(tag, sha)
    created = api("releases", json.dumps(dict(tag_name=tag, target_commitish=sha, body=notes,
                                              name="Qianlier " + tag, draft=True)).encode())
    check_draft(created, tag, {})
    path = "releases/" + str(int(created["id"]))
    sent = {}
    for name, digest in digests.items():
        check_refs(tag, sha)
        check_draft(api(path), tag, sent)
        api(f"{path}/assets?name={name}", (directory / name).read_bytes(), upload=True)
        sent[name] = digest
    check_refs(tag, sha)
    check_draft(api(path), tag, digests)
    print("Verified unpublished macOS draft and all three GitHub asset digests")


def main():
    tag, sha = authorize(os.environ)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == sha,
            "checkout mismatch")
    notes = notes_for(tag[1:])
    if sys.argv[1:] == ["check"]:
        metadata = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]))
        desktop, = [p for p in metadata["packages"] if p["name"] == DESKTOP]
        require(desktop["version"] == tag[1:] and
                Path(desktop["manifest_path"]) == Path("desktop/Cargo.toml").resolve(),
                "tag and locked desktop version differ")
        preflight(tag, sha)
    elif sys.argv[1:] == ["recheck"]:
        preflight(tag, sha)
    elif sys.argv[1:] == ["upload"]:
        upload(Path(os.environ["RUNNER_TEMP"], "direct-output"), tag, sha, notes)
    else:
        raise ValueError("unexpected command")


if __name__ == "__main__":
    main()
