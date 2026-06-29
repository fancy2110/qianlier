# Proxy Data Flow And Checks

```text
listener -> handler -> CONNECT passthrough or MITM TLS
         -> upstream forwarder -> response body collection
         -> TrafficRecord completion -> ProxyService relay
         -> setup traffic-record event -> trafficStore
         -> get_traffic_detail -> ContentTabs/body renderer
```

Checks:

```bash
cargo test -p proxy
cargo test -p proxy --test proxy_server_tests
cargo test -p qianlier service::proxy
./scripts/verify_proxy.sh 8080 8443
```

The live verifier must cover JSON, XML, image, text, and binary providers. Treat a provider as skipped only when its direct request also fails. For a missing body, inspect record serialization before UI state and inspect Tauri detail retrieval before renderer CSS.
