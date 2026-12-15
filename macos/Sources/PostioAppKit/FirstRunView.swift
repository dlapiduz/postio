import PostioFFI
import SwiftUI
import PostioKit

public struct FirstRunView: View {
    @Bindable private var model: FirstRunModel
    private let otherWays: () -> Void
    private let finished: () -> Void

    private enum Field: Hashable {
        case name, address, password, imapHost, smtpHost, login
    }

    @FocusState private var focus: Field?

    public init(model: FirstRunModel, otherWays: @escaping () -> Void, finished: @escaping () -> Void) {
        self.model = model
        self.otherWays = otherWays
        self.finished = finished
    }

    public var body: some View {
        GeometryReader { proxy in
            ScrollViewReader { scroll in
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        header
                        switch model.phase {
                        case .account, .connecting: account
                        case .syncWindow, .finished: syncWindow
                        }
                    }
                    .frame(maxWidth: 540)
                    .padding(.horizontal, 24)
                    .padding(.top, min(max(22, (proxy.size.height - 460) / 4), 88))
                    .padding(.bottom, 28)
                    .frame(maxWidth: .infinity)
                }
                .onChange(of: model.problem) { _, problem in
                    if problem != nil { scroll.scrollTo("account-actions") }
                }
            }
        }
        .background(.background)
        .onAppear { focus = .name }
        .onChange(of: focus) { left, _ in
            // Leaving the field is the deliberate step that looks it up: each lookup goes to the
            // network, so never a keystroke.
            if left == .address { Task { await model.lookUp() } }
        }
        .onChange(of: model.phase) { _, now in
            if now == .finished { finished() }
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(systemName: "envelope.fill")
                .font(.system(size: 32, weight: .medium))
                .symbolRenderingMode(.hierarchical)
                .foregroundStyle(.tint)
                .accessibilityHidden(true)
            Text("Add account")
                .font(.system(size: 24, weight: .semibold))
                .accessibilityAddTraits(.isHeader)
            Spacer()
            Text("Step \(model.counter)")
                .font(.callout.monospacedDigit())
                .foregroundStyle(.secondary)
        }
    }

    private var account: some View {
        VStack(alignment: .leading, spacing: 16) {
            labelled("Your name") {
                TextField("", text: $model.name, prompt: Text("Ada Moreno"))
                    .textContentType(.name)
                    .focused($focus, equals: .name)
                    .onSubmit { focus = .address }
                    .accessibilityLabel("Your name")
            }
            labelled("Email address") {
                TextField("", text: $model.address, prompt: Text(verbatim: "you@example.com"))
                    .textContentType(.emailAddress)
                    .focused($focus, equals: .address)
                    .onSubmit { focus = .password }
                    .accessibilityLabel("Email address")
            }
            if model.signsInWithBrowser {
                browser
            } else {
                labelled("Password") {
                    SecureField("", text: $model.password)
                        .textContentType(.password)
                        .focused($focus, equals: .password)
                        .onSubmit { Task { await model.connect() } }
                        .accessibilityLabel("Password")
                }
            }
            settings
            if let problem = model.problem {
                Label(problem, systemImage: "exclamationmark.triangle")
                    .font(.callout)
                    .padding(PostioTokens.space3)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
                    .background(Color.orange.opacity(0.1), in: .rect(cornerRadius: 8))
                    .accessibilityAddTraits(.updatesFrequently)
            }
            Divider()
            HStack(spacing: 12) {
                Button("Other ways to add an account…", action: otherWays)
                    .buttonStyle(.link)
                Spacer(minLength: 0)
                if !model.editing, model.discovered != nil, !model.signsInWithBrowser {
                    Button("Edit manually") { model.editing = true }
                        .buttonStyle(.bordered)
                }
                if !model.signsInWithBrowser {
                    Button {
                        Task { await model.connect() }
                    } label: {
                        if model.phase == .connecting {
                            HStack(spacing: PostioTokens.space2) {
                                ProgressView().controlSize(.small).tint(.white)
                                Text("Signing in…")
                            }
                        } else {
                            Text("Connect")
                        }
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!model.canConnect)
                    .help("Sign in, and only then save the account")
                }
            }
            .id("account-actions")
            .disabled(model.phase == .connecting)
        }
        .textFieldStyle(.roundedBorder)
    }

    @ViewBuilder
    private var settings: some View {
        if model.lookingUp {
            panel {
                HStack(spacing: PostioTokens.space3) {
                    ProgressView().controlSize(.small)
                    Text("Looking up \(domain)…")
                        .foregroundStyle(.secondary)
                }
            }
        } else if let card = model.discovered, !model.signsInWithBrowser {
            panel {
                VStack(alignment: .leading, spacing: PostioTokens.space3) {
                    HStack(alignment: .firstTextBaseline, spacing: PostioTokens.space3) {
                        Image(systemName: card.found ? "checkmark" : "questionmark.circle")
                            .foregroundStyle(.tint)
                        Text(card.heading)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if model.editing {
                        manual
                    } else {
                        line("IMAP", card.imapLine)
                        line("SMTP", card.smtpLine)
                        line("Auth", "password · secret in Keychain")
                    }
                    if let note = card.note {
                        Text(note)
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                    if card.requiresAppPassword {
                        HStack(spacing: PostioTokens.space2) {
                            Text("This provider needs an app password, not your own.")
                                .font(.callout)
                            if let help = card.helpUrl, let url = URL(string: help) {
                                Link("Make one…", destination: url)
                                    .font(.callout)
                            }
                        }
                    }
                }
            }
        }
    }

    private var manual: some View {
        Grid(alignment: .leading, horizontalSpacing: PostioTokens.space3, verticalSpacing: PostioTokens.space3) {
            server("IMAP", host: $model.imapHost, port: $model.imapPort, security: $model.imapSecurity, field: .imapHost)
            server("SMTP", host: $model.smtpHost, port: $model.smtpPort, security: $model.smtpSecurity, field: .smtpHost)
            if ServerFfi.validPort(model.imapPort) == nil || ServerFfi.validPort(model.smtpPort) == nil {
                Label("Enter a port between 1 and 65535.", systemImage: "exclamationmark.triangle")
                    .font(.callout)
            }
            GridRow {
                mono("Login")
                TextField("", text: $model.login)
                    .focused($focus, equals: .login)
                    .accessibilityLabel("Login")
                    .gridCellColumns(3)
            }
        }
    }

    private func server(
        _ name: String,
        host: Binding<String>,
        port: Binding<String>,
        security: Binding<SecurityFfi>,
        field: Field
    ) -> some View {
        GridRow {
            mono(name)
            TextField("", text: host, prompt: Text("\(name.lowercased()).example.com"))
                .focused($focus, equals: field)
                .accessibilityLabel("\(name) server")
            TextField("", text: port)
                .frame(width: 64)
                .accessibilityLabel("\(name) port")
            Picker("", selection: security) {
                Text("TLS").tag(SecurityFfi.tls)
                Text("STARTTLS").tag(SecurityFfi.startTls)
            }
            .labelsHidden()
            .frame(width: 110)
            .accessibilityLabel("\(name) security")
        }
    }

    private var browser: some View {
        panel {
            VStack(alignment: .leading, spacing: PostioTokens.space3) {
                Text("\(model.discovered?.source ?? domain) signs in through your browser.")
                Text("Consent happens in your browser, against the provider's own page. Postio asks for your mail and nothing else.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                Button("Sign in with your browser…", action: otherWays)
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
            }
        }
    }

    private var syncWindow: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(alignment: .firstTextBaseline, spacing: PostioTokens.space3) {
                Image(systemName: "checkmark")
                    .foregroundStyle(.tint)
                Text("\(model.address) is connected.")
            }
            Text("How far back should Postio fetch?")
                .font(.title3.weight(.semibold))
            Picker("", selection: $model.window) {
                ForEach(model.choices, id: \.window) { choice in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(choice.label)
                        Text(choice.estimate)
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                    .tag(choice.window)
                }
            }
            .pickerStyle(.radioGroup)
            .labelsHidden()
            if let problem = model.problem {
                Label(problem, systemImage: "exclamationmark.triangle")
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.updatesFrequently)
            }
            Text("Older mail stays on the server: nothing there is moved or deleted.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Divider()
            Button("Start sync") { model.startSync() }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .keyboardShortcut(.defaultAction)
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        // VoiceOver focus stays on Start sync when the write fails.
        .onChange(of: model.problem) { _, now in
            if let now { AccessibilityNotification.Announcement(now).post() }
        }
    }

    private var domain: String {
        model.address.split(separator: "@").last.map(String.init) ?? model.address
    }

    private func labelled<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: PostioTokens.space2) {
            Text(title)
                .font(.system(size: 13, weight: .medium))
            content()
                .controlSize(.large)
        }
    }

    private func panel<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        content()
            .padding(PostioTokens.space6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.quaternary.opacity(0.5), in: .rect(cornerRadius: 10))
    }

    private func line(_ label: String, _ value: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: PostioTokens.space4) {
            mono(label)
            Text(value)
                .font(.system(.body, design: .monospaced))
                .textSelection(.enabled)
        }
    }

    private func mono(_ text: String) -> some View {
        Text(text)
            .font(.system(.body, design: .monospaced))
            .foregroundStyle(.secondary)
            .frame(width: 44, alignment: .leading)
    }
}
