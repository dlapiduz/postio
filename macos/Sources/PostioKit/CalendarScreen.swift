import PostioFFI
import SwiftUI

public struct CalendarScreen: View {
    let model: CalendarModel

    public init(model: CalendarModel) {
        self.model = model
    }

    private static let firstRowHeight: CGFloat = 46
    public static let headerHeight: CGFloat = 54
    public static let allDayHeight: CGFloat = 28
    public static let footerHeight: CGFloat = 30

    public var body: some View {
        if let screen = model.screen {
            let adding = model.accounts?.shown(in: .calendar)
            let eventPanel = model.editor != nil || model.quickAdd != nil || screen.conflict != nil
            VStack(spacing: 0) {
                CalendarBar(screen: screen, run: model.run)
                Divider()
                GeometryReader { proxy in
                    Group {
                        if let month = screen.month {
                            CalendarMonthView(screen: screen, month: month, model: model)
                        } else {
                            CalendarTimeGrid(screen: screen, model: model)
                        }
                    }
                    .onAppear { model.laidOut(width: proxy.size.width) }
                    .onChange(of: proxy.size.width) { _, width in model.laidOut(width: width) }
                }
                Divider()
                CalendarFooter(screen: screen, run: model.run)
            }
            .background(Color(nsColor: .textBackgroundColor))
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Calendar, \(screen.title)")
            .coveredByPanel(adding != nil || eventPanel)
            .overlay {
                if let accounts = model.accounts, adding != nil {
                    CardBackdrop { accounts.close() }
                } else if eventPanel {
                    CardBackdrop { model.run("back") }
                } else if screen.popover != nil || screen.invitation != nil {
                    Color.clear.contentShape(Rectangle()).onTapGesture { model.run("back") }
                        .accessibilityHidden(true)
                }
            }
            .overlay(alignment: .topTrailing) {
                if let popover = screen.popover {
                    CalendarsPopoverCard(
                        popover: popover, setShown: model.setShown, run: model.run,
                        present: { model.present?($0) })
                        .padding(.top, Self.firstRowHeight - 4)
                        .padding(.trailing, 12)
                }
            }
            .overlay(alignment: .top) {
                if let accounts = model.accounts, let adding {
                    AddCalendarAccountCard(model: accounts, view: adding)
                        .padding(.top, 40)
                } else if let editor = model.editor {
                    EventEditorCardView(model: model, view: editor)
                        .padding(.top, 40)
                } else if let conflict = screen.conflict {
                    CalendarConflictCard(table: conflict, pick: model.conflictPick, run: model.run)
                        .padding(.top, 40)
                } else if let quickAdd = model.quickAdd {
                    QuickAddCardView(model: model, view: quickAdd)
                        .padding(.top, 40)
                }
            }
        }
    }
}

struct CalendarBar: View {
    let screen: CalendarScreenFfi
    let run: (String) -> Void

    var body: some View {
        SectionBarLayout(trailing: true) {
            HStack(spacing: 8) {
                HStack(spacing: 2) {
                    arrow("chevron.left", screen.earlierCommand, "Earlier")
                    arrow("chevron.right", screen.laterCommand, "Later")
                }
                Text(screen.title)
                    .font(.system(size: 18, weight: .semibold))
                    .accessibilityAddTraits(.isHeader)
                if !screen.subtitle.isEmpty {
                    Text(screen.subtitle)
                        .foregroundStyle(.secondary)
                }
                Button { run(screen.todayCommand) } label: {
                    HStack(spacing: 5) {
                        Text("Today").fontWeight(.medium)
                        if let cap = KeyCapSpelling.cap(screen.todayKey) { KeyCap(cap) }
                    }
                    .padding(.horizontal, 7)
                    .frame(height: 26)
                    .background(.quaternary, in: .rect(cornerRadius: 6))
                    .contentShape(Rectangle())
                }
            }
            modes
            HStack {
                if let calendars = screen.calendars {
                    Button { run(screen.calendarsCommand) } label: {
                        HStack(spacing: 5) {
                            Image(systemName: "calendar")
                            Text(calendars).fontWeight(.medium)
                            if let cap = KeyCapSpelling.cap(screen.calendarsKey) { KeyCap(cap) }
                            Image(systemName: "chevron.down").font(.system(size: 9, weight: .semibold))
                                .foregroundStyle(.secondary)
                        }
                        .padding(.horizontal, 6)
                        .frame(height: 28)
                        .contentShape(Rectangle())
                    }
                    .accessibilityLabel(calendars)
                }
            }
        }
        .buttonStyle(ChromeButtonStyle())
        .font(.system(size: 13))
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(.bar)
    }

