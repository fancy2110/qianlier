import androidx.compose.ui.window.Window
import com.fancy2110.app.qianlier.App
import platform.AppKit.NSApp
import platform.AppKit.NSApplication
import platform.Foundation.NSFileManager
import platform.Foundation.NSLog

fun main() {
    NSApplication.sharedApplication()
    val fm = NSFileManager.defaultManager()
    val currentDirectoryPath = fm.currentDirectoryPath
    NSLog("Current directory: $currentDirectoryPath")
    Window("Chat App") {
        App()
    }
    NSApp?.run()
}
