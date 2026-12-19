"""Prepare F1 data or summarize measured F2 runs. Never launch or configure an app."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import sys
from urllib.parse import urlsplit

from verify_native import require


def session(destination):
    # Use the persisted session format for both products and the canonical
    # Rust corpus for scenario data. Avoid replay, network access and HAR UUIDs.
    source = json.loads(Path("src/lib/fixtures/scenarios.json").read_text())
    fixtures = [s for s in source if s["ingress"] == "http_proxy" and s["body"]["kind"] == "text"]
    require(fixtures, "no text fixtures")
    records = []
    for i in range(5000):
        sample = fixtures[i % len(fixtures)]
        key = f"f1-{5000-i:04d}"
        start = 1700000000000 - i * 1000
        duration = sample["duration_ms"]
        scheme = "https" if sample["tls"] else "http"
        path = urlsplit(sample["path"])
        url = f"{scheme}://{sample['host']}{sample['path']}"
        url += ("&" if path.query else "?") + f"row={key}"
        body = sample["body"]
        size = len(body["text"].encode())
        row = dict(id=key, method=sample["method"], host=sample["host"], path=path.path,
                   status_code=sample["status"], tls_enabled=sample["tls"], start_time=start)
        row["detail"] = dict(
            id=key,
            request=dict(method=row["method"], uri=url, scheme=scheme, host=row["host"],
                         path=path.path, query=urlsplit(url).query, headers={}),
            response=dict(status_code=row["status_code"], status_text="", headers={},
                          content_length=size, content_type=body["content_type"],
                          body=dict(size=size, content=dict(type="Text", data=body["text"]),
                                    truncated=False, encoding="utf-8")),
            timing=dict(start_time=start, end_time=start + duration, total_duration_ms=duration),
            metadata=dict(source="proxy", client_addr="127.0.0.1:5000", server_addr="127.0.0.1:80",
                          tls_enabled=sample["tls"], http_version="HTTP/1.1", tags=[sample["key"]]))
        records.append(row)
    with destination.open("x") as out:
        json.dump(records, out, separators=(",", ":"))
    print(destination, len(records), records[0]["id"], records[-1]["id"])


def startup(path):
    with path.open(newline="") as source:
        rows = list(csv.DictReader(source))
    require(len(rows) == 10, "expected 5 runs per build")
    results = []
    for track in ("legacy", "native"):
        runs = [row for row in rows if row["track"] == track]
        require({row["run"] for row in runs} == set("12345"), f"missing runs for {track}")
        for name in ("first_frame_ms", "service_ready_ms", "interactive_ms", "recovery_done_ms"):
            values = [float(row[name]) for row in runs]
            require(all(math.isfinite(t) and t > 0 for t in values), f"invalid {track} {name}")
            results.append((track, name, median(values)))
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["session", "startup"])
    parser.add_argument("file", type=Path)
    args = parser.parse_args()
    try:
        if args.mode == "session":
            session(args.file)
        else:
            for track, name, value in startup(args.file):
                print(track, name, "median", value)
    except (ValueError, OSError, KeyError) as error:
        sys.exit(str(error))
