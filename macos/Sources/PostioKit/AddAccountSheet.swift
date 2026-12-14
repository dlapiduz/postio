import PostioFFI
import SwiftUI
import UniformTypeIdentifiers

public struct AddAccountSheet: View {
    private let session: PostioSession?
    @Bindable private var model: AddAccountModel
    private let done: (Bool) -> Void

    private enum Field { case address, login, password, client, folder }

    @FocusState private var focus: Field?
    @State private var choosingStore = false
    @State private var folderProblem: String?

    public init(
        session: PostioSession?,
        model: AddAccountModel,
        done: @escaping (Bool) -> Void
    ) {
        self.session = session
        self.model = model
        self.done = done
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: PostioTokens.space6) {
            header
            Group {
                switch model.step {
                case .address: address
                case .credentials:
                    if model.route == .browser { browser } else { servers }
                case .store: folder
                }
            }
            .disabled(model.busy)
            .textFieldStyle(.roundedBorder)
            if let problem = model.problem ?? folderProblem {
                Label(problem, systemImage: "exclamationmark.triangle")
                    .font(.callout)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Divider()
            buttons
        }
        .padding(PostioTokens.space6)
        .frame(width: 520)
        .interactiveDismissDisabled(model.busy)
        .onChange(of: model.step, initial: true) {
            folderProblem = nil
            switch model.step {
            case .address: focus = .address
            case .credentials:
                focus = model.route == .browser ? .client : (model.login.isEmpty ? .login : .password)
            case .store: focus = .folder
            }
        }
        .onDisappear { model.cancelSignIn(through: session) }
    }

    private var title: (String, String) {
        switch model.step {
        case .address: ("Add an account", "envelope.badge")
        case .store: ("Choose a Maildir folder", "folder")
        case .credentials:
            model.route == .browser
                ? ("Sign in with your browser", "safari")
                : ("Mail server settings", "server.rack")
        }
    }

    private var header: some View {
        HStack(spacing: PostioTokens.space4) {
            Image(systemName: title.1)
                .font(.title2)
                .foregroundStyle(Color.accentColor)
                .frame(width: 42, height: 42)
                .background(Color.accentColor.opacity(0.1), in: .rect(cornerRadius: PostioTokens.radiusMd))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: PostioTokens.space1) {
                Text(title.0).font(.title2.weight(.semibold))
                Text(model.step == .address ? "Connect a mailbox to Postio." : model.trimmedAddress)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer()
            Text(model.counter)
                .font(.callout.monospacedDigit())
                .foregroundStyle(.secondary)
                .accessibilityLabel("Step \(model.counter)")
        }
    }

