#!/usr/bin/env python3
"""Verify Qianlier as a LAN HTTP proxy for a simulated phone.

The script plays the role of a phone that configured its Wi-Fi HTTP proxy to
the desktop Qianlier instance at ``http://<LAN_IP>:<http_port>`` and checks
that HTTP and HTTPS traffic works end to end:

* HTTP plaintext through the wildcard LAN listener, with a local origin server
  covering HTML, JSON, CSS, JS, plain text, XML, SVG, PNG, JPEG, GIF, animated
  GIF, binary, download, gzip, redirect, form POST and SSE.
* HTTPS CONNECT for a host outside ``ssl_proxying_hosts`` (TLS passthrough):
  the origin certificate must remain untouched and the session must be recorded
  as ``tls_passthrough`` with no decrypted body.
* HTTPS CONNECT for hosts inside ``ssl_proxying_hosts`` (MITM): Qianlier signs
  the leaf certificate, decrypts and captures the response, including an
  HTTP/2 client request to an HTTP/1.1-only origin (the regression this work
  fixed in ``crates/proxy/src/forwarder.rs``).
* ``/cert`` download, trust chain and the rule that ``/cert`` is not recorded
  as a traffic session.
* ``session_store.json`` assertions (when ``full_persistence`` is enabled):
  LAN client address, server address, inspection mode, decoded bodies and
  headers.

Usage:
    ./scripts/verify_phone_proxy.sh
    ./scripts/verify_phone_proxy.sh --lan-ip 192.168.3.209 --http-port 8080
    HOME=/tmp/qianlier-iso ./scripts/verify_phone_proxy.sh

Exit codes: 0 = no FAIL (SKIP allowed), 1 = at least one FAIL, 2 = setup error.
"""

from __future__ import annotations

import argparse
import base64
import gzip
import http.server
import ipaddress
import json
import os
import re
import shutil
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path

try:
    from PIL import Image  # type: ignore
except Exception:  # pragma: no cover - PIL is optional
    Image = None


PHONE_UA = "QianlierPhoneSim/1.0 (iPhone; iOS 18.0; simulated LAN client)"
ORIGIN_HEADER = "qianlier-local-test"

# ---------------------------------------------------------------------------
# Deterministic fixtures (mirrors scripts/verify_proxy.sh data-type coverage).
# ---------------------------------------------------------------------------

HTML_BYTES = (
    '<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">'
    "<title>测试页面</title></head><body><h1>你好 Qianlier</h1>"
    "<p>手机代理测试 HTML</p></body></html>"
).encode("utf-8")

JSON_BYTES = (
    '{\n  "ok": true,\n  "message": "你好，钱列！",\n  "count": 42,\n'
    '  "nested": {\n    "items": [\n      1,\n      2,\n      3\n    ],\n'
    '    "flag": false\n  },\n  "url": "https://example.com"\n}'
).encode("utf-8")

CSS_BYTES = (
    "body { background: #f5f5f5; color: #333; "
    "font-family: -apple-system, sans-serif; }\n"
    ".card { padding: 12px; border-radius: 8px; }\n"
).encode("utf-8")

JS_BYTES = (
    "export function greet(name) {\n"
    "  return `你好, ${name}!`;\n"
    "}\n"
    "console.log(greet('Qianlier'));\n"
).encode("utf-8")

TEXT_BYTES = "纯文本测试 plain text\n第二行：UTF-8 中文内容\n".encode("utf-8")

XML_BYTES = (
    '<?xml version="1.0" encoding="UTF-8"?>'
    '<catalog><book id="1"><title>钱列测试</title></book></catalog>'
).encode("utf-8")

SVG_BYTES = (
    '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60">'
    '<rect width="120" height="60" fill="#4f46e5"/>'
    '<text x="12" y="36" fill="#fff" font-size="16">Qianlier</text></svg>'
).encode("utf-8")

PNG_BYTES = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAGAAAABACAIAAABqVuVZAAAAmUlEQVR4nO3QARHAIBDAsAeFyEbW"
    "FIwaSK4KuubcPaP9P4EXg4JBwaBgUDAoGBQMCgYFg4JBwaBgUDAoGBQMCgYFg4JBwaBgUDAoGBQM"
    "CgYFg4JBwaBgUDAoGBQMCgYFg4JBwaBgUDAoGBQMCgYFg4JBwaBgUDAoGBQMCgYFg4JBwaBgUDAo"
    "GBQMCgYFg4JBwaBgUDAoGDRvH5f0Albo2B/LAAAAAElFTkSuQmCC"
)

JPEG_BYTES = base64.b64decode(
    "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAUDBAQEAwUEBAQFBQUGBwwIBwcHBw8LCwkMEQ8SEhEP"
    "ERETFhwXExQaFRERGCEYGh0dHx8fExciJCIeJBweHx7/2wBDAQUFBQcGBw4ICA4eFBEUHh4eHh4e"
    "Hh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh7/wAARCAAwAEADASIA"
    "AhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQA"
    "AAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3"
    "ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWm"
    "p6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEA"
    "AwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSEx"
    "BhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElK"
    "U1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3"
    "uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwDlaKK9"
    "V8B+EvD2p+FLK+vtP824l8ze/nSLnEjAcBgOgFfb8S8S4XhzCxxWKjKUZSUfdSbu031a00fU+Ayj"
    "KK2a1nRotJpX1v3S6J9zyqivcf8AhA/Cn/QK/wDJiX/4qj/hA/Cn/QK/8mJf/iq+H/4jHkf/AD6q"
    "/wDgMP8A5M+i/wBQsx/nh98v/kTw6ivcf+ED8Kf9Ar/yYl/+Ko/4QPwp/wBAr/yYl/8AiqP+Ix5H"
    "/wA+qv8A4DD/AOTD/ULMf54ffL/5E8Oorq/ifpGn6Nr8Frptv5ELWqyMu9myxdxnLEnoBXKV+kZT"
    "mdLNMFTxlFNRmrq9r/Oza/E+Tx2EngsRPD1Gm4uztt+gV7j8L/8AkRdO/wC2v/o168Or3H4X/wDI"
    "i6d/21/9GvX5v4x/8iOl/wBfY/8ApEz6zgL/AJGM/wDA/wD0qJ01FFFfzWfrYUUUUAeQ/Gn/AJGm"
    "2/68k/8AQ3rhq7n40/8AI023/Xkn/ob1w1f2DwL/AMk9hP8AD+rPwniT/ka1/wDEFdz4X+IH9iaF"
    "b6X/AGT9o8nd+8+07d25i3TafX1rhqK9bOcjwGdUFh8dT54J8yV2tUmr+609mzhwGZYnL6jq4aXL"
    "Jq2yemj6p9j0z/hav/UB/wDJv/7Cj/hav/UB/wDJv/7CvM6K+a/4hnwx/wBAv/k9T/5M9f8A1vzj"
    "/n9/5LH/AORPTP8Ahav/AFAf/Jv/AOwo/wCFq/8AUB/8m/8A7CvM6KP+IZ8Mf9Av/k9T/wCTD/W/"
    "OP8An9/5LH/5E3fGniD/AISTVIr77J9l2QCLZ5m/OGY5zgf3v0rCoor7DAYGhl+HhhsPHlhFWSu3"
    "ZeruzwsTiauKqyrVXeUt3/wx/9k="
)

GIF_BYTES = base64.b64decode(
    "R0lGODdhIAAgAIEAAP8AAAD/AAAAAAAAACwAAAAAIAAgAEAIagABCBxIsKDBgwgDKFzIsKHDhQkf"
    "SpQYcaJFiAcvagxQcSPFjB4nIhxJsqTJkyNDigSp0mHHlhgNwnTJcqbClzNR6tzJs6fPgjYZ"
    "4oQ5tGVRlUdDJvW4dGNTjU8vRrU4daXMoDd/at1KMCAAOw=="
)

GIF_ANIM_BYTES = base64.b64decode(
    "R0lGODlhMAAwAIEAAAAAAP8AAAAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQADAAAACwAAAAA"
    "MAAwAAAIlQABCBxIsKDBgwgTKlzIsKHDhxAjSpxIsaLFixgzatzoMIDHjyBDihwJEiLJkyhD"
    "mkzJkuTKljA/vowJcyZNljZvosyp0+XDni15AlX5c+jOokZ9dkyqtCHTpgyfjhTKlGpSq0ax"
    "DtUKlGtPrzrB3hRLk2xMszWRSpWpdm0AtEHbroWLU65Ujnjz6t3Lt6/fv4AD4w0IACH5BAEM"
    "AAIALAgACAAgACAAgQAAAAD/AAAAAAAAAAg1AAMIHEiwoMGDCBMqXMiwocOHECNKnEixosWL"
    "GDNq3Mixo8ePIEOKHEmypMmTKFOqXMlSZEAAIfkEAQwAAgAsCAAIACAAIACBAAAAAAD/AAAA"
    "AAAACDUAAwgcSLCgwYMIEypcyLChw4cQI0qcSLGixYsYM2rcyLGjx48gQ4ocSbKkyZMoU6pc"
    "yVJkQAA7"
)

BINARY_BYTES = bytes(range(256)) * 2
DOWNLOAD_BYTES = b"Qianlier download payload\n" + bytes(range(64))
GZIP_BYTES = gzip.compress(JSON_BYTES, mtime=0)
FORM_BODY = "name=qianlier&msg=你好"
FORM_RESPONSE = b"form received: name=qianlier, msg=\xe4\xbd\xa0\xe5\xa5\xbd"
SSE_BODY = "".join(
    f"id: {i}\ndata: 事件 {i} hello\n\n" for i in range(3)
).encode("utf-8")
REDIRECT_BODY = b"redirecting"
FORM_HTML = (
    b'<!doctype html><meta charset="utf-8"><form method="post" action="/form">'
    b'<input name="name" value="qianlier"><button>submit</button></form>'
)

# ---------------------------------------------------------------------------
# Local origin server (HTTP + HTTPS) embedded in this script.
# ---------------------------------------------------------------------------


class OriginHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):  # keep script output clean
        pass

    def _send(self, status, ctype, body, extra=None):
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("X-Origin-Server", ORIGIN_HEADER)
        self.send_header("Cache-Control", "no-store")
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def do_GET(self):
        path = urllib.parse.urlsplit(self.path).path
        if path == "/health":
            self._send(200, "text/plain; charset=utf-8", b"OK")
        elif path == "/html":
            self._send(200, "text/html; charset=utf-8", HTML_BYTES)
        elif path == "/json":
            self._send(200, "application/json; charset=utf-8", JSON_BYTES)
        elif path == "/css":
            self._send(200, "text/css; charset=utf-8", CSS_BYTES)
        elif path == "/js":
            self._send(200, "application/javascript; charset=utf-8", JS_BYTES)
        elif path == "/text":
            self._send(200, "text/plain; charset=utf-8", TEXT_BYTES)
        elif path == "/xml":
            self._send(200, "application/xml; charset=utf-8", XML_BYTES)
        elif path == "/svg":
            self._send(200, "image/svg+xml", SVG_BYTES)
        elif path == "/png":
            self._send(200, "image/png", PNG_BYTES)
        elif path == "/jpg":
            self._send(200, "image/jpeg", JPEG_BYTES)
        elif path == "/gif":
            self._send(200, "image/gif", GIF_BYTES)
        elif path == "/gif-animated":
            self._send(200, "image/gif", GIF_ANIM_BYTES)
        elif path == "/binary":
            self._send(200, "application/octet-stream", BINARY_BYTES)
        elif path == "/download":
            self._send(
                200,
                "application/octet-stream",
                DOWNLOAD_BYTES,
                {"Content-Disposition": 'attachment; filename="report.bin"'},
            )
        elif path == "/gzip":
            self._send(
                200,
                "application/json; charset=utf-8",
                GZIP_BYTES,
                {"Content-Encoding": "gzip"},
            )
        elif path == "/redirect":
            self._send(302, "text/plain; charset=utf-8", REDIRECT_BODY, {"Location": "/html"})
        elif path == "/form":
            self._send(200, "text/html; charset=utf-8", FORM_HTML)
        elif path == "/sse":
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream; charset=utf-8")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "close")
            self.send_header("X-Origin-Server", ORIGIN_HEADER)
            self.end_headers()
            try:
                for i in range(3):
                    self.wfile.write(f"id: {i}\ndata: 事件 {i} hello\n\n".encode("utf-8"))
                    self.wfile.flush()
                    time.sleep(0.2)
            except (BrokenPipeError, ConnectionResetError):
                pass
            self.close_connection = True
        elif path == "/echo":
            length = int(self.headers.get("Content-Length") or 0)
            body = self.rfile.read(length) if length else b""
            ctype = self.headers.get("Content-Type", "application/octet-stream")
            self._send(200, ctype, body)
        else:
            self._send(404, "text/plain; charset=utf-8", b"not found")

    def do_POST(self):
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else b""
        path = urllib.parse.urlsplit(self.path).path
        if path == "/form":
            fields = urllib.parse.parse_qs(body.decode("utf-8", "replace"))
            out = "form received: " + ", ".join(
                f"{k}={','.join(v)}" for k, v in fields.items()
            )
            self._send(200, "text/plain; charset=utf-8", out.encode("utf-8"))
        elif path == "/echo":
            ctype = self.headers.get("Content-Type", "application/octet-stream")
            self._send(200, ctype, body)
        else:
            self._send(404, "text/plain; charset=utf-8", b"not found")


class TlsThreadingHTTPServer(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, server_address, handler_class, ssl_context):
        self.ssl_context = ssl_context
        super().__init__(server_address, handler_class)

    def get_request(self):
        sock, addr = super().get_request()
        try:
            return self.ssl_context.wrap_socket(sock, server_side=True), addr
        except (ssl.SSLError, OSError) as exc:
            try:
                sock.close()
            except OSError:
                pass
            # Let BaseServer._handle_request_noblock skip this connection so
            # serve_forever can observe shutdown requests instead of blocking
            # inside accept() forever.
            raise OSError("TLS handshake failed") from exc


def start_origin_servers(http_port, https_port, cert_pem, key_pem, tmp_dir):
    try:
        http_srv = http.server.ThreadingHTTPServer(("127.0.0.1", http_port), OriginHandler)
    except OSError as exc:
        raise SetupError(
            f"无法监听本地 HTTP origin 127.0.0.1:{http_port}: {exc}；"
            "请释放该端口或使用 --origin-http-port 指定其他端口"
        )
    http_srv.daemon_threads = True
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    try:
        ctx.load_cert_chain(str(cert_pem), str(key_pem))
    except Exception as exc:
        http_srv.server_close()
        raise SetupError(f"加载本地 origin HTTPS 证书失败: {exc}")
    try:
        https_srv = TlsThreadingHTTPServer(("127.0.0.1", https_port), OriginHandler, ctx)
    except OSError as exc:
        http_srv.server_close()
        raise SetupError(
            f"无法监听本地 HTTPS origin 127.0.0.1:{https_port}: {exc}；"
            "请释放该端口或使用 --origin-https-port 指定其他端口"
        )
    threads = []
    for srv in (http_srv, https_srv):
        t = threading.Thread(target=srv.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True)
        t.start()
        threads.append(t)
    return http_srv, https_srv


# ---------------------------------------------------------------------------
# Output helpers
# ---------------------------------------------------------------------------


class SetupError(Exception):
    pass


class Report:
    def __init__(self, color=None):
        self.passed = 0
        self.failed = 0
        self.skipped = 0
        self.failures = []
        use_color = sys.stdout.isatty() if color is None else color
        if use_color:
            self.green = "\033[32m"
            self.red = "\033[31m"
            self.yellow = "\033[33m"
            self.cyan = "\033[36m"
            self.reset = "\033[0m"
        else:
            self.green = self.red = self.yellow = self.cyan = self.reset = ""

    def ok(self, label, detail=""):
        self.passed += 1
        suffix = f" → {detail}" if detail else ""
        print(f"  {self.green}PASS{self.reset} {label}{suffix}", flush=True)

    def fail(self, label, detail=""):
        self.failed += 1
        self.failures.append((label, detail))
        suffix = f" → {detail}" if detail else ""
        print(f"  {self.red}FAIL{self.reset} {label}{suffix}", flush=True)

    def skip(self, label, detail=""):
        self.skipped += 1
        suffix = f" → {detail}" if detail else ""
        print(f"  {self.yellow}SKIP{self.reset} {label}{suffix}", flush=True)

    def info(self, text):
        print(f"  {self.cyan}INFO{self.reset} {text}", flush=True)


def section(title):
    print(f"\n=== {title} ===", flush=True)


# ---------------------------------------------------------------------------
# Small subprocess / network helpers
# ---------------------------------------------------------------------------


def run_cmd(cmd, timeout=20, input_bytes=None):
    try:
        return subprocess.run(
            cmd,
            input=input_bytes,
            capture_output=True,
            timeout=timeout,
        )
    except FileNotFoundError:
        return None
    except subprocess.TimeoutExpired:
        class _Timeout:
            returncode = 124
            stdout = b""
            stderr = b"timeout"

        return _Timeout()


def run_quiet(cmd):
    proc = run_cmd(cmd, timeout=5)
    if proc is None or proc.returncode != 0:
        return None
    return proc.stdout.decode("utf-8", "replace")


def load_json_file(path):
    try:
        with open(path, "r", encoding="utf-8") as f:
            return json.load(f)
    except Exception:
        return None


def classify_ipv4(ip):
    try:
        addr = ipaddress.IPv4Address(ip)
    except ValueError:
        return "invalid"
    if addr.is_loopback:
        return "loopback"
    if addr.is_link_local:
        return "link_local"
    if addr.is_unspecified or addr.is_multicast or addr.is_reserved:
        return "unusable"
    if addr in ipaddress.IPv4Network("198.18.0.0/15"):
        return "benchmark"
    return "ok"


def detect_lan_ipv4():
    for iface in ("en0", "en1", "en2", "en3", "en4", "en5"):
        out = run_quiet(["ipconfig", "getifaddr", iface])
        if out and classify_ipv4(out.strip()) == "ok":
            return out.strip(), iface
    route = run_quiet(["route", "-n", "get", "default"])
    if route:
        m = re.search(r"interface:\s*(\S+)", route)
        if m:
            iface = m.group(1)
            if not iface.startswith(("lo", "utun", "ipsec", "ppp")):
                out = run_quiet(["ipconfig", "getifaddr", iface])
                if out and classify_ipv4(out.strip()) == "ok":
                    return out.strip(), iface
    ifconfig = run_quiet(["ifconfig"])
    if ifconfig:
        iface = None
        for line in ifconfig.splitlines():
            if line and not line[0].isspace() and ":" in line:
                iface = line.split(":", 1)[0]
            m = re.search(r"\binet (\d+\.\d+\.\d+\.\d+)\b", line)
            if m and iface and not iface.startswith(
                ("lo", "utun", "ipsec", "ppp", "awdl", "llw", "bridge", "anpi", "gif", "stf")
            ):
                ip = m.group(1)
                if classify_ipv4(ip) == "ok":
                    return ip, iface
    return None, None


def parse_header_file(path):
    blocks = []
    current = {}
    try:
        text = Path(path).read_text(encoding="utf-8", errors="replace")
    except OSError:
        return {}
    for line in text.splitlines():
        if line.startswith("HTTP/"):
            if current:
                blocks.append(current)
            current = {}
            continue
        if ":" in line:
            k, v = line.split(":", 1)
            current.setdefault(k.strip().lower(), []).append(v.strip())
    if current:
        blocks.append(current)
    return blocks[-1] if blocks else {}


def header_values(headers, name):
    vals = []
    lname = name.lower()
    for k, v in (headers or {}).items():
        if str(k).lower() == lname:
            if isinstance(v, list):
                vals.extend(str(x) for x in v)
            else:
                vals.append(str(v))
    return vals


def header_first(headers, name):
    vals = header_values(headers, name)
    return vals[0] if vals else None


class CurlResult:
    def __init__(self, proc, headers_path, body_path):
        self.proc = proc
        self.returncode = proc.returncode if proc is not None else 127
        self.stderr = (proc.stderr or b"").decode("utf-8", "replace") if proc is not None else "curl not found"
        stdout = (proc.stdout or b"").decode("utf-8", "replace").strip() if proc is not None else ""
        code, _, version = stdout.partition("|")
        self.code = code.strip() if code.strip() else "000"
        self.http_version = version.strip()
        self.headers = parse_header_file(headers_path)
        try:
            self.body = Path(body_path).read_bytes()
        except OSError:
            self.body = b""

    @property
    def ok(self):
        return self.returncode == 0 and self.code.isdigit() and self.code != "000"


def curl_request(
    url,
    *,
    proxy_url=None,
    headers_path,
    body_path,
    extra=None,
    timeout=25,
    follow=False,
    cacert=None,
    http_version=None,
    compressed=False,
    direct=False,
    max_time=None,
):
    cmd = [
        "curl",
        "-sS",
        "--connect-timeout",
        "5",
        "--max-time",
        str(max_time if max_time is not None else timeout),
        "-A",
        PHONE_UA,
        "-D",
        str(headers_path),
        "-o",
        str(body_path),
        "-w",
        "%{http_code}|%{http_version}",
    ]
    if direct:
        cmd += ["--noproxy", "*"]
    else:
        cmd += ["--noproxy", "", "-x", proxy_url]
    if follow:
        cmd.append("-L")
    if cacert:
        cmd += ["--cacert", str(cacert)]
    if http_version:
        cmd.append(http_version)
    if compressed:
        cmd.append("--compressed")
    if extra:
        cmd += extra
    cmd.append(url)
    proc = run_cmd(cmd, timeout=(max_time if max_time is not None else timeout) + 10)
    return CurlResult(proc, headers_path, body_path)


