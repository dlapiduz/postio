import Observation
import PostioFFI

public protocol CalendarEngine: AnyObject {
    func focusCalendarWidth(_ width: Double)
    func focusCalendarPick(_ id: String)
    func focusCalendarPickDay(_ day: Int32)
    func focusCalendarEventDropped(_ id: String, _ day: Int32, _ minute: UInt16)
    func focusCalendarEventStretched(_ id: String, _ minutes: UInt16)
    func focusQuickAddAt(_ day: Int32, _ minute: UInt16)
    func focusQuickAddTyped(_ text: String)
    func focusQuickAddNextCalendar()
    func focusEventEditorTyped(_ field: EditorFieldFfi, _ text: String)
    func focusEventEditorScope(_ scope: EditScopeFfi)
    func focusEventEditorTellGuests(_ on: Bool)
    func focusEventEditorNextOffer()
    func focusCalendarOpenMail(_ message: Int64)
    func focusConflictPick(_ row: UInt32, _ side: ConflictSideFfi)
    func focusCalendarSetShown(_ calendar: Int64, _ shown: Bool)
    func focusSections() -> [SectionTabFfi]
    func invoke(_ id: String)
}

extension PostioSession: CalendarEngine {}

@MainActor
@Observable
public final class CalendarModel {
    public private(set) var screen: CalendarScreenFfi?
    public private(set) var sections: [SectionTabFfi]
    public private(set) var quickAdd: QuickAddFfi?
    public private(set) var editor: EventEditorFfi?
    public var accounts: CalendarAccountsModel?
    /// A command the app presents a window for (Settings, Add account), which the session alone
    /// would not answer.
    public var present: ((String) -> Void)?

    @ObservationIgnored private let engine: CalendarEngine
    @ObservationIgnored private var width: Double?

    public init(engine: CalendarEngine) {
        self.engine = engine
        sections = engine.focusSections()
    }

    public var isOpen: Bool { screen != nil }
    public private(set) var popped = false
    public var shownInMain: Bool { isOpen && !popped }

    @discardableResult
    public func apply(_ event: UiEvent) -> Bool {
        switch event {
        case let .focusCalendar(next):
            screen = next
            return true
        case .focusSection:
            sections = engine.focusSections()
            return true
        case let .focusCalendarWindow(open):
            popped = open
            return true
        case .focusCloseSurface(.calendar):
            screen = nil
            return true
        case let .focusCalendarSheets(editor: nextEditor, quickAdd: nextQuickAdd):
            editor = nextEditor
            quickAdd = nextQuickAdd
            return true
        default:
            return false
        }
    }

    public func laidOut(width next: Double) {
        let rounded = next.rounded()
        guard rounded > 0, rounded != width else { return }
        width = rounded
        engine.focusCalendarWidth(rounded)
    }

    public func pick(_ id: String) {
        guard screen != nil else { return }
        engine.focusCalendarPick(id)
    }

    public func open(_ id: String) {
        guard screen != nil else { return }
        engine.focusCalendarPick(id)
        engine.invoke("open_message")
    }

    public func pick(day: Int32) {
        guard screen != nil else { return }
        engine.focusCalendarPickDay(day)
    }

    /// A click on a Month day: its popover, as `Return` on it.
    public func open(day: Int32) {
        guard screen != nil else { return }
        engine.focusCalendarPickDay(day)
        engine.invoke("open_message")
    }

    /// A click on a line of the day's popover: Day, with that event under the cursor.
    public func open(line id: String) {
        guard screen?.dayPopover != nil else { return }
        engine.invoke("open_message")
        engine.focusCalendarPick(id)
    }

    /// A verb chosen from an event's menu acts on that event, wherever the cursor was.
    public func run(_ command: String, on id: String) {
        guard screen != nil else { return }
        engine.focusCalendarPick(id)
        engine.invoke(command)
    }

    /// The minutes a drag of `points` down the grid covers, to the quarter hour.
    public func quarterHours(_ points: Double) -> Int {
        guard let screen, screen.hourHeight > 0 else { return 0 }
        return Int((points / Double(screen.hourHeight) * 4).rounded()) * 15
    }

    /// A card let go of with its middle at `x` across the grid, `down` points below where it
    /// was: the controller opens the move card for the day and quarter hour it landed on.
    public func drop(_ card: CalendarCardFfi, from day: Int32, middle x: Double, down: Double) {
        guard let screen, quickAdd == nil, editor == nil else { return }
        let landed = screen.columns.first { x >= Double($0.x) && x < Double($0.x + $0.w) }?.day ?? day
        let minute = min(max(Int(card.startMinute) + quarterHours(down), 0), 24 * 60 - 15)
        guard landed != day || minute != Int(card.startMinute) else { return }
        engine.focusCalendarEventDropped(card.id, landed, UInt16(minute))
    }

    /// A card's lower edge let go of `down` points below where it was.
    public func stretch(_ card: CalendarCardFfi, down: Double) {
        guard screen != nil, quickAdd == nil, editor == nil else { return }
        let was = Int(card.endMinute) - Int(card.startMinute)
        let length = min(max(was + quarterHours(down), 15), 24 * 60 - Int(card.startMinute))
        guard length != was else { return }
        engine.focusCalendarEventStretched(card.id, UInt16(length))
    }

    /// A double click on empty time: the half hour it fell in.
    public func quickAdd(day: Int32, y: Double) {
        guard let screen, quickAdd == nil, editor == nil, screen.hourHeight > 0 else { return }
        let minute = Int(max(y, 0) / Double(screen.hourHeight) * 60) / 30 * 30
        engine.focusQuickAddAt(day, UInt16(min(minute, 23 * 60 + 30)))
    }

    public func quickAddTyped(_ text: String) {
        guard quickAdd != nil else { return }
        engine.focusQuickAddTyped(text)
    }

    public func quickAddNextCalendar() {
        guard quickAdd != nil else { return }
        engine.focusQuickAddNextCalendar()
    }

    public func editorTyped(_ field: EditorFieldFfi, _ text: String) {
        guard editor != nil else { return }
        engine.focusEventEditorTyped(field, text)
    }

    public func editorScope(_ scope: EditScopeFfi) {
        guard editor != nil else { return }
        engine.focusEventEditorScope(scope)
    }

    public func editorTellGuests(_ on: Bool) {
        guard editor != nil else { return }
        engine.focusEventEditorTellGuests(on)
    }

    public func editorNextOffer() {
        guard editor != nil else { return }
        engine.focusEventEditorNextOffer()
    }

    /// A related-mail row of Day's panel: the controller opens it in Mail.
    public func openMail(_ message: Int64) {
        guard screen?.detail != nil else { return }
        engine.focusCalendarOpenMail(message)
    }

    public func conflictPick(_ row: UInt32, _ side: ConflictSideFfi) {
        guard screen?.conflict != nil else { return }
        engine.focusConflictPick(row, side)
    }

    public func setShown(_ calendar: Int64, _ shown: Bool) {
        guard screen?.popover != nil else { return }
        engine.focusCalendarSetShown(calendar, shown)
    }

    /// Which of Calendar's key contexts holds the keyboard: the conflict's and the popover's keys
    /// are their own.
    public var keyContext: UiContext {
        if accounts?.shown(in: .calendar) != nil { return .calendar }
        if screen?.conflict != nil { return .calendarConflict }
        if editor?.asksWhichOnes == true { return .eventScope }
        if screen?.popover != nil { return .calendarsPopover }
        return .calendar
    }

    public func run(_ command: String) {
        engine.invoke(command)
    }
}
