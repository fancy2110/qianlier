import Darwin
import Foundation
import NetworkExtension
import os.log

/// Forwards captured packets to the container app over a Unix domain socket.
///
/// Frame format (network byte order for multi-byte fields):
/// ```text
/// [direction: u8] [timestamp_ms: i64 BE] [length: u32 BE] [payload: length bytes]
/// ```
///
/// `direction` is `0` for outbound and `1` for inbound (`NETrafficDirection`).
/// The container app (Rust) listens on the shared `/tmp/qianlier-packets.sock`
/// socket and reads length-prefixed frames.
final class PacketSender: @unchecked Sendable {
    /// Fixed socket path shared with the container app. Lives in `/tmp` because
    /// the system extension runs as root and its App Group container resolves
    /// under `/var/root/…`, not the app's `~/Library/Group Containers/…`.
    private static let sharedSocketPath = "/tmp/qianlier-packets.sock"
    private static let headerSize = 1 + 8 + 4
    private static let maxPacketBytes = 16 * 1024
    private static let maxQueueDepth = 16_384

    private let log = Logger(
        subsystem: "com.fancy2110.qianlier.ProxyProvider",
        category: "sender"
    )

    private let socketPath: String

    // Bounded queue protected by `lock`. Dropped packets are counted, not
    // reported synchronously (the data-plane handler must never block).
    private let lock = NSLock()
    private var queue: [Data] = []
    private var droppedCount: UInt64 = 0

    private var running = false
    private var sendThread: Thread?

    init() {
        socketPath = Self.sharedSocketPath
    }

    /// Non-blocking enqueue called from the `filterPackets` data-plane handler.
    /// Performs a single memcpy into a framed `Data` and appends to the queue.
    func enqueue(bytes: UnsafeRawPointer, length: Int, direction: NETrafficDirection) {
        let capped = min(length, Self.maxPacketBytes)

        var frame = Data(capacity: Self.headerSize + capped)
        let dirByte: UInt8
        switch direction {
        case .outbound: dirByte = 0
        case .inbound: dirByte = 1
        default: dirByte = 2 // .any — treat as unknown
        }
        frame.append(dirByte)

        let timestamp = Int64(Date().timeIntervalSince1970 * 1000).bigEndian
        withUnsafeBytes(of: timestamp) { frame.append(contentsOf: $0) }

        let payloadLength = UInt32(capped).bigEndian
        withUnsafeBytes(of: payloadLength) { frame.append(contentsOf: $0) }

        frame.append(bytes.assumingMemoryBound(to: UInt8.self), count: capped)

        lock.lock()
        if queue.count < Self.maxQueueDepth {
            queue.append(frame)
        } else {
            droppedCount += 1
        }
        lock.unlock()
    }

    func start() {
        guard !running else { return }
        running = true
        let thread = Thread { [weak self] in self?.sendLoop() }
        thread.name = "qianlier-packet-sender"
        sendThread = thread
        thread.start()
        log.info("Packet sender started (socket \(self.socketPath, privacy: .public))")
    }

    func stop() {
        running = false
        sendThread = nil
        lock.lock()
        let queued = queue.count
        queue.removeAll()
        lock.unlock()
        log.info("Packet sender stopped (dropped \(self.droppedCount), flushed \(queued))")
    }

    // MARK: - Send loop

    private func sendLoop() {
        while running {
            let fd = Self.connect(socketPath)
            guard fd >= 0 else {
                // Container app not listening yet — back off and retry.
                Thread.sleep(forTimeInterval: 0.1)
                continue
            }

            while running {
                guard let frame = dequeue() else {
                    Thread.sleep(forTimeInterval: 0.001)
                    continue
                }
                if !writeAll(fd: fd, data: frame) {
                    break // Connection lost; reconnect on the next iteration.
                }
            }

            close(fd)
        }
    }

    private func dequeue() -> Data? {
        lock.lock()
        defer { lock.unlock() }
        guard !queue.isEmpty else { return nil }
        return queue.removeFirst()
    }

    /// Write the full buffer, retrying on partial writes. Returns `false` when
    /// the socket is no longer writable (peer closed).
    private func writeAll(fd: Int32, data: Data) -> Bool {
        var written = 0
        return data.withUnsafeBytes { raw in
            guard let base = raw.baseAddress else { return false }
            while written < raw.count {
                let n = write(fd, base + written, raw.count - written)
                if n <= 0 {
                    return false
                }
                written += n
            }
            return true
        }
    }

    // MARK: - Unix socket plumbing

    static func connect(_ path: String) -> Int32 {
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return -1 }

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        withUnsafeMutablePointer(to: &addr.sun_path) { ptr in
            _ = path.withCString { cstr in
                memcpy(UnsafeMutableRawPointer(ptr), cstr, strlen(cstr) + 1)
            }
        }
        let len = socklen_t(MemoryLayout<sockaddr_un>.size)
        let rc = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockaddrPtr in
                Darwin.connect(fd, sockaddrPtr, len)
            }
        }
        if rc != 0 {
            close(fd)
            return -1
        }
        return fd
    }
}
