import PostioFFI
import Testing

@testable import PostioKit

@MainActor
@Suite struct CalendarAccountsModelTests {
    final class Engine: CalendarAccountsEngine {
        var opened: [Int64?] = []
        var closed = 0
        var picked: [UInt32] = []
        var typed: [(OfferFieldFfi, String)] = []
        var connected = 0
        var acted: [OfferActionFfi] = []
        func focusCalendarAccountsOpened(_ account: Int64?) { opened.append(account) }
        func focusCalendarAccountsClosed() { closed += 1 }
        func focusCalendarAccountPicked(_ index: UInt32) { picked.append(index) }
        func focusCalendarAccountTyped(_ field: OfferFieldFfi, _ text: String) { typed.append((field, text)) }
        func focusCalendarAccountConnect() { connected += 1 }
        func focusCalendarAccountAction(_ action: OfferActionFfi) { acted.append(action) }
    }

    nonisolated static func sheet(connect: String? = "Connect", busy: Bool = false) -> AddCalendarAccountFfi {
        AddCalendarAccountFfi(
            title: "Add an account", lede: "Calendars sync with one of your mail accounts.",
            rows: [
                OfferRowFfi(
                    account: 2, badge: "i", title: "ada@example.com", detail: "Signs in with an app-specific password",
                    said: "", action: nil, actionLabel: nil)
            ],
            selected: 0,
            fields: [
                OfferFieldViewFfi(
                    field: .password, label: "App-specific password", value: "", placeholder: "",
                    help: "Make one at account.apple.com")
            ],
            syncs: "Calendars sync.", error: nil, connect: connect, connectKey: "Return", cancelKey: "Escape",
            busy: busy, footer: "Passwords are kept in the system keyring.")
    }

    @Test func theSheetShowsInTheWindowThatAskedForItAndNowhereElse() {
        let engine = Engine()
        let model = CalendarAccountsModel(engine: engine)
        model.open(2, from: .settings)
        #expect(engine.opened == [2])
        #expect(model.shown(in: .settings) == nil, "nothing is shown until the controller says what")
        #expect(model.apply(.focusAddCalendarAccount(view: Self.sheet())))
        #expect(model.shown(in: .settings)?.title == "Add an account")
        #expect(model.shown(in: .calendar) == nil)

        #expect(model.apply(.focusAddCalendarAccount(view: nil)), "connected, or left with Esc")
        #expect(model.shown(in: .settings) == nil)
        #expect(engine.closed == 0, "the controller closed it: there is nothing to report back")
    }

    @Test func whatIsPressedGoesDownOnlyWhileTheSheetIsUp() {
        let engine = Engine()
        let model = CalendarAccountsModel(engine: engine)
        model.typed(.password, "x")
        model.connect()
        model.close()
        #expect(engine.typed.isEmpty && engine.connected == 0 && engine.closed == 0)

        model.open(nil, from: .calendar)
        #expect(model.apply(.focusAddCalendarAccount(view: Self.sheet(busy: true))))
        model.connect()
        #expect(engine.connected == 0, "a connection is already being tried")
        #expect(model.apply(.focusAddCalendarAccount(view: Self.sheet(connect: nil))))
        model.connect()
        #expect(engine.connected == 0, "this row has nothing to connect")

        #expect(model.apply(.focusAddCalendarAccount(view: Self.sheet())))
        model.typed(.password, "abcd-efgh")
        model.connect()
        #expect(engine.typed.map(\.1) == ["abcd-efgh"] && engine.connected == 1)
        model.close()
        #expect(engine.closed == 1 && model.shown(in: .calendar) == nil)
    }
}
