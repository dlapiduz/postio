import PostioFFI
import SwiftUI

/// A verb of the event under the cursor, pressable; its key is beside its word.
struct CalendarVerbButton: View {
    let verb: CalendarVerbFfi
    let run: (String) -> Void

    var body: some View {
        Button { run(verb.command) } label: {
            HStack(spacing: 6) {
                Text(verb.label).font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(verb.primary ? Color.white : Color.primary)
                if let cap = KeyCapSpelling.cap(verb.key) { KeyCap(cap) }
            }
            .lineLimit(1)
            .fixedSize()
            .padding(.horizontal, 10)
            .frame(height: 28)
            .background(
                RoundedRectangle(cornerRadius: 6)
                    .fill(verb.primary ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.quaternary))
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(verb.label)
    }
}

struct CalendarPeopleList: View {
    let heading: String?
    let people: [CalendarPersonFfi]

    var body: some View {
        if !people.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                if let heading { CalendarSectionHeading(heading) }
                ForEach(Array(people.enumerated()), id: \.offset) { _, person in
                    HStack(spacing: 8) {
                        Text(person.initials)
                            .font(.system(size: 10, weight: .semibold))
                            .frame(width: 24, height: 24)
                            .background(Circle().fill(.quaternary))
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(person.name).font(.system(size: 12.5, weight: .medium))
                            if !person.note.isEmpty {
                                Text(person.note).font(.system(size: 11)).foregroundStyle(.secondary)
                            }
                        }
                        Spacer(minLength: 8)
                        Text(person.answer)
                            .font(.system(size: 11.5))
                            .italic(person.tentative)
                            .foregroundStyle(.secondary)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
        }
    }
}

struct CalendarSectionHeading: View {
    let words: String

    init(_ words: String) { self.words = words }

    var body: some View {
        Text(words)
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(.secondary)
            .textCase(.uppercase)
            .accessibilityAddTraits(.isHeader)
    }
}

struct CalendarRelatedRow: View {
    let row: CalendarRelatedFfi

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "envelope").font(.system(size: 11)).foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                Text(row.subject).font(.system(size: 12.5, weight: .medium)).lineLimit(1)
                Text(row.detail).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// Day's panel: the event under the cursor (screens 02 and 10).
struct CalendarDetailPanel: View {
    let detail: CalendarDetailFfi
    let run: (String) -> Void
    let openMail: (Int64) -> Void

    var body: some View {
        if detail.title.isEmpty, let empty = detail.empty {
            Text(empty)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView(.vertical) {
                VStack(alignment: .leading, spacing: 16) {
                    heading
                    if let empty = detail.empty {
                        Text(empty).font(.system(size: 12.5)).foregroundStyle(.secondary)
                    }
                    if let banner = detail.banner {
                        Text(banner)
                            .font(.system(size: 12))
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(RoundedRectangle(cornerRadius: 8).fill(.quaternary))
                    }
                    CalendarVerbFlow(verbs: detail.verbs, run: run)
                    CalendarPeopleList(heading: detail.peopleHeading, people: detail.people)
                    place
                    if !detail.notes.isEmpty {
                        Text(detail.notes)
                            .font(.system(size: 12.5))
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    related
                    if let note = detail.privateNote {
                        VStack(alignment: .leading, spacing: 6) {
                            CalendarSectionHeading(note.heading)
                            Text(note.text)
                                .font(.system(size: 12.5))
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                            Text(note.said).font(.system(size: 11)).foregroundStyle(.secondary)
                        }
                    }
                }
                .padding(20)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(detail.title)
        }
    }

    private var heading: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                RoundedRectangle(cornerRadius: 2)
                    .fill(CalendarColour.of(detail.colour))
                    .frame(width: 9, height: 9)
                    .accessibilityHidden(true)
                Text(detail.calendarLine).font(.system(size: 12)).foregroundStyle(.secondary)
            }
            Text(detail.title)
                .font(.system(size: 21, weight: .bold))
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            HStack(spacing: 8) {
                Text(detail.when).font(.system(size: 13))
                if let countdown = detail.countdown {
                    Text(countdown).font(.system(size: 13)).foregroundStyle(.secondary)
                }
            }
        }
    }

