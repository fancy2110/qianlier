import Foundation
import NetworkExtension
import os.log

let log = Logger(
    subsystem: "com.fancy2110.qianlier.ProxyProvider",
    category: "main"
)

autoreleasepool {
    log.info("Qianlier packet capture extension launching")
    NEProvider.startSystemExtensionMode()
    log.info("System extension mode active")
}

dispatchMain()
