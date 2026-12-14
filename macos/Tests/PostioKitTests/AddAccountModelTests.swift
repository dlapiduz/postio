import PostioFFI
import Testing

@testable import PostioKit

@MainActor
@Suite struct AddAccountModelTests {
    private let unknown = "ada@ostwald.invalid"

    @Test func theCounterSaysWhereYouAre() {
        let model = AddAccountModel()
        #expect(model.counter == "1 of 2")

        model.address = unknown
        model.next()
        #expect(model.counter == "2 of 2")
    }

    @Test func choosingMaildirBeforeTypingTheAddressKeepsTheFolderRoute() {
        let model = AddAccountModel()
        model.route = .localStore
        for c in unknown { model.address.append(c) }
        model.next()
        #expect(model.step == .store)
        #expect(model.counter == "2 of 2")
    }

    @Test func theCredentialsStepCanFinishWithoutALocalPath() {
        let model = AddAccountModel(storePath: "")
        model.address = " \(unknown)\n"
        model.next()
        model.imapHost = "imap.example.com"
        model.smtpHost = "smtp.example.com"
        model.password = "sample"
        #expect(model.canContinue)
        #expect(model.counter == "2 of 2")
        #expect(model.login == unknown)
        model.next()
        #expect(model.step == .credentials)
    }

    @Test func continueDoesNothingUntilThereIsAnAddress() {
        let model = AddAccountModel()
        #expect(!model.canContinue)

        model.address = "ada@"
        #expect(!model.canContinue, "an address that stops at the @ is not one")

        model.address = unknown
        #expect(model.canContinue)
    }

    @Test func theVerdictAndTheRouteAreTheBoundarysAnswer() {
        let model = AddAccountModel()
        #expect(model.hint == nil)

        model.address = unknown
        let hint = providerHint(address: unknown)

        #expect(model.verdict == hint.verdict)
        #expect(model.route == hint.route)
    }

    @Test func anUnknownDomainOffersImapAndFillsInNoServers() {
        // A guess that dials someone else's server is what this must not do.
        let model = AddAccountModel()
        model.address = unknown
        model.next()

        #expect(model.route == .imap)
        #expect(model.imapHost.isEmpty)
        #expect(model.smtpHost.isEmpty)
        #expect(!model.canContinue, "and Continue waits for the servers")
    }

    @Test func theServerFieldsAreFilledFromWhateverTheTableAnswered() {
        let model = AddAccountModel()
        model.address = unknown
        model.next()
        let hint = providerHint(address: unknown)

        #expect(model.imapHost == hint.imap.host)
        #expect(model.imapPort == String(hint.imap.port))
        #expect(model.smtpPort == String(hint.smtp.port))
        #expect(UInt16(model.imapPort) != 0, "a port field showing 0 asks an unanswerable question")
    }

    @Test func aCustomLoginAndDeliveryMethodReachTheAccount() throws {
        let model = AddAccountModel()
        model.address = unknown
        model.next()
        model.imapHost = "imap.ostwald.invalid"
        model.smtpHost = "smtp.ostwald.invalid"
        model.smtpPort = "587"
        model.smtpSecurity = .startTls
        model.login = " username "
        model.password = "test"
        let account = try #require(model.credentials)
        #expect(account.login == "username")
        #expect(account.smtp.port == 587 && account.smtp.security == .startTls)
        #expect(account.imap.security == .tls)
    }

    @Test func backKeepsCustomPortsUntilTheAddressChanges() {
        let model = AddAccountModel()
        model.address = unknown
        model.next()
        model.imapHost = "in.ostwald.invalid"
        model.imapPort = "1993"
        model.smtpHost = "out.ostwald.invalid"
        model.smtpPort = "1465"
        model.password = "test"
        model.clientId = "test-client"
        model.clientSecret = "test-secret"
        model.back()
        model.next()
        #expect(model.imapPort == "1993")
        #expect(model.smtpPort == "1465")
        #expect(model.canContinue)

        model.back()
        model.address = "ada@hollis.invalid"
        model.next()
        #expect(model.imapHost.isEmpty && model.smtpHost.isEmpty)
        #expect(model.password.isEmpty && model.clientId.isEmpty && model.clientSecret.isEmpty)
        #expect(!model.canContinue)
    }

