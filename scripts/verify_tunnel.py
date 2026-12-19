"""Send one synthetic device claim and StreamOpen to the standalone validator."""
import argparse
import json
from pathlib import Path
import socket
import ssl
import struct
import subprocess
import tempfile
import time


def check_log(log):
    lines = log.splitlines()
    if ("DEVICE_CLAIM device=android-dev" not in lines or
            "STREAM_OPEN device=android-dev stream=1 kind=TcpConnect target=127.0.0.1:80" not in lines or
            not lines or lines[-1] != "PASS android_to_desktop=true" or
            any(line.startswith("FAIL ") for line in lines)):
        raise ValueError("validator did not complete the expected handshake")


def send(port):
    # The development validator generates a disposable self-signed certificate.
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.check_hostname = False
    context.verify_mode = ssl.CERT_NONE
    with socket.create_connection(("127.0.0.1", port), timeout=8) as raw:
        with context.wrap_socket(raw, server_hostname="qianlier.local") as tls:
            claim = json.dumps({"device_id": "android-dev"}).encode()
            target = {"host": "127.0.0.1", "port": 80}
            stream = struct.pack(">HBB", 1, 1, 0) + json.dumps(
                {"stream_type": "TcpConnect", "target": target}).encode()
            for kind, payload in enumerate((claim, stream)):
                tls.sendall(struct.pack(">BHHB", kind, kind, len(payload), 0) + payload)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bind", nargs="?", default="127.0.0.1:9843")
    bind = parser.parse_args().bind
    host, _, port = bind.partition(":")
    if host != "127.0.0.1" or not port.isdigit() or not 0 < int(port) <= 65535:
        parser.error("expected 127.0.0.1:PORT")
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"]))
    binary = Path(meta["target_directory"], "debug", "tunnel-validator")
    with tempfile.TemporaryDirectory() as tmp:
        log = Path(tmp, "validator.log")
        with log.open("w") as output, subprocess.Popen(
            [binary, "--bind", bind, "--device", "android-dev", "--once"],
            stdout=output, stderr=subprocess.STDOUT,
        ) as validator:
            try:
                deadline = time.monotonic() + 10
                while f"LISTENING bind={bind} " not in log.read_text():
                    if validator.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError("validator did not start")
                    time.sleep(0.05)
                send(int(port))
                if validator.wait(timeout=10) != 0:
                    raise RuntimeError("validator exited unsuccessfully")
                check_log(log.read_text())
            finally:
                if validator.poll() is None:
                    validator.kill()
                    validator.wait()
                print(log.read_text())


if __name__ == "__main__":
    main()