def direct_probe(url, timeout=8):
    """Return HTTP status of a direct (no proxy) GET, or None if unreachable."""
    proc = run_cmd(
        [
            "curl",
            "-sS",
            "--noproxy",
            "*",
            "--connect-timeout",
            "4",
            "--max-time",
            str(timeout),
            "-o",
            "/dev/null",
            "-w",
            "%{http_code}",
            url,
        ],
        timeout=timeout + 5,
    )
    if proc is None or proc.returncode != 0:
        return None
    code = (proc.stdout or b"").decode("utf-8", "replace").strip()
    return code if code.isdigit() and code != "000" else None


def openssl_peer(connect, *, proxy=None, servername=None, cafile=None, timeout=12):
    cmd = ["openssl", "s_client", "-connect", connect]
    if proxy:
        cmd += ["-proxy", proxy]
    if servername:
        cmd += ["-servername", servername]
    if cafile:
        cmd += ["-CAfile", str(cafile), "-verify_return_error"]
    proc = run_cmd(cmd, timeout=timeout, input_bytes=b"")
    if proc is None:
        return "", "openssl not found", 127
    return (
        (proc.stdout or b"").decode("utf-8", "replace"),
        (proc.stderr or b"").decode("utf-8", "replace"),
        proc.returncode,
    )


def x509_subject_issuer(path):
    proc = run_cmd(["openssl", "x509", "-in", str(path), "-noout", "-subject", "-issuer"], timeout=8)
    if proc is None or proc.returncode != 0:
        return "", ""
    text = (proc.stdout or b"").decode("utf-8", "replace")
    subject = ""
    issuer = ""
    for line in text.splitlines():
        if line.startswith("subject="):
            subject = line.split("=", 1)[1].strip()
        elif line.startswith("issuer="):
            issuer = line.split("=", 1)[1].strip()
    return subject, issuer


def x509_fingerprint(path):
    proc = run_cmd(
        ["openssl", "x509", "-in", str(path), "-noout", "-fingerprint", "-sha256"], timeout=8
    )
    if proc is None or proc.returncode != 0:
        return None
    return (proc.stdout or b"").decode("utf-8", "replace").strip()


# ---------------------------------------------------------------------------
# Body validators (pure stdlib; PIL used only as an optional extra check)
# ---------------------------------------------------------------------------


class ValidationError(Exception):
    pass


def require(cond, msg):
    if not cond:
        raise ValidationError(msg)


def pil_check(data, expected_format=None, expected_size=None, expected_frames=None):
    if Image is None:
        return ""
    try:
        import io

        with Image.open(io.BytesIO(data)) as im:
            im.load()
            if expected_format and im.format != expected_format:
                raise ValidationError(f"PIL 识别格式为 {im.format}，期望 {expected_format}")
            if expected_size and im.size != tuple(expected_size):
                raise ValidationError(f"PIL 尺寸为 {im.size}，期望 {expected_size}")
            if expected_frames is not None:
                frames = getattr(im, "n_frames", 1)
                if frames != expected_frames:
                    raise ValidationError(f"PIL 帧数为 {frames}，期望 {expected_frames}")
    except ValidationError:
        raise
    except Exception as exc:
        raise ValidationError(f"PIL 解码失败: {exc}")
    return "，PIL 解码通过"


def parse_png(data):
    require(data[:8] == b"\x89PNG\r\n\x1a\n", "PNG 签名错误")
    pos = 8
    width = height = None
    color_type = interlace = None
    idat = bytearray()
    seen_iend = False
    while pos + 8 <= len(data):
        length = struct.unpack_from(">I", data, pos)[0]
        ctype = data[pos + 4 : pos + 8]
        require(pos + 12 + length <= len(data), f"PNG 块 {ctype!r} 长度越界")
        chunk = data[pos + 8 : pos + 8 + length]
        crc = struct.unpack_from(">I", data, pos + 8 + length)[0]
        require(zlib.crc32(ctype + chunk) & 0xFFFFFFFF == crc, f"PNG 块 {ctype!r} CRC 错误")
        if ctype == b"IHDR":
            width, height, _depth, color_type, _comp, _filt, interlace = struct.unpack(
                ">IIBBBBB", chunk
            )
        elif ctype == b"IDAT":
            idat.extend(chunk)
        elif ctype == b"IEND":
            seen_iend = True
        pos += 12 + length
    require(width is not None and height is not None, "PNG 缺少 IHDR")
    require(seen_iend, "PNG 缺少 IEND")
    require(idat, "PNG 缺少 IDAT")
    raw = zlib.decompress(bytes(idat))
    if interlace == 0:
        channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(color_type)
        if channels:
            require(
                len(raw) == height * (1 + width * channels),
                f"PNG 解压长度 {len(raw)} 与 {width}x{height} 不符",
            )
    return width, height


def parse_jpeg(data):
    require(data[:2] == b"\xff\xd8", "JPEG 缺少 SOI")
    require(data[-2:] == b"\xff\xd9", "JPEG 缺少 EOI")
    pos = 2
    width = height = None
    while pos + 2 <= len(data):
        require(data[pos] == 0xFF, f"JPEG 标记错位 @ {pos}")
        while pos < len(data) and data[pos] == 0xFF:
            pos += 1
        require(pos < len(data), "JPEG 标记截断")
        marker = data[pos]
        pos += 1
        if marker in (0xD8, 0xD9) or 0xD0 <= marker <= 0xD7:
            continue
        require(pos + 2 <= len(data), "JPEG 段截断")
        seg_len = struct.unpack_from(">H", data, pos)[0]
        require(seg_len >= 2 and pos + seg_len <= len(data), "JPEG 段长度越界")
        if marker in (0xC0, 0xC1, 0xC2, 0xC3, 0xC5, 0xC6, 0xC7, 0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF):
            require(seg_len >= 7, "JPEG SOF 段过短")
            height, width = struct.unpack_from(">HH", data, pos + 3)
            break
        if marker == 0xDA:
            break
        pos += seg_len
    require(width is not None, "JPEG 缺少 SOF")
    return width, height


def parse_gif(data):
    require(data[:6] in (b"GIF87a", b"GIF89a"), "GIF 签名错误")
    width, height = struct.unpack_from("<HH", data, 6)
    packed = data[10]
    pos = 13
    if packed & 0x80:
        pos += 3 * (2 ** ((packed & 0x07) + 1))
    frames = 0
    loop = None
    require(len(data) > pos, "GIF 数据过短")
    while pos < len(data):
        block = data[pos]
        pos += 1
        if block == 0x3B:
            break
        if block == 0x21:
            require(pos < len(data), "GIF 扩展块截断")
            label = data[pos]
            pos += 1
            if label == 0xFF:
                require(pos < len(data), "GIF 应用扩展截断")
                size = data[pos]
                pos += 1
                ident = data[pos : pos + size]
                pos += size
                sub_blocks = []
                while pos < len(data):
                    n = data[pos]
                    pos += 1
                    if n == 0:
                        break
                    sub_blocks.append(data[pos : pos + n])
                    pos += n
                if ident.startswith(b"NETSCAPE2.0") and sub_blocks and len(sub_blocks[0]) >= 3:
                    loop = struct.unpack_from("<H", sub_blocks[0], 1)[0]
            else:
                while pos < len(data):
                    n = data[pos]
                    pos += 1
                    if n == 0:
                        break
                    pos += n
        elif block == 0x2C:
            frames += 1
            require(pos + 9 <= len(data), "GIF 图像描述符截断")
            img_packed = data[pos + 8]
            pos += 9
            if img_packed & 0x80:
                pos += 3 * (2 ** ((img_packed & 0x07) + 1))
            require(pos < len(data), "GIF LZW 最小码长截断")
            pos += 1
            while pos < len(data):
                n = data[pos]
                pos += 1
                if n == 0:
                    break
                pos += n
        else:
            raise ValidationError(f"未知 GIF 块 0x{block:02x} @ {pos - 1}")
    require(frames > 0, "GIF 无图像帧")
    return width, height, frames, loop


def validate_local_body(kind, body, headers):
    if kind == "html":
        text = body.decode("utf-8")
        require("<!doctype html>" in text.lower(), "HTML 缺少 doctype")
        require("<title>测试页面</title>" in text, "HTML 标题不符")
        require("你好 Qianlier" in text, "HTML 中文内容不符")
        return f"HTML {len(body)} B，UTF-8 中文正常"
    if kind == "json":
        text = body.decode("utf-8")
        data = json.loads(text)
        require(data.get("ok") is True, "JSON ok 字段不符")
        require(data.get("message") == "你好，钱列！", "JSON message 字段不符")
        require(data.get("count") == 42, "JSON count 字段不符")
        require(data.get("nested") == {"items": [1, 2, 3], "flag": False}, "JSON nested 字段不符")
        require(data.get("url") == "https://example.com", "JSON url 字段不符")
        return f"JSON {len(body)} B，可解析（ok=true, message=你好，钱列！, count=42）"
    if kind == "css":
        text = body.decode("utf-8")
        require("border-radius: 8px" in text and "font-family" in text, "CSS 内容不符")
        return f"CSS {len(body)} B，UTF-8 正常"
    if kind == "js":
        text = body.decode("utf-8")
        require("export function greet" in text and "你好" in text, "JS 内容不符")
        return f"JS {len(body)} B，UTF-8 正常"
    if kind == "text":
        text = body.decode("utf-8")
        require("纯文本测试 plain text" in text and "UTF-8 中文内容" in text, "文本内容不符")
        return f"纯文本 {len(body)} B，中文无乱码"
    if kind == "xml":
        text = body.decode("utf-8")
        root = ET.fromstring(text)
        require(root.tag == "catalog", f"XML 根元素为 {root.tag}")
        require(root.findtext("book/title") == "钱列测试", "XML title 不符")
        return f"XML {len(body)} B，可解析（catalog/book/title=钱列测试）"
    if kind == "svg":
        text = body.decode("utf-8")
        root = ET.fromstring(text)
        require(root.tag.endswith("svg"), "SVG 根元素不符")
        require(root.attrib.get("width") == "120" and root.attrib.get("height") == "60", "SVG 尺寸不符")
        require("Qianlier" in text, "SVG 文本不符")
        return f"SVG {len(body)} B，120x60"
    if kind == "png":
        width, height = parse_png(body)
        require((width, height) == (96, 64), f"PNG 尺寸 {width}x{height}，期望 96x64")
        extra = pil_check(body, "PNG", (96, 64))
        return f"PNG {width}x{height}，{len(body)} B，CRC/IDAT 正常{extra}"
    if kind == "jpeg":
        width, height = parse_jpeg(body)
        require((width, height) == (64, 48), f"JPEG 尺寸 {width}x{height}，期望 64x48")
        extra = pil_check(body, "JPEG", (64, 48))
        return f"JPEG {width}x{height}，{len(body)} B，SOI/SOF/EOI 正常{extra}"
    if kind == "gif":
        width, height, frames, _loop = parse_gif(body)
        require((width, height) == (32, 32), f"GIF 尺寸 {width}x{height}，期望 32x32")
        require(frames == 1, f"GIF 帧数 {frames}，期望 1")
        extra = pil_check(body, "GIF", (32, 32), 1)
        return f"GIF {width}x{height}，{frames} 帧，{len(body)} B{extra}"
    if kind == "gif_anim":
        width, height, frames, loop = parse_gif(body)
        require((width, height) == (48, 48), f"GIF 尺寸 {width}x{height}，期望 48x48")
        require(frames == 3, f"GIF 帧数 {frames}，期望 3")
        require(loop is not None, "动图缺少 NETSCAPE 循环扩展")
        extra = pil_check(body, "GIF", (48, 48), 3)
        return f"GIF 动图 {width}x{height}，{frames} 帧，loop={loop}，{len(body)} B{extra}"
    if kind == "binary":
        require(len(body) == len(BINARY_BYTES), f"二进制长度 {len(body)}，期望 {len(BINARY_BYTES)}")
        require(body == BINARY_BYTES, "二进制字节不一致")
        return f"二进制 {len(body)} B，0x00-0xFF 字节完全一致"
    if kind == "download":
        require(len(body) == len(DOWNLOAD_BYTES), f"下载长度 {len(body)}，期望 {len(DOWNLOAD_BYTES)}")
        require(body == DOWNLOAD_BYTES, "下载字节不一致")
        require(
            "report.bin" in (header_first(headers, "content-disposition") or ""),
            "Content-Disposition 缺少 report.bin",
        )
        return f"下载 {len(body)} B，Content-Disposition 正确"
    if kind == "gzip":
        require(body[:2] == b"\x1f\x8b", "gzip 魔数缺失")
        require(header_first(headers, "content-encoding") == "gzip", "缺少 Content-Encoding: gzip")
        plain = gzip.decompress(body)
        require(plain == JSON_BYTES, "gzip 解压结果与 JSON 原文不一致")
        json.loads(plain.decode("utf-8"))
        return f"gzip {len(body)} B → 解压 {len(plain)} B，JSON 可解析"
    if kind == "redirect":
        require(header_first(headers, "location") == "/html", "Location 不是 /html")
        require(body == REDIRECT_BODY, "302 响应体不符")
        return "302 Location=/html"
    if kind == "form":
        require(body == FORM_RESPONSE, f"表单响应不符: {body!r}")
        return f"表单响应 {len(body)} B，中文解码正常"
    if kind == "sse":
        text = body.decode("utf-8")
        require(header_first(headers, "content-type", ).startswith("text/event-stream"), "SSE Content-Type 不符")
        for i in range(3):
            require(f"data: 事件 {i} hello" in text, f"SSE 缺少事件 {i}")
        return f"SSE {len(body)} B，3 个事件"
    raise ValidationError(f"未知校验类型 {kind}")


