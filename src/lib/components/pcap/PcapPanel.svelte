<script lang="ts">
  // Mock pcap data matching design-preview.html
  const mockPackets = [
    { no: 1, time: '14:22:01.001', src: '192.168.1.100', dst: '93.184.216.34', protocol: 'TCP', length: 74, info: '52341 → 80 [SYN] Seq=0 Win=65535 Len=0 MSS=1460', cls: 'text-[var(--color-green)]' },
    { no: 2, time: '14:22:01.023', src: '93.184.216.34', dst: '192.168.1.100', protocol: 'TCP', length: 74, info: '80 → 52341 [SYN,ACK] Seq=0 Ack=1', cls: 'text-[var(--color-green)]' },
    { no: 3, time: '14:22:01.024', src: '192.168.1.100', dst: '93.184.216.34', protocol: 'TCP', length: 66, info: '52341 → 80 [ACK] Seq=1 Ack=1', cls: 'text-[var(--color-amber)]' },
    { no: 4, time: '14:22:01.045', src: '192.168.1.100', dst: '8.8.8.8', protocol: 'DNS', length: 78, info: 'Standard query A example.com', cls: 'text-[var(--color-cyan)]' },
    { no: 5, time: '14:22:01.068', src: '8.8.8.8', dst: '192.168.1.100', protocol: 'DNS', length: 142, info: 'Standard query response A 93.184.216.34', cls: 'text-[var(--color-cyan)]' },
    { no: 6, time: '14:22:01.085', src: '192.168.1.100', dst: '93.184.216.34', protocol: 'HTTP', length: 484, info: 'GET /index.html HTTP/1.1 Host: example.com', cls: 'text-[var(--color-pink)]' },
    { no: 7, time: '14:22:01.086', src: '93.184.216.34', dst: '192.168.1.100', protocol: 'TCP', length: 66, info: '80 → 52341 [ACK] Seq=1 Ack=419', cls: 'text-[var(--color-green)]' },
    { no: 8, time: '14:22:01.142', src: '93.184.216.34', dst: '192.168.1.100', protocol: 'HTTP', length: 1514, info: 'HTTP/1.1 200 OK text/html (part 1/3)', cls: 'text-[var(--color-pink)]' },
    { no: 9, time: '14:22:01.143', src: '192.168.1.100', dst: '93.184.216.34', protocol: 'TCP', length: 66, info: '52341 → 80 [ACK] Seq=419 Ack=1461', cls: 'text-[var(--color-green)]' },
    { no: 10, time: '14:22:01.143', src: '93.184.216.34', dst: '192.168.1.100', protocol: 'HTTP', length: 1514, info: 'HTTP/1.1 200 OK text/html (part 2/3)', cls: 'text-[var(--color-pink)]' },
    { no: 11, time: '14:22:02.210', src: '192.168.1.100', dst: '142.250.80.46', protocol: 'TLSv1.3', length: 583, info: 'Client Hello (SNI=google.com)', cls: 'text-[var(--color-violet)]' },
    { no: 12, time: '14:22:02.235', src: '142.250.80.46', dst: '192.168.1.100', protocol: 'TLSv1.3', length: 1514, info: 'Server Hello, Certificate', cls: 'text-[var(--color-violet)]' },
    { no: 13, time: '14:22:03.500', src: '192.168.1.100', dst: '224.0.0.251', protocol: 'MDNS', length: 256, info: 'Standard query _http._tcp.local PTR', cls: 'text-[var(--color-cyan)]' },
    { no: 14, time: '14:22:04.100', src: '192.168.1.100', dst: '8.8.8.8', protocol: 'ICMP', length: 84, info: 'Echo (ping) request id=0x1234 seq=1', cls: 'text-[var(--color-amber)]' },
    { no: 15, time: '14:22:04.125', src: '8.8.8.8', dst: '192.168.1.100', protocol: 'ICMP', length: 84, info: 'Echo (ping) reply id=0x1234 seq=1 ttl=117', cls: 'text-[var(--color-amber)]' },
    { no: 16, time: '14:22:05.001', src: '192.168.1.100', dst: '93.184.216.34', protocol: 'TCP', length: 66, info: '52341 → 80 [FIN,ACK] Seq=419 Ack=4382', cls: 'text-[var(--color-amber)]' },
    { no: 17, time: '14:22:05.050', src: '192.168.1.100', dst: '104.16.132.229', protocol: 'TCP', length: 66, info: '52350 → 443 [RST] Seq=1 Win=0', cls: 'text-[var(--color-red)]' },
    { no: 18, time: '14:22:06.300', src: '192.168.1.100', dst: '239.255.255.250', protocol: 'SSDP', length: 312, info: 'M-SEARCH * HTTP/1.1', cls: 'text-[var(--color-text-muted)]' },
    { no: 19, time: '14:22:07.000', src: '192.168.1.100', dst: '34.107.221.82', protocol: 'TLSv1.3', length: 1312, info: 'Application Data (WebSocket frame)', cls: 'text-[var(--color-violet)]' },
    { no: 20, time: '14:22:08.500', src: '192.168.1.100', dst: '140.82.113.3', protocol: 'SSH', length: 104, info: 'Client: Protocol (SSH-2.0-OpenSSH_9.6)', cls: 'text-[var(--color-text-dim)]' },
  ];

  let selectedNo = $state(11);
