-- Pre-tunnel traffic_records schema (ae17aa0). Indexes are recreated on open.
CREATE TABLE traffic_records (
    id TEXT PRIMARY KEY,
    method TEXT NOT NULL,
    uri TEXT NOT NULL,
    scheme TEXT,
    host TEXT,
    path TEXT NOT NULL,
    query TEXT,
    status_code INTEGER,
    status_text TEXT,
    content_type TEXT,
    request_content_length INTEGER,
    response_content_length INTEGER,
    start_time INTEGER NOT NULL,
    end_time INTEGER,
    duration_ms INTEGER,
    client_addr TEXT NOT NULL,
    server_addr TEXT NOT NULL,
    tls_enabled INTEGER NOT NULL DEFAULT 0,
    tls_version TEXT,
    http_version TEXT NOT NULL,
    request_headers TEXT,
    response_headers TEXT,
    request_body TEXT,
    response_body TEXT,
    tags TEXT,
    notes TEXT,
    created_at INTEGER NOT NULL DEFAULT (strftime('%s', 'now') * 1000)
);

INSERT INTO traffic_records (
    id, method, uri, host, path, status_code, status_text, start_time,
    client_addr, server_addr, http_version, request_headers, response_headers,
    response_body, tags, notes
) VALUES (
    'old', 'GET', 'http://old.test/', 'old.test', '/', 200, 'OK', 1700000000000,
    '127.0.0.1:5000', '192.0.2.1:80', 'HTTP/1.1', '{"accept":["*/*"]}', '{}',
    '{"size":2,"content":{"type":"Text","data":"ok"},"truncated":false,"encoding":"utf-8"}',
    '["replay-source:original"]', 'keep me'
);
