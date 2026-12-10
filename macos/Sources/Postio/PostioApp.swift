import PostioFFI
import PostioAppKit
import PostioKit
import SwiftUI
import os

@main
struct PostioApp: App {
    private static let log = Logger(subsystem: "dev.postio.Postio", category: "app")
    @State private var engine = Engine()
    @State private var settings: SettingsStore
    @State private var shortcuts: ShortcutsSettingsModel
    @Environment(\.scenePhase) private var phase
    // `onOpenURL` only fires for an existing scene, and a `mailto:` click is how Postio is often
    // launched.
    @NSApplicationDelegateAdaptor(URLHandler.self) private var urls

    init() {
        let path: String
        do {
            path = try settingsPath()
        } catch {
            Self.log.error(
                "settings path unavailable (\(String(describing: type(of: error)), privacy: .public))"
            )
            path = ""
        }
        let settings = SettingsStore(path: path)
        _settings = State(wrappedValue: settings)
        _shortcuts = State(wrappedValue: ShortcutsSettingsModel(engine: settings))
    }

    var body: some Scene {
        WindowGroup("Postio") {
            MainWindow(engine: engine)
                .background(WindowConfigurator())
                .preferredColorScheme(engine.colorScheme)
                // The delegate exists before a session, so it gets a closure: a `mailto:` during
                // launch finds what is true when clicked.
                .onAppear {
                    urls.write = { engine.write(mailto: $0) }
                    urls.follow = { engine.follow($0) }
                    urls.stop = { engine.shutdown() }
                    engine.shortcutRecorderPress = { reduced in shortcuts.press(reduced) }
                }
        }
        .onChange(of: phase) { _, now in
            // Not on `.background`: `⌘W`, `⌘H` and minimising all produce it, and ending the
            // session there stopped every sync and IDLE connection with no way back (the session
            // opens once). Shutdown lives in `applicationWillTerminate`; `SessionLifetime` is the
            // rule.
            if SessionLifetime.shouldEnd(on: SessionPhase(now)) { engine.shutdown() }
        }
        .defaultSize(width: 1440, height: 900)
        .windowToolbarStyle(.unified)
        // Size and position use `NSWindow`'s own autosave, the only thing that survives a window
        // being closed and reopened.
        .windowResizability(.contentMinSize)

        // `Window`, not the `Settings` scene: the scene opens only by a selector that reached no
        // handler here (#1261), while `openWindow` is a call.
        Window("Settings", id: WindowId.settings) {
            SettingsWindow(engine: engine, settings: settings, shortcuts: shortcuts)
        }
        .defaultSize(width: 900, height: 560)
        .windowResizability(.contentSize)

    }
}

/// `terminating` has no `ScenePhase`; it arrives from `applicationWillTerminate`.
extension SessionPhase {
    init(_ phase: ScenePhase) {
        switch phase {
        case .active: self = .active
        case .inactive: self = .inactive
        case .background: self = .background
        @unknown default: self = .inactive
        }
    }
}

/// The Settings window's content, as a view of its own: inline in `PostioApp.body` it read
/// `engine.mailboxes`, which moves every sync event, rebuilding the menus each time (`File` blinked
/// in the menu bar). Read in a view's own body, a change redraws only this window.
private struct SettingsWindow: View {
    private static let log = Logger(subsystem: "dev.postio.Postio", category: "app")
    let engine: Engine
    let settings: SettingsStore
    let shortcuts: ShortcutsSettingsModel

    var body: some View {
        SettingsPaneView(
            store: settings,
            accounts: engine.accounts,
            mailboxes: engine.mailboxes,
            actions: engine.settingsActions,
            accountCursor: engine.settingsAccounts,
            repair: engine.accountRepair,
            reloadAccounts: { engine.refreshAccounts() },
            session: engine.session,
            contacts: engine.contactsSettings,
            calendarsSettings: engine.calendarsSettings,
            section: engine.settingsSection,
            shortcuts: shortcuts,
            run: engine.session == nil ? nil : { command in engine.runFromSettings(command) }
        )
        .preferredColorScheme(engine.colorScheme)
        .background(WindowConfigurator(role: .settings))
        // `nil` until it lands, so the pane says nothing rather than a zero.
        .task {
            guard let session = engine.session else { return }
            let outcome = await Task.detached(priority: .userInitiated) {
                Result { try session.focusCounts() }
            }.value
            switch outcome {
            case let .success(counts):
                settings.filteredToday = counts.filteredToday
                settings.modelFilingStopped = counts.modelFilingStopped
            case let .failure(error):
                Self.log.error(
                    "focus counts read failed (\(String(describing: type(of: error)), privacy: .public))"
                )
            }
        }
    }
}
