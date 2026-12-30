import AppKit
import HeliosDiagnostics

@main
enum HeliosMain {
    @MainActor static func main() {
        let app = NSApplication.shared
        #if HELIOS_DIAGNOSTICS
        if let probe = ProbeRequest(arguments: CommandLine.arguments) {
            app.setActivationPolicy(.accessory)             // no Dock icon, and it does not come to the front
            Task { exit(await ProbeRunner.run(probe)) }
            app.run()
        }
        #endif
        let delegate = AppDelegate()
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }       // the app itself keeps only a weak reference
    }
}