def validate_external_body(kind, body, headers, *, snippet=None, size=None):
    if kind == "html":
        text = body.decode("utf-8", "replace")
        require("<html" in text.lower() or "<!doctype html" in text.lower(), "HTML 结构缺失")
        if snippet:
            require(snippet.lower() in text.lower(), f"HTML 不含预期文本 {snippet!r}")
        return f"HTML {len(body)} B"
    if kind == "json":
        text = body.decode("utf-8")
        data = json.loads(text)
        require(isinstance(data, (dict, list)), "JSON 顶层不是对象/数组")
        return f"JSON {len(body)} B，可解析"
    if kind == "xml":
        ET.fromstring(body.decode("utf-8"))
        return f"XML {len(body)} B，可解析"
    if kind == "svg":
        text = body.decode("utf-8", "replace")
        require("<svg" in text, "SVG 缺少 <svg>")
        return f"SVG {len(body)} B"
    if kind == "text":
        text = body.decode("utf-8")
        if snippet:
            require(snippet in text, f"文本不含预期内容 {snippet!r}")
        return f"文本 {len(body)} B，UTF-8 正常"
    if kind == "png":
        width, height = parse_png(body)
        extra = pil_check(body, "PNG", (width, height))
        return f"PNG {width}x{height}，{len(body)} B，CRC/IDAT 正常{extra}"
    if kind == "binary":
        require(len(body) == size, f"二进制长度 {len(body)}，期望 {size}")
        return f"二进制 {len(body)} B"
    raise ValidationError(f"未知外部校验类型 {kind}")


# ---------------------------------------------------------------------------
# Session store checker
# ---------------------------------------------------------------------------


class SessionChecker:
    def __init__(self, store_path, client_ip, server_addr):
        self.store_path = Path(store_path)
        self.client_ip = client_ip
        self.server_addr = server_addr
        self.consumed = set()
        records = self.load()
        self.baseline = {
            r.get("id") for r in (records or []) if isinstance(r, dict) and r.get("id") is not None
        }

    def load(self):
        for _ in range(12):
            try:
                with open(self.store_path, "r", encoding="utf-8") as f:
                    data = json.load(f)
                if isinstance(data, list):
                    return data
            except (FileNotFoundError, json.JSONDecodeError, OSError):
                time.sleep(0.05)
        return None

    def find(self, *, host=None, path=None, method=None, uri=None, timeout=3.0, consume=True):
        deadline = time.time() + timeout
        while True:
            records = self.load()
            if records:
                for rec in reversed(records):
                    if not isinstance(rec, dict):
                        continue
                    rid = rec.get("id")
                    if rid in self.baseline or rid in self.consumed:
                        continue
                    detail = rec.get("detail") or {}
                    meta = detail.get("metadata") or {}
                    req = detail.get("request") or {}
                    client = str(meta.get("client_addr") or "")
                    if not client.startswith(self.client_ip + ":"):
                        continue
                    if meta.get("server_addr") != self.server_addr:
                        continue
                    if method is not None and rec.get("method") != method:
                        continue
                    if host is not None and rec.get("host") != host:
                        continue
                    if path is not None and (rec.get("path") or "") != path:
                        continue
                    if uri is not None and req.get("uri") != uri:
                        continue
                    if consume:
                        self.consumed.add(rid)
                    return rec
            if time.time() >= deadline:
                return None
            time.sleep(0.1)

    def new_records(self):
        records = self.load() or []
        return [
            r
            for r in records
            if isinstance(r, dict) and r.get("id") not in self.baseline
        ]


def session_body_bytes(resp):
    body = resp.get("body") or {}
    content = body.get("content") or {}
    if content.get("type") == "Text":
        return (content.get("data") or "").encode("utf-8")
    if content.get("type") == "Base64":
        try:
            return base64.b64decode(content.get("data") or "")
        except Exception:
            return b""
    return b""


def check_session_http(
    report,
    checker,
    *,
    label,
    origin_host,
    path,
    method,
    expected_status,
    expected_body,
    expected_type,
    body_kind,
    request_body=None,
    expected_headers=None,
):
    if checker is None:
        return None
    rec = checker.find(host=origin_host, path=path, method=method)
    if rec is None:
        report.fail(
            label,
            f"session_store 未找到新记录 {method} {origin_host}{path}（client={checker.client_ip}:*）",
        )
        return None
    problems = []
    detail = rec.get("detail") or {}
    meta = detail.get("metadata") or {}
    req = detail.get("request") or {}
    resp = detail.get("response") or {}
    if rec.get("status_code") != expected_status:
        problems.append(f"status={rec.get('status_code')} 期望 {expected_status}")
    if meta.get("inspection_mode") != "http":
        problems.append(f"inspection_mode={meta.get('inspection_mode')!r} 期望 'http'")
    if meta.get("server_addr") != checker.server_addr:
        problems.append(f"server_addr={meta.get('server_addr')!r} 期望 {checker.server_addr!r}")
    client = str(meta.get("client_addr") or "")
    if not client.startswith(checker.client_ip + ":"):
        problems.append(f"client_addr={client!r} 不是 LAN 客户端")
    if rec.get("tls_enabled"):
        problems.append("tls_enabled 应为 false")
    expected_uri = f"http://{origin_host}{path}"
    if req.get("uri") != expected_uri:
        problems.append(f"request.uri={req.get('uri')!r} 期望 {expected_uri!r}")
    resp_ct = str(resp.get("content_type") or "")
    if expected_type and not resp_ct.startswith(expected_type):
        problems.append(f"response.content_type={resp_ct!r} 期望前缀 {expected_type!r}")
    body = resp.get("body") or {}
    content = body.get("content") or {}
    if body.get("truncated"):
        problems.append("response.body.truncated=true")
    if body_kind == "binary":
        if content.get("type") != "Base64":
            problems.append(f"response.body.content.type={content.get('type')!r} 期望 Base64")
        elif session_body_bytes(resp) != expected_body:
            problems.append(
                f"会话正文与响应不一致（{len(session_body_bytes(resp))} B vs {len(expected_body)} B）"
            )
    else:
        if content.get("type") != "Text":
            problems.append(f"response.body.content.type={content.get('type')!r} 期望 Text")
        elif session_body_bytes(resp) != expected_body:
            problems.append(
                f"会话正文与响应不一致（{len(session_body_bytes(resp))} B vs {len(expected_body)} B）"
            )
    if request_body is not None:
        rbody = req.get("body") or {}
        rcontent = rbody.get("content") or {}
        if rcontent.get("type") != "Text" or rcontent.get("data") != request_body:
            problems.append(
                f"request.body={rcontent.get('type')!r} data={rcontent.get('data')!r} 期望 {request_body!r}"
            )
        if not str(req.get("content_type") or "").startswith("application/x-www-form-urlencoded"):
            problems.append(f"request.content_type={req.get('content_type')!r}")
    for hname, needle in (expected_headers or {}).items():
        vals = header_values(resp.get("headers"), hname)
        if not any(needle in v for v in vals):
            problems.append(f"response.headers[{hname}]={vals!r} 不含 {needle!r}")
    if problems:
        report.fail(label, "; ".join(problems))
    else:
        ctype = content.get("type") or "?"
        report.ok(
            label,
            f"client={client}, server={meta.get('server_addr')}, mode=http, "
            f"status={rec.get('status_code')}, body={ctype}({len(expected_body)} B), 响应头已捕获",
        )
    return rec