    private var address: some View {
        VStack(alignment: .leading, spacing: PostioTokens.space6) {
            labelled("Email address") {
                TextField("Email address", text: $model.address, prompt: Text(verbatim: "you@example.com"))
                    .focused($focus, equals: .address)
                    .accessibilityLabel("Email address")
                    .controlSize(.large)
            }
            labelled("Connection method") {
                Picker("Connection method", selection: $model.route) {
                    if let hint = model.hint, hint.route == .browser {
                        Text("Sign in with \(hint.provider) in your browser").tag(RouteFfi.browser)
                    }
                    Text(model.hint?.requiresAppPassword == true
                        ? "App password (IMAP and SMTP)" : "Password (IMAP and SMTP)")
                        .tag(RouteFfi.imap)
                    Text("Local Maildir folder").tag(RouteFfi.localStore)
                }
                .pickerStyle(.radioGroup)
                .labelsHidden()
                Text(model.verdict)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var servers: some View {
        let needsAppPassword = model.hint?.requiresAppPassword == true
        let passwordTitle = needsAppPassword ? "App password" : "Password"
        return VStack(alignment: .leading, spacing: PostioTokens.space4) {
            HStack(spacing: PostioTokens.space4) {
                labelled("Username") {
                    TextField("Username", text: $model.login)
                        .focused($focus, equals: .login)
                        .accessibilityLabel("Username")
                }
                labelled(passwordTitle) {
                    SecureField("", text: $model.password)
                        .focused($focus, equals: .password)
                        .accessibilityLabel(passwordTitle)
                }
            }
            if needsAppPassword {
                Text("Generate an app password in your provider’s account settings.")
                    .font(.callout)
            }
            server("Incoming (IMAP)", "imap.example.com", host: $model.imapHost,
                   port: $model.imapPort, security: $model.imapSecurity)
            server("Outgoing (SMTP)", "smtp.example.com", host: $model.smtpHost,
                   port: $model.smtpPort, security: $model.smtpSecurity)
            if ServerFfi.validPort(model.imapPort) == nil || ServerFfi.validPort(model.smtpPort) == nil {
                Label("Enter a port between 1 and 65535.", systemImage: "exclamationmark.triangle")
                    .font(.callout)
            }
            Label("Postio saves your password in your Mac’s Keychain.", systemImage: "lock")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
    }

    private func server(
        _ title: String, _ example: String, host: Binding<String>,
        port: Binding<String>, security: Binding<SecurityFfi>
    ) -> some View {
        HStack(spacing: PostioTokens.space3) {
            labelled(title) {
                TextField(example, text: host)
                    .accessibilityLabel(title)
            }
            labelled("Port") {
                TextField("", text: port)
                    .frame(width: 70)
                    .accessibilityLabel("\(title) port")
            }
            labelled("Security") {
                Picker("\(title) security", selection: security) {
                    Text("TLS").tag(SecurityFfi.tls)
                    Text("STARTTLS").tag(SecurityFfi.startTls)
                }
                .labelsHidden()
                .frame(width: 124)
            }
        }
    }

    private var browser: some View {
        let scopes = signInScopes(address: model.trimmedAddress)
        return VStack(alignment: .leading, spacing: PostioTokens.space4) {
            labelled("OAuth client ID") {
                TextField("Client ID from your provider", text: $model.clientId)
                    .focused($focus, equals: .client)
                    .accessibilityLabel("OAuth client ID")
                Text("Register a desktop app with your provider to get your own client ID.")
                    .foregroundStyle(.secondary)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
            }
            labelled("Client secret (optional)") {
                SecureField("", text: $model.clientSecret)
                    .accessibilityLabel("Client secret (optional)")
            }
            VStack(alignment: .leading, spacing: PostioTokens.space2) {
                Label(scopes.askedFor, systemImage: "envelope")
                Label(scopes.notAskedFor, systemImage: "minus.circle")
                    .foregroundStyle(.secondary)
                if !scopes.requested.isEmpty {
                    DisclosureGroup("Requested permissions") {
                        Text(scopes.requested.joined(separator: "\n"))
                            .font(.system(.caption, design: .monospaced))
                            .textSelection(.enabled)
                    }
                }
            }
            .font(.callout)
        }
    }

    private var folder: some View {
        VStack(alignment: .leading, spacing: PostioTokens.space4) {
            labelled("Maildir folder") {
                HStack {
                    TextField("~/Maildir", text: $model.storePath)
                        .focused($focus, equals: .folder)
                        .accessibilityLabel("Maildir folder")
                    Button("Choose…") { choosingStore = true }
                        .fileImporter(isPresented: $choosingStore, allowedContentTypes: [.folder]) { result in
                            if case let .success(url) = result { model.storePath = url.path }
                        }
                }
                Text("Choose the folder containing cur, new and tmp.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            Label("No mail server or password is needed.", systemImage: "internaldrive")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
        .task(id: model.storePath) {
            folderProblem = nil
            let path = model.storePath
            guard let session, !path.isEmpty else { return }
            try? await Task.sleep(for: .milliseconds(180))
            guard !Task.isCancelled else { return }
            let problem = await Task.detached { session.inspectLocalStore(path) }.value
            guard !Task.isCancelled, path == model.storePath else { return }
            folderProblem = problem
        }
    }

    private var buttons: some View {
        HStack {
            if model.step != .address {
                Button("Back") { model.back() }.disabled(model.busy)
            }
            if model.busy {
                ProgressView().controlSize(.small)
                Text(model.signingIn ? model.signInMessage : "Connecting…")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button("Cancel", role: .cancel) {
                model.cancelSignIn(through: session)
                done(false)
            }
            .keyboardShortcut(.cancelAction)
            .disabled(model.finishing)
            Button(continueTitle) {
                if model.step == .address {
                    model.next()
                } else {
                    Task { if await model.finish(through: session) { done(true) } }
                }
            }
            .keyboardShortcut(.defaultAction)
            .buttonStyle(.borderedProminent)
            .disabled(!model.canContinue || model.busy || folderProblem != nil)
        }
    }

    private var continueTitle: String {
        switch model.step {
        case .address: "Continue"
        case .store: "Add Folder"
        case .credentials: model.route == .browser ? "Sign In" : "Connect"
        }
    }

    private func labelled<Content: View>(
        _ label: String, @ViewBuilder content: () -> Content
    ) -> some View {
        VStack(alignment: .leading, spacing: PostioTokens.space2) {
            Text(label).font(.headline)
            content()
        }
    }
}
