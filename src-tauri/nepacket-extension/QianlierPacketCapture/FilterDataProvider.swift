import Foundation
import NetworkExtension
import os.log

/// Dummy filter data provider — required by macOS for content filter
/// system extension category validation. Qianlier is a packet-level inspector
/// and uses `NEFilterPacketProvider` for actual capture; the data provider
/// exists solely to satisfy the system extension category check.
///
/// This provider always returns `.allow` for all flows and never inspects
/// flow content — Qianlier operates at Layer 2 (packet level) only.
final class FilterDataProvider: NEFilterDataProvider {
    private let log = Logger(
        subsystem: "com.fancy2110.qianlier.ProxyProvider",
        category: "filter-data"
    )

    override func startFilter(completionHandler: @escaping (Error?) -> Void) {
        log.info("FilterDataProvider started (passthrough, no-op)")
        completionHandler(nil)
    }

    override func stopFilter(
        with reason: NEProviderStopReason,
        completionHandler: @escaping () -> Void
    ) {
        log.info("FilterDataProvider stopped (reason \(reason.rawValue))")
        completionHandler()
    }

    override func handleNewFlow(_ flow: NEFilterFlow) -> NEFilterNewFlowVerdict {
        // Always allow — filtering decisions are not part of Qianlier's scope.
        return .allow()
    }
}