    private var modes: some View {
        HStack(spacing: 2) {
            ForEach(Array(screen.views.enumerated()), id: \.offset) { _, tab in
                Button { run(tab.command) } label: {
                    HStack(spacing: 5) {
                        Text(tab.label).fontWeight(tab.selected ? .semibold : .regular)
                        if let cap = KeyCapSpelling.cap(tab.key) { KeyCap(cap) }
                    }
                    .padding(.horizontal, 7)
                    .frame(height: 26)
                    .background(
                        RoundedRectangle(cornerRadius: 6)
                            .fill(tab.selected ? Color(nsColor: .controlBackgroundColor) : .clear)
                            .shadow(color: .black.opacity(tab.selected ? 0.15 : 0), radius: 1, y: 0.5)
                    )
                    .contentShape(Rectangle())
                }
                .accessibilityLabel(tab.label)
                .accessibilityAddTraits(tab.selected ? .isSelected : [])
            }
        }
        .padding(2)
        .background(.quaternary, in: .rect(cornerRadius: 8))
        .fixedSize()
    }

    private func arrow(_ symbol: String, _ command: String, _ label: String) -> some View {
        Button { run(command) } label: {
            Image(systemName: symbol)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.secondary)
                .frame(width: 28, height: 30)
                .contentShape(Rectangle())
        }
        .help(label)
        .accessibilityLabel(label)
    }
}

struct CalendarTimeGrid: View {
    let screen: CalendarScreenFfi
    let model: CalendarModel
    @Environment(\.colorScheme) private var scheme
    @State private var dragged: (id: String, by: CGSize)?
    @State private var stretched: (id: String, by: CGFloat)?

    private var gutter: CGFloat { CGFloat(screen.columns.first?.x ?? 44) }

    var body: some View {
        HStack(spacing: 0) {
            VStack(spacing: 0) {
                headers
                Divider()
                allDay
                Divider()
                timeline
            }
            if screen.panelWidth > 0 {
                Divider()
                Group {
                    if let detail = screen.detail {
                        CalendarDetailPanel(detail: detail, run: model.run, openMail: model.openMail)
                    } else {
                        Color.clear.accessibilityHidden(true)
                    }
                }
                .frame(width: CGFloat(screen.panelWidth))
                .frame(maxHeight: .infinity)
                .background(Color(nsColor: .windowBackgroundColor))
            }
        }
        .overlay {
            if let empty = screen.empty {
                Text(empty)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(.regularMaterial, in: .rect(cornerRadius: 8))
            }
        }
    }

    private var headers: some View {
        ZStack(alignment: .topLeading) {
            ForEach(Array(screen.columns.enumerated()), id: \.offset) { _, column in
                CalendarDayHeader(column: column)
                    .frame(width: CGFloat(column.w), height: CalendarScreen.headerHeight)
                    .background(column.wide ? Color.primary.opacity(0.025) : .clear)
                    .offset(x: CGFloat(column.x))
            }
        }
        .frame(maxWidth: .infinity, minHeight: CalendarScreen.headerHeight, alignment: .topLeading)
    }

