import HeliosSystem
import SwiftUI

/// The first minutes: what Helios is, and which apps it may use. Choosing a model and trying it out follow with the models.
struct Onboarding: View {
    enum Page: Int, CaseIterable { case welcome, apps }

    let permissions: PermissionManager
    @State var page = Page.welcome
    var finish: () -> Void = {}

    var body: some View {
        VStack(spacing: 0) {
            Group {
                switch page {
                case .welcome: welcome
                case .apps: apps
                }
            }.frame(maxWidth: .infinity, maxHeight: .infinity)
            HStack {
                Spacer()
                if page == .apps { Button("Later", action: finish) }
                Button("Continue") { page == .welcome ? page = .apps : finish() }.buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
            }.padding(20)
        }
        .frame(width: 560, height: 400)
    }

    private var welcome: some View {
        VStack(spacing: 16) {
            Image(systemName: "sun.max.fill").font(.system(size: 64)).foregroundStyle(Theme.amber).accessibilityHidden(true)
            Text("Helios").font(.largeTitle.bold())
            Text("AI that runs on this Mac and can use your apps for you.").font(.title3)
            Text("Nothing you say, type or show it leaves this Mac.").foregroundStyle(.secondary)
        }.multilineTextAlignment(.center).padding(30)
    }

    private var apps: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Let Helios use your apps").font(.title.bold())
            Text("macOS will ask which apps. Choose the ones you want help with. You can add more later.").foregroundStyle(.secondary)
            Form {
                PermissionRow(kind: .control, permissions: permissions)
                PermissionRow(kind: .screen, permissions: permissions)
            }.formStyle(.grouped).scrollDisabled(true).scrollContentBackground(.hidden).padding(.horizontal, -20)
        }.padding([.top, .horizontal], 24).keepsFresh(permissions)
    }
}