</script>

<div class="mode-panel">
  <div class="mode-panel-toolbar">
    <span class="eyebrow">Packet Filter</span>
    <input
      class="field mono"
      placeholder="e.g. tcp.port == 443 or dns"
    />
    <span class="count">{mockPackets.length} packets</span>
  </div>

  <div class="pcap-workspace">
    <div class="pcap-table-wrap">
      <table class="packet-table">
        <thead>
          <tr>
            <th>No.</th>
            <th>Time</th>
            <th>Source</th>
            <th>Destination</th>
            <th>Protocol</th>
            <th>Length</th>
            <th>Info</th>
          </tr>
        </thead>
        <tbody>
          {#each mockPackets as pkt}
            <tr
              class:selected={selectedNo === pkt.no}
              onclick={() => selectedNo = pkt.no}
            >
              <td class="numeric">{pkt.no}</td>
              <td>{pkt.time}</td>
              <td>{pkt.src}</td>
              <td>{pkt.dst}</td>
              <td class={pkt.cls}>{pkt.protocol}</td>
              <td class="numeric">{pkt.length}</td>
              <td class="packet-info">{pkt.info}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>

    <div class="pcap-detail-pane">
      <div class="packet-tree">
        <div class="pl-0">
          <div class="packet-node">
            <span class="packet-chevron">▾</span>
            <span class="packet-node-title">Frame 11</span>
            <span>: 583 bytes on wire</span>
          </div>
        </div>
        <div class="pl-0">
          <div class="packet-node">
            <span class="packet-chevron">▾</span>
            <span class="packet-node-title">Ethernet II</span>
            <span>, Src: aa:bb:cc:dd:ee:ff, Dst: 11:22:33:44:55:66</span>
          </div>
        </div>
        <div class="pl-0">
          <div class="packet-node">
            <span class="packet-chevron">▾</span>
            <span class="packet-node-title">IPv4</span>
            <span>, Src: 192.168.1.100, Dst: 142.250.80.46</span>
          </div>
        </div>
        <div class="pl-0">
          <div class="packet-node">
            <span class="packet-chevron">▾</span>
            <span class="packet-node-title">TCP</span>
            <span>, Src Port: 52352, Dst Port: 443</span>
          </div>
        </div>
        <div class="pl-0">
          <div class="packet-node">
            <span class="packet-chevron">▾</span>
            <span class="packet-node-title">TLSv1.3</span>
            <span>: Client Hello (SNI=google.com)</span>
          </div>
        </div>
      </div>
      <div class="hex-pane">
        <div class="hex-line"><span>00000000</span><code>aa bb cc dd ee ff 11 22 33 44 55 66 08 00 45 00</code><span>.."3DUf.E.</span></div>
        <div class="hex-line"><span>00000010</span><code>02 47 00 00 40 00 36 06 c0 a8 01 64 8e fa 50</code><span>.G..@.6....P</span></div>
        <div class="hex-line"><span>00000020</span><code>2e cc 80 01 bb 00 00 00 00 00 00 00 01 50 18</code><span>.............P.</span></div>
        <div class="hex-line"><span>00000030</span><code>ff ff 00 00 16 03 01 02 00 01 fc 03 03 7f 8b</code><span>...............</span></div>
        <div class="hex-line"><span>00000040</span><code>c2 a1 00 00 00 00 00 00 00 00 00 00 00 00 00 00</code><span>................</span></div>
      </div>
    </div>
  </div>
</div>