    private var allDay: some View {
        ZStack(alignment: .topLeading) {
            ForEach(Array(screen.columns.enumerated()), id: \.offset) { _, column in
                HStack(spacing: 3) {
                    ForEach(Array(column.allDay.enumerated()), id: \.offset) { _, chip in
                        Text(chip.title)
                            .font(.system(size: 11, weight: .semibold))
                            .lineLimit(1)
                            .padding(.horizontal, 5)
                            .frame(maxWidth: .infinity, minHeight: 20, alignment: .leading)
                            .background(
                                RoundedRectangle(cornerRadius: 4)
                                    .fill(CalendarColour.tint(chip.colour, dark: scheme == .dark))
                            )
                            .overlay(
                                RoundedRectangle(cornerRadius: 4)
                                    .strokeBorder(Color.accentColor, lineWidth: chip.cursor ? 2 : 0)
                            )
                            .contentShape(Rectangle())
                            .onTapGesture(count: 2) { model.open(chip.id) }
                            .onTapGesture { model.pick(chip.id) }
                            .contextMenu { CalendarEventMenu(id: chip.id, model: model) }
                            .accessibilityElement()
                            .help(chip.accessible)
                            .accessibilityLabel(chip.accessible)
                            .accessibilityAction { model.open(chip.id) }
                            .accessibilityAddTraits(chip.cursor ? [.isButton, .isSelected] : .isButton)
                    }
                    if let more = column.allDayMore {
                        Text(more).font(.system(size: 11)).foregroundStyle(.secondary)
                    }
                }
                .padding(.horizontal, 3)
                .frame(width: CGFloat(column.w), height: CalendarScreen.allDayHeight, alignment: .leading)
                .background(column.wide ? Color.primary.opacity(0.025) : .clear)
                .offset(x: CGFloat(column.x))
            }
        }
        .frame(maxWidth: .infinity, minHeight: CalendarScreen.allDayHeight, alignment: .topLeading)
    }

    private var timeline: some View {
        ScrollViewReader { reader in
            ScrollView(.vertical) {
                ZStack(alignment: .topLeading) {
                    hourLines
                    ForEach(Array(screen.columns.enumerated()), id: \.offset) { _, column in
                        ZStack(alignment: .topLeading) {
                            Rectangle()
                                .fill(column.wide ? Color.primary.opacity(0.025) : .clear)
                                .contentShape(Rectangle())
                                .gesture(
                                    SpatialTapGesture(count: 2).onEnded { tap in
                                        model.quickAdd(day: column.day, y: tap.location.y)
                                    })
                            ForEach(column.cards, id: \.id) { card in
                                let moved = dragged?.id == card.id ? dragged?.by ?? .zero : .zero
                                let longer = stretched?.id == card.id ? stretched?.by ?? 0 : 0
                                CalendarCard(card: card, model: model)
                                    .frame(width: CGFloat(card.w), height: max(CGFloat(card.h) + longer, 10))
                                    .overlay(alignment: .bottom) { stretchHandle(card) }
                                    .opacity(dragged?.id == card.id ? 0.85 : 1)
                                    .offset(x: CGFloat(card.x) + moved.width, y: CGFloat(card.y) + moved.height)
                                    .zIndex(dragged?.id == card.id ? 1 : 0)
                                    .gesture(card.hatched ? nil : move(card, in: column))
                            }
                        }
                        .frame(width: CGFloat(column.w), height: CGFloat(screen.dayHeight))
                        // A card carried over another day is drawn above that day's own.
                        .zIndex(column.cards.contains { $0.id == dragged?.id } ? 1 : 0)
                        .overlay(alignment: .leading) {
                            Rectangle().fill(.separator).frame(width: 0.5)
                        }
                        .offset(x: CGFloat(column.x))
                    }
                    nowLine
                    invitation
                }
                .background(alignment: .topLeading) {
                    VStack(spacing: 0) {
                        ForEach(0..<24, id: \.self) { hour in
                            Color.clear
                                .frame(width: 1, height: CGFloat(screen.hourHeight))
                                .id("hour-\(hour)")
                        }
                    }
                }
                .frame(
                    maxWidth: .infinity, minHeight: CGFloat(screen.dayHeight),
                    maxHeight: CGFloat(screen.dayHeight), alignment: .topLeading
                )
            }
            .onAppear { scroll(reader) }
            .onChange(of: screen.scrollMinute) { _, _ in scroll(reader) }
            .onChange(of: screen.view) { _, _ in scroll(reader) }
        }
    }

