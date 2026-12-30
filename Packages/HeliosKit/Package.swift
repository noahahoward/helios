// swift-tools-version: 6.2
import PackageDescription

/// The modules of Helios, lowest first. Each one may use the modules before it and no others.
let modules = [
    "HeliosCore",         // shared basics, no AppKit
    "HeliosSystem",       // talking to macOS: permissions, displays, shortcuts, stop
    "HeliosActions",      // the action language and its safety rules
    "HeliosPerception",   // seeing: accessibility, pictures, text recognition, camera
    "HeliosExecution",    // doing: validate, act, verify
    "HeliosModels",       // model files: library, catalog, downloads
    "HeliosEngine",       // running models
    "HeliosAgent",        // deciding: tasks, prompts, hand-off
    "HeliosVoice",        // listening and speaking
    "HeliosUI",           // everything visible
    "HeliosDiagnostics",  // probes, lab suites, export
]
/// Modules that have a folder in Tests.
let tested = ["HeliosCore", "HeliosSystem", "HeliosEngine", "HeliosUI", "HeliosDiagnostics"]

/// Probes and lab suites are part of debug builds. build-app.sh adds the same flag to lab builds, and never to a release.
let diagnostics = SwiftSetting.define("HELIOS_DIAGNOSTICS", .when(configuration: .debug))

let package = Package(
    name: "HeliosKit",
    defaultLocalization: "en",
    platforms: [.macOS("27.3")],
    products: [.library(name: "HeliosApp", targets: ["HeliosUI", "HeliosDiagnostics"])],
    targets: modules.enumerated().map { index, name in
        .target(name: name, dependencies: modules[..<index].map { .byName(name: $0) },
                swiftSettings: [diagnostics] + (name == "HeliosUI" ? [.defaultIsolation(MainActor.self)] : []))
    } + [
        // A clock the tests move by hand, and fakes that several of them share.
        .target(name: "HeliosTestSupport", dependencies: ["HeliosCore", "HeliosSystem"], path: "Tests/HeliosTestSupport"),
    ] + tested.map { name in
        .testTarget(name: name + "Tests", dependencies: [.byName(name: name), "HeliosTestSupport"], swiftSettings: [diagnostics])
    } + [
        // Version, changelog, note and README have to agree.
        .testTarget(name: "ReleaseFilesTests"),
    ],
    swiftLanguageModes: [.v6]
)