    @Test func aMistypedPortCannotBecomeAnotherPort() {
        let model = AddAccountModel()
        model.address = unknown
        model.next()
        model.imapHost = "in.ostwald.invalid"
        model.smtpHost = "out.ostwald.invalid"
        model.password = "test"
        for bad in ["", "abc", "9x3", "+1", "-1", "0", "65536"] {
            model.imapPort = bad
            #expect(!model.canContinue)
            model.imapPort = "993"
            model.smtpPort = bad
            #expect(!model.canContinue)
            model.smtpPort = "465"
            #expect(model.canContinue)
        }
    }

    @Test func aRouteSomebodyPickedIsTheRouteTheyGet() {
        // The address suggests a route; a click on another is the person deciding, so `next` must
        // not put the suggestion back.
        let model = AddAccountModel()
        model.address = unknown
        model.route = .localStore
        model.next()

        #expect(model.route == .localStore)
        #expect(!model.canContinue)
        model.storePath = "  "
        #expect(!model.canContinue)
        model.storePath = "~/mail"
        #expect(model.canContinue, "a local store has no credential to wait for")
    }

    @Test func aLocalStoreHasNoCredentialStepToShow() {
        let model = AddAccountModel()
        model.address = unknown
        model.route = .localStore
        #expect(model.counter == "1 of 2")
        model.next()
        #expect(model.step == .store)
        #expect(model.counter == "2 of 2")
        model.back()
        #expect(model.step == .address, "and Back returns to the address, not to an empty page")
    }

    @Test func typingAnotherAddressSuggestsAgain() {
        let model = AddAccountModel()
        model.address = "ada@hollis.invalid"
        model.route = .browser
        model.address = unknown
        #expect(model.route == providerHint(address: unknown).route)
    }

    @Test func goingBackKeepsWhatWasTyped() {
        let model = AddAccountModel()
        model.address = unknown
        model.next()
        model.back()

        #expect(model.step == .address)
        #expect(model.address == unknown)
    }

    @Test func backFromTheFirstStepGoesNowhere() {
        let model = AddAccountModel()
        model.back()
        #expect(model.step == .address)
    }

    @Test func theBrowserStepCannotSkipSignIn() async {
        let model = AddAccountModel()
        model.address = unknown
        model.route = .browser
        model.next()
        model.clientId = "example-client"
        model.next()
        #expect(model.step == .credentials)
        #expect(model.counter == "2 of 2")
        let finished = await model.finish(through: nil)
        #expect(!finished)
    }

    @Test func anOauthRouteWaitsForTheClientIdThatPostioDoesNotShip() {
        // A client id inside an open-source app is shared by every user, and a provider that
        // notices revokes it for all (ADR 0006 Q1).
        let model = AddAccountModel()
        model.address = unknown
        model.next()
        model.route = .browser

        #expect(!model.canContinue, "there is nothing to sign in with yet")

        model.clientId = "the-users-own-client"
        #expect(model.canContinue)
    }

    @Test func aClientIdOfNothingButSpacesIsNotAClientId() {
        let model = AddAccountModel()
        model.address = unknown
        model.next()
        model.route = .browser
        model.clientId = "   "

        #expect(!model.canContinue)
    }

    @Test func nothingIsSigningInBeforeAnybodyPressesSignIn() {
        let model = AddAccountModel()
        #expect(!model.signingIn)
        #expect(model.signInMessage.isEmpty)
    }

    @Test func cancellingASignInStopsWaitingEvenWithNoSession() {
        let model = AddAccountModel()
        model.cancelSignIn(through: nil)

        #expect(!model.signingIn)
        #expect(model.signInMessage.isEmpty)
    }
}
