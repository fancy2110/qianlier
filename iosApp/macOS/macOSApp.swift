//
//  macOSApp.swift
//  macOS
//
//  Created by fancy2110 on 2025/1/13.
//  Copyright © 2025 orgName. All rights reserved.
//

import SwiftUI

@main
struct macOSApp: App {
    let persistenceController = PersistenceController.shared

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environment(\.managedObjectContext, persistenceController.container.viewContext)
        }
    }
}
