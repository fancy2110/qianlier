import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.window.Window
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import com.fancy2110.app.qianlier.App
import platform.AppKit.NSApplication

fun main() {
    val app = NSApplication.sharedApplication()

    val store = object: ViewModelStoreOwner {
        override val viewModelStore: ViewModelStore
            get() = ViewModelStore()
    }

    Window("Chat App") {
        CompositionLocalProvider( LocalViewModelStoreOwner provides store ) {
            App()
        }
    }

    app.run()
}