    private var quarterHour: CGFloat { max(CGFloat(screen.hourHeight) / 4, 1) }

    /// The drag is measured on the screen, not in the card: the card moves under the pointer, and
    /// its own coordinates would move with it.
    private func move(_ card: CalendarCardFfi, in column: CalendarColumnFfi) -> some Gesture {
        DragGesture(minimumDistance: 6, coordinateSpace: .global)
            .onChanged { value in
                let down = (value.translation.height / quarterHour).rounded() * quarterHour
                dragged = (card.id, CGSize(width: value.translation.width, height: down))
            }
            .onEnded { value in
                dragged = nil
                model.drop(
                    card, from: column.day,
                    middle: Double(column.x + card.x) + Double(card.w) / 2 + value.translation.width,
                    down: value.translation.height)
            }
    }

    @ViewBuilder
    private func stretchHandle(_ card: CalendarCardFfi) -> some View {
        if !card.hatched, card.h >= 20 {
            Color.clear
                .frame(height: 6)
                .contentShape(Rectangle())
                .onHover { inside in
                    (inside ? NSCursor.resizeUpDown : NSCursor.arrow).set()
                }
                .gesture(
                    DragGesture(minimumDistance: 2, coordinateSpace: .global)
                        .onChanged { value in
                            let down = (value.translation.height / quarterHour).rounded() * quarterHour
                            stretched = (card.id, down)
                        }
                        .onEnded { value in
                            stretched = nil
                            model.stretch(card, down: value.translation.height)
                        }
                )
                .accessibilityHidden(true)
        }
    }

    /// Beside its hatched card: to the right while there is room, else to the left.
    @ViewBuilder private var invitation: some View {
        if let invitation = screen.invitation,
           let column = screen.columns.first(where: { $0.cards.contains { $0.id == invitation.event } }),
           let card = column.cards.first(where: { $0.id == invitation.event })
        {
            let left = CGFloat(column.x + card.x)
            let right = left + CGFloat(card.w)
            let end = CGFloat((screen.columns.last?.x ?? 0) + (screen.columns.last?.w ?? 0))
            CalendarInvitationCard(invitation: invitation, run: model.run)
                .offset(x: right + 388 <= end ? right + 8 : max(left - 388, gutter), y: CGFloat(card.y))
        }
    }

    private func scroll(_ reader: ScrollViewProxy) {
        let hour = "hour-\(Int(screen.scrollMinute) / 60)"
        DispatchQueue.main.async { reader.scrollTo(hour, anchor: .top) }
    }

    private var hourLines: some View {
        ZStack(alignment: .topLeading) {
            ForEach(Array(screen.hours.enumerated()), id: \.offset) { _, mark in
                Rectangle()
                    .fill(.separator)
                    .frame(height: 0.5)
                    .padding(.leading, gutter)
                    .offset(y: CGFloat(mark.y))
                if mark.y > 0, !hidden(mark) {
                    Text(mark.label)
                        .font(.system(size: 10).monospacedDigit())
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.trailing)
                        .frame(width: gutter - 5, alignment: .trailing)
                        .offset(y: CGFloat(mark.y) + 1)
                        .accessibilityHidden(true)
                }
            }
        }
    }

    private func hidden(_ mark: CalendarHourFfi) -> Bool {
        guard let now = screen.now else { return false }
        return abs(Int(mark.y) - Int(now.y)) < 12
    }

    @ViewBuilder
    private var nowLine: some View {
        if let now = screen.now, Int(now.column) < screen.columns.count {
            let column = screen.columns[Int(now.column)]
            Rectangle()
                .fill(Color.red)
                .frame(width: CGFloat(column.w), height: 2)
                .offset(x: CGFloat(column.x), y: CGFloat(now.y) - 1)
            Circle()
                .fill(Color.red)
                .frame(width: 7, height: 7)
                .offset(x: CGFloat(column.x) - 3.5, y: CGFloat(now.y) - 3.5)
            Text(now.label)
                .font(.system(size: 10, weight: .semibold).monospacedDigit())
                .foregroundStyle(Color.red)
                .frame(width: gutter - 6, alignment: .trailing)
                .offset(y: CGFloat(now.y) - 6)
                .accessibilityLabel("Now, \(now.label)")
        }
    }
}

