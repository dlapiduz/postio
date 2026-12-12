import Observation
import PostioFFI

@MainActor
public protocol CalendarsSettingsEngine: AnyObject {
    func focusCalendarsSettingsOpened()
    func focusCalendarsSettingsClosed()
    func focusCalendarsSettings() -> CalendarsSettingsFfi
    func focusCalendarsSyncNow()
    func focusCalendarsTurnOff(_ account: Int64)
    func focusCalendarSetShown(_ calendar: Int64, _ shown: Bool)
    func focusCalendarSetReminder(_ calendar: Int64, _ minutes: UInt32?)
    func focusCalendarSetDefaultFor(_ calendar: Int64, _ defaultFor: CalendarDefaultFfi?)
    func focusCalendarSetWorkHours(_ typed: String)
}

extension PostioSession: CalendarsSettingsEngine {}

/// Every word and decision is `postio_ui::calendar::settings`'s, read fresh on open and redrawn as
/// `FocusCalendarsSettings` after. Turning on an off account opens `accounts`' sheet on it.
@MainActor
@Observable
public final class CalendarsSettingsModel {
    public private(set) var view: CalendarsSettingsFfi?
    public private(set) var turningOff: (account: Int64, question: CalendarsTurnOffQuestionFfi)?
    public var accounts: CalendarAccountsModel?

    @ObservationIgnored private let engine: CalendarsSettingsEngine

    public init(engine: CalendarsSettingsEngine) {
        self.engine = engine
    }

    public func opened() {
        view = engine.focusCalendarsSettings()
        engine.focusCalendarsSettingsOpened()
    }

    public func closed() {
        engine.focusCalendarsSettingsClosed()
    }

    @discardableResult
    public func apply(_ event: UiEvent) -> Bool {
        guard case let .focusCalendarsSettings(said) = event else { return false }
        view = said
        return true
    }

    public func turnOn(_ account: Int64) {
        accounts?.open(account, from: .settings)
    }

    public func syncNow() {
        engine.focusCalendarsSyncNow()
    }

    public func setShown(_ calendar: Int64, _ shown: Bool) {
        engine.focusCalendarSetShown(calendar, shown)
    }

    public func setReminder(_ calendar: Int64, _ minutes: UInt32?) {
        engine.focusCalendarSetReminder(calendar, minutes)
    }

    public func setDefaultFor(_ calendar: Int64, _ defaultFor: CalendarDefaultFfi?) {
        engine.focusCalendarSetDefaultFor(calendar, defaultFor)
    }

    public func setWorkHours(_ typed: String) {
        engine.focusCalendarSetWorkHours(typed)
    }

    /// `nil` from `calendarsTurnOffQuestion` means nothing of this account's is synced yet, so
    /// there is nothing to ask about.
    public func askTurnOff(_ account: Int64) {
        guard let view,
            let question = calendarsTurnOffQuestion(accounts: view.accounts, account: account)
        else { return }
        turningOff = (account, question)
    }

    public func cancelTurnOff() {
        turningOff = nil
    }

    public func confirmTurnOff() {
        guard let turningOff else { return }
        engine.focusCalendarsTurnOff(turningOff.account)
        self.turningOff = nil
    }
}
