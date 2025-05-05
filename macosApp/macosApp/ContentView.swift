//
//  ContentView.swift
//  macosApp
//
//  Created by 樊溪 on 2025/4/9.
//

import AppKit
import SwiftUI
import CoreData
import desktopApp


struct ComposeView: NSViewControllerRepresentable {
    
    
    func makeNSViewController(context: Context) -> NSViewController {
        return NSViewController()
    }

    func updateNSViewController(_ uiViewController: NSViewController, context: Context) {}
}



struct ContentView: View {
    @Environment(\.managedObjectContext) private var viewContext


    var body: some View {
        ComposeView()
                   // macOS 上没有 .ignoresSafeArea(.keyboard)，因为 macOS 键盘交互方式不同
                   .onAppear {
                       // 视图出现时的操作
                   }
                   .onDisappear {
                       // 视图消失时的操作
                   }
    }
}

#Preview {
    ContentView().environment(\.managedObjectContext, PersistenceController.preview.container.viewContext)
}