struct CalendarDayHeader: View {
    let column: CalendarColumnFfi

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Text(column.weekday)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(column.today ? Color.red : .primary)
                if column.today {
                    Text(column.date)
                        .font(.system(size: 14, weight: .bold))
                        .foregroundStyle(.white)
                        .frame(minWidth: 24, minHeight: 24)
                        .background(Circle().fill(Color.red))
                } else {
                    Text(column.date).font(.system(size: 15, weight: .semibold))
                }
                if !column.note.isEmpty {
                    Text(column.note)
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            CalendarLoadBar(meeting: column.meetingPermille, focus: column.focusPermille)
                .help(column.loadTooltip)
        }
        .padding(.horizontal, 8)
        .padding(.top, 10)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(column.accessible)
        .accessibilityAddTraits(.isHeader)
    }
}

struct CalendarLoadBar: View {
    let meeting: UInt16
    let focus: UInt16

    var body: some View {
        GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Capsule().fill(.quaternary)
                Capsule()
                    .fill(.secondary)
                    .frame(width: proxy.size.width * CGFloat(meeting) / 1000)
                Capsule()
                    .fill(.tertiary)
                    .frame(width: proxy.size.width * CGFloat(focus) / 1000)
                    .offset(x: proxy.size.width * CGFloat(meeting) / 1000)
            }
        }
        .frame(height: 3)
        .accessibilityHidden(true)
    }
}

struct CalendarCard: View {
    let card: CalendarCardFfi
    let model: CalendarModel
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let colour = CalendarColour.of(card.colour)
        ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 5)
                .fill(card.hatched ? Color(nsColor: .textBackgroundColor) : CalendarColour.tint(card.colour, dark: scheme == .dark))
            if card.hatched {
                CalendarHatch(colour: colour.opacity(scheme == .dark ? 0.35 : 0.22))
                    .clipShape(RoundedRectangle(cornerRadius: 5))
                RoundedRectangle(cornerRadius: 5).strokeBorder(colour, lineWidth: 1)
            }
            Rectangle()
                .fill(colour)
                .frame(width: 3)
                .clipShape(UnevenRoundedRectangle(topLeadingRadius: 5, bottomLeadingRadius: 5))
            caption
                .padding(.leading, 8)
                .padding(.trailing, 4)
                .padding(.top, 3)
        }
        .clipped()
        .overlay(
            RoundedRectangle(cornerRadius: 5)
                .strokeBorder(Color.accentColor, lineWidth: card.cursor ? 2 : 0)
        )
        .contentShape(Rectangle())
        .onTapGesture(count: 2) { model.open(card.id) }
        .onTapGesture { model.pick(card.id) }
        .contextMenu { CalendarEventMenu(id: card.id, model: model) }
        .accessibilityElement(children: .ignore)
        .help(card.accessible)
        .accessibilityLabel(card.accessible)
        .accessibilityAction { model.open(card.id) }
        .accessibilityAddTraits(card.cursor ? [.isButton, .isSelected] : .isButton)
    }

    var caption: some View {
        ViewThatFits(in: .vertical) {
            if card.narrow && card.w >= 76 {
                lines.lineLimit(2).fixedSize(horizontal: false, vertical: true)
            }
            lines.lineLimit(1)
        }
    }

    private var lines: some View {
        VStack(alignment: .leading, spacing: 1) {
            ForEach(Array(card.lines.enumerated()), id: \.offset) { _, line in
                lineView(line)
            }
        }
    }

    @ViewBuilder
    private func lineView(_ line: CalendarCardLineFfi) -> some View {
        switch line {
        case let .title(text):
            Text(text).font(.system(size: 12, weight: .semibold))
        case let .time(text), let .detail(text):
            Text(text).font(.system(size: 11)).foregroundStyle(.secondary)
        case let .avatars(initials):
            HStack(spacing: 2) {
                ForEach(Array(initials.enumerated()), id: \.offset) { _, letters in
                    Text(letters)
                        .font(.system(size: 9, weight: .semibold))
                        .frame(width: 18, height: 18)
                        .background(Circle().fill(.quaternary))
                }
            }
        }
    }
}

