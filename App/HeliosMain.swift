import AppKit
import HeliosDiagnostics
import HeliosUI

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
        if CommandLine.arguments.dropFirst().starts(with: ["--demo", "cursor"]) {
            app.setActivationPolicy(.accessory)
            Task { await CursorDemo.run(); exit(0) }
            app.run()
        }
        #endif
        let controller = AppController()
        app.delegate = controller
        withExtendedLifetime(controller) { app.run() }      // the app itself keeps only a weak reference
    }
}
