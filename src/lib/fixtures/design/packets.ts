/**
 * Design-baseline capture corpus (browser preview only).
 *
 * Verbatim port of the design capture pane: the ten packets #1833–1842 and the
 * deterministic mulberry byte model. Header bytes are real; payload bytes are
 * seeded fixture entropy so the hex view is stable across reloads.
 */
import type { PacketField, ProtocolLayer, RawTraffic } from "$lib/types/traffic";
import { i18n } from "$lib/i18n/index.svelte";

export interface DesignPacketSeed {
    no: number;
    t: string;
    src: string;
    dst: string;
    proto: string;
    len: number;
    info: string;
    app?: string;
    layers: string[];
    f: {
        sni?: string;
        version2?: string;
        record?: string;
        query?: string;
        answer?: string;
    };
}

export const designPackets: DesignPacketSeed[] = [
    {
        no: 1842,
        t: "14:08:41.2041",
        src: "192.168.1.24",
        dst: "140.82.112.6",
        proto: "TLS",
        len: 1428,
        info: "Application Data",
        app: "GitHub",
        layers: ["frame", "eth", "ip", "tcp", "tls"],
        f: { sni: "api.github.com", version2: "TLS 1.3", record: "Application Data (23)" },
    },
    {
        no: 1841,
        t: "14:08:41.1028",
        src: "140.82.112.6",
        dst: "192.168.1.24",
        proto: "TCP",
        len: 66,
        info: "443 → 53124 [ACK] Seq=1 Ack=814 Win=64",
        layers: ["frame", "eth", "ip", "tcp"],
        f: {},
    },
    {
        no: 1840,
        t: "14:08:40.8812",
        src: "192.168.1.24",
        dst: "104.18.24.119",
        proto: "TLS",
        len: 214,
        info: "Application Data",
        app: "商城",
        layers: ["frame", "eth", "ip", "tcp", "tls"],
        f: { sni: "stream.example.dev", version2: "TLS 1.3", record: "Application Data (23)" },
    },
    {
        no: 1839,
        t: "14:08:39.9044",
        src: "192.168.1.24",
        dst: "35.186.224.25",
        proto: "QUIC",
        len: 1284,
        info: "CRYPTO / STREAM frames",
        layers: ["frame", "eth", "ip", "udp"],
        f: {},
    },
    {
        no: 1838,
        t: "14:08:39.4120",
        src: "192.168.1.24",
        dst: "1.1.1.1",
        proto: "DNS",
        len: 78,
        info: "query: api.linear.app A",
        app: "Chrome",
        layers: ["frame", "eth", "ip", "udp", "dns"],
        f: { query: "api.linear.app", answer: "35.186.224.25" },
    },
    {
        no: 1837,
        t: "14:08:39.4001",
        src: "1.1.1.1",
        dst: "192.168.1.24",
        proto: "DNS",
        len: 94,
        info: "answer: api.linear.app A 35.186.224.25",
        app: "Chrome",
        layers: ["frame", "eth", "ip", "udp", "dns"],
        f: { query: "api.linear.app", answer: "35.186.224.25" },
    },
    {
        no: 1836,
        t: "14:08:38.7710",
        src: "192.168.1.24",
        dst: "104.16.85.20",
        proto: "TCP",
        len: 54,
        info: "53180 → 443 [SYN] Seq=0 Win=65535",
        layers: ["frame", "eth", "ip", "tcp"],
        f: {},
    },
    {
        no: 1835,
        t: "14:08:38.1203",
        src: "192.168.1.24",
        dst: "104.18.7.192",
        proto: "TLS",
        len: 624,
        info: "Application Data (text/event-stream)",
        app: "Terminus",
        layers: ["frame", "eth", "ip", "tcp", "tls"],
        f: { sni: "api.openai.com", version2: "TLS 1.3", record: "Application Data (23)" },
    },
    {
        no: 1834,
        t: "14:08:37.6640",
        src: "fe80::10af",
        dst: "ff02::1",
        proto: "ICMP",
        len: 118,
        info: "Router advertisement",
        layers: ["frame", "eth", "ip"],
        f: {},
    },
    {
        no: 1833,
        t: "14:08:36.9982",
        src: "aa:bb:cc:11:22:33",
        dst: "ff:ff:ff:ff:ff:ff",
        proto: "ARP",
        len: 60,
        info: "Who has 192.168.1.1?",
        layers: ["frame", "eth"],
        f: {},
    },
];

export const designCaptureStats = {
    visible: 1842,
    total: 2418,
    rate: "1.24",
    rateUnit: "MB/s",
    dropped: 0,
    tlsPercent: 68,
    duration: "04:17",
};