def check_session_mitm(
    report,
    checker,
    *,
    label,
    host,
    path,
    expected_status,
    expected_body,
    expected_type,
    body_kind,
    http_version_prefix=None,
):
    if checker is None:
        return None
    rec = checker.find(host=host, path=path, method="GET")
    if rec is None:
        report.fail(label, f"session_store 未找到新记录 GET {host}{path}（client={checker.client_ip}:*）")
        return None
    problems = []
    detail = rec.get("detail") or {}
    meta = detail.get("metadata") or {}
    resp = detail.get("response") or {}
    if rec.get("status_code") != expected_status:
        problems.append(f"status={rec.get('status_code')} 期望 {expected_status}")
    if meta.get("inspection_mode") != "https_mitm":
        problems.append(f"inspection_mode={meta.get('inspection_mode')!r} 期望 'https_mitm'")
    if not rec.get("tls_enabled"):
        problems.append("tls_enabled 应为 true")
    if meta.get("server_addr") != checker.server_addr:
        problems.append(f"server_addr={meta.get('server_addr')!r} 期望 {checker.server_addr!r}")
    client = str(meta.get("client_addr") or "")
    if not client.startswith(checker.client_ip + ":"):
        problems.append(f"client_addr={client!r} 不是 LAN 客户端")
    resp_ct = str(resp.get("content_type") or "")
    if expected_type and not resp_ct.startswith(expected_type):
        problems.append(f"response.content_type={resp_ct!r} 期望前缀 {expected_type!r}")
    if http_version_prefix and not str(meta.get("http_version") or "").startswith(http_version_prefix):
        problems.append(
            f"metadata.http_version={meta.get('http_version')!r} 期望前缀 {http_version_prefix!r}"
        )
    body = resp.get("body") or {}
    content = body.get("content") or {}
    if body.get("truncated"):
        problems.append("response.body.truncated=true")
    if body_kind == "binary":
        if content.get("type") != "Base64":
            problems.append(f"response.body.content.type={content.get('type')!r} 期望 Base64")
        elif session_body_bytes(resp) != expected_body:
            problems.append(
                f"会话正文与响应不一致（{len(session_body_bytes(resp))} B vs {len(expected_body)} B）"
            )
    else:
        if content.get("type") != "Text":
            problems.append(f"response.body.content.type={content.get('type')!r} 期望 Text")
        elif session_body_bytes(resp) != expected_body:
            problems.append(
                f"会话正文与响应不一致（{len(session_body_bytes(resp))} B vs {len(expected_body)} B）"
            )
    if problems:
        report.fail(label, "; ".join(problems))
    else:
        ctype = content.get("type") or "?"
        report.ok(
            label,
            f"client={client}, server={meta.get('server_addr')}, mode=https_mitm, "
            f"http_version={meta.get('http_version')}, body={ctype}({len(expected_body)} B)",
        )
    return rec


# ---------------------------------------------------------------------------
# Certificate generation for the local HTTPS origin
# ---------------------------------------------------------------------------


def generate_origin_certs(cert_dir):
    ca_key = cert_dir / "local-ca.key"
    ca_pem = cert_dir / "local-ca.pem"
    srv_key = cert_dir / "server.key"
    srv_csr = cert_dir / "server.csr"
    srv_pem = cert_dir / "server.pem"
    srv_ext = cert_dir / "server.ext"
    srv_ext.write_text(
        "basicConstraints=CA:FALSE\n"
        "keyUsage=digitalSignature,keyEncipherment\n"
        "extendedKeyUsage=serverAuth\n"
        "subjectAltName=DNS:localhost,IP:127.0.0.1\n",
        encoding="utf-8",
    )

    def openssl(args, what):
        proc = run_cmd(["openssl"] + args, timeout=20)
        if proc is None:
            raise SetupError("未找到 openssl，无法生成本地 HTTPS origin 证书")
        if proc.returncode != 0:
            err = (proc.stderr or b"").decode("utf-8", "replace")
            raise SetupError(f"生成{what}失败: {err.strip()}")
        return proc

    openssl(
        [
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            str(ca_key),
            "-out",
            str(ca_pem),
            "-days",
            "2",
            "-subj",
            "/CN=Qianlier Local Test CA",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
        ],
        "本地测试 CA",
    )
    openssl(
        [
            "req",
            "-new",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            str(srv_key),
            "-out",
            str(srv_csr),
            "-subj",
            "/CN=localhost",
        ],
        "本地 origin 证书请求",
    )
    openssl(
        [
            "x509",
            "-req",
            "-in",
            str(srv_csr),
            "-CA",
            str(ca_pem),
            "-CAkey",
            str(ca_key),
            "-CAcreateserial",
            "-out",
            str(srv_pem),
            "-days",
            "2",
            "-sha256",
            "-extfile",
            str(srv_ext),
        ],
        "本地 origin 证书",
    )
    return ca_pem, srv_pem, srv_key


