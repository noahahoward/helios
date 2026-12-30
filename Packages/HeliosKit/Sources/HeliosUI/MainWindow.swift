import HeliosCore
import HeliosSystem
import SwiftUI

/// The window with everything that is not needed while working: tasks and permissions. Models follow.
struct MainView: View {
    enum Page: String, CaseIterable, Identifiable {
        case tasks = "Tasks", permissions = "Permissions"
        var id: String { rawValue }
        var symbol: String { self == .tasks ? "list.bullet" : "lock.shield" }
    }

    let model: AppModel
    @State var page: Page? = .tasks
    var apps: [AppRef] = []
    var newTask: () -> Void = {}
    var openSettings: () -> Void = {}

    var body: some View {
        NavigationSplitView {
            List(Page.allCases, selection: $page) { page in Label(page.rawValue, systemImage: page.symbol).tag(page) }.navigationSplitViewColumnWidth(200)
        } detail: {
            switch page ?? .tasks {
            case .tasks: TasksPage(requests: model.requests, shortcut: model.settings[.summonShortcut].label)
            case .permissions: PermissionsPage(permissions: model.permissions, apps: apps)
            }
        }
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button("New task", systemImage: "plus", action: newTask).help("New task")
                Button("Settings", systemImage: "gearshape", action: openSettings).help("Settings")
            }
        }
        .frame(minWidth: 820, minHeight: 560)
    }
}

struct TasksPage: View {
    let requests: [String]
    let shortcut: String

    var body: some View {
        Group {
            if requests.isEmpty {
                ContentUnavailableView("Nothing yet", systemImage: "sun.max", description: Text("Press \(shortcut) and ask for something."))
            } else {
                List(Array(requests.enumerated()), id: \.offset) { _, request in Text(request) }
            }
        }.navigationTitle("Tasks")
    }
}
