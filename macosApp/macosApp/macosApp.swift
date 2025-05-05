//
//  macosAppApp.swift
//  macosApp
//
//  Created by 樊溪 on 2025/4/9.
//

import SwiftUI
import desktopApp


@main
struct macosApp: App {
    let persistenceController = PersistenceController.shared

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environment(\.managedObjectContext, persistenceController.container.viewContext)
        }
    }
    
    @MainActor @preconcurrency
    static func main() {
        MainKt.main()
    }
}
