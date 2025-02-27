import SwiftUI
import ExtensionKit
import NetworkExtension
import ComposeApp
import Foundation


class LocalApi: VpnFactory {
    static let manager = AppProxyManager()
    
    func create() -> any Vpn {
        return LocalApi.manager
    }
}

@main
struct iOSApp: App {
    var center: UNUserNotificationCenter! = nil
    // 创建通知委托实例
    let notificationDelegate = NotificationDelegate()
    
    init() {
        self.center = UNUserNotificationCenter.current()
        self.center.delegate = self.notificationDelegate
        self.center.requestAuthorization(options: [.alert]) { (granted, error) in
            if granted {
                NSLog("granted")
            } else {
                NSLog("not granted")
            }
        }
        Platform_iosKt.getPlatform().vpnFactory = LocalApi()
    }
    
    var body: some Scene {
        WindowGroup {
            ContentView()
        }
    }
}
