//
//  macosAppApp.swift
//  macosApp
//
//  Created by 樊溪 on 2025/4/9.
//

import SwiftUI

@main
struct macosAppApp: App {
    let persistenceController = PersistenceController.shared

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environment(\.managedObjectContext, persistenceController.container.viewContext)
        }
    }
}
