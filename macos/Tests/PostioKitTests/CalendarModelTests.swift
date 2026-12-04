import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct CalendarModelTests {
    final class Engine: CalendarEngine {
        var widths: [Double] = []
        var picks: [String] = []
        var days: [Int32] = []
        var invoked: [String] = []
        var calendarShown = false
        var asked = 0
        var quickAddTyped: [String] = []
        var quickAddNextCalendarCount = 0
        var editorTyped: [(field: EditorFieldFfi, text: String)] = []
        var editorScopes: [EditScopeFfi] = []
        var editorGuests: [Bool] = []
        var editorNextOfferCount = 0
        func focusCalendarWidth(_ width: Double) { widths.append(width) }
        func focusCalendarPick(_ id: String) { picks.append(id) }
        func focusCalendarPickDay(_ day: Int32) { days.append(day) }
        func focusQuickAddTyped(_ text: String) { quickAddTyped.append(text) }
        func focusQuickAddNextCalendar() { quickAddNextCalendarCount += 1 }
        func focusEventEditorTyped(_ field: EditorFieldFfi, _ text: String) {
            editorTyped.append((field, text))
        }
        func focusEventEditorScope(_ scope: EditScopeFfi) { editorScopes.append(scope) }
        func focusEventEditorTellGuests(_ on: Bool) { editorGuests.append(on) }
        func focusEventEditorNextOffer() { editorNextOfferCount += 1 }
        func focusSections() -> [SectionTabFfi] {
            asked += 1
            return [
                SectionTabFfi(label: "Mail", command: "go_to_mail", key: "cmd+1", selected: !calendarShown),
                SectionTabFfi(
                    label: "Calendar", command: "go_to_calendar", key: "cmd+2", selected: calendarShown),
            ]
        }
        func invoke(_ id: String) { invoked.append(id) }
    }

    nonisolated static func card(_ id: String, cursor: Bool = false) -> CalendarCardFfi {
        CalendarCardFfi(
            id: id, x: 3, y: 683, w: 374, h: 43, startMinute: 660, endMinute: 705, lane: 0, lanes: 1,
            lines: [.title(text: "1:1 with Lena"), .time(text: "11:00–11:45 · Work")],
            colour: "#2f8a68", hatched: false, narrow: false, cursor: cursor, continuesBefore: false,
            continuesAfter: false, accessible: "1:1 with Lena, 11:00–11:45, Work calendar")
    }

    nonisolated static func screen(view: CalendarViewFfi = .plan) -> CalendarScreenFfi {
        let tabs: [(CalendarViewFfi, String, String, String)] = [
            (.day, "Day", "calendar_day", "1"), (.plan, "Plan", "calendar_plan", "2"),
            (.week, "Week", "calendar_week", "3"), (.month, "Month", "calendar_month", "4"),
        ]
        return CalendarScreenFfi(
            view: view, drawn: view, anchor: 20724, title: "Monday 28 September",
            subtitle: "Today and the next 6 days",
            views: tabs.map {
                CalendarViewTabFfi(view: $0.0, label: $0.1, command: $0.2, key: $0.3, selected: $0.0 == view)
            },
            todayCommand: "calendar_today", todayKey: ".", earlierCommand: "calendar_previous",
            laterCommand: "calendar_next",
            columns: [
                CalendarColumnFfi(
                    day: 20724, x: 44, w: 380, weekday: "Mon", date: "28", today: true, wide: true,
                    weekend: false, note: "3 meetings · 7h 15m free", meetingPermille: 194,
                    focusPermille: 0, loadTooltip: "3 meetings, 1h 45m booked of 9h, 7h 15m free",
                    allDay: [], allDayMore: nil, cards: [card("1@1", cursor: true)],
                    accessible: "Monday 28 September, 3 meetings")
            ],
            hours: [CalendarHourFfi(y: 558, label: "09:00")], hourHeight: 62, dayHeight: 1488,
            scrollMinute: 480, now: CalendarNowFfi(column: 0, y: 703, label: "11:20"), panelWidth: 0,
            month: nil, dayPopover: nil,
            footer: [FocusHintFfi(key: "h/l", label: "day"), FocusHintFfi(key: "1–4", label: "view")],
            summary: "This week: 2h 45m meetings", empty: nil, loaded: true)
    }

    @Test func theScreenOpensRedrawsAndClosesOnTheControllersWord() {
        let model = CalendarModel(engine: Engine())
        #expect(!model.isOpen)
        #expect(model.apply(.focusCalendar(screen: Self.screen())))
        #expect(model.screen?.title == "Monday 28 September")
        #expect(model.apply(.focusCalendar(screen: Self.screen(view: .week))))
        #expect(model.screen?.view == .week)

        #expect(!model.apply(.focusCloseSurface(kind: .contacts)), "another surface's close")
        #expect(model.isOpen)
        #expect(model.apply(.focusCloseSurface(kind: .calendar)))
        #expect(!model.isOpen)
    }

    @Test func theSectionControlAsksAgainWhenTheSectionChanges() {
        let engine = Engine()
        let model = CalendarModel(engine: engine)
        #expect(model.sections.map(\.selected) == [true, false])
        engine.calendarShown = true
        #expect(model.apply(.focusSection(section: .calendar)))
        #expect(model.sections.map(\.selected) == [false, true])
        #expect(engine.asked == 2)
    }

    @Test func theWidthIsSaidOncePerWholePoint() {
        let engine = Engine()
        let model = CalendarModel(engine: engine)
        model.laidOut(width: 1440.2)
        model.laidOut(width: 1439.8)
        model.laidOut(width: 1200)
        model.laidOut(width: 0)
        #expect(engine.widths == [1440, 1200])
    }

    @Test func aClickRingsAndADoubleClickOpensAsReturnWould() {
        let engine = Engine()
        let model = CalendarModel(engine: engine)
        model.pick("1@1")
        #expect(engine.picks.isEmpty, "nothing to click while Calendar is not shown")
        model.apply(.focusCalendar(screen: Self.screen()))
        model.pick("1@1")
        model.open("2@2")
        model.pick(day: 20724)
        #expect(engine.picks == ["1@1", "2@2"])
        #expect(engine.invoked == ["open_message"])
        #expect(engine.days == [20724])
    }

    @Test func theKeysOnTheBarAndTheToolbarAreSpelledTheMacsWay() {
        let screen = Self.screen()
        #expect(screen.views.map { KeyCapSpelling.cap($0.key) } == ["1", "2", "3", "4"])
        #expect(KeyCapSpelling.cap(screen.todayKey) == ".")
        let tabs = Engine().focusSections()
        #expect(tabs.map { KeyCapSpelling.cap($0.key) } == ["⌘1", "⌘2"])
    }

    @Test func aCalendarsStoredColourIsReadAndABadOneIsNoColour() {
        let rgb = CalendarColour.components("#2f8a68")
        #expect(rgb?.0 == Double(0x2f) / 255)
        #expect(rgb?.2 == Double(0x68) / 255)
        #expect(CalendarColour.components("#2f8a68ff")?.1 == Double(0x8a) / 255)
        #expect(CalendarColour.components("") == nil)
        #expect(CalendarColour.components("teal") == nil)
    }

    @Test func poppedOutTheCalendarLeavesTheMainWindowUntilItIsTakenBack() {
        let model = CalendarModel(engine: Engine())
        model.apply(.focusCalendar(screen: Self.screen()))
        #expect(model.shownInMain)
        #expect(model.apply(.focusCalendarWindow(open: true)))
        model.apply(.focusCloseSurface(kind: .calendar))
        model.apply(.focusCalendar(screen: Self.screen()))
        #expect(model.popped)
        #expect(!model.shownInMain, "drawn in its own window, not twice")
        #expect(model.isOpen)
        model.apply(.focusCalendarWindow(open: false))
        #expect(model.shownInMain)
    }

    @Test func quickAddArrivesWithTheSheetsEventAndClearsOnAnEmptyOne() {
        let model = CalendarModel(engine: Engine())
        #expect(model.quickAdd == nil)
        let open = QuickAddFfi(text: "Lunch", rows: [], strip: nil, keys: [])
        #expect(model.apply(.focusCalendarSheets(editor: nil, quickAdd: open)))
        #expect(model.quickAdd == open)
        #expect(model.apply(.focusCalendarSheets(editor: nil, quickAdd: nil)))
        #expect(model.quickAdd == nil)
    }

    @Test func typingAndTabReachTheEngineOnlyWhileQuickAddIsOpen() {
        let engine = Engine()
        let model = CalendarModel(engine: engine)
        model.quickAddTyped("Lunch")
        model.quickAddNextCalendar()
        #expect(engine.quickAddTyped.isEmpty, "nothing to type while quick add is not open")
        #expect(engine.quickAddNextCalendarCount == 0)

        model.apply(.focusCalendarSheets(
            editor: nil, quickAdd: QuickAddFfi(text: "", rows: [], strip: nil, keys: [])))
        model.quickAddTyped("Lunch")
        model.quickAddNextCalendar()
        #expect(engine.quickAddTyped == ["Lunch"])
        #expect(engine.quickAddNextCalendarCount == 1)
    }

    static func editor(
        heading: String = "Edit event", scope: EditScopeFfi? = nil, guests: GuestSwitchFfi? = nil,
        suggestions: [String] = []
    ) -> EventEditorFfi {
        EventEditorFfi(
            heading: heading, fields: [EditorFieldValueFfi(field: .title, text: "Standup")],
            when: "Today, 10:00", whenIsError: false, scope: scope, scopes: [], guests: guests,
            error: nil, keys: [], suggestions: suggestions)
    }

    @Test func theEditorArrivesWithTheSheetsEventAndClearsOnAnEmptyOne() {
        let model = CalendarModel(engine: Engine())
        #expect(model.editor == nil)
        let open = Self.editor()
        #expect(model.apply(.focusCalendarSheets(editor: open, quickAdd: nil)))
        #expect(model.editor == open)
        #expect(model.apply(.focusCalendarSheets(editor: nil, quickAdd: nil)))
        #expect(model.editor == nil)
    }

    @Test func editingReachesTheEngineOnlyWhileTheEditorIsOpen() {
        let engine = Engine()
        let model = CalendarModel(engine: engine)
        model.editorTyped(.title, "Standup")
        model.editorScope(.all)
        model.editorTellGuests(true)
        model.editorNextOffer()
        #expect(engine.editorTyped.isEmpty, "nothing to type while no editor is open")
        #expect(engine.editorScopes.isEmpty)
        #expect(engine.editorGuests.isEmpty)
        #expect(engine.editorNextOfferCount == 0)

        model.apply(.focusCalendarSheets(editor: Self.editor(), quickAdd: nil))
        model.editorTyped(.title, "Standup")
        model.editorScope(.all)
        model.editorTellGuests(true)
        model.editorNextOffer()
        #expect(engine.editorTyped.map(\.field) == [.title])
        #expect(engine.editorTyped.map(\.text) == ["Standup"])
        #expect(engine.editorScopes == [.all])
        #expect(engine.editorGuests == [true])
        #expect(engine.editorNextOfferCount == 1)
    }
}