    @ViewBuilder private var place: some View {
        if !detail.whereRows.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                CalendarSectionHeading("Where")
                ForEach(Array(detail.whereRows.enumerated()), id: \.offset) { _, row in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Image(systemName: row.call ? "video" : "mappin.and.ellipse")
                            .font(.system(size: 11)).foregroundStyle(.secondary)
                            .frame(width: 16)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(row.text).font(.system(size: 12.5, weight: .medium))
                            if !row.note.isEmpty {
                                Text(row.note).font(.system(size: 11)).foregroundStyle(.secondary)
                            }
                        }
                    }
                    .accessibilityElement(children: .combine)
                }
            }
        }
    }

    @ViewBuilder private var related: some View {
        if !detail.related.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                if let heading = detail.relatedHeading { CalendarSectionHeading(heading) }
                ForEach(Array(detail.related.enumerated()), id: \.offset) { _, row in
                    Button { openMail(row.message) } label: {
                        CalendarRelatedRow(row: row).frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }
}

struct CalendarVerbFlow: View {
    let verbs: [CalendarVerbFfi]
    let run: (String) -> Void

    var body: some View {
        if !verbs.isEmpty {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { buttons }
                VStack(alignment: .leading, spacing: 8) { buttons }
            }
        }
    }

    private var buttons: some View {
        ForEach(Array(verbs.enumerated()), id: \.offset) { _, verb in
            CalendarVerbButton(verb: verb, run: run)
        }
    }
}

/// The popover of an unanswered invitation, beside its event (screen 06).
struct CalendarInvitationCard: View {
    let invitation: CalendarInvitationFfi
    let run: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    RoundedRectangle(cornerRadius: 2)
                        .fill(CalendarColour.of(invitation.colour))
                        .frame(width: 9, height: 9)
                        .accessibilityHidden(true)
                    Text(invitation.calendarLine).font(.system(size: 11.5)).foregroundStyle(.secondary)
                }
                Text(invitation.title).font(.system(size: 16, weight: .bold))
                    .fixedSize(horizontal: false, vertical: true)
                Text(invitation.when).font(.system(size: 12.5))
            }
            if !invitation.overlaps.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    if let heading = invitation.overlapsHeading {
                        Text(heading).font(.system(size: 11.5, weight: .semibold)).foregroundStyle(.orange)
                    }
                    ForEach(Array(invitation.overlaps.enumerated()), id: \.offset) { _, overlap in
                        HStack(spacing: 6) {
                            RoundedRectangle(cornerRadius: 2)
                                .fill(CalendarColour.of(overlap.colour))
                                .frame(width: 8, height: 8)
                                .accessibilityHidden(true)
                            Text(overlap.title).font(.system(size: 12.5, weight: .medium)).lineLimit(1)
                            Text(overlap.time).font(.system(size: 11.5)).foregroundStyle(.secondary)
                            Spacer(minLength: 4)
                            if overlap.mine, let move = invitation.moveKey {
                                HintButton(move, run: run)
                            }
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
            }
            CalendarPeopleList(heading: invitation.peopleHeading, people: invitation.people)
            if let mail = invitation.mail {
                VStack(alignment: .leading, spacing: 6) {
                    CalendarSectionHeading("In your mail")
                    Button { run("open_message") } label: { CalendarRelatedRow(row: mail) }
                        .buttonStyle(.plain)
                }
            }
            Divider()
            CalendarVerbFlow(verbs: invitation.verbs, run: run)
        }
        .padding(14)
        .frame(width: 380, alignment: .leading)
        .background(.thickMaterial, in: .rect(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator, lineWidth: 0.5))
        .shadow(color: .black.opacity(0.22), radius: 14, y: 5)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Invitation, \(invitation.title)")
    }
}

/// Under "Calendars N of M": show or hide each calendar (screen 07).
struct CalendarsPopoverCard: View {
    /// Screen 07's two buttons: each opens a window of the app's.
    static let windows = ["add_account", "settings"]