# ---------------------------------------------------------------------------
# Main verification flow
# ---------------------------------------------------------------------------


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Simulate a phone using Qianlier as its LAN HTTP/HTTPS proxy and verify proxy correctness.",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog=(
            "Examples:\n"
            "  ./scripts/verify_phone_proxy.sh\n"
            "  ./scripts/verify_phone_proxy.sh --lan-ip 192.168.3.209 --http-port 8080\n"
            "  HOME=/tmp/qianlier-iso ./scripts/verify_phone_proxy.sh --keep-temp\n"
        ),
    )
    parser.add_argument("--lan-ip", default=os.environ.get("QIANLIER_LAN_IP"),
                        help="LAN IPv4 address of the desktop (default: detect en0/private interface)")
    parser.add_argument("--http-port", type=int,
                        default=int(os.environ.get("QIANLIER_HTTP_PORT", "8080")),
                        help="Qianlier HTTP proxy port (default: 8080)")
    parser.add_argument("--https-port", type=int,
                        default=int(os.environ.get("QIANLIER_HTTPS_PORT", "8443")),
                        help="Qianlier HTTPS proxy port, informational (default: 8443)")
    parser.add_argument("--data-dir",
                        default=os.environ.get("QIANLIER_DATA_DIR"),
                        help="Qianlier data directory (default: $HOME/Library/Application Support/qianlier)")
    parser.add_argument("--ca-file", default=os.environ.get("QIANLIER_CA_FILE"),
                        help="Qianlier root CA PEM (default: $HOME/.qianlier/ca/root-ca.pem)")
    parser.add_argument("--allowlist-host", action="append", default=None, metavar="HOST",
                        help="Override SSL allowlist used for MITM checks (repeatable); default: ssl_proxying_hosts from settings")
    parser.add_argument("--mitm-url", action="append", default=None, metavar="URL",
                        help="Additional allowlisted HTTPS URL to fetch through MITM (repeatable)")
    parser.add_argument("--origin-http-port", type=int, default=18080,
                        help="Local HTTP origin port (default: 18080)")
    parser.add_argument("--origin-https-port", type=int, default=18443,
                        help="Local HTTPS origin port (default: 18443)")
    parser.add_argument("--no-session-checks", action="store_true",
                        help="Skip session_store.json assertions")
    parser.add_argument("--force-session-checks", action="store_true",
                        help="Attempt session_store.json assertions even if full_persistence is false")
    parser.add_argument("--no-mitm", action="store_true",
                        help="Skip public HTTPS MITM checks")
    parser.add_argument("--keep-temp", action="store_true",
                        help="Keep temporary certificates/downloads for inspection")
    args = parser.parse_args(argv)

    report = Report()
    home = Path(os.environ.get("HOME", str(Path.home())))
    data_dir = Path(args.data_dir).expanduser() if args.data_dir else (
        home / "Library" / "Application Support" / "qianlier"
    )
    ca_file = Path(args.ca_file).expanduser() if args.ca_file else (home / ".qianlier" / "ca" / "root-ca.pem")
    if args.ca_file is None and not ca_file.exists():
        # Derive the CA path when --data-dir points at another HOME tree.
        candidate = None
        try:
            candidate = data_dir.parents[2] / ".qianlier" / "ca" / "root-ca.pem"
        except IndexError:
            candidate = None
        if candidate is not None and candidate.exists():
            ca_file = candidate
    if not ca_file.exists():
        ca_file = None

    # ---- 0. Environment -------------------------------------------------
    section("0. 环境与监听检查")
    if shutil.which("curl") is None:
        print("setup error: 未找到 curl", file=sys.stderr)
        return 2
    if shutil.which("openssl") is None:
        print("setup error: 未找到 openssl", file=sys.stderr)
        return 2

    lan_iface = None
    if args.lan_ip:
        lan_ip = args.lan_ip.strip()
        kind = classify_ipv4(lan_ip)
        if kind == "benchmark":
            report.fail(
                "LAN 地址",
                f"{lan_ip} 属于 198.18.0.0/15（utun 虚拟地址，手机不可达；主分支 detect_lan_ipv4() 会误返回它）；"
                "请使用 en0 地址或 --lan-ip 指定真实局域网 IP",
            )
            print("\n=== 汇总 ===\n  请先修正 LAN 地址后重试。")
            return 2
        if kind != "ok":
            report.fail(
                "LAN 地址",
                f"{lan_ip} 不是可用的局域网 IPv4（{kind}）；模拟手机必须使用非 loopback 的局域网地址",
            )
            print("\n=== 汇总 ===\n  请先修正 LAN 地址后重试。")
            return 2
    else:
        lan_ip, lan_iface = detect_lan_ipv4()
        if not lan_ip:
            print(
                "setup error: 未检测到局域网 IPv4（en0/en1 等），请用 --lan-ip 指定桌面局域网地址",
                file=sys.stderr,
            )
            return 2
    report.ok("LAN 地址", f"{lan_ip}" + (f"（接口 {lan_iface}）" if lan_iface else ""))

    proxy_url = f"http://{lan_ip}:{args.http_port}"
    # Listener reachability + duplicate-listener diagnostic.
    lsof_out = run_quiet(["lsof", "-nP", f"-iTCP:{args.http_port}", "-sTCP:LISTEN"])
    listener_pids = set()
    if lsof_out:
        for line in lsof_out.splitlines()[1:]:
            parts = line.split()
            if len(parts) >= 2 and parts[0] != "COMMAND":
                listener_pids.add(parts[1])
        for line in lsof_out.splitlines():
            report.info(f"lsof {line}")
    if len(listener_pids) > 1:
        report.fail(
            f"端口 {args.http_port} 独占",
            f"多个进程同时监听（PID {', '.join(sorted(listener_pids))}）；旧版 SO_REUSEPORT 会让多个实例分摊连接、"
            "会话分散在各自内存；请只保留一个 Qianlier 实例",
        )
    elif len(listener_pids) == 1:
        report.ok(f"端口 {args.http_port} 独占", f"仅 PID {next(iter(listener_pids))} 监听")

    try:
        sock = socket.create_connection((lan_ip, args.http_port), timeout=3)
        sock.close()
        report.ok("代理可达", f"TCP {lan_ip}:{args.http_port} 可连接")
    except OSError as exc:
        report.fail(
            "代理可达",
            f"无法连接 {lan_ip}:{args.http_port}（{exc}）；确认桌面端已点击「开始」启动代理"
            "（应用启动后不会自动启动代理），且监听 0.0.0.0:8080",
        )
        print("\n=== 汇总 ===")
        print(f"  通过 {report.passed}  失败 {report.failed}  跳过 {report.skipped}")
        return 1

    settings = load_json_file(data_dir / "dao_settings.json")
    allowlist = args.allowlist_host
    if allowlist is None:
        raw_hosts = (settings or {}).get("ssl_proxying_hosts") or []
        allowlist = [h for h in raw_hosts if isinstance(h, str)]
    normalized_allowlist = {h.strip().lower().rstrip(".") for h in allowlist if h.strip()}
    if settings:
        report.info(
            "dao_settings → "
            f"http_port={settings.get('http_port')}, https_port={settings.get('https_port')}, "
            f"network_mode={settings.get('network_mode')!r}, capture_body={settings.get('capture_body')}, "
            f"full_persistence={settings.get('full_persistence')}, ssl_proxying_enabled={settings.get('ssl_proxying_enabled')}"
        )
        if settings.get("http_port") not in (None, args.http_port):
            report.info(
                f"注意：设置中的 http_port={settings.get('http_port')} 与脚本 --http-port={args.http_port} 不同"
                "（若刻意连接其他实例可忽略）"
            )
        if settings.get("ssl_proxying_enabled") is False:
            report.info(
                "ssl_proxying_enabled=false 仅为旧字段；MITM 白名单由 ssl_proxying_hosts 决定"
                "（crates/proxy/src/mitm_policy.rs：旧布尔值不再放行）"
            )
    else:
        report.info(f"未读取到 {data_dir / 'dao_settings.json'}，allowlist 使用命令行/空集")
    report.info(f"SSL allowlist（用于 MITM 判定）→ {sorted(normalized_allowlist) or '（空）'}")
    if ca_file is None:
        report.info(f"未找到 Qianlier 根 CA（默认 {home / '.qianlier/ca/root-ca.pem'}）；MITM/证书链校验将跳过")
    else:
        report.info(f"Qianlier 根 CA → {ca_file}")

    # Session store checks.
    full_persistence = (settings or {}).get("full_persistence")
    checker = None
    if args.no_session_checks:
        report.skip("会话落盘校验", "--no-session-checks")
    elif full_persistence is True or args.force_session_checks:
        checker = SessionChecker(data_dir / "session_store.json", lan_ip, f"{lan_ip}:{args.http_port}")
        report.info(
            f"会话落盘校验已启用 → {data_dir / 'session_store.json'}（基线 {len(checker.baseline)} 条）"
        )
    else:
        report.skip(
            "会话落盘校验",
            f"full_persistence={full_persistence!r}，默认不写 session_store.json；"
            "如需校验请使用隔离数据目录并设置 full_persistence=true，或加 --force-session-checks",
        )

    tmp_dir = Path(tempfile.mkdtemp(prefix="qianlier-phone-proxy."))
    http_srv = https_srv = None
    try:
        cert_dir = tmp_dir / "certs"
        cert_dir.mkdir()
        local_ca_pem, srv_pem, srv_key = generate_origin_certs(cert_dir)
        http_srv, https_srv = start_origin_servers(
            args.origin_http_port, args.origin_https_port, srv_pem, srv_key, tmp_dir
        )
        origin_http_host = f"127.0.0.1:{args.origin_http_port}"
        origin_http_base = f"http://{origin_http_host}"
        origin_https_base = f"https://127.0.0.1:{args.origin_https_port}"
        report.ok(
            "本地 origin 就绪",
            f"HTTP {origin_http_base} · HTTPS {origin_https_base}（CA={local_ca_pem.name}）",
        )

        # ---- 1. HTTP plaintext through the LAN proxy --------------------
        section(f"1. 模拟手机 HTTP（-x {proxy_url}，目标 {origin_http_base}）")

        http_items = [
            # path, kind, expected content-type prefix, session body kind, description
            ("/html", "html", "text/html", "text", "HTML 网页"),
            ("/json", "json", "application/json", "text", "JSON 数据"),
            ("/css", "css", "text/css", "text", "CSS 样式"),
            ("/js", "js", "application/javascript", "text", "JavaScript 代码"),
            ("/text", "text", "text/plain", "text", "纯文本（中文）"),
            ("/xml", "xml", "application/xml", "text", "XML"),
            ("/svg", "svg", "image/svg+xml", "text", "SVG 矢量图"),
            ("/png", "png", "image/png", "binary", "PNG 图片 96x64"),
            ("/jpg", "jpeg", "image/jpeg", "binary", "JPEG 图片 64x48"),
            ("/gif", "gif", "image/gif", "binary", "GIF 图片 32x32"),
            ("/gif-animated", "gif_anim", "image/gif", "binary", "GIF 动图 48x48 3 帧"),
            ("/binary", "binary", "application/octet-stream", "binary", "二进制 512 B"),
            ("/download", "download", "application/octet-stream", "binary", "附件下载"),
            ("/gzip", "gzip", "application/json", "binary", "gzip 压缩响应"),
        ]

        headers_path = tmp_dir / "headers.txt"
        body_path = tmp_dir / "body.bin"

        for path, kind, ctype_prefix, body_kind, desc in http_items:
            url = origin_http_base + path
            res = curl_request(
                url, proxy_url=proxy_url, headers_path=headers_path, body_path=body_path, timeout=20
            )
            label = f"HTTP GET {path}（{desc}）"
            if not res.ok:
                report.fail(label, f"curl 失败 rc={res.returncode} code={res.code}: {res.stderr.strip()[:160]}")
                continue
            resp_ct = header_first(res.headers, "content-type") or ""
            if res.code != "200":
                report.fail(label, f"状态码 {res.code}，期望 200（body {len(res.body)} B）")
                continue
            if not resp_ct.startswith(ctype_prefix):
                report.fail(label, f"Content-Type={resp_ct!r}，期望前缀 {ctype_prefix!r}")
                continue
            try:
                detail = validate_local_body(kind, res.body, res.headers)
            except ValidationError as exc:
                report.fail(label, f"响应体校验失败: {exc}")
                continue
            report.ok(label, f"200 {resp_ct} · {detail}")
            extra_headers = {"x-origin-server": ORIGIN_HEADER}
            if path == "/download":
                extra_headers["content-disposition"] = "report.bin"
            if path == "/gzip":
                extra_headers["content-encoding"] = "gzip"
            check_session_http(
                report,
                checker,
                label=f"会话 {path}",
                origin_host=origin_http_host,
                path=path,
                method="GET",
                expected_status=200,
                expected_body=res.body,
                expected_type=ctype_prefix,
                body_kind=body_kind,
                expected_headers=extra_headers,
            )

        # gzip with curl --compressed: client transparently decodes.
        res = curl_request(
            origin_http_base + "/gzip",
            proxy_url=proxy_url,
            headers_path=headers_path,
            body_path=body_path,
            compressed=True,
            timeout=20,
        )
        if res.ok and res.code == "200" and res.body == JSON_BYTES:
            report.ok("HTTP GET /gzip（curl --compressed 透明解压）", "200，解压后与 JSON 原文一致")
        elif not res.ok:
            report.fail("HTTP GET /gzip（curl --compressed）", f"curl 失败 code={res.code}: {res.stderr.strip()[:160]}")
        else:
            report.fail(
                "HTTP GET /gzip（curl --compressed）",
                f"code={res.code}, body={len(res.body)} B, 与 JSON 原文不一致",
            )
        check_session_http(
            report,
            checker,
            label="会话 /gzip（--compressed 仍保留原始 gzip）",
            origin_host=origin_http_host,
            path="/gzip",
            method="GET",
            expected_status=200,
            expected_body=GZIP_BYTES,
            expected_type="application/json",
            body_kind="binary",
            expected_headers={"content-encoding": "gzip", "x-origin-server": ORIGIN_HEADER},
        )

        # Redirect: 302 without -L, then follow to HTML.
        res = curl_request(
            origin_http_base + "/redirect",
            proxy_url=proxy_url,
            headers_path=headers_path,
            body_path=body_path,
            timeout=20,
        )
        if not res.ok:
            report.fail("HTTP GET /redirect（不跟随）", f"curl 失败 code={res.code}: {res.stderr.strip()[:160]}")
        elif res.code != "302":
            report.fail("HTTP GET /redirect（不跟随）", f"状态码 {res.code}，期望 302")
        else:
            try:
                detail = validate_local_body("redirect", res.body, res.headers)
                report.ok("HTTP GET /redirect（不跟随）", f"302 Location={header_first(res.headers, 'location')} · {detail}")
            except ValidationError as exc:
                report.fail("HTTP GET /redirect（不跟随）", str(exc))
        check_session_http(
            report,
            checker,
            label="会话 /redirect",
            origin_host=origin_http_host,
            path="/redirect",
            method="GET",
            expected_status=302,
            expected_body=REDIRECT_BODY,
            expected_type="text/plain",
            body_kind="text",
            expected_headers={"location": "/html", "x-origin-server": ORIGIN_HEADER},
        )
        res = curl_request(
            origin_http_base + "/redirect",
            proxy_url=proxy_url,
            headers_path=headers_path,
            body_path=body_path,
            follow=True,
            timeout=20,
        )
        if not res.ok:
            report.fail("HTTP GET /redirect（-L 跟随）", f"curl 失败 code={res.code}: {res.stderr.strip()[:160]}")
        elif res.code != "200" or res.body != HTML_BYTES:
            report.fail(
                "HTTP GET /redirect（-L 跟随）",
                f"最终 code={res.code}, body={len(res.body)} B，期望 200 且与 /html 一致",
            )
        else:
            report.ok("HTTP GET /redirect（-L 跟随）", "302 → /html 200，最终正文与 HTML 一致")
        check_session_http(
            report,
            checker,
            label="会话 /html（重定向跟随）",
            origin_host=origin_http_host,
            path="/html",
            method="GET",
            expected_status=200,
            expected_body=HTML_BYTES,
            expected_type="text/html",
            body_kind="text",
            expected_headers={"x-origin-server": ORIGIN_HEADER},
        )

        # Form POST with UTF-8 body.
        res = curl_request(
            origin_http_base + "/form",
            proxy_url=proxy_url,
            headers_path=headers_path,
            body_path=body_path,
            extra=["--data-binary", FORM_BODY],
            timeout=20,
        )
        if not res.ok:
            report.fail("HTTP POST /form（表单）", f"curl 失败 code={res.code}: {res.stderr.strip()[:160]}")
        elif res.code != "200":
            report.fail("HTTP POST /form（表单）", f"状态码 {res.code}，期望 200")
        else:
            try:
                detail = validate_local_body("form", res.body, res.headers)
                report.ok("HTTP POST /form（表单）", f"200 {detail}")
            except ValidationError as exc:
                report.fail("HTTP POST /form（表单）", str(exc))
        check_session_http(
            report,
            checker,
            label="会话 POST /form（请求体 UTF-8 捕获）",
            origin_host=origin_http_host,
            path="/form",
            method="POST",
            expected_status=200,
            expected_body=FORM_RESPONSE,
            expected_type="text/plain",
            body_kind="text",
            request_body=FORM_BODY,
            expected_headers={"x-origin-server": ORIGIN_HEADER},
        )

        # SSE streaming response.
        res = curl_request(
            origin_http_base + "/sse",
            proxy_url=proxy_url,
            headers_path=headers_path,
            body_path=body_path,
            extra=["-N"],
            timeout=20,
        )
        if not res.ok:
            report.fail("HTTP GET /sse（事件流）", f"curl 失败 code={res.code}: {res.stderr.strip()[:160]}")
        elif res.code != "200":
            report.fail("HTTP GET /sse（事件流）", f"状态码 {res.code}，期望 200")
        else:
            try:
                detail = validate_local_body("sse", res.body, res.headers)
                report.ok("HTTP GET /sse（事件流）", f"200 {detail}")
            except ValidationError as exc:
                report.fail("HTTP GET /sse（事件流）", str(exc))
        check_session_http(
            report,
            checker,
            label="会话 /sse",
            origin_host=origin_http_host,
            path="/sse",
            method="GET",
            expected_status=200,
            expected_body=SSE_BODY,
            expected_type="text/event-stream",
            body_kind="text",
            expected_headers={"x-origin-server": ORIGIN_HEADER},
        )

        # ---- 2. HTTPS passthrough (host not in allowlist) ---------------
        section("2. 模拟手机 HTTPS 透传（目标 127.0.0.1 不在 ssl_proxying_hosts）")
        if "127.0.0.1" in normalized_allowlist:
            report.skip(
                "HTTPS 透传",
                "127.0.0.1 在 ssl_proxying_hosts 中，会走 MITM；请从白名单移除 127.0.0.1 或改用其他未列入白名单的主机",
            )
        else:
            url = origin_https_base + "/json"
            res = curl_request(
                url,
                proxy_url=proxy_url,
                headers_path=headers_path,
                body_path=body_path,
                cacert=local_ca_pem,
                timeout=20,
            )
            if not res.ok:
                report.fail(
                    "HTTPS 透传 GET /json（使用 origin CA）",
                    f"curl 失败 rc={res.returncode} code={res.code}: {res.stderr.strip()[:200]}",
                )
            elif res.code != "200" or res.body != JSON_BYTES:
                report.fail(
                    "HTTPS 透传 GET /json（使用 origin CA）",
                    f"code={res.code}, body={len(res.body)} B；期望 200 且与 JSON 原文一致",
                )
            else:
                report.ok(
                    "HTTPS 透传 GET /json（使用 origin CA）",
                    f"200 application/json · {len(res.body)} B；TLS 端到端未被替换",
                )

            # Origin certificate issuer must be the local CA, not Qianlier CA.
            out, err, rc = openssl_peer(
                f"127.0.0.1:{args.origin_https_port}",
                proxy=f"{lan_ip}:{args.http_port}",
                cafile=local_ca_pem,
            )
            combined = out + "\n" + err
            if rc == 0 and "Qianlier Local Test CA" in combined and "Verify return code: 0 (ok)" in combined:
                report.ok(
                    "HTTPS 透传证书链",
                    "openssl s_client 校验通过，issuer=CN=Qianlier Local Test CA（未被 MITM 替换）",
                )
            else:
                report.fail(
                    "HTTPS 透传证书链",
                    f"openssl 校验失败 rc={rc}: {combined.strip()[-240:]}",
                )

            if ca_file is not None:
                neg = curl_request(
                    url,
                    proxy_url=proxy_url,
                    headers_path=headers_path,
                    body_path=body_path,
                    cacert=ca_file,
                    timeout=15,
                )
                if neg.returncode != 0 and ("certificate" in neg.stderr.lower() or "SSL" in neg.stderr):
                    report.ok(
                        "HTTPS 透传未被解密",
                        "仅信任 Qianlier CA 时连接被拒（origin 证书未被替换）",
                    )
                elif neg.returncode == 0:
                    report.fail(
                        "HTTPS 透传未被解密",
                        "仅信任 Qianlier CA 仍能成功访问 127.0.0.1 HTTPS origin，说明发生了 MITM 或证书校验被绕过",
                    )
                else:
                    report.fail(
                        "HTTPS 透传未被解密",
                        f"意外 curl 失败 rc={neg.returncode}: {neg.stderr.strip()[:160]}",
                    )
            else:
                report.skip("HTTPS 透传未被解密", "缺少 Qianlier 根 CA 文件，无法做负向校验")

            # Session record: CONNECT tls_passthrough, no decrypted GET.
            if checker is not None:
                connect_uri = f"https://127.0.0.1:{args.origin_https_port}"
                rec = checker.find(
                    host="127.0.0.1",
                    path="",
                    method="CONNECT",
                    uri=connect_uri,
                    timeout=3.0,
                )
                if rec is None:
                    report.fail(
                        "会话 CONNECT 透传",
                        f"session_store 未找到 CONNECT {connect_uri}（client={lan_ip}:*）",
                    )
                else:
                    problems = []
                    detail = rec.get("detail") or {}
                    meta = detail.get("metadata") or {}
                    resp = detail.get("response") or {}
                    if rec.get("status_code") != 200:
                        problems.append(f"status={rec.get('status_code')}")
                    if meta.get("inspection_mode") != "tls_passthrough":
                        problems.append(f"inspection_mode={meta.get('inspection_mode')!r}")
                    if meta.get("server_addr") != f"{lan_ip}:{args.http_port}":
                        problems.append(f"server_addr={meta.get('server_addr')!r}")
                    client = str(meta.get("client_addr") or "")
                    if not client.startswith(lan_ip + ":"):
                        problems.append(f"client_addr={client!r}")
                    if not rec.get("tls_enabled"):
                        problems.append("tls_enabled 应为 true")
                    tunnel_hdr = header_values(resp.get("headers"), "x-qianlier-tunnel")
                    if not any("Tunnel relayed without decryption" in v for v in tunnel_hdr):
                        problems.append(f"x-qianlier-tunnel={tunnel_hdr!r}")
                    if problems:
                        report.fail("会话 CONNECT 透传", "; ".join(problems))
                    else:
                        report.ok(
                            "会话 CONNECT 透传",
                            f"client={client}, server={meta.get('server_addr')}, mode=tls_passthrough, "
                            "X-Qianlier-Tunnel=Tunnel relayed without decryption",
                        )
                # Must not contain a decrypted GET for this local HTTPS origin.
                time.sleep(0.2)
                decrypted = []
                for rec in checker.new_records():
                    detail = rec.get("detail") or {}
                    meta = detail.get("metadata") or {}
                    if meta.get("inspection_mode") != "https_mitm":
                        continue
                    req = detail.get("request") or {}
                    if (rec.get("host") == f"127.0.0.1:{args.origin_https_port}" or
                            req.get("host") == f"127.0.0.1:{args.origin_https_port}") and \
                            (rec.get("path") or "") == "/json":
                        decrypted.append(rec.get("id"))
                if decrypted:
                    report.fail(
                        "透传未生成解密记录",
                        f"发现 {len(decrypted)} 条 https_mitm GET 127.0.0.1:{args.origin_https_port}/json 记录",
                    )
                else:
                    report.ok(
                        "透传未生成解密记录",
                        f"session_store 无 127.0.0.1:{args.origin_https_port}/json 明文记录（UI 仅显示直通 CONNECT 行）",
                    )

        # ---- 3. HTTPS MITM (hosts in allowlist) -------------------------
        section("3. 模拟手机 HTTPS MITM（目标在 ssl_proxying_hosts）")
        mitm_reachable_host = None
        mitm_checked_hosts = []

        def proxy_https_get(url, headers_path, body_path, *, http_version=None, timeout=25):
            return curl_request(
                url,
                proxy_url=proxy_url,
                headers_path=headers_path,
                body_path=body_path,
                cacert=ca_file,
                http_version=http_version,
                timeout=timeout,
            )

        def do_mitm_check(
            *,
            host,
            path,
            kind,
            expected_type,
            snippet=None,
            size=None,
            body_kind="text",
            http_version_flag=None,
            expect_client_version=None,
            label=None,
            validate_fn=None,
        ):
            """Fetch https://host+path via MITM, validate body + session."""
            url = f"https://{host}{path}"
            label = label or f"HTTPS MITM {host}{path}"
            if ca_file is None:
                report.skip(label, "缺少 Qianlier 根 CA 文件（--ca-file）")
                return False
            direct_code = direct_probe(url)
            if direct_code is None or not direct_code.startswith(("2", "3")):
                report.skip(label, f"直连 {url} 不可用（{direct_code}），无法判定代理结果")
                return False
            res = proxy_https_get(
                url,
                headers_path,
                body_path,
                http_version=http_version_flag,
                timeout=25,
            )
            if not res.ok:
                report.fail(label, f"curl 失败 rc={res.returncode} code={res.code}: {res.stderr.strip()[:200]}")
                return False
            if res.code != "200":
                report.fail(label, f"状态码 {res.code}，期望 200（直连 {direct_code}）")
                return False
            resp_ct = header_first(res.headers, "content-type") or ""
            if not resp_ct.startswith(expected_type):
                report.fail(label, f"Content-Type={resp_ct!r}，期望前缀 {expected_type!r}")
                return False
            try:
                if validate_fn is not None:
                    detail = validate_fn(res.body, res.headers)
                else:
                    detail = validate_external_body(kind, res.body, res.headers, snippet=snippet, size=size)
            except ValidationError as exc:
                report.fail(label, f"响应体校验失败: {exc}")
                return False
            if expect_client_version and res.http_version != expect_client_version:
                report.fail(
                    label,
                    f"curl 协商到 HTTP/{res.http_version}，期望 HTTP/{expect_client_version}",
                )
                return False
            report.ok(label, f"200 {resp_ct} · {detail} · HTTP/{res.http_version}")
            session_version_prefix = None
            if res.http_version == "2":
                session_version_prefix = "HTTP/2"
            elif res.http_version == "1.1":
                session_version_prefix = "HTTP/1.1"
            check_session_mitm(
                report,
                checker,
                label=f"会话 MITM {host}{path}",
                host=host,
                path=path,
                expected_status=200,
                expected_body=res.body,
                expected_type=expected_type,
                body_kind=body_kind,
                http_version_prefix=session_version_prefix,
            )
            return True

        # www.baidu.com: default allowlist host; covers h2->h1 upstream fallback.
        if "www.baidu.com" in normalized_allowlist:
            ok_h2 = do_mitm_check(
                host="www.baidu.com",
                path="/",
                kind="html",
                expected_type="text/html",
                snippet="百度",
                body_kind="text",
                http_version_flag="--http2",
                expect_client_version="2",
                label="HTTPS MITM www.baidu.com（客户端 HTTP/2）",
            )
            ok_h1 = do_mitm_check(
                host="www.baidu.com",
                path="/",
                kind="html",
                expected_type="text/html",
                snippet="百度",
                body_kind="text",
                http_version_flag="--http1.1",
                expect_client_version="1.1",
                label="HTTPS MITM www.baidu.com（客户端 HTTP/1.1）",
            )
            if ok_h2 or ok_h1:
                mitm_checked_hosts.append("www.baidu.com")

        # example.com: HTML + MITM certificate issuer + negative trust check.
        if "example.com" in normalized_allowlist:
            ok_example = do_mitm_check(
                host="example.com",
                path="/",
                kind="html",
                expected_type="text/html",
                snippet="Example Domain",
                body_kind="text",
            )
            if ok_example:
                mitm_checked_hosts.append("example.com")
                if ca_file is not None:
                    out, err, rc = openssl_peer(
                        "example.com:443",
                        proxy=f"{lan_ip}:{args.http_port}",
                        servername="example.com",
                        cafile=ca_file,
                    )
                    combined = out + "\n" + err
                    if rc == 0 and "Qianlier Proxy Root CA" in combined and "Verify return code: 0 (ok)" in combined:
                        report.ok(
                            "MITM 证书签发",
                            "example.com 叶证书由 CN=Qianlier Proxy Root CA 签发，openssl 校验通过",
                        )
                        if mitm_reachable_host is None:
                            mitm_reachable_host = "example.com"
                    else:
                        report.fail(
                            "MITM 证书签发",
                            f"openssl 校验失败 rc={rc}: {combined.strip()[-240:]}",
                        )
                    neg = curl_request(
                        "https://example.com/",
                        proxy_url=proxy_url,
                        headers_path=headers_path,
                        body_path=body_path,
                        cacert=local_ca_pem,
                        timeout=15,
                    )
                    if neg.returncode != 0:
                        report.ok(
                            "MITM 负向校验",
                            "仅信任本地测试 CA 访问 example.com 被拒（确认发生 MITM 替换）",
                        )
                    else:
                        report.fail(
                            "MITM 负向校验",
                            "仅信任本地测试 CA 仍能访问 example.com，MITM 未生效",
                        )
            elif ok_example is False:
                pass

        # httpbin.org: JSON, PNG, binary, XML, SVG, text.
        if "httpbin.org" in normalized_allowlist:
            httpbin_any = False
            httpbin_items = [
                ("/json", "json", "application/json", None, None, "text"),
                ("/image/png", "png", "image/png", None, None, "binary"),
                ("/bytes/64", "binary", "application/octet-stream", None, 64, "binary"),
                ("/xml", "xml", "application/xml", None, None, "text"),
                ("/image/svg", "svg", "image/svg+xml", None, None, "text"),
                ("/robots.txt", "text", "text/plain", "User-agent", None, "text"),
            ]
            for path, kind, ctype_prefix, snippet, size, body_kind in httpbin_items:
                ok_item = do_mitm_check(
                    host="httpbin.org",
                    path=path,
                    kind=kind,
                    expected_type=ctype_prefix,
                    snippet=snippet,
                    size=size,
                    body_kind=body_kind,
                )
                httpbin_any = httpbin_any or ok_item
            if httpbin_any:
                mitm_checked_hosts.append("httpbin.org")

        # httpbingo.org: same API as httpbin; cover JSON + PNG when allowlisted.
        if "httpbingo.org" in normalized_allowlist:
            bingo_any = False
            for path, kind, ctype_prefix, body_kind in [
                ("/json", "json", "application/json", "text"),
                ("/image/png", "png", "image/png", "binary"),
            ]:
                bingo_any = do_mitm_check(
                    host="httpbingo.org",
                    path=path,
                    kind=kind,
                    expected_type=ctype_prefix,
                    body_kind=body_kind,
                ) or bingo_any
            if bingo_any:
                mitm_checked_hosts.append("httpbingo.org")

        # Custom --mitm-url targets (generic checks).
        for url in args.mitm_url or []:
            parsed = urllib.parse.urlsplit(url)
            host = parsed.hostname or ""
            path = parsed.path or "/"
            if parsed.query:
                path += "?" + parsed.query
            label = f"HTTPS MITM {url}"
            if ca_file is None:
                report.skip(label, "缺少 Qianlier 根 CA 文件")
                continue
            if host not in normalized_allowlist:
                report.skip(label, f"{host} 不在 allowlist 中，将走透传而非 MITM")
                continue
            direct_code = direct_probe(url)
            if direct_code is None or not direct_code.startswith(("2", "3")):
                report.skip(label, f"直连不可用（{direct_code}）")
                continue
            res = proxy_https_get(url, headers_path, body_path, timeout=30)
            if not res.ok or res.code != "200":
                report.fail(label, f"curl rc={res.returncode} code={res.code}: {res.stderr.strip()[:160]}")
                continue
            report.ok(label, f"200 {header_first(res.headers, 'content-type') or ''} · {len(res.body)} B · HTTP/{res.http_version}")
            if checker is not None:
                rec = checker.find(host=host, path=path, method="GET")
                if rec is None:
                    report.fail(f"会话 MITM {url}", "session_store 未找到新记录")
                else:
                    detail = rec.get("detail") or {}
                    meta = detail.get("metadata") or {}
                    resp = detail.get("response") or {}
                    stored = session_body_bytes(resp)
                    problems = []
                    if meta.get("inspection_mode") != "https_mitm":
                        problems.append(f"inspection_mode={meta.get('inspection_mode')!r}")
                    if rec.get("status_code") != 200:
                        problems.append(f"status={rec.get('status_code')}")
                    if stored != res.body:
                        problems.append(f"会话正文 {len(stored)} B 与响应 {len(res.body)} B 不一致")
                    if problems:
                        report.fail(f"会话 MITM {url}", "; ".join(problems))
                    else:
                        report.ok(
                            f"会话 MITM {url}",
                            f"mode=https_mitm, client={meta.get('client_addr')}, body={len(stored)} B",
                        )
            if mitm_reachable_host is None:
                mitm_reachable_host = host
            if host not in mitm_checked_hosts:
                mitm_checked_hosts.append(host)

        if not mitm_checked_hosts:
            report.skip(
                "HTTPS MITM",
                "没有可验证的白名单目标（当前 allowlist="
                f"{sorted(normalized_allowlist) or '空'}；支持 www.baidu.com / example.com / httpbin.org / httpbingo.org，"
                "或使用 --mitm-url / --allowlist-host；在 设置→SSL 代理主机 添加目标后重试）",
            )

        # ---- 4. /cert download and trust chain ---------------------------
        section("4. 根证书下载 /cert 与信任链")
        cert_path = tmp_dir / "downloaded-ca.pem"
        res = curl_request(
            f"http://{lan_ip}:{args.http_port}/cert",
            proxy_url=proxy_url,
            headers_path=headers_path,
            body_path=cert_path,
            timeout=15,
        )
        if not res.ok:
            report.fail("GET /cert", f"curl 失败 rc={res.returncode} code={res.code}: {res.stderr.strip()[:160]}")
        elif res.code != "200":
            report.fail("GET /cert", f"状态码 {res.code}，期望 200")
        else:
            resp_ct = header_first(res.headers, "content-type") or ""
            disp = header_first(res.headers, "content-disposition") or ""
            problems = []
            if "application/x-x509-ca-cert" not in resp_ct:
                problems.append(f"Content-Type={resp_ct!r}")
            if "qianlier-root-ca.pem" not in disp:
                problems.append(f"Content-Disposition={disp!r}")
            if not res.body.startswith(b"-----BEGIN CERTIFICATE-----"):
                problems.append("正文不是 PEM 证书")
            subject, issuer = x509_subject_issuer(cert_path)
            if "Qianlier Proxy Root CA" not in subject or "Qianlier Proxy Root CA" not in issuer:
                problems.append(f"subject={subject!r}, issuer={issuer!r}")
            if problems:
                report.fail("GET /cert", "; ".join(problems))
            else:
                report.ok(
                    "GET /cert",
                    f"200 {resp_ct} · {disp} · {len(res.body)} B · subject/issuer 含 Qianlier Proxy Root CA",
                )
            if ca_file is not None:
                fp_downloaded = x509_fingerprint(cert_path)
                fp_local = x509_fingerprint(ca_file)
                if fp_downloaded and fp_local and fp_downloaded == fp_local:
                    report.ok("根 CA 指纹一致", f"{fp_downloaded}")
                else:
                    report.fail(
                        "根 CA 指纹一致",
                        f"下载={fp_downloaded!r} 本地={fp_local!r}（可能连接了不同数据目录的实例）",
                    )
            else:
                report.skip("根 CA 指纹一致", "未找到本地 Qianlier 根 CA 文件")
            if checker is not None:
                time.sleep(0.2)
                cert_records = []
                for rec in checker.new_records():
                    detail = rec.get("detail") or {}
                    req = detail.get("request") or {}
                    if (rec.get("path") or "") == "/cert" or str(req.get("uri") or "").endswith("/cert"):
                        cert_records.append(rec.get("id"))
                if cert_records:
                    report.fail("GET /cert 不入会话", f"发现 {len(cert_records)} 条 /cert 会话记录")
                else:
                    report.ok("GET /cert 不入会话", "按设计排除在抓包会话之外（避免证书下载污染流量列表）")
            # Trust chain: /cert root must verify the MITM leaf for a reachable host.
            if mitm_reachable_host and ca_file is not None:
                out, err, rc = openssl_peer(
                    f"{mitm_reachable_host}:443",
                    proxy=f"{lan_ip}:{args.http_port}",
                    servername=mitm_reachable_host,
                    cafile=cert_path,
                )
                combined = out + "\n" + err
                if rc == 0 and "Qianlier Proxy Root CA" in combined and "Verify return code: 0 (ok)" in combined:
                    report.ok(
                        "信任链 /cert → MITM 叶证书",
                        f"使用下载的 /cert 验证 {mitm_reachable_host} 叶证书通过（issuer=CN=Qianlier Proxy Root CA）",
                    )
                else:
                    report.fail(
                        "信任链 /cert → MITM 叶证书",
                        f"openssl 校验失败 rc={rc}: {combined.strip()[-240:]}",
                    )
            else:
                report.skip("信任链 /cert → MITM 叶证书", "没有可用的 MITM 目标或根 CA")

        report.info(
            "手机信任链：HTTPS MITM 解密要求手机安装并完全信任 /cert 下载的根 CA"
            "（iOS：设置→通用→关于本机→证书信任设置；Android：安装 CA 证书）；"
            "未列入 allowlist 的主机走透传，不需要安装根 CA"
        )

        # ---- Summary -----------------------------------------------------
        section("汇总")
        print(f"  通过 {report.passed}  失败 {report.failed}  跳过 {report.skipped}", flush=True)
        if report.failures:
            print("  失败项:", flush=True)
            for label, detail in report.failures:
                print(f"    - {label}: {detail}", flush=True)
        print(
            "  覆盖：HTTP 明文（HTML/JSON/CSS/JS/文本/XML/SVG/PNG/JPEG/GIF/动图/二进制/下载/gzip/重定向/表单/SSE）"
            " · HTTPS 透传 · HTTPS MITM（含 HTTP/2 客户端回归） · /cert · 会话落盘",
            flush=True,
        )
        print(
            "  UI 核验：桌面端「代理」页按 host/path 筛选上述会话，查看「响应」页签；"
            "JSON 高亮、图片/动图预览、HTML/CSS/JS 源码高亮、文本 UTF-8、二进制 Hex、gzip 解压提示、"
            "MITM 显示 🔒 HTTPS · MITM，透传显示「直通 CONNECT host:443」且正文未采集。",
            flush=True,
        )
        return 0 if report.failed == 0 else 1
    finally:
        for srv in (http_srv, https_srv):
            if srv is not None:
                try:
                    srv.shutdown()
                except Exception:
                    pass
                try:
                    srv.server_close()
                except Exception:
                    pass
        if args.keep_temp:
            print(f"临时目录保留：{tmp_dir}", flush=True)
        else:
            shutil.rmtree(tmp_dir, ignore_errors=True)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except SetupError as exc:
        print(f"setup error: {exc}", file=sys.stderr)
        sys.exit(2)
    except KeyboardInterrupt:
        print("\ninterrupted", file=sys.stderr)
        sys.exit(130)
