import Foundation
import PostioFFI

@MainActor
@Observable
public final class AddAccountModel: Identifiable {
    public let id = UUID()

    public enum Step {
        case address
        case credentials
        case store
    }

    public private(set) var step: Step = .address

    public var address = "" {
        didSet {
            let address = trimmedAddress
            guard address != oldValue.trimmingCharacters(in: .whitespacesAndNewlines) else { return }
            password = ""
            clientId = ""
            clientSecret = ""
            problem = nil
            hint = looksLikeAnAddress(address: address) ? providerHint(address: address) : nil
            if route != .localStore { route = hint?.route ?? .imap }
            imapHost = hint?.imap.host ?? ""
            smtpHost = hint?.smtp.host ?? ""
            imapPort = String(hint?.imap.port ?? 993)
            smtpPort = String(hint?.smtp.port ?? 465)
            imapSecurity = hint?.imap.security ?? .tls
            smtpSecurity = hint?.smtp.security ?? .tls
            login = hint?.login ?? address
        }
    }
    public private(set) var hint: ProviderHintFfi?
    public var route: RouteFfi = .imap

    public var login = ""
    public var password = ""
    public var clientId = ""
    public var clientSecret = ""
    public private(set) var signingIn = false
    public private(set) var signInMessage = ""
    public var imapHost = ""
    public var imapPort = "993"
    public var imapSecurity: SecurityFfi = .tls
    public var smtpHost = ""
    public var smtpPort = "465"
    public var smtpSecurity: SecurityFfi = .tls

    public var storePath: String

    public private(set) var problem: String?

    public init(storePath: String = "") {
        self.storePath = storePath
    }

    var trimmedAddress: String { address.trimmingCharacters(in: .whitespacesAndNewlines) }

    public var counter: String { step == .address ? "1 of 2" : "2 of 2" }

    var busy: Bool { signingIn || finishing }

    var verdict: String {
        if route == .localStore { return "Choose an existing Maildir folder on this Mac." }
        if route == .imap && hint?.route == .browser {
            return hint?.requiresAppPassword == true
                ? "Create an app password in your provider’s account settings."
                : "Enter your own incoming and outgoing mail server settings."
        }
        return hint?.verdict ?? "Enter your address to check for browser sign-in."
    }

    private var imap: ServerFfi? {
        ServerFfi(host: imapHost, checkedPort: imapPort, security: imapSecurity)
    }

    private var smtp: ServerFfi? {
        ServerFfi(host: smtpHost, checkedPort: smtpPort, security: smtpSecurity)
    }

    /// Shallow on purpose: the server is the authority on whether an address exists.
    public var canContinue: Bool {
        switch step {
        case .address: hint != nil
        case .credentials:
            switch route {
            case .imap: credentials != nil
            case .browser: !clientId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            case .localStore: false
            }
        case .store: !storePath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
    }

    public func next() {
        guard step == .address, canContinue else { return }
        problem = nil
        step = route == .localStore ? .store : .credentials
    }

    public func back() {
        guard !busy else { return }
        problem = nil
        step = .address
    }

    public private(set) var finishing = false

    var credentials: NewAccountFfi? {
        let login = login.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let imap, let smtp, !login.isEmpty, !password.isEmpty else { return nil }
        return NewAccountFfi(
            address: trimmedAddress,
            name: "",
            password: password,
            login: login,
            imap: imap,
            smtp: smtp
        )
    }

    public func finish(through session: PostioSession?) async -> Bool {
        guard step != .address, canContinue, !busy, let session else { return false }
        problem = nil
        if route == .browser { return await signIn(through: session) }

        finishing = true
        defer { finishing = false }
        if route == .localStore {
            let address = trimmedAddress
            let path = storePath
            problem = await Task.detached { session.addLocalAccount(address: address, path: path) }.value
        } else {
            guard let account = credentials else { return false }
            problem = await Task.detached { session.connectAccount(account) }.value
        }
        return problem == nil
    }

    private func signIn(through session: PostioSession) async -> Bool {
        signingIn = true
        let address = trimmedAddress
        let clientId = self.clientId.trimmingCharacters(in: .whitespacesAndNewlines)
        let secret = clientSecret.isEmpty ? nil : clientSecret

        // Poll the boundary for the port while the flow runs: a person sent to Safari is asked to
        // trust that what waits is Postio, and the port is the only evidence a mail client can offer.
        let watching = Task { @MainActor in
            while signingIn && !Task.isCancelled {
                signInMessage = session.signInProgress.message
                try? await Task.sleep(for: .milliseconds(250))
            }
        }

        let complaint = await Task.detached { [session] in
            session.signInWithBrowser(
                address: address, clientId: clientId, clientSecret: secret)
        }.value

        watching.cancel()
        guard signingIn else { return false }
        signingIn = false
        signInMessage = ""
        problem = complaint
        return complaint == nil
    }

    public func cancelSignIn(through session: PostioSession?) {
        guard signingIn else { return }
        session?.cancelSignIn()
        signingIn = false
        signInMessage = ""
    }
}
