import PostioFFI
import SwiftUI

public struct CalendarsSettingsView: View {
    let model: CalendarsSettingsModel
    let onUpdatePassword: (Int64) -> Void

    @State private var revealed: Set<Int> = []
    @State private var hoursTyped = ""
    @FocusState private var hoursFocused: Bool

    /// `onUpdatePassword` hands the account id up rather than duplicating Settings ▸ Accounts' own
    /// credential flow.
    public init(model: CalendarsSettingsModel, onUpdatePassword: @escaping (Int64) -> Void) {
        self.model = model
        self.onUpdatePassword = onUpdatePassword
    }

    private func workHours(_ row: WorkHoursRowFfi) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Text(row.label).font(.system(size: 13, weight: .medium))
                TextField(row.placeholder, text: $hoursTyped)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 90)
                    .focused($hoursFocused)
                    .onSubmit { model.setWorkHours(hoursTyped) }
                    .accessibilityLabel(row.label)
            }
            Text(row.error ?? row.note).font(.system(size: 11.5))
                .foregroundStyle(row.error == nil ? Color.secondary : Color.red)
                .fixedSize(horizontal: false, vertical: true)
        }
        .onAppear { hoursTyped = row.text }
        .onChange(of: row.text) { _, text in hoursTyped = text }
        // Leaving the field is saying it, as Return is: nothing typed is dropped unread.
        .onChange(of: hoursFocused) { _, focused in
            if !focused, hoursTyped != row.text { model.setWorkHours(hoursTyped) }
        }
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                if let view = model.view {
                    if !view.accounts.isEmpty {
                        VStack(alignment: .leading, spacing: 10) {
                            heading(calendarsSyncHeading())
                            VStack(spacing: 0) {
                                ForEach(Array(view.accounts.enumerated()), id: \.offset) { index, row in
                                    syncRow(row, at: index)
                                    if index != view.accounts.count - 1 { Divider() }
                                }
                            }
                            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator))
                            Text(calendarsSyncNote()).font(.system(size: 11.5)).foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    if !view.off.isEmpty {
                        VStack(alignment: .leading, spacing: 10) {
                            heading(calendarsOffHeading())
                            VStack(spacing: 0) {
                                ForEach(Array(view.off.enumerated()), id: \.offset) { index, row in
                                    HStack(spacing: 12) {
                                        VStack(alignment: .leading, spacing: 1) {
                                            Text(row.title).font(.system(size: 13.5, weight: .bold))
                                            Text(row.detail).font(.system(size: 12)).foregroundStyle(.secondary)
                                                .fixedSize(horizontal: false, vertical: true)
                                        }
                                        Spacer(minLength: 8)
                                        Button(calendarsTurnOnLabel()) { model.turnOn(row.account) }
                                    }
                                    .padding(12)
                                    if index != view.off.count - 1 { Divider() }
                                }
                            }
                            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator))
                        }
                    }
                    ForEach(view.groups, id: \.heading) { group in
                        VStack(alignment: .leading, spacing: 10) {
                            heading(group.heading)
                            VStack(spacing: 0) {
                                ForEach(Array(group.rows.enumerated()), id: \.offset) { index, row in
                                    calendarRow(row)
                                    if index != group.rows.count - 1 { Divider() }
                                }
                            }
                            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator))
                        }
                    }
                    workHours(view.workHours)
                    Text(view.footer).font(.system(size: 11.5)).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    Text(calendarsRemindersNote()).font(.system(size: 11.5)).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .onAppear { model.opened() }
        .onDisappear { model.closed() }
        .sheet(
            isPresented: Binding(
                get: { model.accounts?.shown(in: .settings) != nil },
                set: { if !$0 { model.accounts?.close() } })
        ) {
            if let accounts = model.accounts, let adding = accounts.shown(in: .settings) {
                AddCalendarAccountCard(model: accounts, view: adding)
            }
        }
        .alert(
            model.turningOff?.question.heading ?? "",
            isPresented: Binding(get: { model.turningOff != nil }, set: { if !$0 { model.cancelTurnOff() } })
        ) {
            Button("Cancel", role: .cancel) { model.cancelTurnOff() }
            Button(calendarsTurnOffLabel(), role: .destructive) { model.confirmTurnOff() }
        } message: {
            Text(model.turningOff?.question.body ?? "")
        }
    }

    private func heading(_ text: String) -> some View {
        Text(text).font(.system(size: 12, weight: .bold)).foregroundStyle(.secondary)
    }

    private func syncRow(_ row: CalendarSyncRowFfi, at index: Int) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(row.title).font(.system(size: 13.5, weight: .bold))
                    if !row.detail.isEmpty {
                        Text(row.detail).font(.system(size: 12))
                            .foregroundStyle(row.state == .broken ? .red : .secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                Spacer(minLength: 8)
                Text(row.said).font(.system(size: 12)).foregroundStyle(.secondary)
                if row.state != .waiting {
                    Button(calendarsTurnOffLabel()) { model.askTurnOff(row.account) }
                        .buttonStyle(.plain)
                        .foregroundStyle(.secondary)
                }
                if let action = row.action {
                    Button(calendarsSyncActionLabel(action: action)) {
                        switch action {
                        case .syncNow: model.syncNow()
                        case .updatePassword: onUpdatePassword(row.account)
                        case .show:
                            if revealed.contains(index) { revealed.remove(index) } else { revealed.insert(index) }
                        }
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(12)
            if row.action == .show, revealed.contains(index) {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(row.changes, id: \.self) { change in
                        Text(change).font(.system(size: 11.5)).foregroundStyle(.secondary)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 10)
            }
        }
    }

    private func calendarRow(_ row: CalendarSettingsRowFfi) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 1) {
                Text(row.name).font(.system(size: 13, weight: .semibold))
                if !row.note.isEmpty {
                    Text(row.note).font(.system(size: 11.5)).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            Spacer(minLength: 8)
            Picker(
                "Default reminder on \(row.name)",
                selection: Binding(
                    get: { row.reminder }, set: { model.setReminder(row.id, $0) })
            ) {
                ForEach(row.reminders, id: \.minutes) { choice in
                    Text(choice.label).tag(choice.minutes)
                }
            }
            .labelsHidden()
            .fixedSize()
            if !row.choices.isEmpty {
                Picker(
                    "New events on \(row.name)",
                    selection: Binding(
                        get: { row.defaultFor }, set: { model.setDefaultFor(row.id, $0) })
                ) {
                    ForEach(row.choices, id: \.value) { choice in
                        Text(choice.label).tag(choice.value)
                    }
                }
                .labelsHidden()
                .fixedSize()
            }
            Toggle(
                "Show \(row.name)",
                isOn: Binding(get: { row.shown }, set: { model.setShown(row.id, $0) })
            )
            .labelsHidden()
            .toggleStyle(.switch)
        }
        .padding(12)
    }
}
