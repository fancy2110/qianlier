# Proxy response body test endpoints

The verification script uses multiple independent hosts for every required body
category. HTTPBingo remains the compact baseline; the other providers prevent a
single service outage from removing format coverage.

| Format | Providers | Validation |
|---|---|---|
| JSON | HTTPBingo, Postman Echo, JSONPlaceholder | MIME, non-empty body, JSON prefix |
| XML | HTTPBingo, W3C XML Schema, W3Schools | MIME, non-empty body, XML prefix |
| Image | HTTPBingo PNG, DummyImage PNG, Rust SVG | MIME plus PNG/SVG signature |
| Text | HTTPBingo robots, Rust README on GitHub Raw, IETF robots | `text/plain` and non-empty body |
| Binary | HTTPBingo bytes, Cloudflare download, W3C PDF | MIME, non-empty body, PDF signature |

Each endpoint is reported separately. A provider that also fails without the
proxy is marked `SKIP`; a provider that works directly but fails through the
proxy is marked `FAIL`. The script additionally requires at least one passing
provider in each of the five categories.

Run the full verification after Qianlier reports `Running`:

```bash
./scripts/verify_proxy.sh 8080 8443
```

The repository also contains equivalent local fixtures. Debug builds load them
only when the persisted traffic store is empty, so body rendering remains
testable when the public service or network is unavailable.