struct CalendarHatch: View {
    let colour: Color

    var body: some View {
        Canvas { context, size in
            var path = Path()
            var x: CGFloat = -size.height
            while x < size.width {
                path.move(to: CGPoint(x: x, y: size.height))
                path.addLine(to: CGPoint(x: x + size.height, y: 0))
                x += 8
            }
            context.stroke(path, with: .color(colour), lineWidth: 3)
        }
        .accessibilityHidden(true)
    }
}

struct CalendarMonthView: View {
    let screen: CalendarScreenFfi
    let month: CalendarMonthFfi
    let model: CalendarModel

    var body: some View {
        let rows = max(month.cells.count / 7, 1)
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                ForEach(Array(month.weekdays.enumerated()), id: \.offset) { _, name in
                    Text(name)
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(.secondary)
                        .padding(.leading, 10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .frame(height: 26)
            Divider()
            GeometryReader { proxy in
                let width = proxy.size.width / 7
                let height = proxy.size.height / CGFloat(rows)
                ZStack(alignment: .topLeading) {
                    ForEach(Array(month.cells.enumerated()), id: \.offset) { index, cell in
                        CalendarMonthCell(cell: cell, model: model)
                            .frame(width: width, height: height)
                            .offset(x: CGFloat(index % 7) * width, y: CGFloat(index / 7) * height)
                    }
                    if let popover = screen.dayPopover,
                       let at = month.cells.firstIndex(where: { $0.day == popover.day })
                    {
                        let column = at % 7
                        let row = at / 7
                        let x = column < 4 ? CGFloat(column + 1) * width + 8 : CGFloat(column) * width - 368
                        let lower = row * 2 >= rows
                        let room = lower ? CGFloat(row + 1) * height : proxy.size.height - CGFloat(row) * height
                        CalendarDayPopoverView(
                            popover: popover, tallest: room - 8, run: model.run,
                            open: { model.open(line: $0) })
                            .frame(width: 360)
                            .frame(height: room, alignment: lower ? .bottom : .top)
                            .offset(x: x, y: lower ? 0 : CGFloat(row) * height)
                    }
                }
            }
        }
    }
}

struct CalendarMonthCell: View {
    let cell: CalendarMonthCellFfi
    let model: CalendarModel

