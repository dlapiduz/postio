import PostioFFI
import Testing

@testable import PostioKit

@MainActor
@Suite struct CalendarsSettingsModelTests {
    final class Engine: CalendarsSettingsEngine {
        var view: CalendarsSettingsFfi
        var openedCount = 0
        var closedCount = 0
        var syncNowCount = 0
        var turnedOff: [Int64] = []
        var shownSet: [(calendar: Int64, shown: Bool)] = []
        var reminderSet: [(calendar: Int64, minutes: UInt32?)] = []
        var defaultForSet: [(calendar: Int64, defaultFor: CalendarDefaultFfi?)] = []
        var hoursTyped: [String] = []

        init(view: CalendarsSettingsFfi) { self.view = view }

        func focusCalendarsSettingsOpened() { openedCount += 1 }
        func focusCalendarsSettingsClosed() { closedCount += 1 }
        func focusCalendarsSettings() -> CalendarsSettingsFfi { view }
        func focusCalendarsSyncNow() { syncNowCount += 1 }
        func focusCalendarsTurnOff(_ account: Int64) { turnedOff.append(account) }
        func focusCalendarSetShown(_ calendar: Int64, _ shown: Bool) {
            shownSet.append((calendar, shown))
        }
        func focusCalendarSetReminder(_ calendar: Int64, _ minutes: UInt32?) {
            reminderSet.append((calendar, minutes))
        }
        func focusCalendarSetDefaultFor(_ calendar: Int64, _ defaultFor: CalendarDefaultFfi?) {
            defaultForSet.append((calendar, defaultFor))
        }
        func focusCalendarSetWorkHours(_ typed: String) { hoursTyped.append(typed) }
    }

    static func syncRow(
        _ account: Int64, _ state: SyncStateFfi, changes: [String] = []
    ) -> CalendarSyncRowFfi {
        CalendarSyncRowFfi(
            account: account, title: "ada@example.com", detail: "", said: "", state: state,
            action: .syncNow, changes: changes)
    }

    static func view(accounts: [CalendarSyncRowFfi] = []) -> CalendarsSettingsFfi {
        CalendarsSettingsFfi(
            accounts: accounts, off: [], groups: [],
            workHours: WorkHoursRowFfi(
                label: "Work hours", text: "9-18", placeholder: "9-18", note: "", error: nil),
            footer: "")
    }

    @Test func workHoursGoToTheControllerAsTheyWereTyped() {
        let (model, engine) = model()
        model.setWorkHours("8 to 17")
        #expect(engine.hoursTyped == ["8 to 17"])
    }

    private func model(accounts: [CalendarSyncRowFfi] = []) -> (CalendarsSettingsModel, Engine) {
        let engine = Engine(view: Self.view(accounts: accounts))
        return (CalendarsSettingsModel(engine: engine), engine)
    }

    @Test func openedReadsAnImmediateSnapshotAndAsksForAFreshOne() {
        let (settings, engine) = model(accounts: [Self.syncRow(1, .healthy)])
        settings.opened()
        #expect(settings.view?.accounts.map(\.account) == [1])
        #expect(engine.openedCount == 1)
    }

    @Test func applyUpdatesTheViewOnAMatchingEventAndIgnoresOthers() {
        let (settings, _) = model()
        #expect(!settings.apply(.focusContactsFocusFilter))
        #expect(settings.view == nil)

        let redrawn = Self.view(accounts: [Self.syncRow(2, .broken)])
        #expect(settings.apply(.focusCalendarsSettings(view: redrawn)))
        #expect(settings.view == redrawn)
    }

    @Test func closedTellsTheEngineOnce() {
        let (settings, engine) = model()
        settings.closed()
        #expect(engine.closedCount == 1)
    }

    @Test func syncNowTellsTheEngine() {
        let (settings, engine) = model()
        settings.syncNow()
        #expect(engine.syncNowCount == 1)
    }

    @Test func settingShownReminderAndDefaultForwardTheRowsId() {
        let (settings, engine) = model()
        settings.setShown(7, false)
        settings.setReminder(7, 30)
        settings.setDefaultFor(7, .workHours)
        #expect(engine.shownSet.map(\.calendar) == [7])
        #expect(engine.shownSet.map(\.shown) == [false])
        #expect(engine.reminderSet.map(\.minutes) == [30])
        #expect(engine.defaultForSet.map(\.defaultFor) == [.workHours])
    }

    @Test func askingToTurnOffAnAccountWithALossShowsTheQuestion() {
        let (settings, engine) = model(accounts: [
            Self.syncRow(1, .healthy),
            Self.syncRow(1, .waiting, changes: ["Harbor review (new)"]),
        ])
        settings.opened()
        settings.askTurnOff(1)
        #expect(settings.turningOff?.account == 1)
        #expect(settings.turningOff?.question.heading == "Turn off calendars for ada@example.com?")
        #expect(engine.turnedOff.isEmpty, "asking is not turning off")
    }

    @Test func askingToTurnOffAnAccountWithNothingToAskDoesNothing() {
        let (settings, _) = model(accounts: [Self.syncRow(1, .waiting, changes: ["New"])])
        settings.opened()
        settings.askTurnOff(1)
        #expect(settings.turningOff == nil)
    }

    @Test func confirmingTurnOffTellsTheEngineAndClearsTheQuestion() {
        let (settings, engine) = model(accounts: [Self.syncRow(1, .healthy)])
        settings.opened()
        settings.askTurnOff(1)
        settings.confirmTurnOff()
        #expect(engine.turnedOff == [1])
        #expect(settings.turningOff == nil)
    }

    @Test func cancellingTurnOffClearsTheQuestionWithoutTellingTheEngine() {
        let (settings, engine) = model(accounts: [Self.syncRow(1, .healthy)])
        settings.opened()
        settings.askTurnOff(1)
        settings.cancelTurnOff()
        #expect(settings.turningOff == nil)
        #expect(engine.turnedOff.isEmpty)
    }
}