    let popover: CalendarsPopoverFfi
    let setShown: (Int64, Bool) -> Void
    let run: (String) -> Void
    let present: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(popover.title).font(.system(size: 13, weight: .bold))
            ForEach(Array(popover.groups.enumerated()), id: \.offset) { _, group in
                VStack(alignment: .leading, spacing: 6) {
                    CalendarSectionHeading(group.heading)
                    ForEach(group.rows, id: \.id) { row in
                        HStack(spacing: 8) {
                            RoundedRectangle(cornerRadius: 3)
                                .fill(CalendarColour.of(row.colour))
                                .frame(width: 10, height: 10)
                                .accessibilityHidden(true)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(row.name).font(.system(size: 12.5, weight: .medium))
                                if !row.note.isEmpty {
                                    Text(row.note).font(.system(size: 11)).foregroundStyle(.secondary)
                                }
                            }
                            Spacer(minLength: 8)
                            if let cap = KeyCapSpelling.cap(row.key) { KeyCap(cap) }
                            Toggle(
                                row.name,
                                isOn: Binding(get: { row.shown }, set: { setShown(row.id, $0) })
                            )
                            .toggleStyle(.switch)
                            .controlSize(.mini)
                            .labelsHidden()
                        }
                    }
                }
            }
            Divider()
            HStack(spacing: 8) {
                ForEach(Self.windows, id: \.self) { command in
                    if let spec = PostioRegistry.commands.first(where: { $0.id == command }) {
                        Button(spec.title) { present(command) }.controlSize(.small)
                    }
                }
            }
            HStack(spacing: 12) {
                ForEach(Array(popover.keys.enumerated()), id: \.offset) { _, hint in
                    HintButton(hint, run: run)
                }
            }
        }
        .padding(14)
        .frame(width: 320, alignment: .leading)
        .background(.thickMaterial, in: .rect(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator, lineWidth: 0.5))
        .shadow(color: .black.opacity(0.22), radius: 14, y: 5)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(popover.title)
    }
}

/// An event changed here and on its server: one side is chosen for each field (screen 12).
struct CalendarConflictCard: View {
    /// The one button that writes what the table shows.
    static let saving = "save_mix"

    let table: ConflictTableFfi
    let pick: (UInt32, ConflictSideFfi) -> Void
    let run: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(table.title).font(.system(size: 15, weight: .bold))
            Text(table.line).font(.system(size: 12)).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Grid(alignment: .leading, horizontalSpacing: 8, verticalSpacing: 6) {
                GridRow {
                    Text("")
                    Text(table.mineHeading).font(.system(size: 11.5, weight: .semibold))
                        .fixedSize(horizontal: false, vertical: true)
                    Text(table.theirsHeading).font(.system(size: 11.5, weight: .semibold))
                        .fixedSize(horizontal: false, vertical: true)
                }
                ForEach(Array(table.rows.enumerated()), id: \.offset) { index, row in
                    GridRow {
                        Text(row.label).font(.system(size: 11.5)).foregroundStyle(.secondary)
                            .gridColumnAlignment(.trailing)
                        cell(row.mine, row: row, index: index, side: .mine)
                        cell(row.theirs, row: row, index: index, side: .theirs)
                    }
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            Text(table.foot).font(.system(size: 11.5)).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 8) {
                Spacer(minLength: 8)
                ForEach(Array(table.buttons.enumerated()), id: \.offset) { _, hint in
                    HintButton(hint, style: hint.command == Self.saving ? .primary : .card, run: run)
                }
            }
        }
        .padding(16)
        .frame(width: 620, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color(nsColor: .windowBackgroundColor)))
        .shadow(radius: 12, y: 4)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(table.title)
    }

    private func cell(_ words: String, row: ConflictRowFfi, index: Int, side: ConflictSideFfi) -> some View {
        let chosen = row.chosen == side
        return Button { pick(UInt32(index), side) } label: {
            Text(words)
                .font(.system(size: 12.5, weight: chosen && row.differs ? .semibold : .regular))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 8)
                .padding(.vertical, 5)
                .background(
                    RoundedRectangle(cornerRadius: 6)
                        .fill(chosen && row.differs ? AnyShapeStyle(Color.accentColor.opacity(0.18)) : AnyShapeStyle(.clear))
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 6)
                        .strokeBorder(Color.accentColor, lineWidth: row.here && chosen ? 1.5 : 0)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!row.differs)
        .accessibilityLabel("\(row.label), \(side == .mine ? table.mineHeading : table.theirsHeading): \(words)")
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

/// An event's verbs under the secondary click; each acts on the event clicked.
struct CalendarEventMenu: View {
    static let verbs = [
        "open_message", "edit_event", "move_event", "reschedule_event", "duplicate_event",
        "email_attendees", "join_call", "delete",
    ]

    let id: String
    let model: CalendarModel

    var body: some View {
        ForEach(Self.verbs, id: \.self) { command in
            if let spec = PostioRegistry.commands.first(where: { $0.id == command }) {
                if command == "delete" { Divider() }
                Button(commandTitle(id: command, context: .calendar) ?? spec.title) {
                    model.run(command, on: id)
                }
            }
        }
    }
}
