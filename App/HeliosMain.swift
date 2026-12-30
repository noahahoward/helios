import AppKit

@main
enum HeliosMain {
    @MainActor static func main() {
        let app = NSApplication.shared
        let delegate = AppDelegate()
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }       // the app itself keeps only a weak reference
    }
}