    private var details: String {
        let entries = cell.items.map { [$0.time, $0.title].filter { !$0.isEmpty }.joined(separator: " ") }
        return ([cell.accessible] + entries).joined(separator: "\n")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if cell.today {
                Text(cell.label)
                    .font(.system(size: 12.5, weight: .bold))
                    .foregroundStyle(.white)
                    .frame(minWidth: 22, minHeight: 22)
                    .background(Circle().fill(Color.red))
            } else {
                Text(cell.label)
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(cell.inMonth ? .primary : .tertiary)
            }
            if !cell.items.isEmpty {
                ViewThatFits(in: .vertical) {
                    VStack(alignment: .leading, spacing: 1) {
                        ForEach(cell.items, id: \.id) { item in
                            HStack(spacing: 4) {
                                dot(item)
                                if !item.time.isEmpty {
                                    Text(item.time)
                                        .font(.system(size: 10.5).monospacedDigit())
                                        .foregroundStyle(.secondary)
                                        .fixedSize()
                                }
                                Text(item.title).font(.system(size: 11.5))
                            }
                        }
                        more
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    HStack(spacing: 4) {
                        ForEach(cell.items, id: \.id) { dot($0) }
                        more
                    }
                }
                .lineLimit(1)
            }
            Spacer(minLength: 0)
            CalendarLoadBar(meeting: cell.loadPermille, focus: 0)
        }
        .padding(.horizontal, 7)
        .padding(.vertical, 5)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(cell.weekend ? Color.primary.opacity(0.025) : .clear)
        .overlay(alignment: .trailing) { Rectangle().fill(.separator).frame(width: 0.5) }
        .overlay(alignment: .bottom) { Rectangle().fill(.separator).frame(height: 0.5) }
        .overlay(
            Rectangle().strokeBorder(Color.accentColor, lineWidth: cell.cursor ? 2 : 0)
        )
        .contentShape(Rectangle())
        .onTapGesture { model.open(day: cell.day) }
        .accessibilityElement(children: .ignore)
        .help(details)
        .accessibilityLabel(details)
        .accessibilityAction { model.open(day: cell.day) }
        .accessibilityAddTraits(cell.cursor ? [.isButton, .isSelected] : .isButton)
    }

    private func dot(_ item: CalendarMonthItemFfi) -> some View {
        Circle().fill(CalendarColour.of(item.colour)).frame(width: 6, height: 6)
    }

    @ViewBuilder private var more: some View {
        if let more = cell.more {
            Text(more).font(.system(size: 11)).foregroundStyle(.secondary)
        }
    }
}

struct CalendarDayPopoverView: View {
    let popover: CalendarDayPopoverFfi
    let tallest: CGFloat
    let run: (String) -> Void
    let open: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(popover.title).font(.system(size: 15, weight: .bold))
            Text(popover.summary).font(.system(size: 12)).foregroundStyle(.secondary)
            Divider()
            ScrollView(.vertical) {
                VStack(alignment: .leading, spacing: 8) { lines }
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: max(tallest - 150, 60))
            .fixedSize(horizontal: false, vertical: true)
            Divider()
            keys
        }
        .padding(14)
        .background(.regularMaterial, in: .rect(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator, lineWidth: 0.5))
        .shadow(color: .black.opacity(0.18), radius: 12, y: 4)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(popover.title)
    }

    private var lines: some View {
        ForEach(Array(popover.lines.enumerated()), id: \.offset) { _, line in
            Button { open(line.id) } label: {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    RoundedRectangle(cornerRadius: 2)
                        .fill(CalendarColour.of(line.colour))
                        .frame(width: 8, height: 8)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(line.title).font(.system(size: 12.5, weight: .medium))
                        Text([line.time, line.calendar].filter { !$0.isEmpty }.joined(separator: " \u{b7} "))
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .combine)
        }
    }

    private var keys: some View {
            HStack(spacing: 8) {
                ForEach(Array(popover.keys.enumerated()), id: \.offset) { _, hint in
                    HintButton(hint, style: .card, run: run)
                }
            }
    }
}

struct CalendarFooter: View {
    let screen: CalendarScreenFfi
    let run: (String) -> Void

    var body: some View {
        HStack(spacing: 14) {
            ForEach(Array(screen.footer.enumerated()), id: \.offset) { _, hint in
                HStack(spacing: 0) { HintButton(hint, run: run) }
            }
            Spacer()
            Text(screen.summary).font(.system(size: 11.5)).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 14)
        .frame(height: CalendarScreen.footerHeight)
    }
}
