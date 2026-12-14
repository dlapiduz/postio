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
        var dropped: [(id: String, day: Int32, minute: UInt16)] = []
        func focusCalendarEventDropped(_ id: String, _ day: Int32, _ minute: UInt16) {
            dropped.append((id, day, minute))
        }
        var stretched: [(id: String, minutes: UInt16)] = []
        func focusCalendarEventStretched(_ id: String, _ minutes: UInt16) {
            stretched.append((id, minutes))
        }
        var quickAddAt: [(day: Int32, minute: UInt16)] = []
        func focusQuickAddAt(_ day: Int32, _ minute: UInt16) { quickAddAt.append((day, minute)) }
        func focusQuickAddTyped(_ text: String) { quickAddTyped.append(text) }
        func focusQuickAddNextCalendar() { quickAddNextCalendarCount += 1 }
        func focusEventEditorTyped(_ field: EditorFieldFfi, _ text: String) {
            editorTyped.append((field, text))
        }
        func focusEventEditorScope(_ scope: EditScopeFfi) { editorScopes.append(scope) }
        func focusEventEditorTellGuests(_ on: Bool) { editorGuests.append(on) }
        func focusEventEditorNextOffer() { editorNextOfferCount += 1 }
        var mailOpened: [Int64] = []
        func focusCalendarOpenMail(_ message: Int64) { mailOpened.append(message) }
        var conflictPicks: [(row: UInt32, side: ConflictSideFfi)] = []
        var shownSet: [(calendar: Int64, shown: Bool)] = []
        func focusConflictPick(_ row: UInt32, _ side: ConflictSideFfi) { conflictPicks.append((row, side)) }
        func focusCalendarSetShown(_ calendar: Int64, _ shown: Bool) { shownSet.append((calendar, shown)) }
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

    nonisolated static func conflict() -> ConflictTableFfi {
        ConflictTableFfi(
            title: "Lunch with Ana changed in two places", line: "Pick a side for each field that differs.",
            mineHeading: "On this computer", theirsHeading: "Work",
            rows: [
                ConflictRowFfi(
                    label: "Time", mine: "12:30", theirs: "13:00", differs: true, chosen: .mine, here: true)
            ],
            foot: "", buttons: [FocusHintFfi(key: "Return", label: "save the mix", command: "save_mix")],
            keys: [])
    }

    @Test func aLongDateAndFourModesLeaveRoomForCalendarControls() {
        var screen = Self.screen()
        screen.calendars = "Calendars"
        screen.calendarsKey = "c"
        let bar = CalendarBar(screen: screen, run: { _ in })
        let wide = measured(bar, width: 1440)
        let narrow = measured(bar, width: 800)
        #expect(narrow.width <= 800)
        #expect(narrow.height > wide.height)
        screen.title = "Sunday 13 December"
        screen.calendars = "Calendars 5 of 5"
        screen.calendarsKey = "option+c"
        let regular = measured(CalendarBar(screen: screen, run: { _ in }), width: 1024)
        #expect(regular.height == wide.height)
    }

    @Test func aTallEventUsesItsRoomForTheWholeTitleWithoutStretchingShortEvents() {
        var card = Self.card("1@1")
        card.narrow = true
        card.w = 80
        card.lines = [.title(text: "Design review"), .time(text: "10:00 AM–11:30 AM")]
        let event = CalendarCard(card: card, model: CalendarModel(engine: Engine()))
        let short = measured(event.caption, width: 68, height: 34)
        let tall = measured(event.caption, width: 68, height: 84)
        #expect(short.height <= 34)
        #expect(tall.height > short.height + 12)
        #expect(tall.width <= 68)
        card.w = 46
        let overlap = CalendarCard(card: card, model: event.model)
        let halfLane = measured(overlap.caption, width: 34, height: 84)
        #expect(halfLane.height <= 34)
    }

    @Test func aBusyDayStaysInsideItsMonthCellInAShortWindow() {
        let items = (1...3).map {
            CalendarMonthItemFfi(id: "\($0)", time: "11:30 AM", title: "Budget and forecast", colour: "#2f8a68")
        }
        let cell = CalendarMonthCellFfi(
            day: 20724, label: "28", inMonth: true, today: true, weekend: false, items: items,
            more: "+2 more", loadPermille: 125, cursor: true, accessible: "September 28, five events")
        let day = CalendarMonthCell(cell: cell, model: CalendarModel(engine: Engine()))
        for height in [56.0, 96.0, 145.0] {
            let size = measured(day, width: 114, height: height)
            #expect(size.width <= 114)
            #expect(size.height <= height)
        }
    }

    @Test func aDraggedCardLandsOnTheQuarterHourItWasLetGoOver() {
        let engine = Engine()
        let model = CalendarModel(engine: engine)
        #expect(model.apply(.focusCalendar(screen: Self.screen())))
        let card = Self.card("1@1")

        model.drop(card, from: 20724, middle: 200, down: 62 * 3.5 + 4)
        #expect(engine.dropped.map(\.id) == ["1@1"] && engine.dropped.map(\.day) == [20724])
        #expect(engine.dropped.map(\.minute) == [14 * 60 + 30], "11:00 and three and a half hours")
        model.drop(card, from: 20724, middle: 200, down: 3)
        #expect(engine.dropped.count == 1, "less than a quarter hour is where it was")
        model.drop(card, from: 20724, middle: 9000, down: 62)
        #expect(engine.dropped.last?.day == 20724, "let go outside every day, it keeps its own")
        #expect(engine.dropped.map(\.minute).last == 720, "an hour after 11:00")

        model.stretch(card, down: 62 * 0.75)
        #expect(engine.stretched.map(\.minutes) == [90], "45 minutes and 45 more")
        model.stretch(card, down: -400)
        #expect(engine.stretched.last?.minutes == 15, "never shorter than a quarter hour")
        model.stretch(card, down: 2)
        #expect(engine.stretched.count == 2)
    }

    @Test func thePointerOpensADayAnEventsMenuAndASlot() {
        let engine = Engine()
        let model = CalendarModel(engine: engine)
        #expect(model.apply(.focusCalendar(screen: Self.screen())))

        model.open(day: 20730)
        #expect(engine.days == [20730] && engine.invoked == ["open_message"], "a click on a day is Return on it")
        model.run("duplicate_event", on: "7@1")
        #expect(engine.picks == ["7@1"] && engine.invoked.last == "duplicate_event")

        model.quickAdd(day: 20724, y: 62 * 14.75)
        #expect(engine.quickAddAt.map(\.day) == [20724])
        #expect(engine.quickAddAt.map(\.minute) == [14 * 60 + 30], "14:45 falls in the half hour from 14:30")
    }

    @Test func aClickInTheConflictOrThePopoverGoesDownOnlyWhileItIsShown() {
        let engine = Engine()
        let model = CalendarModel(engine: engine)
        var screen = Self.screen()
        #expect(model.apply(.focusCalendar(screen: screen)))
        #expect(model.keyContext == .calendar)
        model.conflictPick(0, .theirs)
        model.setShown(3, false)
        #expect(engine.conflictPicks.isEmpty && engine.shownSet.isEmpty, "nothing is shown to click")

        screen.popover = CalendarsPopoverFfi(
            title: "Calendars 1 of 1",
            groups: [
                CalendarsGroupFfi(
                    heading: "On this computer",
                    rows: [CalendarsRowFfi(id: 3, key: "1", name: "On this computer", colour: "", shown: true, note: "")])
            ],
            keys: [])
        #expect(model.apply(.focusCalendar(screen: screen)))
        #expect(model.keyContext == .calendarsPopover, "the digits are the popover's while it is open")
        model.setShown(3, false)
        #expect(engine.shownSet.map(\.calendar) == [3] && engine.shownSet.map(\.shown) == [false])

        screen.popover = nil
        screen.conflict = Self.conflict()
        #expect(model.apply(.focusCalendar(screen: screen)))
        #expect(model.keyContext == .calendarConflict, "h, l, 1 and 2 are the conflict's")
        model.conflictPick(0, .theirs)
        #expect(engine.conflictPicks.map(\.row) == [0] && engine.conflictPicks.map(\.side) == [.theirs])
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

    @Test func whileTheEditorAsksWhichOnesTheKeysAreThePickers() {
        let model = CalendarModel(engine: Engine())
        let choice = { (scope: EditScopeFfi, key: String?) in
            ScopeChoiceFfi(
                scope: scope, sentence: "Only Tuesday 29 September changes.",
                key: key.map { FocusHintFfi(key: $0, label: "Only this one", command: "scope_this") })
        }
        let editing = EventEditorFfi(
            heading: "Edit event", fields: [EditorFieldValueFfi(field: .title, text: "Standup")],
            when: "Today, 10:00", whenIsError: false, scope: .this, scopes: [choice(.this, nil)],
            guests: nil, error: nil, keys: [], suggestions: [])
        _ = model.apply(.focusCalendarSheets(editor: editing, quickAdd: nil))
        #expect(model.keyContext == .calendar, "a card with fields takes the typing itself")

        let asking = EventEditorFfi(
            heading: "Change a repeating event", fields: [], when: "Today, 10:00",
            whenIsError: false, scope: .this, scopes: [choice(.this, "1")], guests: nil,
            error: nil, keys: [], suggestions: [])
        _ = model.apply(.focusCalendarSheets(editor: asking, quickAdd: nil))
        #expect(asking.asksWhichOnes)
        #expect(model.keyContext == .eventScope)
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
