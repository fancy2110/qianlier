# Proxy response body test endpoints

Use `httpbingo.org` as the primary public fixture host. It exposes all required
formats from one TLS origin, which keeps CONNECT and MIME checks comparable.

| Format | URL | Expected Content-Type | UI expectation |
|---|---|---|---|
| JSON | `https://httpbingo.org/json` | `application/json` | Pretty JSON and raw/hex views |
| XML | `https://httpbingo.org/xml` | `application/xml` | Readable XML and raw/hex views |
| Image | `https://httpbingo.org/image/png` | `image/png` | Image preview and raw/hex views |
| Text | `https://httpbingo.org/robots.txt` | `text/plain` | UTF-8 text and raw/hex views |
| Binary | `https://httpbingo.org/bytes/64?seed=42` | `application/octet-stream` | Binary marker and exact hex bytes |

Postman Echo is the fallback JSON endpoint:
`https://postman-echo.com/get?source=qianlier`.

Run the full verification after Qianlier reports `Running`:

```bash
./scripts/verify_proxy.sh 8080 8443
```

The repository also contains equivalent local fixtures. Debug builds load them
only when the persisted traffic store is empty, so body rendering remains
testable when the public service or network is unavailable.
