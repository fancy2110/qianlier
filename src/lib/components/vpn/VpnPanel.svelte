<script lang="ts">
  // Surge-style VPN dashboard (from design-preview.html)
</script>

<div class="mode-panel scrollable">
  <div class="metric-grid">
    <div class="metric-card">
      <div class="metric-value green">3.2<span>MB/s</span></div>
      <div class="metric-label">↑ Upload Speed</div>
    </div>
    <div class="metric-card">
      <div class="metric-value blue">12.8<span>MB/s</span></div>
      <div class="metric-label">↓ Download Speed</div>
    </div>
    <div class="metric-card">
      <div class="metric-value cyan">42</div>
      <div class="metric-label">Active Connections</div>
    </div>
    <div class="metric-card">
      <div class="metric-value violet">1.4<span>GB</span></div>
      <div class="metric-label">Total Data</div>
    </div>
  </div>

  <div class="card-grid">
    <div class="card">
      <div class="card-row">
        <span class="card-heading">WireGuard — wg0</span>
        <span class="pill success">Active</span>
      </div>
      <div class="inline-meta">
        <span>Endpoint: 203.0.113.10:51820</span>
        <span>Encryption: ChaCha20Poly1305</span>
        <span>Handshake: 23s ago</span>
        <span>Transfer: 234 MB ↑ / 1.2 GB ↓</span>
      </div>
    </div>
    <div class="card">
      <div class="card-row">
        <span class="card-heading">OpenVPN — tun0</span>
        <span class="pill muted">Idle</span>
      </div>
      <div class="inline-meta">
        <span>Encryption: AES-256-GCM</span>
        <span>Status: Standby</span>
        <span>Last active: 12 min ago</span>
      </div>
    </div>
    <div class="card">
      <div class="card-row">
        <span class="card-heading">IPSec — ipsec0</span>
        <span class="pill success">Active</span>
      </div>
      <div class="inline-meta">
        <span>SPI: 0xCAFEBABE</span>
        <span>Encryption: AES-256-CBC</span>
        <span class="danger-text">DNS Leak Detected</span>
      </div>
    </div>
  </div>

  <div class="section-label">Active Connections</div>
  <div class="connection-list">
    <div class="connection-row">
      <span>10.8.0.2:54321</span>
      <span>93.184.216.34:443</span>
      <span class="protocol tcp">TCP</span>
      <span class="numeric">1.2 KB</span>
      <span class="status ok">WireGuard</span>
    </div>
    <div class="connection-row">
      <span>10.8.0.2:54322</span>
      <span>142.250.80.46:443</span>
      <span class="protocol tcp">TCP</span>
      <span class="numeric">4.8 KB</span>
      <span class="status ok">WireGuard</span>
    </div>
    <div class="connection-row">
      <span>10.8.0.2:54323</span>
      <span>8.8.8.8:53</span>
      <span class="protocol udp">UDP</span>
      <span class="numeric">72 B</span>
      <span class="status warn">OpenVPN</span>
    </div>
    <div class="connection-row warning">
      <span>10.8.0.2:54325</span>
      <span>1.1.1.1:53</span>
      <span class="protocol udp">UDP</span>
      <span class="numeric">64 B</span>
      <span class="status ok">WireGuard</span>
      <div>DNS Leak: request to 1.1.1.1 bypassing VPN tunnel via ISP DNS</div>
    </div>
  </div>

  <div class="section-label">DNS Resolution</div>
  <div class="dns-grid">
    <div class="dns-card">
      <div>api.example.com → 93.184.216.34</div>
      <span>via 8.8.8.8 (encrypted tunnel)</span>
    </div>
    <div class="dns-card">
      <div>google.com → 142.250.80.46</div>
      <span>via 8.8.4.4 (encrypted tunnel)</span>
    </div>
    <div class="dns-card danger">
      <div>tracker.example.org → 203.0.113.5</div>
      <span>Leaked via ISP DNS (192.168.1.1)</span>
    </div>
  </div>
</div>
