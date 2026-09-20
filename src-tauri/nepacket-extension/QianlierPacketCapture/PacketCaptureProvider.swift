import Foundation
import NetworkExtension
import os.log

/// `NEFilterPacketProvider` subclass that observes Layer 2 packets in passive
/// mode and forwards them to the container app over an App Group Unix socket.
///
/// Every packet is returned `.allow` — Qianlier is a passive traffic inspector
/// and never alters or blocks traffic. The provider exists solely to obtain
/// system-level packet access without requiring `/dev/bpf` privileges.
final class PacketCaptureProvider: NEFilterPacketProvider {
    private let log = Logger(
        subsystem: "com.fancy2110.qianlier.ProxyProvider",
        category: "provider"
    )

    private var sender: PacketSender?

    override func startFilter(completionHandler: @escaping (Error?) -> Void) {
        let sender = PacketSender()
        self.sender = sender
        sender.start()

        // Passive observation: forward every packet and allow it unconditionally.
        // The handler runs on the data plane and must not block; PacketSender
        // only memcpy's into a bounded queue here. Note the API is the
        // `packetHandler` property (not a method) on NEFilterPacketProvider.
        packetHandler = { [weak sender] _, interface, direction, packetBytes, packetLength in
            sender?.enqueue(
                bytes: packetBytes,
                length: packetLength,
                direction: direction,
                interface: interface
            )
            return .allow
        }

        log.info("Qianlier packet capture filter started")
        completionHandler(nil)
    }

    override func stopFilter(
        with reason: NEProviderStopReason,
        completionHandler: @escaping () -> Void
    ) {
        sender?.stop()
        sender = nil
        log.info("Qianlier packet capture filter stopped (reason \(reason.rawValue))")
        completionHandler()
    }
}