interface FieldSpec {
    key: string;
    value: string;
    range?: [number, number];
}
interface LayerSpec {
    name: string;
    summary: string;
    fields: FieldSpec[];
}
interface PacketModel {
    bytes: number[];
    layers: LayerSpec[];
}

function mulberry(seed: number): () => number {
    let a = seed >>> 0;
    return () => {
        a |= 0;
        a = (a + 0x6d2b79f5) | 0;
        let t = Math.imul(a ^ (a >>> 15), 1 | a);
        t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
}

const ipBytes = (s: string): number[] => s.split(".").map(Number);

function buildModel(p: DesignPacketSeed): PacketModel {
    const bytes = new Uint8Array(p.len);
    const rnd = mulberry(p.no * 2654435761);
    for (let i = 0; i < p.len; i++) bytes[i] = Math.floor(rnd() * 256);

    const put = (off: number, vals: number[]) =>
        vals.forEach((v, i) => {
            bytes[off + i] = v & 0xff;
        });
    const w16 = (off: number, v: number) => {
        bytes[off] = (v >> 8) & 0xff;
        bytes[off + 1] = v & 0xff;
    };
    const w32 = (off: number, v: number) => {
        bytes[off] = (v >>> 24) & 0xff;
        bytes[off + 1] = (v >>> 16) & 0xff;
        bytes[off + 2] = (v >>> 8) & 0xff;
        bytes[off + 3] = v & 0xff;
    };
    const field = (key: string, value: string, range?: [number, number]): FieldSpec => ({
        key,
        value,
        range,
    });

    const layers: Record<string, LayerSpec> = {};
    layers.frame = {
        name: i18n.t("capture.layer.frame"),
        summary: `${p.len} bytes · en0`,
        fields: [
            field("capture.f.iface", "en0 (Wi-Fi)"),
            field("capture.f.encap", "Ethernet"),
            field("capture.f.captured", `${p.len} bytes`, [0, p.len]),
            field("capture.f.marked", p.t),
        ],
    };

    // Ethernet II — 14 bytes.
    put(0, [0x08, 0x17, 0x22, 0xf4, 0x90, 0xab]);
    put(6, [0xd4, 0x91, 0x2c, 0x7a, 0x0e, 0x51]);
    const hasIp = p.layers.includes("ip");
    w16(12, hasIp ? 0x0800 : 0x0806);
    layers.eth = {
        name: i18n.t("capture.layer.eth"),
        summary: "Apple_d4:91:2c → Cisco_08:17:22",
        fields: [
            field("capture.f.dstMac", "08:17:22:f4:90:ab", [0, 6]),
            field("capture.f.srcMac", "d4:91:2c:7a:0e:51", [6, 6]),
            field(
                "capture.f.ethertype",
                hasIp ? "IPv4 (0x0800)" : "ARP (0x0806)",
                [12, 2],
            ),
        ],
    };

    if (hasIp) {
        // IPv4 — 20 bytes.
        put(14, [0x45, 0x00]);
        w16(16, p.len);
        put(22, [64]);
        const protoNum = p.layers.includes("tcp")
            ? 6
            : p.layers.includes("udp")
              ? 17
              : 1;
        put(23, [protoNum]);
        put(26, ipBytes(p.src));
        put(30, ipBytes(p.dst));
        layers.ip = {
            name: i18n.t("capture.layer.ip"),
            summary: `${p.src} → ${p.dst}`,
            fields: [
                field("capture.f.version", "IPv4 · IHL 5", [14, 1]),
                field("capture.f.srcIp", p.src, [26, 4]),
                field("capture.f.dstIp", p.dst, [30, 4]),
                field("capture.f.ttl", "64", [22, 1]),
                field(
                    "capture.f.proto",
                    p.layers.includes("tcp")
                        ? "TCP (6)"
                        : p.layers.includes("udp")
                          ? "UDP (17)"
                          : "ICMP (1)",
                    [23, 1],
                ),
            ],
        };

        if (p.layers.includes("tcp")) {
            const isSyn = p.info.includes("SYN");
            w16(34, 53124);
            w16(36, 443);
            w32(38, isSyn ? 0 : 1);
            w32(42, isSyn ? 0 : 814);
            put(46, [0x50, isSyn ? 0x02 : 0x18]);
            w16(48, 65535);
            layers.tcp = {
                name: i18n.t("capture.layer.tcp"),
                summary: p.info,
                fields: [
                    field("capture.f.srcPort", "53124", [34, 2]),
                    field("capture.f.dstPort", "443", [36, 2]),
                    field("capture.f.seq", isSyn ? "0 · relative" : "1 · relative", [38, 4]),
                    field("capture.f.ack", isSyn ? "0" : "814", [42, 4]),
                    field("capture.f.flags", isSyn ? "SYN" : "PSH, ACK", [46, 2]),
                    field("capture.f.window", "65,535", [48, 2]),
                ],
            };
        } else if (p.layers.includes("udp")) {
            const isDns = p.proto === "DNS";
            w16(34, isDns ? 53124 : 443);
            w16(36, isDns ? 53 : 443);
            w16(38, p.len - 34);
            const checksum =
                "0x" +
                bytes[40].toString(16).padStart(2, "0") +
                bytes[41].toString(16).padStart(2, "0");
            layers.udp = {
                name: i18n.t("capture.layer.udp"),
                summary: p.proto === "QUIC" ? "443/udp · QUIC" : "53/udp",
                fields: [
                    field("capture.f.srcPort", isDns ? "53124" : "443", [34, 2]),
                    field("capture.f.dstPort", isDns ? "53" : "443", [36, 2]),
                    field("capture.length", `${p.len - 34} bytes`, [38, 2]),
                    field("capture.f.cksum", checksum, [40, 2]),
                ],
            };
        } else {
            layers.ip.fields.push(
                field("capture.f.payload", `${p.len - 34} bytes`, [34, Math.max(0, p.len - 34)]),
            );
        }

        if (p.layers.includes("tls")) {
            const nextOff = 54;
            put(nextOff, [0x17, 0x03, 0x03]);
            const recLen = Math.min(p.len - nextOff - 5, 16384);
            w16(nextOff + 3, recLen);
            layers.tls = {
                name: i18n.t("capture.layer.tls"),
                summary: `${p.f.sni ?? ""} · ${p.f.version2 ?? "TLS 1.3"}`,
                fields: [
                    field("capture.f.record", "Application Data (23)", [nextOff, 1]),
                    field("capture.f.version2", p.f.version2 || "TLS 1.3", [nextOff + 1, 2]),
                    field("capture.f.recLen", `${recLen} bytes`, [nextOff + 3, 2]),
                    field("capture.f.sni", p.f.sni || "—"),
                    field(
                        "capture.f.payload",
                        `${recLen} bytes · ${i18n.t("capture.payloadEnc")}`,
                        [nextOff + 5, Math.max(0, p.len - nextOff - 5)],
                    ),
                ],
            };
        }
        if (p.layers.includes("dns")) {
            const nextOff = 42;
            const q = (p.f.query || "").replace(/\.$/, "");
            let qoff = nextOff + 12;
            if (q) {
                q.split(".").forEach((lbl) => {
                    bytes[qoff++] = lbl.length;
                    for (const ch of lbl) bytes[qoff++] = ch.charCodeAt(0);
                });
                bytes[qoff++] = 0;
            }
            layers.dns = {
                name: i18n.t("capture.layer.dns"),
                summary: p.info,
                fields: [
                    field("capture.f.query", p.f.query || "—", [nextOff, Math.max(0, p.len - nextOff)]),
                    field("capture.f.answer", p.f.answer || "—"),
                ],
            };
        }
    } else {
        layers.eth.fields.push(
            field("capture.f.payload", `${p.len - 14} bytes · ARP`, [14, Math.max(0, p.len - 14)]),
        );
    }

    const ordered = p.layers
        .map((name) => layers[name])
        .filter((l): l is LayerSpec => !!l);
    return { bytes: Array.from(bytes), layers: ordered };
}

const modelCache = new Map<number, PacketModel>();
export function designPacketModel(no: number): PacketModel {
    let model = modelCache.get(no);
    if (!model) {
        const seed = designPackets.find((p) => p.no === no);
        if (!seed) throw new Error(`unknown design packet ${no}`);
        model = buildModel(seed);
        modelCache.set(no, model);
    }
    return model;
}

/** Project a design packet to the app's RawTraffic DTO. */
export function createDesignRawTraffic(p: DesignPacketSeed): RawTraffic {
    const model = designPacketModel(p.no);
    const layers: ProtocolLayer[] = model.layers.map((layer) => ({
        name: layer.name,
        summary: layer.summary,
        offset: 0,
        length: 0,
        fields: layer.fields.map((f): PacketField => ({
            name: i18n.t(f.key),
            value: f.value,
            offset: f.range ? f.range[0] : 0,
            length: f.range ? f.range[1] : 0,
        })),
    }));
    return {
        timestamp: Date.parse(`2026-09-13T${p.t}`) || Date.now(),
        source: p.src,
        destination: p.dst,
        protocol: p.proto,
        size: p.len,
        metadata: {},
        raw_bytes: model.bytes,
        captured_length: p.len,
        truncated: false,
        layers,
    };
}
