import Darwin
import Foundation
import NetworkExtension
import os.log

/// Forwards captured packets to the container app over a Unix domain socket.
///
/// Frame format (network byte order for multi-byte fields):
/// ```text
/// [direction: u8] [timestamp_ms: i64 BE] [interface: 32 bytes]
/// [captured_length: u32 BE] [original_length: u32 BE] [IP payload]
/// ```
///
/// `direction` is `0` for outbound and `1` for inbound (`NETrafficDirection`).
/// The payload is the L3 IP packet supplied by NEFilterPacketProvider, not an
/// Ethernet frame. The container app listens on `/tmp/qianlier-packets.sock`.
final class PacketSender: @unchecked Sendable {
    /// Fixed socket path shared with the container app. Lives in `/tmp` because
    /// the system extension runs as root and its App Group container resolves
    /// under `/var/root/…`, not the app's `~/Library/Group Containers/…`.
    private static let sharedSocketPath = "/tmp/qianlier-packets.sock"
    private static let headerSize = 1 + 8 + 32 + 4 + 4
    private static let interfaceNameLength = 32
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
    private var connection: UUID?
    private var droppedCount: UInt64 = 0

    // `running` and `droppedCount` are guarded by `lock`.
    private var running = false
    private var sendThread: Thread?

    init() {
        socketPath = Self.sharedSocketPath
    }

    /// Non-blocking enqueue called from the `filterPackets` data-plane handler.
    /// Performs a single memcpy into a framed `Data` and appends to the queue.
    func enqueue(
        bytes: UnsafeRawPointer,
        length: Int,
        direction: NETrafficDirection,
        interface: nw_interface_t?
    ) {
        // Capture belongs to one listener session. Avoid copying packets while
        // disconnected and discard an in-flight copy if the host reconnects.
        guard let session = lock.withLock({ connection }) else { return }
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

        let interfaceName: String
        if let interface {
            interfaceName = String(cString: nw_interface_get_name(interface))
        } else {
            interfaceName = ""
        }
        var nameBytes = Array(interfaceName.utf8.prefix(Self.interfaceNameLength - 1))
        nameBytes.append(contentsOf: repeatElement(
            UInt8(0),
            count: Self.interfaceNameLength - nameBytes.count
        ))
        frame.append(contentsOf: nameBytes)

        let capturedLength = UInt32(capped).bigEndian
        withUnsafeBytes(of: capturedLength) { frame.append(contentsOf: $0) }
        let originalLength = UInt32(length).bigEndian
        withUnsafeBytes(of: originalLength) { frame.append(contentsOf: $0) }

        frame.append(bytes.assumingMemoryBound(to: UInt8.self), count: capped)

        lock.lock()
        if connection == session && queue.count < Self.maxQueueDepth {
            queue.append(frame)
        } else {
            droppedCount += 1
        }
        lock.unlock()
    }

    func start() {
        lock.lock()
        guard !running else {
            lock.unlock()
            return
        }
        running = true
        lock.unlock()

        let thread = Thread { [weak self] in self?.sendLoop() }
        thread.name = "qianlier-packet-sender"
        sendThread = thread
        thread.start()
        log.info("Packet sender started (socket \(self.socketPath, privacy: .public))")
    }

    func stop() {
        lock.lock()
        running = false
        connection = nil
        let dropped = droppedCount
        let queued = queue.count
        queue.removeAll()
        lock.unlock()

        sendThread = nil
        log.info("Packet sender stopped (dropped \(dropped), flushed \(queued))")
    }

    private func isRunning() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return running
    }

    // MARK: - Send loop

    private func sendLoop() {
        while isRunning() {
            let fd = Self.connect(socketPath)
            guard fd >= 0 else {
                // Container app not listening yet — back off and retry.
                Thread.sleep(forTimeInterval: 0.1)
                continue
            }

            lock.withLock {
                if running { connection = UUID() }
            }
            var peer = pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
            while isRunning() {
                guard let frame = dequeue() else {
                    // This stream is send-only. Notice EOF even on an idle
                    // network so the next capture can connect before traffic.
                    let ready = poll(&peer, 1, 1)
                    if ready > 0 || (ready < 0 && errno != EINTR) { break }
                    continue
                }
                if !writeAll(fd: fd, data: frame) {
                    break // Connection lost; reconnect on the next iteration.
                }
            }

            lock.withLock {
                connection = nil
                droppedCount += UInt64(queue.count)
                queue.removeAll()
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

        // The host can stop listening while the filter stays enabled. Let
        // write return EPIPE so the sender can reconnect without SIGPIPE.
        var enabled: Int32 = 1
        let size = socklen_t(MemoryLayout<Int32>.size)
        guard setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &enabled, size) == 0 else {
            close(fd)
            return -1
        }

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
